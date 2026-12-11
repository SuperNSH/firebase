import FirebaseAnalytics
import Foundation
import NshFirebaseBridge
import StoreKit

@_cdecl("nshfb_register_analytics")
public func nshfbRegisterAnalytics() {
    Bridge.register(.analytics, AnalyticsCalls.handlers)
}

enum AnalyticsCalls {
    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.onObject(.analyticsLogEvent) { args, answer in
            guard let name = AnalyticsArguments.text(args["name"]) else {
                throw AnalyticsArguments.invalid("firebase.analytics.logEvent needs a name")
            }
            Analytics.logEvent(
                name, parameters: AnalyticsArguments.parameters(args["params"] as? [String: Any] ?? [:]))
            answer([:])
        }
        handlers.on(.analyticsSetUserId) { (args: AnalyticsSetUserIdArgs, answer: Answer<Empty>) in
            Analytics.setUserID(args.userId)
            answer()
        }
        handlers.onObject(.analyticsSetUserProperty) { args, answer in
            let (name, value) = try AnalyticsArguments.userProperty(args)
            Analytics.setUserProperty(value, forName: name)
            answer([:])
        }
        handlers.onObject(.analyticsLogScreenView) { args, answer in
            Analytics.logEvent(
                AnalyticsEventScreenView, parameters: try AnalyticsArguments.screenView(args))
            answer([:])
        }
        handlers.onObject(.analyticsSetConsent) { args, answer in
            Analytics.setConsent(try AnalyticsArguments.consent(args))
            answer([:])
        }
        handlers.on(.analyticsSetCollectionEnabled) {
            (args: AnalyticsSetCollectionEnabledArgs, answer: Answer<Empty>) in
            Analytics.setAnalyticsCollectionEnabled(args.enabled)
            answer()
        }
        handlers.on(.analyticsSetSessionTimeout) {
            (args: AnalyticsSetSessionTimeoutArgs, answer: Answer<Empty>) in
            Analytics.setSessionTimeoutInterval(TimeInterval(args.ms) / 1000)
            answer()
        }
        handlers.on(.analyticsResetData) { (_: Empty, answer: Answer<Empty>) in
            Analytics.resetAnalyticsData()
            answer()
        }
        handlers.onObject(.analyticsSetDefaultEventParameters) { args, answer in
            Analytics.setDefaultEventParameters(args["params"] as? [String: Any])
            answer([:])
        }
        handlers.on(.analyticsAppInstanceId) { (_: Empty, answer: Answer<AnalyticsAppInstanceIdReply>) in
            answer(AnalyticsAppInstanceIdReply(id: Analytics.appInstanceID()))
        }
        handlers.on(.analyticsSessionId) { (_: Empty, answer: Answer<AnalyticsSessionIdReply>) in
            Analytics.sessionID { id, error in
                let known = error == nil && id != 0
                answer(AnalyticsSessionIdReply(id: known ? String(id) : nil))
            }
        }
        handlers.on(.analyticsLogTransaction) {
            (args: AnalyticsLogTransactionArgs, answer: Answer<Empty>) in
            guard let id = UInt64(args.transactionId) else {
                throw AnalyticsArguments.invalid("firebase.analytics.logTransaction needs a transaction id")
            }
            logTransaction(id, answer)
        }
        handlers.on(.analyticsInitiateOnDeviceConversion) {
            (args: AnalyticsInitiateOnDeviceConversionArgs, answer: Answer<Empty>) in
            try initiateOnDeviceConversion(args)
            answer()
        }
        return handlers
    }

    @MainActor
    private static func logTransaction(_ id: UInt64, _ answer: Answer<Empty>) {
        Task { @MainActor in
            for await result in StoreKit.Transaction.all {
                if case .verified(let transaction) = result, transaction.id == id {
                    Analytics.logTransaction(transaction)
                    return answer()
                }
            }
            answer.fail(AnalyticsArguments.invalid("no verified transaction has that id"))
        }
    }

    @MainActor
    private static func initiateOnDeviceConversion(_ args: AnalyticsInitiateOnDeviceConversionArgs) throws {
        #if os(iOS)
            switch args.kind {
            case "email":
                Analytics.initiateOnDeviceConversionMeasurement(emailAddress: args.value)
            case "phone":
                Analytics.initiateOnDeviceConversionMeasurement(phoneNumber: args.value)
            case "hashedEmail":
                Analytics.initiateOnDeviceConversionMeasurement(
                    hashedEmailAddress: try AnalyticsArguments.sha256(args.value))
            case "hashedPhone":
                Analytics.initiateOnDeviceConversionMeasurement(
                    hashedPhoneNumber: try AnalyticsArguments.sha256(args.value))
            default:
                throw AnalyticsArguments.invalid("firebase.analytics.initiateOnDeviceConversion: unknown kind")
            }
        #else
            throw BridgeError("core/unavailable", "on-device conversion needs iOS")
        #endif
    }
}
