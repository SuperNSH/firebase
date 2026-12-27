package dev.nsh.firebase;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.anyBoolean;
import static org.mockito.ArgumentMatchers.anyMap;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.mockConstruction;
import static org.mockito.Mockito.mockStatic;
import static org.mockito.Mockito.never;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;
import static org.robolectric.Shadows.shadowOf;

import android.app.Activity;
import android.app.Application;
import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.content.Context;
import android.content.Intent;
import android.os.Bundle;
import android.os.Looper;

import com.google.android.gms.tasks.Tasks;
import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;
import com.google.firebase.analytics.FirebaseAnalytics;
import com.google.firebase.appcheck.AppCheckToken;
import com.google.firebase.appdistribution.AppDistributionRelease;
import com.google.firebase.appdistribution.FirebaseAppDistribution;
import com.google.firebase.appdistribution.FirebaseAppDistributionException;
import com.google.firebase.appcheck.FirebaseAppCheck;
import com.google.firebase.appcheck.debug.internal.DebugAppCheckProvider;
import com.google.firebase.appcheck.internal.DefaultFirebaseAppCheck;
import com.google.firebase.appcheck.internal.NetworkClient;
import com.google.firebase.appcheck.playintegrity.PlayIntegrityAppCheckProviderFactory;
import com.google.firebase.crashlytics.FirebaseCrashlytics;
import com.google.firebase.crashlytics.NshFirebaseFatalError;
import com.google.firebase.inappmessaging.FirebaseInAppMessaging;
import com.google.firebase.installations.FirebaseInstallations;
import com.google.firebase.installations.InstallationTokenResult;
import com.google.firebase.messaging.FirebaseMessaging;
import com.google.firebase.messaging.RemoteMessage;
import com.google.firebase.perf.FirebasePerformance;
import com.google.firebase.perf.metrics.HttpMetric;
import com.google.firebase.perf.metrics.Trace;
import com.google.firebase.remoteconfig.FirebaseRemoteConfig;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigFetchThrottledException;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigInfo;
import com.google.firebase.remoteconfig.FirebaseRemoteConfigValue;

import dev.nsh.firebase.messaging.NotificationPresses;
import dev.nsh.firebase.messaging.NshFirebaseMessagingReceiver;
import dev.nsh.firebase.messaging.RemoteMessages;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.mockito.ArgumentCaptor;
import org.mockito.MockedConstruction;
import org.mockito.MockedStatic;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.android.controller.ActivityController;
import org.robolectric.annotation.Config;

import java.time.Duration;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.Set;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34)
public class ProductHandlersTest {
    private static final class Answer {
        boolean ok;
        JSONObject value;

        String code() {
            assertNotNull("no answer", value);
            assertFalse(value.toString(), ok);
            return value.optString("code");
        }

        JSONObject reply() {
            assertNotNull("no answer", value);
            assertTrue(value.toString(), ok);
            return value;
        }
    }

    private Context context;
    private final List<String> events = new ArrayList<>();

    @Before
    public void configure() {
        context = RuntimeEnvironment.getApplication();
        NshFirebaseActivities.setCurrent(null);
        NshFirebaseEvents.setSink((name, payload) -> true);
        NshFirebaseEvents.setSink((name, payload) -> events.add(name + " " + payload));
        FirebaseApp.initializeApp(context, new FirebaseOptions.Builder()
                .setApplicationId("1:123456789012:android:abc123def456")
                .setApiKey("AIzaSyFAKE-nsh-firebase-demo-0000000000")
                .setProjectId("demo-nsh")
                .setGcmSenderId("123456789012")
                .build());
    }

    @After
    public void forgetTheApp() {
        FirebaseApp.clearInstancesForTest();
    }

    private Answer call(String name, String json) throws JSONException {
        Answer answer = new Answer();
        NshFirebaseHandlers.run(context, name, new JSONObject(json), new NshFirebaseReply((ok, value) -> {
            answer.ok = ok;
            answer.value = value;
        }));
        shadowOf(Looper.getMainLooper()).idle();
        return answer;
    }

    @Test
    public void theCapabilitiesListEveryLinkedProduct() throws JSONException {
        JSONObject reply = call(Wire.CORE_CAPABILITIES, "{}").reply();
        assertEquals("[\"installations\",\"analytics\",\"crashlytics\",\"messaging\",\"perf\","
                + "\"remote-config\",\"appCheck\",\"inAppMessaging\",\"appDistribution\"]",
                reply.getJSONArray("products").toString());
        assertEquals("[\"auth-ui\",\"phone-auth\",\"files\"]", reply.getJSONArray("features").toString());
        assertEquals(2, reply.getInt("protocol"));
        assertEquals("android", reply.getString("platform"));
        assertEquals(context.getPackageName(), reply.getString("applicationId"));
        assertTrue(reply.getBoolean("configured"));
    }

    @Test
    public void configuringADifferentProjectIsRefused() throws JSONException {
        String same = "{\"options\":{\"appId\":\"1:123456789012:android:abc123def456\","
                + "\"apiKey\":\"AIzaSyFAKE-nsh-firebase-demo-0000000000\",\"projectId\":\"demo-nsh\"}}";
        assertTrue(call(Wire.CORE_CONFIGURE, same).reply().getBoolean("configured"));
        assertEquals("core/config-mismatch",
                call(Wire.CORE_CONFIGURE, same.replace("demo-nsh\"", "demo-nsh-2\"")).code());
        assertEquals("core/invalid-argument", call(Wire.CORE_CONFIGURE, "{\"options\":{}}").code());
    }

    @Test
    public void anUnreadableArgumentIsInvalid() throws JSONException {
        assertEquals("core/invalid-argument", call(Wire.MESSAGING_SUBSCRIBE, "{}").code());
    }

    @Test
    public void eventParametersKeepTheirTypes() throws JSONException {
        FirebaseAnalytics analytics = mock(FirebaseAnalytics.class);
        try (MockedStatic<FirebaseAnalytics> sdk = mockStatic(FirebaseAnalytics.class)) {
            sdk.when(() -> FirebaseAnalytics.getInstance(any())).thenReturn(analytics);
            call(Wire.ANALYTICS_LOG_EVENT, "{\"name\":\"purchase\",\"params\":{\"count\":2,\"price\":1.5,"
                    + "\"gift\":true,\"note\":\"x\",\"items\":[{\"item_id\":\"a\",\"quantity\":3}]}}").reply();
        }
        ArgumentCaptor<Bundle> params = ArgumentCaptor.forClass(Bundle.class);
        verify(analytics).logEvent(eq("purchase"), params.capture());
        Bundle sent = params.getValue();
        assertEquals(2L, sent.get("count"));
        assertEquals(1.5, sent.get("price"));
        assertEquals(1L, sent.get("gift"));
        assertEquals("x", sent.get("note"));
        Bundle item = (Bundle) sent.getParcelableArray("items")[0];
        assertEquals("a", item.get("item_id"));
        assertEquals(3L, item.get("quantity"));
    }

    @Test
    public void aSessionIdThatNeverComesIsAnsweredEmpty() throws JSONException {
        FirebaseAnalytics analytics = mock(FirebaseAnalytics.class);
        when(analytics.getSessionId()).thenReturn(new com.google.android.gms.tasks.TaskCompletionSource<Long>().getTask());
        Answer answer;
        try (MockedStatic<FirebaseAnalytics> sdk = mockStatic(FirebaseAnalytics.class)) {
            sdk.when(() -> FirebaseAnalytics.getInstance(any())).thenReturn(analytics);
            answer = call(Wire.ANALYTICS_SESSION_ID, "{}");
        }
        assertNull(answer.value);
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(21));
        assertEquals("{}", answer.reply().toString());
    }

    @Test
    public void aRecordedErrorKeepsItsFramesAndReason() throws JSONException {
        FirebaseCrashlytics crashlytics = mock(FirebaseCrashlytics.class);
        try (MockedStatic<FirebaseCrashlytics> sdk = mockStatic(FirebaseCrashlytics.class)) {
            sdk.when(FirebaseCrashlytics::getInstance).thenReturn(crashlytics);
            call(Wire.CRASHLYTICS_RECORD_ERROR, "{\"message\":\"boom\",\"name\":\"TypeError\",\"reason\":\"tap\","
                    + "\"information\":[\"hint\"],\"stack\":\"run@app.js:12:3\\n    at go (lib.js:7:1)\"}").reply();
        }
        ArgumentCaptor<Throwable> recorded = ArgumentCaptor.forClass(Throwable.class);
        verify(crashlytics).log("hint");
        verify(crashlytics).recordException(recorded.capture());
        assertEquals("TypeError: boom (tap)", recorded.getValue().getMessage());
        StackTraceElement[] frames = recorded.getValue().getStackTrace();
        assertEquals("run", frames[0].getMethodName());
        assertEquals("app.js", frames[0].getFileName());
        assertEquals(12, frames[0].getLineNumber());
        assertEquals("go", frames[1].getMethodName());
        assertEquals(7, frames[1].getLineNumber());
    }

    @Test
    public void aFatalErrorIsRecordedAsOne() throws JSONException {
        FirebaseCrashlytics crashlytics = mock(FirebaseCrashlytics.class);
        try (MockedStatic<FirebaseCrashlytics> sdk = mockStatic(FirebaseCrashlytics.class);
                MockedStatic<NshFirebaseFatalError> fatal = mockStatic(NshFirebaseFatalError.class)) {
            sdk.when(FirebaseCrashlytics::getInstance).thenReturn(crashlytics);
            call(Wire.CRASHLYTICS_RECORD_ERROR, "{\"message\":\"boom\",\"fatal\":true,\"frames\":"
                    + "[{\"file\":\"a.rs\",\"line\":4,\"method\":\"main\"}]}").reply();
            fatal.verify(() -> NshFirebaseFatalError.record(any()));
        }
        verify(crashlytics, never()).recordException(any());
    }

    @Test
    public void aWholeCustomKeyIsALong() throws JSONException {
        FirebaseCrashlytics crashlytics = mock(FirebaseCrashlytics.class);
        try (MockedStatic<FirebaseCrashlytics> sdk = mockStatic(FirebaseCrashlytics.class)) {
            sdk.when(FirebaseCrashlytics::getInstance).thenReturn(crashlytics);
            call(Wire.CRASHLYTICS_SET_CUSTOM_KEY, "{\"key\":\"n\",\"value\":3}").reply();
            call(Wire.CRASHLYTICS_SET_CUSTOM_KEY, "{\"key\":\"d\",\"value\":0.5}").reply();
            call(Wire.CRASHLYTICS_SET_CUSTOM_KEY, "{\"key\":\"b\",\"value\":true}").reply();
        }
        verify(crashlytics).setCustomKey("n", 3L);
        verify(crashlytics).setCustomKey("d", 0.5);
        verify(crashlytics).setCustomKey("b", true);
    }

    @Test
    public void aTraceStopsWithItsMetricsAndAttributes() throws JSONException {
        FirebasePerformance performance = mock(FirebasePerformance.class);
        Trace trace = mock(Trace.class);
        HttpMetric metric = mock(HttpMetric.class);
        when(performance.newTrace("load")).thenReturn(trace);
        when(performance.newHttpMetric("https://demo-nsh.test/", "GET")).thenReturn(metric);
        try (MockedStatic<FirebasePerformance> sdk = mockStatic(FirebasePerformance.class)) {
            sdk.when(FirebasePerformance::getInstance).thenReturn(performance);
            String id = call(Wire.PERF_START_TRACE, "{\"name\":\"load\"}").reply().getString("id");
            call(Wire.PERF_STOP_TRACE, "{\"id\":\"" + id
                    + "\",\"metrics\":{\"rows\":4},\"attributes\":{\"kind\":\"cold\"}}").reply();
            String http = call(Wire.PERF_START_HTTP_METRIC,
                    "{\"url\":\"https://demo-nsh.test/\",\"method\":\"GET\"}").reply().getString("id");
            call(Wire.PERF_STOP_HTTP_METRIC, "{\"id\":\"" + http
                    + "\",\"responseCode\":204,\"contentType\":\"text/plain\"}").reply();
        }
        verify(trace).start();
        verify(trace).putMetric("rows", 4L);
        verify(trace).putAttribute("kind", "cold");
        verify(trace).stop();
        verify(metric).setHttpResponseCode(204);
        verify(metric).setResponseContentType("text/plain");
        verify(metric).stop();
    }

    @Test
    public void stoppingAnUnknownTraceOrMetricFails() throws JSONException {
        assertEquals("perf/sdk-error", call(Wire.PERF_STOP_TRACE, "{\"id\":\"absent\"}").code());
        assertEquals("perf/sdk-error", call(Wire.PERF_STOP_HTTP_METRIC, "{\"id\":\"absent\"}").code());
        assertEquals("perf/sdk-error", call(Wire.PERF_STOP_SCREEN_TRACE, "{\"id\":\"absent\"}").code());
    }

    @Test
    public void theMessageDisplayIsInstalledWhenTheAppIsConfigured() throws JSONException {
        FirebaseInAppMessaging messaging = mock(FirebaseInAppMessaging.class);
        try (MockedStatic<FirebaseInAppMessaging> sdk = mockStatic(FirebaseInAppMessaging.class)) {
            sdk.when(FirebaseInAppMessaging::getInstance).thenReturn(messaging);
            call(Wire.CORE_CONFIGURE, "{\"options\":{\"appId\":\"1:123456789012:android:abc123def456\","
                    + "\"apiKey\":\"AIzaSyFAKE-nsh-firebase-demo-0000000000\",\"projectId\":\"demo-nsh\"}}")
                    .reply();
        }
        verify(messaging).setMessageDisplayComponent(any());
    }

    @Test
    public void aTesterChecksForANewRelease() throws JSONException {
        FirebaseAppDistribution distribution = mock(FirebaseAppDistribution.class);
        AppDistributionRelease release = mock(AppDistributionRelease.class);
        when(release.getDisplayVersion()).thenReturn("1.2");
        when(release.getVersionCode()).thenReturn(7L);
        when(release.getReleaseNotes()).thenReturn("notes");
        when(distribution.isTesterSignedIn()).thenReturn(true);
        when(distribution.signInTester()).thenReturn(Tasks.forResult(null));
        when(distribution.checkForNewRelease()).thenReturn(Tasks.forResult(release));
        try (MockedStatic<FirebaseAppDistribution> sdk = mockStatic(FirebaseAppDistribution.class)) {
            sdk.when(FirebaseAppDistribution::getInstance).thenReturn(distribution);
            assertTrue(call("firebase.appDistribution.isTesterSignedIn", "{}").reply().getBoolean("signedIn"));
            call("firebase.appDistribution.signInTester", "{}").reply();
            call("firebase.appDistribution.signOutTester", "{}").reply();
            JSONObject found = call("firebase.appDistribution.checkForUpdate", "{}").reply().getJSONObject("release");
            assertEquals("1.2", found.getString("displayVersion"));
            assertEquals("7", found.getString("buildVersion"));
            assertEquals("notes", found.getString("releaseNotes"));
            when(distribution.checkForNewRelease()).thenReturn(Tasks.forResult(null));
            assertTrue(call("firebase.appDistribution.checkForUpdate", "{}").reply().isNull("release"));
        }
        verify(distribution).signOutTester();
    }

    @Test
    public void appDistributionWithoutTheTesterSdkIsUnavailable() throws JSONException {
        FirebaseAppDistribution distribution = mock(FirebaseAppDistribution.class);
        FirebaseAppDistributionException missing = mock(FirebaseAppDistributionException.class);
        when(missing.getErrorCode()).thenReturn(FirebaseAppDistributionException.Status.NOT_IMPLEMENTED);
        when(distribution.signInTester()).thenReturn(Tasks.forException(missing));
        try (MockedStatic<FirebaseAppDistribution> sdk = mockStatic(FirebaseAppDistribution.class)) {
            sdk.when(FirebaseAppDistribution::getInstance).thenReturn(distribution);
            assertEquals("core/unavailable", call("firebase.appDistribution.signInTester", "{}").code());
        }
    }

    @Test
    public void aScreenTraceNeedsAnActivity() throws JSONException {
        assertEquals("core/unavailable", call(Wire.PERF_START_SCREEN_TRACE, "{\"name\":\"Home\"}").code());
    }

    @Test
    public void remoteConfigFailuresHaveTheContractsCodes() throws JSONException {
        FirebaseRemoteConfig config = mock(FirebaseRemoteConfig.class);
        FirebaseRemoteConfigInfo info = mock(FirebaseRemoteConfigInfo.class);
        when(config.getInfo()).thenReturn(info);
        try (MockedStatic<FirebaseRemoteConfig> sdk = mockStatic(FirebaseRemoteConfig.class)) {
            sdk.when(FirebaseRemoteConfig::getInstance).thenReturn(config);
            when(config.fetch()).thenReturn(Tasks.forException(new FirebaseRemoteConfigFetchThrottledException(1L)));
            assertEquals("remote-config/throttled", call(Wire.REMOTE_CONFIG_FETCH, "{}").code());
            when(config.fetch()).thenReturn(Tasks.forException(
                    new IllegalStateException(new java.net.SocketTimeoutException())));
            assertEquals("remote-config/fetch-timeout", call(Wire.REMOTE_CONFIG_FETCH, "{}").code());
            when(config.fetch()).thenReturn(Tasks.forException(new IllegalStateException("secret text")));
            Answer failed = call(Wire.REMOTE_CONFIG_FETCH, "{}");
            assertEquals("remote-config/fetch-failed", failed.code());
            assertFalse(failed.value.toString().contains("secret"));
            when(config.fetch()).thenReturn(Tasks.forResult(null));
            when(info.getLastFetchStatus()).thenReturn(FirebaseRemoteConfig.LAST_FETCH_STATUS_SUCCESS);
            when(info.getFetchTimeMillis()).thenReturn(1_700_000_000_000L);
            JSONObject reply = call(Wire.REMOTE_CONFIG_FETCH, "{}").reply();
            assertEquals("success", reply.getString("lastFetchStatus"));
            assertEquals(1_700_000_000_000L, reply.getLong("fetchTimeMs"));
        }
    }

    @Test
    public void remoteConfigRemembersItsDefaultsAndNamesItsSources() throws JSONException {
        FirebaseRemoteConfig config = mock(FirebaseRemoteConfig.class);
        FirebaseRemoteConfigValue value = mock(FirebaseRemoteConfigValue.class);
        when(value.asString()).thenReturn("blue");
        when(value.getSource()).thenReturn(FirebaseRemoteConfig.VALUE_SOURCE_REMOTE);
        when(config.setDefaultsAsync(anyMap())).thenReturn(Tasks.forResult(null));
        when(config.getValue("color")).thenReturn(value);
        when(config.getAll()).thenReturn(Map.of("color", value));
        try (MockedStatic<FirebaseRemoteConfig> sdk = mockStatic(FirebaseRemoteConfig.class)) {
            sdk.when(FirebaseRemoteConfig::getInstance).thenReturn(config);
            call(Wire.REMOTE_CONFIG_SET_DEFAULTS, "{\"map\":{\"color\":\"red\",\"rows\":3,\"on\":true}}").reply();
            JSONObject defaults = call(Wire.REMOTE_CONFIG_GET_DEFAULTS, "{}").reply();
            assertEquals("red", defaults.get("color"));
            assertEquals(3, defaults.get("rows"));
            assertEquals(true, defaults.get("on"));
            JSONObject got = call(Wire.REMOTE_CONFIG_GET, "{\"key\":\"color\"}").reply();
            assertEquals("blue", got.getString("value"));
            assertEquals("remote", got.getString("source"));
            assertEquals("remote", call(Wire.REMOTE_CONFIG_GET_ALL, "{}").reply()
                    .getJSONObject("values").getJSONObject("color").getString("source"));
        }
    }

    @Test
    public void anInstallationTokenSaysWhenItExpires() throws JSONException {
        FirebaseInstallations installations = mock(FirebaseInstallations.class);
        InstallationTokenResult token = mock(InstallationTokenResult.class);
        when(token.getToken()).thenReturn("fake-token");
        when(token.getTokenCreationTimestamp()).thenReturn(1_700_000_000L);
        when(token.getTokenExpirationTimestamp()).thenReturn(604_800L);
        when(installations.getToken(true)).thenReturn(Tasks.forResult(token));
        when(installations.delete()).thenReturn(Tasks.forException(new IllegalStateException()));
        try (MockedStatic<FirebaseInstallations> sdk = mockStatic(FirebaseInstallations.class)) {
            sdk.when(FirebaseInstallations::getInstance).thenReturn(installations);
            JSONObject reply = call(Wire.INSTALLATIONS_GET_TOKEN, "{\"forceRefresh\":true}").reply();
            assertEquals(1_700_604_800_000L, reply.getLong("expiresAtMs"));
            assertEquals("installations/request-failed", call(Wire.INSTALLATIONS_DELETE, "{}").code());
        }
        ArgumentCaptor<com.google.firebase.installations.internal.FidListener> listener =
                ArgumentCaptor.forClass(com.google.firebase.installations.internal.FidListener.class);
        verify(installations).registerFidListener(listener.capture());
        listener.getValue().onFidChanged("fake-id");
        assertEquals(List.of("firebase.installations.idChanged {\"app\":\"[DEFAULT]\",\"id\":\"fake-id\"}"), events);
    }

    @Test
    public void appCheckActivatesTheProviderThatWasNamed() throws JSONException {
        DefaultFirebaseAppCheck appCheck = mock(DefaultFirebaseAppCheck.class);
        try (MockedStatic<FirebaseAppCheck> sdk = mockStatic(FirebaseAppCheck.class)) {
            sdk.when(FirebaseAppCheck::getInstance).thenReturn(appCheck);
            assertEquals("app-check/provider-not-ready", call(Wire.APP_CHECK_GET_TOKEN, "{}").code());
            assertEquals("app-check/attestation-unsupported",
                    call(Wire.APP_CHECK_ACTIVATE, "{\"provider\":\"appAttest\",\"autoRefresh\":true}").code());
            assertEquals("core/invalid-argument",
                    call(Wire.APP_CHECK_ACTIVATE, "{\"provider\":\"recaptcha\",\"autoRefresh\":true}").code());
            verify(appCheck, never()).installAppCheckProviderFactory(any(), anyBoolean());
            call(Wire.APP_CHECK_ACTIVATE, "{\"provider\":\"playIntegrity\",\"autoRefresh\":false}").reply();
            verify(appCheck).installAppCheckProviderFactory(any(PlayIntegrityAppCheckProviderFactory.class), eq(false));
        }
    }

    @Test
    public void aGivenDebugTokenReachesTheDebugProvider() throws JSONException {
        DefaultFirebaseAppCheck appCheck = mock(DefaultFirebaseAppCheck.class);
        ArgumentCaptor<com.google.firebase.appcheck.AppCheckProviderFactory> factory =
                ArgumentCaptor.forClass(com.google.firebase.appcheck.AppCheckProviderFactory.class);
        ArgumentCaptor<FirebaseAppCheck.AppCheckListener> listener =
                ArgumentCaptor.forClass(FirebaseAppCheck.AppCheckListener.class);
        try (MockedStatic<FirebaseAppCheck> sdk = mockStatic(FirebaseAppCheck.class);
                MockedConstruction<NetworkClient> network = mockConstruction(NetworkClient.class)) {
            sdk.when(FirebaseAppCheck::getInstance).thenReturn(appCheck);
            call(Wire.APP_CHECK_ACTIVATE,
                    "{\"provider\":\"debug\",\"debugToken\":\"fake-debug\",\"autoRefresh\":true}").reply();
            verify(appCheck).installAppCheckProviderFactory(factory.capture(), eq(true));
            assertTrue(factory.getValue().create(FirebaseApp.getInstance()) instanceof DebugAppCheckProvider);
            assertEquals(1, network.constructed().size());
        }
        verify(appCheck).addAppCheckListener(listener.capture());
        AppCheckToken token = mock(AppCheckToken.class);
        when(token.getToken()).thenReturn("fake-token");
        when(token.getExpireTimeMillis()).thenReturn(5L);
        listener.getValue().onAppCheckTokenChanged(token);
        assertEquals(1, events.size());
        assertTrue(events.get(0), events.get(0).startsWith("firebase.appCheck.tokenChanged "));
    }

    @Test
    public void messagingMapsFailuresToItsCodes() throws JSONException {
        FirebaseMessaging messaging = mock(FirebaseMessaging.class);
        when(messaging.getToken()).thenReturn(Tasks.forException(new java.io.IOException("SERVICE_NOT_AVAILABLE")));
        when(messaging.subscribeToTopic("bad topic")).thenReturn(Tasks.forException(new IllegalArgumentException()));
        when(messaging.subscribeToTopic("news")).thenReturn(Tasks.forResult(null));
        try (MockedStatic<FirebaseMessaging> sdk = mockStatic(FirebaseMessaging.class)) {
            sdk.when(FirebaseMessaging::getInstance).thenReturn(messaging);
            Answer failed = call(Wire.MESSAGING_TOKEN, "{}");
            assertEquals("messaging/token-failed", failed.code());
            assertEquals("SERVICE_NOT_AVAILABLE",
                    failed.value.getJSONObject("details").getString("nativeCode"));
            assertEquals("core/unavailable", call(Wire.MESSAGING_TOKEN, "{\"senderId\":\"999\"}").code());
            assertEquals("messaging/invalid-topic",
                    call(Wire.MESSAGING_SUBSCRIBE, "{\"topic\":\"bad topic\"}").code());
            assertEquals("news", call(Wire.MESSAGING_SUBSCRIBE, "{\"topic\":\"news\"}").reply().getString("topic"));
        }
    }

    @Test
    public void aChannelIsCreatedWithItsImportance() throws JSONException {
        call(Wire.MESSAGING_CREATE_CHANNEL, "{\"id\":\"orders\",\"name\":\"Orders\",\"importance\":2}").reply();
        NotificationChannel channel = context.getSystemService(NotificationManager.class)
                .getNotificationChannel("orders");
        assertEquals(NotificationManager.IMPORTANCE_LOW, channel.getImportance());
        assertEquals("core/invalid-argument", call(Wire.MESSAGING_CREATE_CHANNEL,
                "{\"id\":\"orders\",\"name\":\"Orders\",\"importance\":9}").code());
    }

    @Test
    @Config(sdk = 30)
    public void beforeAndroid13NotificationsNeedNoPermission() throws JSONException {
        JSONObject reply = call(Wire.MESSAGING_PERMISSION, "{}").reply();
        assertEquals("granted", reply.getString("permission"));
        assertEquals("authorized", reply.getString("status"));
    }

    private static Bundle push() {
        Bundle extras = new Bundle();
        extras.putString("google.message_id", "m1");
        extras.putString("from", "123456789012");
        extras.putString("collapse_key", "c");
        extras.putString("google.ttl", "60");
        extras.putString("gcm.n.e", "1");
        extras.putString("gcm.notification.e", "1");
        extras.putString("gcm.notification.title", "Hi");
        extras.putString("gcm.notification.body", "there");
        extras.putString("gcm.notification.android_channel_id", "orders");
        extras.putString("order", "7");
        return extras;
    }

    @Test
    public void aMessageCarriesEveryFieldTheSdkGives() throws JSONException {
        JSONObject json = RemoteMessages.json(new RemoteMessage(push()));
        assertEquals("m1", json.getString("messageId"));
        assertEquals("123456789012", json.getString("from"));
        assertEquals("c", json.getString("collapseKey"));
        assertEquals(60, json.getInt("ttl"));
        assertEquals("7", json.getJSONObject("data").getString("order"));
        JSONObject notification = json.getJSONObject("notification");
        assertEquals("Hi", notification.getString("title"));
        assertEquals("there", notification.getString("body"));
        assertEquals("orders", notification.getJSONObject("android").getString("channelId"));
    }

    @Test
    public void aPressFindsTheNotificationItsIntentLost() throws JSONException {
        new NshFirebaseMessagingReceiver().onReceive(context, new Intent().putExtras(push()));
        Intent press = new Intent().putExtra("google.message_id", "m1");
        NotificationPresses.pressed(context, press);
        assertEquals(1, events.size());
        JSONObject event = new JSONObject(events.get(0).substring("firebase.messaging.press ".length()));
        assertEquals("m1", event.getString("id"));
        assertEquals("Hi", event.getJSONObject("message").getJSONObject("notification").getString("title"));
        NotificationPresses.pressed(context, press);
        assertEquals("a press is reported once", 1, events.size());
    }

    @Test
    public void aColdStartFromANotificationIsTheInitialMessageOnce() throws JSONException {
        NshFirebaseActivities callbacks = new NshFirebaseActivities();
        ((Application) context).registerActivityLifecycleCallbacks(callbacks);
        try (ActivityController<Activity> controller = Robolectric.buildActivity(
                Activity.class, new Intent().putExtras(push())).setup()) {
            assertEquals(controller.get(), NshFirebaseActivities.current());
            assertTrue(NshFirebaseActivities.inForeground());
            JSONObject first = call(Wire.MESSAGING_INITIAL_MESSAGE, "{}").reply();
            assertEquals("m1", first.getJSONObject("message").getString("messageId"));
            assertTrue(call(Wire.MESSAGING_INITIAL_MESSAGE, "{}").reply().isNull("message"));
            controller.pause().stop();
            assertFalse(NshFirebaseActivities.inForeground());
            controller.destroy();
            assertNull(NshFirebaseActivities.current());
        } finally {
            ((Application) context).unregisterActivityLifecycleCallbacks(callbacks);
        }
    }

    @Test
    public void waveThreeHandlersValidateUnsupportedSchemesAndMissingArguments() throws JSONException {
        assertEquals("core/invalid-argument",
                call(Wire.STORAGE_COPY_URI, "{\"uri\":\"https://example.test/a.txt\"}").code());
        assertEquals("core/invalid-argument", call(Wire.AUTH_VERIFY_PHONE, "{}").code());
        assertEquals("core/invalid-argument", call(Wire.AUTH_PLAY_GAMES, "{}").code());
    }
}
