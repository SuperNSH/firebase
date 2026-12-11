package dev.nsh.firebase;

import com.google.firebase.analytics.FirebaseAnalytics.ConsentStatus;
import com.google.firebase.analytics.FirebaseAnalytics.ConsentType;

import java.util.EnumMap;
import java.util.Map;

public final class HandlerArguments {
    private static final long LONGEST_HTTP_METRIC_MS = 300_000;

    private HandlerArguments() {}

    public static Map<ConsentType, ConsentStatus> consent(Map<?, ?> args) {
        Map<ConsentType, ConsentStatus> consent = new EnumMap<>(ConsentType.class);
        putConsent(consent, args, "analyticsStorage", ConsentType.ANALYTICS_STORAGE);
        putConsent(consent, args, "adStorage", ConsentType.AD_STORAGE);
        putConsent(consent, args, "adUserData", ConsentType.AD_USER_DATA);
        putConsent(consent, args, "adPersonalization", ConsentType.AD_PERSONALIZATION);
        if (consent.isEmpty()) {
            throw new IllegalArgumentException("setConsent needs at least one consent type");
        }
        return consent;
    }

    private static void putConsent(Map<ConsentType, ConsentStatus> consent, Map<?, ?> args,
                                   String key, ConsentType type) {
        Object value = value(args, key);
        if (value == null) return;
        if ("granted".equals(value) || Boolean.TRUE.equals(value)) {
            consent.put(type, ConsentStatus.GRANTED);
        } else if ("denied".equals(value) || Boolean.FALSE.equals(value)) {
            consent.put(type, ConsentStatus.DENIED);
        } else {
            throw new IllegalArgumentException(key + " must be \"granted\" or \"denied\"");
        }
    }

    public static String userId(Map<?, ?> args) {
        Object value = value(args, "userId");
        return value == null ? null : String.valueOf(value);
    }

    public static String userPropertyName(Map<?, ?> args) {
        String name = text(args, "name");
        if (name == null) name = text(args, "key");
        if (name == null) throw new IllegalArgumentException("setUserProperty needs a name");
        return name;
    }

    public static String userPropertyValue(Map<?, ?> args) {
        Object value = value(args, "value");
        if (value instanceof Double || value instanceof Float) {
            double number = ((Number) value).doubleValue();
            if (number == Math.rint(number) && Math.abs(number) < 1L << 53) {
                return String.valueOf((long) number);
            }
        }
        return value == null ? null : String.valueOf(value);
    }

    public static String screenName(Map<?, ?> args) {
        String name = text(args, "screenName");
        if (name == null) name = text(args, "name");
        if (name == null) throw new IllegalArgumentException("logScreenView needs a screenName");
        return name;
    }

    public static String screenClass(Map<?, ?> args) {
        String screenClass = text(args, "screenClass");
        return screenClass != null ? screenClass : text(args, "class");
    }

    public static boolean isTimed(Map<?, ?> args) {
        return number(args, "durationMs") != null;
    }

    public static HttpMetricArguments httpMetric(Map<?, ?> args) {
        String url = text(args, "url");
        if (url == null) throw new IllegalArgumentException("recordHttpMetric needs a url");
        Number duration = number(args, "durationMs");
        if (duration == null || !(duration.doubleValue() >= 0)
                || duration.doubleValue() > LONGEST_HTTP_METRIC_MS) {
            throw new IllegalArgumentException("recordHttpMetric needs a durationMs of at most "
                    + LONGEST_HTTP_METRIC_MS + ": a request with no measured duration is not recorded");
        }
        String method = text(args, "method");
        return new HttpMetricArguments(url, method == null ? "GET" : method,
                Math.round(duration.doubleValue()), number(args, "status"),
                number(args, "requestBytes"), number(args, "responseBytes"));
    }

    private static Object value(Map<?, ?> args, String key) {
        return args == null ? null : args.get(key);
    }

    private static String text(Map<?, ?> args, String key) {
        Object value = value(args, key);
        return value instanceof String && !((String) value).isEmpty() ? (String) value : null;
    }

    private static Number number(Map<?, ?> args, String key) {
        Object value = value(args, key);
        return value instanceof Number ? (Number) value : null;
    }

    public static final class HttpMetricArguments {
        public final String url;
        public final String method;
        public final long durationMs;
        public final Number status;
        public final Number requestBytes;
        public final Number responseBytes;

        HttpMetricArguments(String url, String method, long durationMs, Number status,
                            Number requestBytes, Number responseBytes) {
            this.url = url;
            this.method = method;
            this.durationMs = durationMs;
            this.status = status;
            this.requestBytes = requestBytes;
            this.responseBytes = responseBytes;
        }

        public boolean matches(long elapsedMs) {
            return Math.abs(elapsedMs - durationMs) <= Math.max(20, durationMs / 10);
        }
    }
}
