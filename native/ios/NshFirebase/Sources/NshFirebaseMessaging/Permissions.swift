import Foundation
import NshFirebaseBridge
import UserNotifications

enum Permissions {
    static func options(_ args: MessagingRequestPermissionArgs) -> UNAuthorizationOptions {
        var options: UNAuthorizationOptions = []
        if args.alert ?? true { options.insert(.alert) }
        if args.badge ?? true { options.insert(.badge) }
        if args.sound ?? true { options.insert(.sound) }
        if args.carPlay ?? true { options.insert(.carPlay) }
        if args.criticalAlert ?? false { options.insert(.criticalAlert) }
        if args.provisional ?? false { options.insert(.provisional) }
        if args.providesAppNotificationSettings ?? false { options.insert(.providesAppNotificationSettings) }
        return options
    }

    static func status(_ status: UNAuthorizationStatus) -> String {
        switch status {
        case .denied: return "denied"
        case .authorized: return "authorized"
        case .provisional: return "provisional"
        case .notDetermined: return "notDetermined"
        default: return "ephemeral"
        }
    }

    static func permission(_ status: UNAuthorizationStatus) -> String {
        switch status {
        case .notDetermined: return "default"
        case .denied: return "denied"
        default: return "granted"
        }
    }

    static func settings(_ settings: UNNotificationSettings) -> [String: String] {
        var map = [
            "alert": name(settings.alertSetting),
            "badge": name(settings.badgeSetting),
            "sound": name(settings.soundSetting),
            "criticalAlert": name(settings.criticalAlertSetting),
            "lockScreen": name(settings.lockScreenSetting),
            "notificationCenter": name(settings.notificationCenterSetting),
            "timeSensitive": name(settings.timeSensitiveSetting),
            "showPreviews": previews(settings.showPreviewsSetting),
            "providesAppNotificationSettings": settings.providesAppNotificationSettings ? "enabled" : "disabled",
        ]
        #if os(iOS)
            map["announcement"] = name(settings.announcementSetting)
            map["carPlay"] = name(settings.carPlaySetting)
        #endif
        return map
    }

    private static func name(_ setting: UNNotificationSetting) -> String {
        switch setting {
        case .enabled: return "enabled"
        case .disabled: return "disabled"
        default: return "notSupported"
        }
    }

    private static func previews(_ setting: UNShowPreviewsSetting) -> String {
        switch setting {
        case .always: return "always"
        case .whenAuthenticated: return "whenAuthenticated"
        case .never: return "never"
        @unknown default: return "notSupported"
        }
    }
}
