import FirebaseCrashlytics
import Foundation
import NshFirebaseBridge

@_cdecl("nshfb_register_crashlytics")
public func nshfbRegisterCrashlytics() {
    Bridge.register(.crashlytics, CrashlyticsCalls.handlers)
}

enum CrashlyticsCalls {
    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.on(.crashlyticsLog) { (args: CrashlyticsLogArgs, answer: Answer<Empty>) in
            Crashlytics.crashlytics().log(args.message)
            answer()
        }
        handlers.onObject(.crashlyticsSetUserId) { args, answer in
            Crashlytics.crashlytics().setUserID(args["id"] as? String)
            answer([:])
        }
        handlers.on(.crashlyticsSetCustomKey) { (args: CrashlyticsSetCustomKeyArgs, answer: Answer<Empty>) in
            Crashlytics.crashlytics().setCustomValue(try customValue(args.value), forKey: args.key)
            answer()
        }
        handlers.on(.crashlyticsSendUnsentReports) { (_: Empty, answer: Answer<Empty>) in
            Crashlytics.crashlytics().sendUnsentReports()
            answer()
        }
        handlers.on(.crashlyticsDeleteUnsentReports) { (_: Empty, answer: Answer<Empty>) in
            Crashlytics.crashlytics().deleteUnsentReports()
            answer()
        }
        handlers.on(.crashlyticsCheckForUnsentReports) {
            (_: Empty, answer: Answer<CrashlyticsCheckForUnsentReportsReply>) in
            Crashlytics.crashlytics().checkForUnsentReports { unsent in
                answer(CrashlyticsCheckForUnsentReportsReply(unsent: unsent))
            }
        }
        handlers.on(.crashlyticsDidCrashDuringPreviousExecution) {
            (_: Empty, answer: Answer<CrashlyticsDidCrashDuringPreviousExecutionReply>) in
            let crashed = Crashlytics.crashlytics().didCrashDuringPreviousExecution()
            answer(CrashlyticsDidCrashDuringPreviousExecutionReply(crashed: crashed))
        }
        handlers.on(.crashlyticsSetCollectionEnabled) {
            (args: CrashlyticsSetCollectionEnabledArgs, answer: Answer<Empty>) in
            Crashlytics.crashlytics().setCrashlyticsCollectionEnabled(args.enabled)
            answer()
        }
        handlers.on(.crashlyticsIsCollectionEnabled) {
            (_: Empty, answer: Answer<CrashlyticsIsCollectionEnabledReply>) in
            let enabled = Crashlytics.crashlytics().isCrashlyticsCollectionEnabled()
            answer(CrashlyticsIsCollectionEnabledReply(enabled: enabled))
        }
        handlers.on(.crashlyticsRecordError) { (args: CrashlyticsRecordErrorArgs, answer: Answer<Empty>) in
            try record(CrashReport(args), on: Crashlytics.crashlytics())
            answer()
        }
        handlers.on(.crashlyticsCrash) { (_: Empty, answer: Answer<Empty>) in
            answer()
            DispatchQueue.main.async {
                NSException(
                    name: NSExceptionName("FirebaseCrashlyticsTestCrash"),
                    reason: "a test crash the app asked for"
                ).raise()
            }
        }
        return handlers
    }

    private static func customValue(_ value: WireJSON) throws -> Any? {
        switch value {
        case .null: return nil
        case .array, .object: return String(decoding: try JSONEncoder().encode(value), as: UTF8.self)
        default: return value.value
        }
    }

    private static func record(_ report: CrashReport, on crashlytics: Crashlytics) throws {
        report.information.forEach { crashlytics.log($0) }
        guard report.fatal || !report.frames.isEmpty else {
            crashlytics.record(error: report.error)
            return
        }
        let model = report.model
        guard report.fatal else {
            crashlytics.record(exceptionModel: model)
            return
        }
        let onDemand = NSSelectorFromString("recordOnDemandExceptionModel:")
        guard crashlytics.responds(to: onDemand) else {
            throw BridgeError("crashlytics/sdk-error", "this Crashlytics SDK records no fatal error")
        }
        model.setValue(true, forKey: "isFatal")
        model.setValue(true, forKey: "onDemand")
        crashlytics.perform(onDemand, with: model)
    }
}
