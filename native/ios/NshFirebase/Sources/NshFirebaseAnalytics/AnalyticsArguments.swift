import FirebaseAnalytics
import Foundation
import NshFirebaseBridge

enum AnalyticsArguments {
    static func consent(_ args: [String: Any]) throws -> [ConsentType: ConsentStatus] {
        let types: [String: ConsentType] = [
            "adStorage": .adStorage,
            "analyticsStorage": .analyticsStorage,
            "adUserData": .adUserData,
            "adPersonalization": .adPersonalization,
        ]
        var consent: [ConsentType: ConsentStatus] = [:]
        for (key, type) in types {
            guard let value = present(args[key]) else { continue }
            consent[type] = try status(value, key)
        }
        guard !consent.isEmpty else {
            throw invalid("firebase.analytics.setConsent needs at least one consent type")
        }
        return consent
    }

    private static func status(_ value: Any, _ key: String) throws -> ConsentStatus {
        if let word = value as? String {
            if word == "granted" { return .granted }
            if word == "denied" { return .denied }
        } else if let flag = value as? Bool {
            return flag ? .granted : .denied
        }
        throw invalid("firebase.analytics.setConsent: \(key) must be \"granted\" or \"denied\"")
    }

    static func userProperty(_ args: [String: Any]) throws -> (name: String, value: String?) {
        guard let name = text(args["name"]) ?? text(args["key"]) else {
            throw invalid("firebase.analytics.setUserProperty needs a name")
        }
        switch present(args["value"]) {
        case nil: return (name, nil)
        case let word as String: return (name, word)
        case let number as NSNumber:
            let isFlag = CFGetTypeID(number) == CFBooleanGetTypeID()
            return (name, isFlag ? String(number.boolValue) : number.stringValue)
        default:
            throw invalid("firebase.analytics.setUserProperty: the value must be a string, number or boolean")
        }
    }

    static func screenView(_ args: [String: Any]) throws -> [String: Any] {
        var params = parameters(args["params"] as? [String: Any] ?? [:])
        if let name = text(args["screenName"]) ?? text(args["name"]) {
            params[AnalyticsParameterScreenName] = name
        }
        if let screenClass = text(args["screenClass"]) ?? text(args["class"]) {
            params[AnalyticsParameterScreenClass] = screenClass
        }
        guard text(params[AnalyticsParameterScreenName]) != nil else {
            throw invalid("firebase.analytics.logScreenView needs a screenName")
        }
        return params
    }

    private static let wholeNumbers: Set<String> = [
        AnalyticsParameterQuantity, AnalyticsParameterIndex, AnalyticsParameterLevel,
        AnalyticsParameterNumberOfNights, AnalyticsParameterNumberOfPassengers,
        AnalyticsParameterNumberOfRooms, AnalyticsParameterScore,
    ]

    static func parameters(_ params: [String: Any]) -> [String: Any] {
        var cleaned: [String: Any] = [:]
        for (key, value) in params where !(value is NSNull) {
            cleaned[key] = parameter(key, value)
        }
        return cleaned
    }

    private static func parameter(_ key: String, _ value: Any) -> Any {
        if let items = value as? [[String: Any]] {
            return items.map(parameters)
        }
        if wholeNumbers.contains(key) {
            if let number = value as? NSNumber { return NSNumber(value: number.int64Value) }
            if let word = value as? String { return NSNumber(value: (word as NSString).longLongValue) }
        }
        if key == AnalyticsParameterSuccess {
            if let word = value as? String {
                return NSNumber(value: ["true", "yes", "1"].contains(word.lowercased()) ? 1 : 0)
            }
            return NSNumber(value: (value as? NSNumber)?.boolValue == true ? 1 : 0)
        }
        if key == AnalyticsParameterExtendSession, (value as? NSNumber)?.intValue == 1 {
            return NSNumber(value: true)
        }
        return value
    }

    static func sha256(_ hex: String) throws -> Data {
        guard hex.range(of: "^[0-9a-fA-F]{64}$", options: .regularExpression) != nil else {
            throw invalid("firebase.analytics.initiateOnDeviceConversion needs a hex SHA-256")
        }
        let digits = Array(hex)
        return Data(stride(from: 0, to: 64, by: 2).map { UInt8(String(digits[$0...$0 + 1]), radix: 16)! })
    }

    static func invalid(_ message: String) -> BridgeError {
        BridgeError("analytics/invalid-argument", message)
    }

    static func text(_ value: Any?) -> String? {
        guard let text = value as? String, !text.isEmpty else { return nil }
        return text
    }

    private static func present(_ value: Any?) -> Any? {
        value is NSNull ? nil : value
    }
}
