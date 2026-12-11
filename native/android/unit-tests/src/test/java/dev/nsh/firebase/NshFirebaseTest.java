package dev.nsh.firebase;

import static dev.nsh.firebase.HandlerArgumentsTest.args;
import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNotNull;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertTrue;
import static org.mockito.ArgumentMatchers.any;
import static org.mockito.ArgumentMatchers.argThat;
import static org.mockito.ArgumentMatchers.eq;
import static org.mockito.ArgumentMatchers.isA;
import static org.mockito.Mockito.doAnswer;
import static org.mockito.Mockito.mock;
import static org.mockito.Mockito.mockStatic;
import static org.mockito.Mockito.never;
import static org.mockito.Mockito.verify;
import static org.mockito.Mockito.when;
import static org.robolectric.Shadows.shadowOf;

import android.Manifest;
import android.app.Activity;
import android.content.Context;
import android.content.Intent;
import android.os.Looper;

import com.google.android.gms.tasks.Tasks;
import com.google.firebase.FirebaseApp;
import com.google.firebase.FirebaseOptions;
import com.google.firebase.analytics.FirebaseAnalytics;
import com.google.firebase.appcheck.AppCheckProviderFactory;
import com.google.firebase.appcheck.AppCheckToken;
import com.google.firebase.appcheck.FirebaseAppCheck;
import com.google.firebase.appcheck.debug.DebugAppCheckProviderFactory;
import com.google.firebase.appcheck.internal.DefaultFirebaseAppCheck;
import com.google.firebase.appcheck.playintegrity.PlayIntegrityAppCheckProviderFactory;
import com.google.firebase.perf.FirebasePerformance;
import com.google.firebase.perf.metrics.HttpMetric;
import com.google.firebase.remoteconfig.FirebaseRemoteConfig;

import com.longbridge.nsh.NshView;

import dev.nsh.firebase.messaging.MessagingEvents;

import org.json.JSONException;
import org.json.JSONObject;
import org.junit.After;
import org.junit.Before;
import org.junit.Test;
import org.junit.runner.RunWith;
import org.mockito.MockedStatic;
import org.robolectric.Robolectric;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.RuntimeEnvironment;
import org.robolectric.annotation.Config;

import java.time.Duration;
import java.util.Map;
import java.util.concurrent.atomic.AtomicReference;

@RunWith(RobolectricTestRunner.class)
@Config(sdk = 34)
public class NshFirebaseTest {
    private static final class Answer implements NshFirebase.Reply {
        Object value;
        String error;

        @Override
        public void resolve(Object value) {
            this.value = value;
        }

        @Override
        public void reject(String message) {
            error = message;
        }
    }

    private Context context;

    @Before
    public void attach() {
        context = RuntimeEnvironment.getApplication();
        NshFirebaseActivities.setCurrent(null);
        NshFirebase.attach(context);
    }

    @After
    public void forgetTheApp() {
        FirebaseApp.clearInstancesForTest();
    }

    private void configure() {
        FirebaseApp.initializeApp(context, new FirebaseOptions.Builder()
                .setApplicationId("1:123456789012:android:abc123def456")
                .setApiKey("AIzaSyFAKE-nsh-firebase-demo-0000000000")
                .setProjectId("demo-nsh")
                .build());
    }

    private static Answer dispatch(String name, Map<String, Object> args) {
        Answer answer = new Answer();
        NshFirebase.dispatch(name, args, answer);
        return answer;
    }

    @Test
    public void handlersRejectWhenFirebaseIsNotConfigured() {
        for (String name : new String[] {"firebase.messaging.token", "firebase.remote-config.get",
                "firebase.firestore.getDoc", "firebase.crashlytics.log", "firebase.appCheck.getToken",
                "firebase.perf.startTrace", "firebase.analytics.setUserId", "firebase.functions.call"}) {
            Answer answer = dispatch(name, args("name", "a", "path", "a/b", "key", "k"));
            assertNotNull(name, answer.error);
            assertTrue(answer.error, answer.error.contains("not configured"));
        }
    }

    @Test
    public void initDoesNotFallBackToAnotherProject() {
        assertFalse(NshFirebase.init(context));
        assertTrue(FirebaseApp.getApps(context).isEmpty());
    }

    @Test
    public void aNullUserIdClearsTheUser() {
        configure();
        FirebaseAnalytics analytics = analyticsAfter("firebase.analytics.setUserId", args("userId", null));
        verify(analytics).setUserId(null);
    }

    private static FirebaseAnalytics analyticsAfter(String name, Map<String, Object> args) {
        FirebaseAnalytics analytics = mock(FirebaseAnalytics.class);
        try (MockedStatic<FirebaseAnalytics> sdk = mockStatic(FirebaseAnalytics.class)) {
            sdk.when(() -> FirebaseAnalytics.getInstance(any())).thenReturn(analytics);
            assertNull(dispatch(name, args).error);
        }
        return analytics;
    }

    @Test
    public void consentWordsReachTheAnalyticsSdk() {
        configure();
        FirebaseAnalytics analytics = analyticsAfter("firebase.analytics.setConsent",
                args("analyticsStorage", "denied", "adStorage", "granted", "adUserData", null));
        verify(analytics).setConsent(Map.of(
                FirebaseAnalytics.ConsentType.ANALYTICS_STORAGE, FirebaseAnalytics.ConsentStatus.DENIED,
                FirebaseAnalytics.ConsentType.AD_STORAGE, FirebaseAnalytics.ConsentStatus.GRANTED));
    }

    @Test
    public void aUserPropertyReachesTheAnalyticsSdk() {
        configure();
        FirebaseAnalytics analytics = analyticsAfter("firebase.analytics.setUserProperty",
                args("key", "tier", "value", "gold"));
        verify(analytics).setUserProperty("tier", "gold");
    }

    @Test
    public void aScreenViewReachesTheAnalyticsSdk() {
        configure();
        FirebaseAnalytics analytics = analyticsAfter("firebase.analytics.logScreenView",
                args("screenName", "Inventory", "screenClass", "InventoryScreen"));
        verify(analytics).logEvent(eq("screen_view"), argThat(params ->
                "Inventory".equals(params.getString("screen_name"))
                        && "InventoryScreen".equals(params.getString("screen_class"))));
    }

    @Test
    public void settingDebugViewIsRefusedWithTheCommandThatWorks() {
        configure();
        String error = dispatch("firebase.analytics.setDebugViewEnabled", args("enabled", true)).error;
        assertTrue(error, error.contains("setprop debug.firebase.analytics.app"));
    }

    @Test
    public void anHttpMetricRunsForTheMeasuredDuration() {
        configure();
        FirebasePerformance performance = mock(FirebasePerformance.class);
        HttpMetric metric = mock(HttpMetric.class);
        when(performance.newHttpMetric("https://demo-nsh.firebaseio.com/.json", "GET")).thenReturn(metric);
        Answer answer;
        try (MockedStatic<FirebasePerformance> sdk = mockStatic(FirebasePerformance.class)) {
            sdk.when(FirebasePerformance::getInstance).thenReturn(performance);
            answer = dispatch("firebase.perf.recordHttpMetric", args(
                    "url", "https://demo-nsh.firebaseio.com/.json", "method", "GET",
                    "status", 200, "durationMs", 250.0));
        }
        assertNull(answer.error, answer.error);
        verify(metric).start();
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(200));
        verify(metric, never()).stop();
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(50));
        verify(metric).stop();
        assertEquals(Map.of("recorded", true), answer.value);
    }

    @Test
    public void anHttpMetricWithNoDurationIsReportedAsNotRecorded() {
        configure();
        Answer answer = dispatch("firebase.perf.recordHttpMetric", args(
                "url", "https://demo-nsh.firebaseio.com/.json", "method", "GET", "status", 200));
        assertNull(answer.error, answer.error);
        assertEquals(Map.of("recorded", false), answer.value);
    }

    private static DefaultFirebaseAppCheck appCheckHolding(AppCheckProviderFactory factory) {
        DefaultFirebaseAppCheck appCheck = mock(DefaultFirebaseAppCheck.class);
        AtomicReference<AppCheckProviderFactory> installed = new AtomicReference<>(factory);
        when(appCheck.getInstalledAppCheckProviderFactory()).thenAnswer(call -> installed.get());
        doAnswer(call -> {
            installed.set(call.getArgument(0));
            return null;
        }).when(appCheck).installAppCheckProviderFactory(any());
        AppCheckToken token = mock(AppCheckToken.class);
        when(token.getToken()).thenReturn("fake-app-check-token");
        when(token.getExpireTimeMillis()).thenReturn(1_700_000_000_000L);
        when(appCheck.getAppCheckToken(false)).thenReturn(Tasks.forResult(token));
        return appCheck;
    }

    private static void getsAnAppCheckToken(boolean debug) {
        Answer answer = dispatch("firebase.appCheck.getToken", args("debug", debug));
        shadowOf(Looper.getMainLooper()).idle();
        assertNull(answer.error, answer.error);
        assertEquals(Map.of("token", "fake-app-check-token", "expiresAtMs", 1_700_000_000_000L), answer.value);
    }

    @Test
    public void theHostsAppCheckFactoryIsLeftInPlace() {
        configure();
        AppCheckProviderFactory hosts = mock(AppCheckProviderFactory.class);
        DefaultFirebaseAppCheck appCheck = appCheckHolding(hosts);
        try (MockedStatic<FirebaseAppCheck> sdk = mockStatic(FirebaseAppCheck.class)) {
            sdk.when(FirebaseAppCheck::getInstance).thenReturn(appCheck);
            assertTrue(NshFirebase.init(context));
            getsAnAppCheckToken(false);
            verify(appCheck, never()).installAppCheckProviderFactory(any());
            getsAnAppCheckToken(true);
            assertTrue(appCheck.getInstalledAppCheckProviderFactory() instanceof DebugAppCheckProviderFactory);
            getsAnAppCheckToken(false);
            assertEquals(hosts, appCheck.getInstalledAppCheckProviderFactory());
        }
    }

    @Test
    public void aTokenAfterADebugTokenStillComesWhenNothingElseIsInstalled() {
        configure();
        DefaultFirebaseAppCheck appCheck = appCheckHolding(null);
        try (MockedStatic<FirebaseAppCheck> sdk = mockStatic(FirebaseAppCheck.class)) {
            sdk.when(FirebaseAppCheck::getInstance).thenReturn(appCheck);
            getsAnAppCheckToken(true);
            getsAnAppCheckToken(false);
            assertTrue(appCheck.getInstalledAppCheckProviderFactory() instanceof DebugAppCheckProviderFactory);
        }
    }

    @Test
    public void appCheckUsesPlayIntegrityUntilDebugIsAsked() {
        configure();
        DefaultFirebaseAppCheck appCheck = appCheckHolding(null);
        try (MockedStatic<FirebaseAppCheck> sdk = mockStatic(FirebaseAppCheck.class)) {
            sdk.when(FirebaseAppCheck::getInstance).thenReturn(appCheck);
            assertTrue(NshFirebase.init(context));
            verify(appCheck).installAppCheckProviderFactory(isA(PlayIntegrityAppCheckProviderFactory.class));
            dispatch("firebase.appCheck.getToken", args("debug", true));
            verify(appCheck).installAppCheckProviderFactory(isA(DebugAppCheckProviderFactory.class));
        }
    }

    @Test
    public void fetchStatusesUseTheContractsSpelling() {
        assertEquals("no_fetch_yet",
                NshFirebase.fetchStatusName(FirebaseRemoteConfig.LAST_FETCH_STATUS_NO_FETCH_YET));
        assertEquals("success", NshFirebase.fetchStatusName(FirebaseRemoteConfig.LAST_FETCH_STATUS_SUCCESS));
    }

    @Test
    public void everyCallOfTheContractHasAHandlerOnTheView() {
        NshView nsh = view(context);
        NshFirebase.register(nsh);
        for (String name : Wire.CALLS) verify(nsh).handle(eq(name), any());
        verify(nsh).handle(eq("firebase.firestore.getDoc"), any());
        verify(nsh).handle(eq("firebase.functions.call"), any());
        verify(nsh).handle(eq("firebase.analytics.setDebugViewEnabled"), any());
    }

    @Test
    public void theOptionsComeFromTheClientOfTheApp() throws JSONException {
        JSONObject config = new JSONObject("{\"project_info\":{\"project_id\":\"demo-nsh\",\"project_number\":\"1\","
                + "\"firebase_url\":\"https://demo-nsh.firebaseio.com\"},\"client\":["
                + client("dev.nsh.other", "1:1:android:other") + "," + client("dev.nsh.app", "1:1:android:app") + "]}");
        FirebaseOptions options = NshFirebase.options(config, "dev.nsh.app");
        assertEquals("1:1:android:app", options.getApplicationId());
        assertEquals("https://demo-nsh.firebaseio.com", options.getDatabaseUrl());
        assertNull(NshFirebase.options(config, "dev.nsh.absent"));
    }

    private static String client(String packageName, String appId) {
        return "{\"client_info\":{\"mobilesdk_app_id\":\"" + appId
                + "\",\"android_client_info\":{\"package_name\":\"" + packageName
                + "\"}},\"api_key\":[{\"current_key\":\"fake\"}]}";
    }

    private static NshView view(Context context) {
        NshView nsh = mock(NshView.class);
        when(nsh.getContext()).thenReturn(context);
        return nsh;
    }

    @Test
    public void failuresCarryCodesOnceTheBundleAskedForCapabilities() throws JSONException {
        NshFirebase.register(view(context));
        String plain = dispatch("firebase.remote-config.get", args("key", "k")).error;
        assertFalse(plain, plain.startsWith("nshfb2:"));
        assertNull(dispatch("firebase.core.capabilities", null).error);
        String coded = dispatch("firebase.remote-config.get", args("key", "k")).error;
        assertTrue(coded, coded.startsWith("nshfb2:"));
        assertEquals("core/not-configured",
                new JSONObject(coded.substring("nshfb2:".length())).getString("code"));
    }

    @Test
    public void eventsFromTheBridgeReachTheView() {
        NshView view = view(context);
        NshFirebase.register(view);
        MessagingEvents.tokenRefreshed("fake-token");
        shadowOf(Looper.getMainLooper()).idle();
        verify(view).send("firebase.messaging.tokenRefreshed", Map.of("token", "fake-token"));
    }

    private void declareNotifications() {
        shadowOf(context.getPackageManager())
                .getInternalMutablePackageInfo(context.getPackageName())
                .requestedPermissions = new String[] {Manifest.permission.POST_NOTIFICATIONS};
    }

    @Test
    public void askingForPermissionPromptsFromTheViewsActivity() {
        declareNotifications();
        Activity activity = Robolectric.buildActivity(Activity.class).setup().get();
        NshFirebase.attach(activity);
        Answer answer = dispatch("firebase.messaging.requestPermission", null);
        assertNull(answer.error, answer.error);
        assertNull("answered before the prompt", answer.value);
        Intent prompt = shadowOf(activity).getNextStartedActivity();
        assertNotNull("no prompt was shown", prompt);
        assertEquals("android.content.pm.action.REQUEST_PERMISSIONS", prompt.getAction());
    }

    @Test
    public void askingForPermissionWithoutAnActivityIsRefused() {
        declareNotifications();
        Answer answer = dispatch("firebase.messaging.requestPermission", null);
        assertNotNull(answer.error);
        assertTrue(answer.error, answer.error.contains("Activity"));
    }
}
