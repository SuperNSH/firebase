package dev.nsh.firebase;

import static org.junit.Assert.assertEquals;
import static org.junit.Assert.assertFalse;
import static org.junit.Assert.assertNull;
import static org.junit.Assert.assertThrows;
import static org.junit.Assert.assertTrue;

import com.google.firebase.analytics.FirebaseAnalytics.ConsentStatus;
import com.google.firebase.analytics.FirebaseAnalytics.ConsentType;

import org.junit.Test;

import java.util.HashMap;
import java.util.Map;

public class HandlerArgumentsTest {
    static Map<String, Object> args(Object... pairs) {
        Map<String, Object> args = new HashMap<>();
        for (int i = 0; i < pairs.length; i += 2) args.put((String) pairs[i], pairs[i + 1]);
        return args;
    }

    @Test
    public void consentReadsTheWordsTheClientsSend() {
        assertEquals(
                Map.of(ConsentType.ANALYTICS_STORAGE, ConsentStatus.DENIED,
                        ConsentType.AD_STORAGE, ConsentStatus.GRANTED),
                HandlerArguments.consent(args("analyticsStorage", "denied", "adStorage", "granted", "adUserData", null)));
    }

    @Test
    public void consentReadsBooleans() {
        assertEquals(
                Map.of(ConsentType.AD_USER_DATA, ConsentStatus.DENIED, ConsentType.AD_PERSONALIZATION, ConsentStatus.GRANTED),
                HandlerArguments.consent(args("adUserData", false, "adPersonalization", true)));
    }

    @Test
    public void consentRefusesAWordItDoesNotKnow() {
        assertThrows(IllegalArgumentException.class, () -> HandlerArguments.consent(args("adStorage", "yes")));
    }

    @Test
    public void consentWithNothingToSetIsRefused() {
        assertThrows(IllegalArgumentException.class, () -> HandlerArguments.consent(null));
        assertThrows(IllegalArgumentException.class, () -> HandlerArguments.consent(args("adStorage", null)));
    }

    @Test
    public void anAbsentUserIdIsNull() {
        assertNull(HandlerArguments.userId(args("userId", null)));
        assertNull(HandlerArguments.userId(null));
        assertEquals("u1", HandlerArguments.userId(args("userId", "u1")));
    }

    @Test
    public void userPropertyTakesItsNameFromEitherKey() {
        assertEquals("tier", HandlerArguments.userPropertyName(args("key", "tier")));
        assertEquals("tier", HandlerArguments.userPropertyName(args("name", "tier")));
        assertThrows(IllegalArgumentException.class, () -> HandlerArguments.userPropertyName(args("value", "gold")));
    }

    @Test
    public void userPropertyValuesBecomeText() {
        assertEquals("gold", HandlerArguments.userPropertyValue(args("value", "gold")));
        assertEquals("5", HandlerArguments.userPropertyValue(args("value", 5)));
        assertEquals("5", HandlerArguments.userPropertyValue(args("value", 5.0)));
        assertEquals("1.5", HandlerArguments.userPropertyValue(args("value", 1.5)));
        assertEquals("true", HandlerArguments.userPropertyValue(args("value", true)));
        assertNull(HandlerArguments.userPropertyValue(args("value", null)));
    }

    @Test
    public void screenViewReadsBothSpellings() {
        assertEquals("Inventory", HandlerArguments.screenName(args("screenName", "Inventory")));
        assertEquals("mini", HandlerArguments.screenName(args("name", "mini")));
        assertEquals("InventoryScreen", HandlerArguments.screenClass(args("screenClass", "InventoryScreen")));
        assertEquals("App", HandlerArguments.screenClass(args("class", "App")));
        assertNull(HandlerArguments.screenClass(args("screenClass", null)));
        assertThrows(IllegalArgumentException.class, () -> HandlerArguments.screenName(args()));
    }

    private static Map<String, Object> event(Object... changes) {
        Map<String, Object> event = args("url", "https://demo-nsh.firebaseio.com/.json",
                "method", "POST", "status", 200, "durationMs", 120.4, "requestBytes", null, "responseBytes", 24);
        event.putAll(args(changes));
        return event;
    }

    @Test
    public void anHttpMetricKeepsTheMeasuredDuration() {
        HandlerArguments.HttpMetricArguments metric = HandlerArguments.httpMetric(event());
        assertEquals(120, metric.durationMs);
        assertEquals("POST", metric.method);
        assertNull(metric.requestBytes);
        assertEquals(24, metric.responseBytes);
    }

    @Test
    public void anHttpMetricThatCannotBeTimedIsRefused() {
        for (Object duration : new Object[] {null, -1, 300_001, Double.NaN}) {
            assertThrows(IllegalArgumentException.class,
                    () -> HandlerArguments.httpMetric(event("durationMs", duration)));
        }
        assertThrows(IllegalArgumentException.class, () -> HandlerArguments.httpMetric(event("url", "")));
    }

    @Test
    public void anHttpMetricIsDroppedWhenTheTimerWasLate() {
        HandlerArguments.HttpMetricArguments metric = HandlerArguments.httpMetric(event());
        assertTrue(metric.matches(125));
        assertFalse(metric.matches(0));
        assertFalse(metric.matches(4_000));
    }
}
