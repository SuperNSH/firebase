import FirebaseAppCheck
import FirebaseCore
import FirebaseMessaging
import Foundation
import NshFirebaseAnalytics
import NshFirebaseAppCheck
import NshFirebaseBridge
import NshFirebaseCrashlytics
import NshFirebaseMessaging
import NshFirebasePerf
import NshFirebaseRemoteConfig
@preconcurrency import UserNotifications

#if os(iOS)
    import UIKit
#endif

@MainActor
public final class NshFirebase: NSObject, UNUserNotificationCenterDelegate, MessagingDelegate {
    public static let shared = NshFirebase()

    public var sendEvent: (@MainActor (String, Any?) -> Void)? {
        didSet { connectEvents() }
    }

    public var onActivity: (@MainActor (String) -> Void)?

    private static let products: Set<FirebaseProduct> = [
        .core, .installations, .messaging, .analytics, .crashlytics, .perf, .remoteConfig, .appCheck,
    ]

    private static let debugView = "firebase.analytics.setDebugViewEnabled"

    public static let handlerNames: [String] =
        WireCall.allCases.filter { products.contains($0.product) }.map(\.rawValue)
        + LegacyData.names + [debugView]

    public var appCheckProviderFactory: AppCheckProviderFactory = DefaultAttestationFactory() {
        didSet { AppCheckFactory.shared.attestation = appCheckProviderFactory }
    }

    var isConfigured: () -> Bool {
        get { Bridge.isConfigured }
        set { Bridge.isConfigured = newValue }
    }

    override init() {
        super.init()
        AppCheckFactory.shared.attestation = appCheckProviderFactory
        nshfbRegisterAnalytics()
        nshfbRegisterAppCheck()
        nshfbRegisterCrashlytics()
        nshfbRegisterMessaging()
        nshfbRegisterPerf()
        nshfbRegisterRemoteConfig()
    }

    public func configure(from plist: URL) throws {
        guard FirebaseApp.app() == nil else { return }
        guard let options = FirebaseOptions(contentsOfFile: plist.path) else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [
                NSLocalizedDescriptionKey: "not a readable GoogleService-Info.plist: \(plist.path)",
            ])
        }
        try Bridge.guarded {
            Bridge.configure { FirebaseApp.configure(options: options) }
        }
        log("configured")
    }

    public func setAPNSToken(_ deviceToken: Data) {
        MessagingCenter.shared.setApnsToken(deviceToken)
        log("apns token set")
    }

    public func apnsRegistrationFailed(_ error: Error) {
        MessagingCenter.shared.apnsRegistrationFailed(error)
        log("apns registration failed: \((error as NSError).domain)/\((error as NSError).code)")
    }

    public func onRemoteMessage(_ userInfo: [AnyHashable: Any]) {
        MessagingCenter.shared.received(userInfo)
    }

    #if os(iOS)
        public func onRemoteMessage(
            _ userInfo: [AnyHashable: Any],
            completion: @escaping (UIBackgroundFetchResult) -> Void
        ) {
            MessagingCenter.shared.received(userInfo) { result in
                switch result {
                case .newData: completion(.newData)
                case .noData: completion(.noData)
                case .failed: completion(.failed)
                }
            }
        }
    #endif

    public func dispatch(
        name: String, data: Any?,
        reply: @escaping (_ value: Any?, _ error: String?) -> Void
    ) {
        log(name)
        let args = data as? [String: Any] ?? [:]
        if name == Self.debugView || LegacyData.names.contains(name) {
            guard isConfigured() else {
                reply(nil, BridgeError.notConfigured.hostText)
                return
            }
        }
        if name == Self.debugView {
            reply(
                nil,
                BridgeError(
                    "core/unavailable",
                    "an app cannot switch DebugView; launch it with -FIRDebugEnabled or -FIRDebugDisabled"
                ).hostText)
            return
        }
        if LegacyData.names.contains(name) {
            LegacyData.call(name, args, reply)
            return
        }
        guard JSONSerialization.isValidJSONObject(args),
            let json = try? JSONSerialization.data(withJSONObject: args)
        else {
            reply(nil, BridgeError("core/invalid-argument", "the arguments are not JSON").hostText)
            return
        }
        Bridge.call(name, json) { result in
            switch result {
            case .success(let text):
                reply(try? JSONSerialization.jsonObject(with: Data(text.utf8)), nil)
            case .failure(let error):
                reply(nil, error.hostText)
            }
        }
    }

    private func connectEvents() {
        guard sendEvent != nil else { return Bridge.setSink(nil) }
        Bridge.setSink { event, payload in
            DispatchQueue.main.async {
                MainActor.assumeIsolated {
                    NshFirebase.shared.sendEvent?(event, payload)
                    NshFirebase.shared.log(event)
                }
            }
        }
    }

    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        onMain {
            MessagingCenter.shared.userNotificationCenter(
                center, willPresent: notification, withCompletionHandler: completionHandler)
        }
    }

    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        onMain {
            MessagingCenter.shared.userNotificationCenter(
                center, didReceive: response, withCompletionHandler: completionHandler)
        }
    }

    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter, openSettingsFor notification: UNNotification?
    ) {
        onMain {
            MessagingCenter.shared.userNotificationCenter(center, openSettingsFor: notification)
        }
    }

    nonisolated public func messaging(
        _ messaging: Messaging, didReceiveRegistrationToken fcmToken: String?
    ) {
        onMain {
            MessagingCenter.shared.messaging(messaging, didReceiveRegistrationToken: fcmToken)
        }
    }

    nonisolated private func onMain(_ work: @escaping @MainActor () -> Void) {
        if Thread.isMainThread {
            MainActor.assumeIsolated { work() }
        } else {
            DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
        }
    }

    private func log(_ line: String) {
        onActivity?(line)
    }
}
