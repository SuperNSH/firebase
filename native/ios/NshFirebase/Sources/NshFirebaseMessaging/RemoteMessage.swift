import Foundation

enum RemoteMessage {
    static func isFromFcm(_ userInfo: [AnyHashable: Any]) -> Bool {
        userInfo["gcm.message_id"] != nil
    }

    static func aps(_ userInfo: [AnyHashable: Any]) -> [String: Any] {
        userInfo["aps"] as? [String: Any] ?? [:]
    }

    static func isContentAvailable(_ userInfo: [AnyHashable: Any]) -> Bool {
        flag(aps(userInfo)["content-available"])
    }

    static func payload(_ userInfo: [AnyHashable: Any]) -> [String: Any] {
        var message: [String: Any] = [:]
        var data: [String: String] = [:]
        for (key, value) in userInfo {
            let name = key as? String ?? String(describing: key)
            switch name {
            case "gcm.message_id", "google.message_id", "message_id":
                message["messageId"] = text(value)
            case "message_type":
                message["messageType"] = text(value)
            case "collapse_key":
                message["collapseKey"] = text(value)
            case "from", "google.c.sender.id":
                message["from"] = text(value)
            case "to", "google.to":
                message["to"] = text(value)
            case "google.c.a.ts":
                message["sentTime"] = sentTime(value)
            case "aps", "fcm_options":
                break
            default:
                if !name.hasPrefix("gcm."), !name.hasPrefix("google.") { data[name] = text(value) }
            }
        }
        let aps = Self.aps(userInfo)
        message["data"] = data
        message["notification"] = notification(aps) ?? (NSNull() as Any)
        if aps["content-available"] != nil { message["contentAvailable"] = flag(aps["content-available"]) }
        if aps["mutable-content"] != nil { message["mutableContent"] = flag(aps["mutable-content"]) }
        message["category"] = aps["category"] as? String
        message["threadId"] = aps["thread-id"] as? String
        message["fcmOptions"] = fcmOptions(userInfo)
        return message
    }

    private static func notification(_ aps: [String: Any]) -> [String: Any]? {
        var notification: [String: Any] = [:]
        var ios: [String: Any] = [:]
        if let title = aps["alert"] as? String {
            notification["title"] = title
        } else if let alert = aps["alert"] as? [String: Any] {
            notification["title"] = alert["title"] as? String
            notification["titleLocKey"] = alert["title-loc-key"] as? String
            notification["titleLocArgs"] = alert["title-loc-args"] as? [String]
            notification["body"] = alert["body"] as? String
            notification["bodyLocKey"] = alert["loc-key"] as? String
            notification["bodyLocArgs"] = alert["loc-args"] as? [String]
            ios["subtitle"] = alert["subtitle"] as? String
            ios["subtitleLocKey"] = alert["subtitle-loc-key"] as? String
            ios["subtitleLocArgs"] = alert["subtitle-loc-args"] as? [String]
        }
        ios["badge"] = aps["badge"].flatMap(text)
        if let sound = aps["sound"] as? String {
            ios["sound"] = sound
        } else if let sound = aps["sound"] as? [String: Any] {
            ios["sound"] = [
                "name": sound["name"] as? String ?? "default",
                "critical": flag(sound["critical"]),
                "volume": (sound["volume"] as? NSNumber)?.doubleValue ?? 1,
            ] as [String: Any]
        }
        if !ios.isEmpty { notification["ios"] = ios }
        return notification.isEmpty ? nil : notification
    }

    private static func fcmOptions(_ userInfo: [AnyHashable: Any]) -> [String: Any]? {
        var options: [String: Any] = [:]
        let given = userInfo["fcm_options"] as? [String: Any] ?? [:]
        options["imageUrl"] = given["image"] as? String
        options["link"] = given["link"] as? String
        options["analyticsLabel"] = given["analytics_label"] as? String ?? userInfo["google.c.a.m_l"] as? String
        return options.isEmpty ? nil : options
    }

    private static func text(_ value: Any) -> String? {
        switch value {
        case let word as String: return word
        case let number as NSNumber:
            return CFGetTypeID(number) == CFBooleanGetTypeID()
                ? String(number.boolValue) : number.stringValue
        case is NSNull: return nil
        default:
            guard JSONSerialization.isValidJSONObject(value),
                let json = try? JSONSerialization.data(withJSONObject: value)
            else { return nil }
            return String(decoding: json, as: UTF8.self)
        }
    }

    private static func flag(_ value: Any?) -> Bool {
        (value as? NSNumber)?.boolValue == true || value as? String == "1"
    }

    private static func sentTime(_ value: Any) -> Int64? {
        guard let text = Self.text(value), !text.isEmpty,
            text.unicodeScalars.allSatisfy({ (48...57).contains($0.value) }),
            let seconds = Int64(text), seconds > 0, seconds <= Int64.max / 1000
        else { return nil }
        return seconds * 1000
    }
}
