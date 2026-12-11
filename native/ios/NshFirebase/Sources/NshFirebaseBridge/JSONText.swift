import Foundation

enum JSONText {
    static func encode(_ value: [String: Any]) throws -> String {
        guard JSONSerialization.isValidJSONObject(value) else {
            throw BridgeError("core/host-error", "the native reply is not JSON")
        }
        return String(decoding: try JSONSerialization.data(withJSONObject: value), as: UTF8.self)
    }

    static func encode<Value: Encodable>(_ value: Value) throws -> String {
        guard let data = try? JSONEncoder().encode(value) else {
            throw BridgeError("core/host-error", "the native reply is not JSON")
        }
        return String(decoding: data, as: UTF8.self)
    }

    static func object(_ data: Data) throws -> [String: Any] {
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw BridgeError("core/invalid-argument", "the arguments are not a JSON object")
        }
        return object
    }

    static func decode<Args: Decodable>(_ type: Args.Type, _ data: Data) throws -> Args {
        _ = try object(data)
        do {
            return try JSONDecoder().decode(type, from: data)
        } catch let error as DecodingError {
            throw BridgeError("core/invalid-argument", "bad argument \(error.field)")
        }
    }
}

extension DecodingError {
    fileprivate var field: String {
        let path: [CodingKey]
        switch self {
        case .keyNotFound(let key, let context): path = context.codingPath + [key]
        case .typeMismatch(_, let context), .valueNotFound(_, let context), .dataCorrupted(let context):
            path = context.codingPath
        @unknown default: path = []
        }
        return path.map(\.stringValue).joined(separator: ".")
    }
}

extension WireJSON {
    public var value: Any {
        switch self {
        case .null: return NSNull()
        case .bool(let value): return value
        case .int(let value): return value
        case .double(let value): return value
        case .string(let value): return value
        case .array(let value): return value.map(\.value)
        case .object(let value): return value.mapValues(\.value)
        }
    }

    public var object: [String: Any]? {
        value as? [String: Any]
    }
}
