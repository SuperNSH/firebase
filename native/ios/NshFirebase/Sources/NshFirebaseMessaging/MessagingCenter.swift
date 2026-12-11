import FirebaseCore
import FirebaseMessaging
import Foundation
import NshFirebaseBridge
@preconcurrency import UserNotifications

#if os(iOS)
    import UIKit
#elseif os(macOS)
    import AppKit
#endif

@MainActor
public final class MessagingCenter: NSObject {
    public enum BackgroundResult: String, Sendable {
        case newData, noData, failed
    }

    public static let shared = MessagingCenter()

    private static let backgroundLimit: TimeInterval = 25
    private static let registrationLimit: TimeInterval = 5
    private static let deliveryMetricsKey = "dev.nsh.firebase.messaging.deliveryMetricsExport"

    private nonisolated(unsafe) var previousCenterDelegate: UNUserNotificationCenterDelegate?
    private nonisolated(unsafe) var previousMessagingDelegate: MessagingDelegate?
    private var installed = false
    private var earlyApnsToken: Data?
    private var initial: [String: Any]?
    private var initialAsked = false
    private var foreground: UNNotificationPresentationOptions = []
    private var lastPresentedId: String?
    private var background: [String: (BackgroundResult) -> Void] = [:]
    private var registrations: [Answer<Empty>] = []
    private(set) var pushFinish: PushFinish?

    func install() {
        guard !installed else { return }
        installed = true
        previousMessagingDelegate = Messaging.messaging().delegate
        Messaging.messaging().delegate = self
        if pushFinish == nil {
            let center = UNUserNotificationCenter.current()
            previousCenterDelegate = center.delegate
            center.delegate = self
        }
        if let token = earlyApnsToken {
            earlyApnsToken = nil
            setApnsToken(token)
        }
    }

    func attachPush(_ finish: PushFinish?) {
        pushFinish = finish
        guard finish != nil, installed else { return }
        let center = UNUserNotificationCenter.current()
        if center.delegate === self { center.delegate = previousCenterDelegate }
    }

    public func setApnsToken(_ token: Data, type: MessagingAPNSTokenType = .unknown) {
        guard FirebaseApp.app() != nil else {
            earlyApnsToken = token
            return
        }
        Messaging.messaging().setAPNSToken(token, type: type)
        registrations.forEach { $0() }
        registrations = []
    }

    public func apnsRegistrationFailed(_ error: Error) {
        failRegistrations(BridgeError("messaging/unregistered", sdk: error))
    }

    func apnsRegistrationFailed(_ reason: String) {
        failRegistrations(BridgeError("messaging/unregistered", reason))
    }

    private func failRegistrations(_ error: BridgeError) {
        registrations.forEach { $0.fail(error) }
        registrations = []
    }

    static var isRegisteredForRemote: Bool {
        #if os(iOS)
            return UIApplication.shared.isRegisteredForRemoteNotifications
        #else
            return NSApplication.shared.isRegisteredForRemoteNotifications
        #endif
    }

    static func unregisterForRemote() {
        #if os(iOS)
            UIApplication.shared.unregisterForRemoteNotifications()
        #else
            NSApplication.shared.unregisterForRemoteNotifications()
        #endif
    }

    func registerForRemoteMessages(_ answer: Answer<Empty>) {
        let registered = Self.isRegisteredForRemote
        #if os(iOS)
            UIApplication.shared.registerForRemoteNotifications()
        #else
            NSApplication.shared.registerForRemoteNotifications()
        #endif
        if registered { return answer() }
        registrations.append(answer)
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.registrationLimit) {
            if Self.isRegisteredForRemote {
                answer()
            } else {
                answer.fail(BridgeError("messaging/unregistered", "the system did not register the app"))
            }
        }
    }

    func takeInitial() -> [String: Any]? {
        defer { initial = nil }
        initialAsked = true
        return initial
    }

    func setForeground(_ args: MessagingSetForegroundPresentationArgs) {
        foreground = []
        if args.alert { foreground.formUnion([.banner, .list]) }
        if args.badge { foreground.insert(.badge) }
        if args.sound { foreground.insert(.sound) }
    }

    func presentation(_ userInfo: [AnyHashable: Any]) -> UNNotificationPresentationOptions {
        RemoteMessage.isFromFcm(userInfo) && Bridge.clientSpeaksProtocol2
            ? foreground : [.badge, .sound, .list, .banner]
    }

    var exportsDeliveryMetrics: Bool {
        get { UserDefaults.standard.bool(forKey: Self.deliveryMetricsKey) }
        set { UserDefaults.standard.set(newValue, forKey: Self.deliveryMetricsKey) }
    }

    public func received(
        _ userInfo: [AnyHashable: Any], completion: ((BackgroundResult) -> Void)? = nil
    ) {
        guard RemoteMessage.isFromFcm(userInfo) else {
            completion?(.noData)
            return
        }
        countReceipt(userInfo)
        #if os(iOS)
            let inBackground = UIApplication.shared.applicationState == .background
        #else
            let inBackground = false
        #endif
        let alerting = RemoteMessage.aps(userInfo)["alert"] != nil
        if alerting, !inBackground, !RemoteMessage.isContentAvailable(userInfo) {
            completion?(.noData)
            return
        }
        if exportsDeliveryMetrics, inBackground {
            Messaging.serviceExtension().exportDeliveryMetricsToBigQuery(withMessageInfo: userInfo)
        }
        let message = RemoteMessage.payload(userInfo)
        guard inBackground, let completion, Bridge.clientSpeaksProtocol2 else {
            Bridge.emit(.messagingMessage, message)
            completion?(.newData)
            return
        }
        Bridge.emit(
            .messagingBackgroundMessage, ["id": beginBackground(completion), "message": message])
    }

    func beginBackground(_ completion: @escaping (BackgroundResult) -> Void) -> String {
        let id = UUID().uuidString
        background[id] = completion
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.backgroundLimit) { [weak self] in
            self?.backgroundDone(id, .failed)
        }
        return id
    }

    func backgroundDone(_ id: String, _ result: BackgroundResult) {
        background.removeValue(forKey: id)?(result)
    }

    private func countReceipt(_ userInfo: [AnyHashable: Any]) {
        let proxy = Bundle.main.object(forInfoDictionaryKey: "FirebaseAppDelegateProxyEnabled") as? NSNumber
        guard proxy?.boolValue == false, FirebaseApp.app() != nil else { return }
        Messaging.messaging().appDidReceiveMessage(userInfo)
    }

    private var presentsTwice: Bool {
        guard #available(iOS 18.0, *) else { return false }
        if #available(iOS 18.1, *) { return false }
        return true
    }

    func presented(_ userInfo: [AnyHashable: Any]) {
        guard RemoteMessage.isFromFcm(userInfo) else { return }
        countReceipt(userInfo)
        guard !RemoteMessage.isContentAvailable(userInfo) else { return }
        if presentsTwice {
            let id = userInfo["gcm.message_id"] as? String
            guard id != lastPresentedId else { return }
            lastPresentedId = id
        }
        Bridge.emit(.messagingMessage, RemoteMessage.payload(userInfo))
    }

    func pressed(_ identifier: String, _ action: String, _ userInfo: [AnyHashable: Any]) {
        if RemoteMessage.isFromFcm(userInfo) { countReceipt(userInfo) }
        guard action == UNNotificationDefaultActionIdentifier else { return }
        var press: [String: Any] = ["id": identifier]
        if RemoteMessage.isFromFcm(userInfo) {
            let message = RemoteMessage.payload(userInfo)
            press["message"] = message
            if !initialAsked, initial == nil { initial = message }
        }
        Bridge.emit(.messagingPress, press)
    }

    func openSettings(_ userInfo: [AnyHashable: Any]?) {
        var event: [String: Any] = [:]
        if let userInfo, RemoteMessage.isFromFcm(userInfo) {
            event["message"] = RemoteMessage.payload(userInfo)
        }
        Bridge.emit(.messagingOpenSettings, event)
    }

    private nonisolated func onMain(_ work: @escaping @MainActor () -> Void) {
        if Thread.isMainThread {
            MainActor.assumeIsolated { work() }
        } else {
            DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
        }
    }
}

extension MessagingCenter: UNUserNotificationCenterDelegate {
    public nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        let userInfo = notification.request.content.userInfo
        let presentedBefore = previousCenterDelegate?.userNotificationCenter?(
            center, willPresent: notification, withCompletionHandler: completionHandler) != nil
        onMain {
            self.presented(userInfo)
            if !presentedBefore { completionHandler(self.presentation(userInfo)) }
        }
    }

    public nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let request = response.notification.request
        let action = response.actionIdentifier
        onMain { self.pressed(request.identifier, action, request.content.userInfo) }
        let forwarded = previousCenterDelegate?.userNotificationCenter?(
            center, didReceive: response, withCompletionHandler: completionHandler) != nil
        if !forwarded { completionHandler() }
    }

    public nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, openSettingsFor notification: UNNotification?
    ) {
        let userInfo = notification?.request.content.userInfo
        onMain { self.openSettings(userInfo) }
        previousCenterDelegate?.userNotificationCenter?(center, openSettingsFor: notification)
    }
}

extension MessagingCenter: MessagingDelegate {
    public nonisolated func messaging(
        _ messaging: Messaging, didReceiveRegistrationToken fcmToken: String?
    ) {
        tokenRefreshed(fcmToken)
        previousMessagingDelegate?.messaging?(messaging, didReceiveRegistrationToken: fcmToken)
    }

    nonisolated func tokenRefreshed(_ token: String?) {
        guard let token, !token.isEmpty else { return }
        Bridge.emit(.messagingTokenRefreshed, MessagingTokenRefreshedEvent(token: token))
    }

    public nonisolated func messaging(_ messaging: Messaging, didReceiveRegistration installationId: String?) {
        if let installationId {
            Bridge.emit(.messagingRegistered, MessagingRegisteredEvent(token: installationId))
        }
        previousMessagingDelegate?.messaging?(messaging, didReceiveRegistration: installationId)
    }

    public nonisolated func messaging(_ messaging: Messaging, didUnregister installationId: String) {
        Bridge.emit(.messagingUnregistered)
        previousMessagingDelegate?.messaging?(messaging, didUnregister: installationId)
    }
}
