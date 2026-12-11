import Foundation
import NshFirebaseBridge

enum PerfArguments {
    static func canRecordHttpMetric(_ args: [String: Any]) -> Bool {
        number(args["durationMs"]) != nil && number(args["status"]) != nil
    }

    static func httpMetric(_ args: [String: Any]) throws -> HttpMetricArguments {
        guard let urlText = text(args["url"]), let url = URL(string: urlText),
            let method = text(args["method"])
        else {
            throw failure("firebase.perf.recordHttpMetric needs a url and a method")
        }
        guard let status = number(args["status"])?.intValue else {
            throw failure(
                "firebase.perf.recordHttpMetric needs a status: "
                    + "Firebase Performance records no request without one")
        }
        guard let durationMs = number(args["durationMs"])?.doubleValue,
            (0...HttpMetricArguments.longestMs).contains(durationMs)
        else {
            throw failure(
                "firebase.perf.recordHttpMetric needs a durationMs of at most 300000: "
                    + "a request with no measured duration is not recorded")
        }
        return HttpMetricArguments(
            url: url, method: method.uppercased(), status: status,
            requestBytes: number(args["requestBytes"])?.intValue,
            responseBytes: number(args["responseBytes"])?.intValue,
            duration: durationMs / 1000)
    }

    private static func failure(_ message: String) -> BridgeError {
        BridgeError("perf/sdk-error", message)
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
