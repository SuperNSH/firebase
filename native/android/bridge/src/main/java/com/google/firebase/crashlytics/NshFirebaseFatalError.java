package com.google.firebase.crashlytics;

public final class NshFirebaseFatalError {
    private NshFirebaseFatalError() {}

    // why: the SDK records a handled error as fatal only through this member of its own package.
    public static void record(Throwable error) {
        FirebaseCrashlytics crashlytics = FirebaseCrashlytics.getInstance();
        try {
            crashlytics.core.logFatalException(error);
        } catch (LinkageError changed) {
            crashlytics.recordException(error);
        }
    }
}
