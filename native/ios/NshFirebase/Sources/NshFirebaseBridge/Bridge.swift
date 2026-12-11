import FirebaseCore
import Foundation
import NshFirebaseShim

public struct BridgeError: Error, Sendable {
    public let code: String
    public let message: String

    public init(_ code: String, _ message: String) {
        self.code = code
        self.message = message
    }

    public init(sdk error: Error?) {
        let error = error as NSError?
        self.init("core/host-error", "the Firebase SDK failed: \(error?.domain ?? "unknown") \(error?.code ?? 0)")
    }
}

public typealias Reply = (Result<[String: Any], BridgeError>) -> Void
public typealias Handler = @MainActor (_ args: [String: Any], _ reply: @escaping Reply) -> Void

public enum Bridge {
    public typealias Complete = @convention(c) (UInt64, Bool, UnsafePointer<CChar>) -> Void
    public typealias Emit = @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>) -> Void

    private static let lock = NSLock()
    private static var handlers: [String: Handler] = Core.handlers
    private static var registered: [String] = ["installations"]
    private static var complete: Complete?
    private static var emitter: Emit?

    public static var products: [String] {
        lock.withLock { registered }
    }

    public static func register(_ product: String, _ added: [String: Handler]) {
        lock.withLock {
            registered.append(product)
            handlers.merge(added) { _, new in new }
        }
    }

    public static func emit(_ name: String, _ payload: [String: Any]) {
        lock.withLock { emitter }?(name, encode(payload))
    }

    @MainActor
    public static func withApp(_ reply: Reply, _ work: () -> Void) {
        guard FirebaseApp.app() != nil else {
            reply(.failure(BridgeError("core/not-configured", "call initializeApp first")))
            return
        }
        catching(reply, work)
    }

    @MainActor
    static func catching(_ reply: Reply, _ work: () -> Void) {
        if let name = NSHFBExceptionName(work) {
            reply(.failure(BridgeError("core/host-error", "the Firebase SDK raised \(name)")))
        }
    }

    static func setCallbacks(_ complete: @escaping Complete, _ emit: @escaping Emit) {
        lock.withLock {
            self.complete = complete
            self.emitter = emit
        }
    }

    @MainActor
    static func call(_ id: UInt64, _ name: String, _ json: String) {
        let (handler, complete) = lock.withLock { (handlers[name], self.complete) }
        guard let complete else { return }
        let reply: Reply = { result in
            switch result {
            case .success(let value):
                complete(id, true, encode(value))
            case .failure(let error):
                complete(id, false, encode(["code": error.code, "message": error.message]))
            }
        }
        guard let handler else {
            reply(.failure(BridgeError("core/unavailable", "no native handler for \(name)")))
            return
        }
        guard let args = decode(json) else {
            reply(.failure(BridgeError("core/invalid-argument", "\(name) takes a JSON object")))
            return
        }
        handler(args, reply)
    }

    private static func decode(_ json: String) -> [String: Any]? {
        try? JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any]
    }

    private static func encode(_ value: [String: Any]) -> String {
        guard JSONSerialization.isValidJSONObject(value),
            let data = try? JSONSerialization.data(withJSONObject: value)
        else { return "{}" }
        return String(decoding: data, as: UTF8.self)
    }
}

@_cdecl("nshfb_set_callbacks")
public func nshfbSetCallbacks(_ complete: @escaping Bridge.Complete, _ emit: @escaping Bridge.Emit) {
    Bridge.setCallbacks(complete, emit)
}

@_cdecl("nshfb_call")
public func nshfbCall(_ id: UInt64, _ name: UnsafePointer<CChar>, _ json: UnsafePointer<CChar>) {
    let name = String(cString: name)
    let json = String(cString: json)
    DispatchQueue.main.async {
        MainActor.assumeIsolated { Bridge.call(id, name, json) }
    }
}
