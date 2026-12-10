import FirebaseCrashlytics
import NshFirebaseBridge

@_cdecl("nshfb_register_crashlytics")
public func nshfbRegisterCrashlytics() {
    Bridge.register(
        "crashlytics",
        ["firebase.crashlytics.didCrashDuringPreviousExecution": didCrashDuringPreviousExecution])
}

@MainActor
private func didCrashDuringPreviousExecution(_ args: [String: Any], _ reply: @escaping Reply) {
    Bridge.withApp(reply) {
        let crashed = Crashlytics.crashlytics().didCrashDuringPreviousExecution()
        reply(.success(["crashed": crashed]))
    }
}
