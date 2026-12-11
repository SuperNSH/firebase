import FirebaseAnalytics
import Foundation

struct HandlerError: LocalizedError {
    let message: String

    var errorDescription: String? { message }
}

enum HandlerArguments {
    static func consent(_ data: Any?) throws -> [ConsentType: ConsentStatus] {
        let types: [String: ConsentType] = [
            "adStorage": .adStorage,
            "analyticsStorage": .analyticsStorage,
            "adUserData": .adUserData,
            "adPersonalization": .adPersonalization,
        ]
        let args = object(data)
        var consent: [ConsentType: ConsentStatus] = [:]
        for (key, type) in types {
            guard let value = present(args[key]) else { continue }
            consent[type] = try status(value, key)
        }
        guard !consent.isEmpty else {
            throw HandlerError(message: "firebase.analytics.setConsent needs at least one consent type")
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
        throw HandlerError(
            message: "firebase.analytics.setConsent: \(key) must be \"granted\" or \"denied\"")
    }

    static func userProperty(_ data: Any?) throws -> (name: String, value: String?) {
        let args = object(data)
        guard let name = text(args["name"]) ?? text(args["key"]) else {
            throw HandlerError(message: "firebase.analytics.setUserProperty needs a name")
        }
        switch present(args["value"]) {
        case nil: return (name, nil)
        case let word as String: return (name, word)
        case let number as NSNumber:
            let isFlag = CFGetTypeID(number) == CFBooleanGetTypeID()
            return (name, isFlag ? String(number.boolValue) : number.stringValue)
        default:
            throw HandlerError(
                message: "firebase.analytics.setUserProperty: \(name) must be a string, number or boolean")
        }
    }

    static func screenView(_ data: Any?) throws -> [String: Any] {
        let args = object(data)
        guard let name = text(args["screenName"]) ?? text(args["name"]) else {
            throw HandlerError(message: "firebase.analytics.logScreenView needs a screenName")
        }
        var params: [String: Any] = [AnalyticsParameterScreenName: name]
        if let screenClass = text(args["screenClass"]) ?? text(args["class"]) {
            params[AnalyticsParameterScreenClass] = screenClass
        }
        return params
    }

    static func canRecordHttpMetric(_ data: Any?) -> Bool {
        let args = object(data)
        return number(args["durationMs"]) != nil && number(args["status"]) != nil
    }

    static func httpMetric(_ data: Any?) throws -> HttpMetricArguments {
        let args = object(data)
        guard let urlText = text(args["url"]), let url = URL(string: urlText),
            let method = text(args["method"])
        else {
            throw HandlerError(message: "firebase.perf.recordHttpMetric needs a url and a method")
        }
        guard let status = number(args["status"])?.intValue else {
            throw HandlerError(
                message: "firebase.perf.recordHttpMetric needs a status: "
                    + "Firebase Performance records no request without one")
        }
        guard let durationMs = number(args["durationMs"])?.doubleValue,
            (0...HttpMetricArguments.longestMs).contains(durationMs)
        else {
            throw HandlerError(
                message: "firebase.perf.recordHttpMetric needs a durationMs of at most 300000: "
                    + "a request with no measured duration is not recorded")
        }
        return HttpMetricArguments(
            url: url, method: method.uppercased(), status: status,
            requestBytes: number(args["requestBytes"])?.intValue,
            responseBytes: number(args["responseBytes"])?.intValue,
            duration: durationMs / 1000)
    }

    private static func object(_ data: Any?) -> [String: Any] {
        data as? [String: Any] ?? [:]
    }

    private static func present(_ value: Any?) -> Any? {
        value is NSNull ? nil : value
    }

    private static func text(_ value: Any?) -> String? {
        guard let text = value as? String, !text.isEmpty else { return nil }
        return text
    }

    private static func number(_ value: Any?) -> NSNumber? {
        value as? NSNumber
    }
}

struct HttpMetricArguments: Equatable {
    static let longestMs: Double = 300_000

    let url: URL
    let method: String
    let status: Int
    let requestBytes: Int?
    let responseBytes: Int?
    let duration: TimeInterval

    func matches(elapsed: TimeInterval) -> Bool {
        abs(elapsed - duration) <= max(0.02, duration * 0.1)
    }
}
