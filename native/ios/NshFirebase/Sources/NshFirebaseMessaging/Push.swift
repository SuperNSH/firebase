import Foundation
import NshFirebaseBridge
import UserNotifications

public typealias PushFinish = @convention(c) (UInt64, UInt8) -> Void

enum PushForwarding {
    static let everything: UInt8 = 0b1111

    static func userInfo(_ json: UnsafePointer<CChar>) -> [AnyHashable: Any] {
        let data = Data(String(cString: json).utf8)
        return (try? JSONSerialization.jsonObject(with: data)) as? [AnyHashable: Any] ?? [:]
    }

    static func bits(_ options: UNNotificationPresentationOptions) -> UInt8 {
        var bits: UInt8 = 0
        if options.contains(.banner) { bits |= 1 }
        if options.contains(.list) { bits |= 2 }
        if options.contains(.sound) { bits |= 4 }
        if options.contains(.badge) { bits |= 8 }
        return bits
    }

    static func code(_ result: MessagingCenter.BackgroundResult) -> UInt8 {
        switch result {
        case .newData: return 0
        case .noData: return 1
        case .failed: return 2
        }
    }

    static func onMain(_ work: @escaping @MainActor () -> Void) {
        if Thread.isMainThread {
            MainActor.assumeIsolated { work() }
        } else {
            DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
        }
    }
}

@_cdecl("nshfb_push_attach")
public func nshfbPushAttach(_ finish: @escaping PushFinish) {
    PushForwarding.onMain { MessagingCenter.shared.attachPush(finish) }
}

@_cdecl("nshfb_push_token")
public func nshfbPushToken(_ bytes: UnsafePointer<UInt8>, _ count: Int) {
    let token = Data(bytes: bytes, count: count)
    PushForwarding.onMain { MessagingCenter.shared.setApnsToken(token) }
}

@_cdecl("nshfb_push_registration_failed")
public func nshfbPushRegistrationFailed(_ reason: UnsafePointer<CChar>) {
    let reason = String(cString: reason)
    PushForwarding.onMain { MessagingCenter.shared.apnsRegistrationFailed(reason) }
}

@_cdecl("nshfb_push_notification")
public func nshfbPushNotification(_ payload: UnsafePointer<CChar>) {
    let userInfo = PushForwarding.userInfo(payload)
    PushForwarding.onMain { MessagingCenter.shared.presented(userInfo) }
}

@_cdecl("nshfb_push_presentation")
public func nshfbPushPresentation(_ payload: UnsafePointer<CChar>) -> UInt8 {
    let userInfo = PushForwarding.userInfo(payload)
    guard Thread.isMainThread else { return PushForwarding.everything }
    return MainActor.assumeIsolated { PushForwarding.bits(MessagingCenter.shared.presentation(userInfo)) }
}

@_cdecl("nshfb_push_background")
public func nshfbPushBackground(_ payload: UnsafePointer<CChar>, _ token: UInt64) {
    let userInfo = PushForwarding.userInfo(payload)
    PushForwarding.onMain {
        let finish = MessagingCenter.shared.pushFinish
        MessagingCenter.shared.received(userInfo) { finish?(token, PushForwarding.code($0)) }
    }
}

@_cdecl("nshfb_push_received")
public func nshfbPushReceived(_ payload: UnsafePointer<CChar>) {
    let userInfo = PushForwarding.userInfo(payload)
    PushForwarding.onMain { MessagingCenter.shared.received(userInfo) }
}

@_cdecl("nshfb_push_pressed")
public func nshfbPushPressed(_ id: UnsafePointer<CChar>, _ payload: UnsafePointer<CChar>) {
    let identifier = String(cString: id)
    let userInfo = PushForwarding.userInfo(payload)
    PushForwarding.onMain {
        MessagingCenter.shared.pressed(identifier, UNNotificationDefaultActionIdentifier, userInfo)
    }
}
