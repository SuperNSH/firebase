import Foundation

public struct BridgeError: LocalizedError, Sendable {
    public let code: String
    public let message: String
    public let nativeCode: String?

    public init(_ code: String, _ message: String, sdk error: Error? = nil) {
        self.code = code
        self.message = message
        nativeCode = error.map { "\(($0 as NSError).domain)/\(($0 as NSError).code)" }
    }

    public init(_ code: String, sdk error: Error?) {
        self.init(code, "the Firebase SDK failed", sdk: error)
    }

    public var errorDescription: String? { message }

    public var json: String {
        var payload: [String: Any] = ["code": code, "message": message]
        if let nativeCode { payload["details"] = ["nativeCode": nativeCode] }
        return (try? JSONText.encode(payload)) ?? "{}"
    }
}
