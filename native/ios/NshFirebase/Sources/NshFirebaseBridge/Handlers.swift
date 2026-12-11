import Foundation

public typealias Reply = (Result<String, BridgeError>) -> Void

public struct Empty: Codable, Sendable {
    public init() {}
}

public struct Answer<Value>: @unchecked Sendable {
    private let reply: Reply
    private let encode: (Value) throws -> String

    init(_ reply: @escaping Reply, _ encode: @escaping (Value) throws -> String) {
        self.reply = reply
        self.encode = encode
    }

    public func callAsFunction(_ value: Value) {
        do {
            reply(.success(try encode(value)))
        } catch {
            reply(.failure(BridgeError("core/host-error", "the native reply is not JSON")))
        }
    }

    public func fail(_ error: BridgeError) {
        reply(.failure(error))
    }
}

extension Answer where Value == Empty {
    public func callAsFunction() {
        self(Empty())
    }

    public func done(_ error: Error?, _ describe: (Error) -> BridgeError) {
        if let error { fail(describe(error)) } else { self() }
    }
}

typealias Handler = @MainActor (_ args: Data, _ reply: @escaping Reply) throws -> Void

public struct Handlers {
    private(set) var table: [WireCall: Handler] = [:]

    public init() {}

    public mutating func on<Args: Decodable, Value: Encodable>(
        _ call: WireCall, needsApp: Bool = true,
        _ work: @escaping @MainActor (_ args: Args, _ answer: Answer<Value>) throws -> Void
    ) {
        table[call] = { data, reply in
            if needsApp { try Bridge.requireApp() }
            try work(
                JSONText.decode(Args.self, data),
                Answer(reply) { try JSONText.encode($0) as String })
        }
    }

    public mutating func onObject(
        _ call: WireCall, needsApp: Bool = true,
        _ work: @escaping @MainActor (_ args: [String: Any], _ answer: Answer<[String: Any]>) throws -> Void
    ) {
        table[call] = { data, reply in
            if needsApp { try Bridge.requireApp() }
            try work(
                JSONText.object(data),
                Answer(reply) { (value: [String: Any]) in try JSONText.encode(value) })
        }
    }
}
