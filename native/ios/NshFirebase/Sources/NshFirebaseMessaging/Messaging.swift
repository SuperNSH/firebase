import FirebaseCore
import FirebaseMessaging
import Foundation
import NshFirebaseBridge
import UserNotifications

#if os(iOS)
    import UIKit
#endif

@_cdecl("nshfb_register_messaging")
public func nshfbRegisterMessaging() {
    Bridge.register(
        .messaging, MessagingCalls.handlers, afterConfigure: { MessagingCenter.shared.install() })
}

enum MessagingCalls {
    static var handlers: Handlers {
        var handlers = Handlers()
        addTokens(&handlers)
        addTopics(&handlers)
        addNotifications(&handlers)
        return handlers
    }

    private static func addTokens(_ handlers: inout Handlers) {
        handlers.on(.messagingToken) { (args: MessagingTokenArgs, answer: Answer<MessagingTokenReply>) in
            try requireApnsToken()
            Messaging.messaging().retrieveFCMToken(forSenderID: try senderId(args.senderId)) { token, error in
                if let token, !token.isEmpty {
                    answer(MessagingTokenReply(token: token))
                } else {
                    answer.fail(failure(error, "messaging/token-failed"))
                }
            }
        }
        handlers.on(.messagingDeleteToken) { (args: MessagingDeleteTokenArgs, answer: Answer<Empty>) in
            let done: (Error?) -> Void = { answer.done($0) { failure($0, "messaging/token-failed") } }
            if let sender = args.senderId {
                Messaging.messaging().deleteFCMToken(forSenderID: sender, completion: done)
            } else {
                Messaging.messaging().deleteToken(completion: done)
            }
        }
        handlers.on(.messagingRegisterForRemoteMessages) { (_: Empty, answer: Answer<Empty>) in
            MessagingCenter.shared.registerForRemoteMessages(answer)
        }
        handlers.on(.messagingUnregisterForRemoteMessages) { (_: Empty, answer: Answer<Empty>) in
            #if os(iOS)
                UIApplication.shared.unregisterForRemoteNotifications()
                answer()
            #else
                throw BridgeError("core/unavailable", "remote messages need iOS")
            #endif
        }
        handlers.on(.messagingIsRegisteredForRemoteMessages) {
            (_: Empty, answer: Answer<MessagingIsRegisteredForRemoteMessagesReply>) in
            answer(MessagingIsRegisteredForRemoteMessagesReply(registered: isRegistered))
        }
        handlers.on(.messagingGetApnsToken) { (_: Empty, answer: Answer<MessagingGetApnsTokenReply>) in
            let token = Messaging.messaging().apnsToken?.map { String(format: "%02x", $0) }.joined()
            answer(MessagingGetApnsTokenReply(token: token))
        }
        handlers.on(.messagingSetApnsToken) { (args: MessagingSetApnsTokenArgs, answer: Answer<Empty>) in
            guard let token = bytes(args.token) else {
                throw BridgeError("core/invalid-argument", "an APNs token is hex")
            }
            let types: [String: MessagingAPNSTokenType] = ["prod": .prod, "sandbox": .sandbox]
            MessagingCenter.shared.setApnsToken(token, type: types[args.type] ?? .unknown)
            answer()
        }
        handlers.on(.messagingIsAutoInitEnabled) {
            (_: Empty, answer: Answer<MessagingIsAutoInitEnabledReply>) in
            answer(MessagingIsAutoInitEnabledReply(enabled: Messaging.messaging().isAutoInitEnabled))
        }
        handlers.on(.messagingSetAutoInitEnabled) {
            (args: MessagingSetAutoInitEnabledArgs, answer: Answer<Empty>) in
            Messaging.messaging().isAutoInitEnabled = args.enabled
            answer()
        }
        handlers.on(.messagingRegister) { (_: Empty, answer: Answer<Empty>) in
            Messaging.messaging().register { answer.done($0) { failure($0, "messaging/unregistered") } }
        }
        handlers.on(.messagingUnregister) { (_: Empty, answer: Answer<Empty>) in
            Messaging.messaging().unregister { answer.done($0) { failure($0, "messaging/unregistered") } }
        }
    }

    private static func addTopics(_ handlers: inout Handlers) {
        handlers.on(.messagingSubscribe) {
            (args: MessagingSubscribeArgs, answer: Answer<MessagingSubscribeReply>) in
            let topic = try topicName(args.topic)
            Messaging.messaging().subscribe(toTopic: topic) { error in
                if let error { return answer.fail(failure(error, "messaging/unknown")) }
                answer(MessagingSubscribeReply(topic: topic))
            }
        }
        handlers.on(.messagingUnsubscribe) {
            (args: MessagingUnsubscribeArgs, answer: Answer<MessagingUnsubscribeReply>) in
            let topic = try topicName(args.topic)
            Messaging.messaging().unsubscribe(fromTopic: topic) { error in
                if let error { return answer.fail(failure(error, "messaging/unknown")) }
                answer(MessagingUnsubscribeReply(topic: topic))
            }
        }
        handlers.onObject(.messagingInitialMessage) { _, answer in
            answer(["message": MessagingCenter.shared.takeInitial() ?? (NSNull() as Any)])
        }
        handlers.on(.messagingSetForegroundPresentation) {
            (args: MessagingSetForegroundPresentationArgs, answer: Answer<Empty>) in
            MessagingCenter.shared.setForeground(args)
            answer()
        }
        handlers.on(.messagingSetDeliveryMetricsExport) {
            (args: MessagingSetDeliveryMetricsExportArgs, answer: Answer<Empty>) in
            MessagingCenter.shared.exportsDeliveryMetrics = args.enabled
            answer()
        }
        handlers.on(.messagingIsDeliveryMetricsExport) {
            (_: Empty, answer: Answer<MessagingIsDeliveryMetricsExportReply>) in
            answer(MessagingIsDeliveryMetricsExportReply(
                enabled: MessagingCenter.shared.exportsDeliveryMetrics))
        }
        handlers.on(.messagingBackgroundDone) { (args: MessagingBackgroundDoneArgs, answer: Answer<Empty>) in
            guard let result = MessagingCenter.BackgroundResult(rawValue: args.result) else {
                throw BridgeError("core/invalid-argument", "unknown background result")
            }
            MessagingCenter.shared.backgroundDone(args.id, result)
            answer()
        }
    }

    private static func addNotifications(_ handlers: inout Handlers) {
        handlers.on(.messagingPermission, needsApp: false) {
            (_: Empty, answer: Answer<MessagingPermissionReply>) in
            UNUserNotificationCenter.current().getNotificationSettings { settings in
                answer(MessagingPermissionReply(
                    permission: Permissions.permission(settings.authorizationStatus),
                    status: Permissions.status(settings.authorizationStatus),
                    settings: Permissions.settings(settings)))
            }
        }
        handlers.on(.messagingRequestPermission, needsApp: false) {
            (args: MessagingRequestPermissionArgs, answer: Answer<MessagingRequestPermissionReply>) in
            let center = UNUserNotificationCenter.current()
            center.requestAuthorization(options: Permissions.options(args)) { _, error in
                center.getNotificationSettings { settings in
                    if let error, settings.authorizationStatus == .notDetermined {
                        return answer.fail(BridgeError("messaging/permission-blocked", sdk: error))
                    }
                    answer(MessagingRequestPermissionReply(
                        permission: Permissions.permission(settings.authorizationStatus),
                        status: Permissions.status(settings.authorizationStatus),
                        settings: Permissions.settings(settings)))
                }
            }
        }
        handlers.on(.messagingShow, needsApp: false) { (args: MessagingShowArgs, answer: Answer<MessagingShowReply>) in
            let content = UNMutableNotificationContent()
            content.title = args.title
            content.body = args.body
            if args.silent != true { content.sound = .default }
            let request = UNNotificationRequest(identifier: args.id, content: content, trigger: nil)
            UNUserNotificationCenter.current().add(request) { error in
                answer(MessagingShowReply(shown: error == nil))
            }
        }
        handlers.on(.messagingClose, needsApp: false) { (args: MessagingCloseArgs, answer: Answer<Empty>) in
            let center = UNUserNotificationCenter.current()
            center.removePendingNotificationRequests(withIdentifiers: [args.id])
            center.removeDeliveredNotifications(withIdentifiers: [args.id])
            answer()
        }
        handlers.on(.messagingSetBadge, needsApp: false) {
            (args: MessagingSetBadgeArgs, answer: Answer<MessagingSetBadgeReply>) in
            guard #available(iOS 16.0, *) else {
                #if os(iOS)
                    UIApplication.shared.applicationIconBadgeNumber = Int(args.count)
                #endif
                return answer(MessagingSetBadgeReply(applied: true))
            }
            UNUserNotificationCenter.current().setBadgeCount(Int(args.count)) { error in
                answer(MessagingSetBadgeReply(applied: error == nil))
            }
        }
    }

    @MainActor
    private static var isRegistered: Bool {
        #if os(iOS)
            return UIApplication.shared.isRegisteredForRemoteNotifications
        #else
            return Messaging.messaging().apnsToken != nil
        #endif
    }

    @MainActor
    private static func requireApnsToken() throws {
        guard Messaging.messaging().apnsToken == nil else { return }
        throw isRegistered
            ? BridgeError("messaging/apns-token-not-set", "the app has no APNs token yet")
            : BridgeError("messaging/unregistered", "call registerForRemoteMessages first")
    }

    @MainActor
    private static func senderId(_ given: String?) throws -> String {
        try given ?? Bridge.app(nil).options.gcmSenderID
    }

    static func topicName(_ topic: String) throws -> String {
        let name = topic.hasPrefix("/topics/") ? String(topic.dropFirst(8)) : topic
        guard name.range(of: "^[a-zA-Z0-9-_.~%]{1,900}$", options: .regularExpression) != nil else {
            throw BridgeError("messaging/invalid-topic", "the topic name is not valid")
        }
        return name
    }

    static func bytes(_ hex: String) -> Data? {
        guard hex.range(of: "^([0-9a-fA-F]{2})+$", options: .regularExpression) != nil else { return nil }
        let digits = Array(hex)
        return Data(stride(from: 0, to: digits.count, by: 2).compactMap {
            UInt8(String(digits[$0...$0 + 1]), radix: 16)
        })
    }

    static func failure(_ error: Error?, _ otherwise: String) -> BridgeError {
        let missingApnsToken = 505
        let invalidTopic = 8
        guard let error = error as NSError?, error.domain == MessagingErrorDomain else {
            return BridgeError(otherwise, sdk: error)
        }
        switch error.code {
        case missingApnsToken: return BridgeError("messaging/apns-token-not-set", sdk: error)
        case invalidTopic: return BridgeError("messaging/invalid-topic", sdk: error)
        default: return BridgeError(otherwise, sdk: error)
        }
    }
}
