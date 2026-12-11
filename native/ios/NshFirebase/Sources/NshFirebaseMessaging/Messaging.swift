import FirebaseMessaging
import NshFirebaseBridge
import UserNotifications

@_cdecl("nshfb_register_messaging")
public func nshfbRegisterMessaging() {
    Bridge.register("messaging", ["firebase.messaging.permission": permission])
}

@MainActor
private func permission(_ args: [String: Any], _ reply: @escaping Reply) {
    UNUserNotificationCenter.current().getNotificationSettings { settings in
        let permission =
            switch settings.authorizationStatus {
            case .notDetermined: "default"
            case .denied: "denied"
            default: "granted"
            }
        reply(.success(["permission": permission]))
    }
}
