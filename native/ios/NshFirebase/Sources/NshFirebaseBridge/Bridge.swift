import FirebaseCore
import Foundation
import NshFirebaseShim

public enum Bridge {
    public typealias Complete = @convention(c) (UInt64, Bool, UnsafePointer<CChar>) -> Void
    public typealias Emit = @convention(c) (UnsafePointer<CChar>, UnsafePointer<CChar>) -> Void
    public typealias Sink = (_ event: String, _ payload: [String: Any]) -> Void

    @MainActor public static var isConfigured: () -> Bool = { FirebaseApp.app() != nil }
    @MainActor public static var clientSpeaksProtocol2 = false

    private struct Registration {
        let handlers: Handlers
        let beforeConfigure: (@MainActor () -> Void)?
        let afterConfigure: (@MainActor () -> Void)?
    }

    private static let queueLimit = 100
    private static let lock = NSLock()
    private static var registrations: [FirebaseProduct: Registration] = [
        .core: Registration(handlers: Core.handlers, beforeConfigure: nil, afterConfigure: nil),
        .installations: Registration(
            handlers: InstallationCalls.handlers, beforeConfigure: nil,
            afterConfigure: { InstallationCalls.observe() }),
        .files: Registration(handlers: StorageFiles.handlers, beforeConfigure: nil, afterConfigure: nil),
    ]
    private static var complete: Complete?
    private static var sink: Sink?
    private static var queued: [(event: String, payload: [String: Any])] = []

    public static var products: [String] {
        registered(.product)
    }

    public static var features: [String] {
        registered(.feature)
    }

    public static var calls: Set<WireCall> {
        lock.withLock { Set(registrations.values.flatMap(\.handlers.table.keys)) }
    }

    public static func calls(of product: FirebaseProduct) -> Set<WireCall> {
        lock.withLock { Set(registrations[product]?.handlers.table.keys.map { $0 } ?? []) }
    }

    private static func registered(_ kind: FirebaseProduct.Kind) -> [String] {
        lock.withLock { registrations.keys.filter { $0.kind == kind }.map(\.rawValue).sorted() }
    }

    public static func register(
        _ product: FirebaseProduct, _ handlers: Handlers,
        beforeConfigure: (@MainActor () -> Void)? = nil,
        afterConfigure: (@MainActor () -> Void)? = nil
    ) {
        let added = lock.withLock {
            guard registrations[product] == nil else { return false }
            registrations[product] = Registration(
                handlers: handlers, beforeConfigure: beforeConfigure, afterConfigure: afterConfigure)
            return true
        }
        guard added, let afterConfigure else { return }
        DispatchQueue.main.async {
            MainActor.assumeIsolated {
                if FirebaseApp.app() != nil { afterConfigure() }
            }
        }
    }

    @MainActor
    public static func configure(_ configure: () throws -> Void) rethrows {
        let all = lock.withLock { Array(registrations.values) }
        all.forEach { $0.beforeConfigure?() }
        try configure()
        guard FirebaseApp.app() != nil else { return }
        all.forEach { $0.afterConfigure?() }
    }

    @MainActor
    public static func app(_ name: String?) throws -> FirebaseApp {
        let app = name.flatMap { $0 == Core.defaultApp ? nil : $0 }.map(FirebaseApp.app(name:)) ?? FirebaseApp.app()
        guard let app else { throw BridgeError.notConfigured }
        return app
    }

    public static func label(_ appName: String) -> String {
        appName == Core.sdkDefaultApp ? Core.defaultApp : appName
    }

    @MainActor
    static func requireApp() throws {
        guard isConfigured() else { throw BridgeError.notConfigured }
    }

    public static func emit(_ event: WireEvent, _ payload: [String: Any] = [:]) {
        let sink = lock.withLock { () -> Sink? in
            if self.sink == nil {
                queued.append((event.rawValue, payload))
                queued.removeFirst(max(0, queued.count - queueLimit))
            }
            return self.sink
        }
        sink?(event.rawValue, payload)
    }

    public static func emit<Payload: Encodable>(_ event: WireEvent, _ payload: Payload) {
        guard let json = try? JSONText.encode(payload) as String,
            let object = try? JSONText.object(Data(json.utf8))
        else { return }
        emit(event, object)
    }

    public static func setSink(_ sink: Sink?) {
        let waiting = lock.withLock { () -> [(event: String, payload: [String: Any])] in
            self.sink = sink
            guard sink != nil else { return [] }
            defer { queued = [] }
            return queued
        }
        waiting.forEach { sink?($0.event, $0.payload) }
    }

    @MainActor
    public static func call(_ name: String, _ args: Data, _ reply: @escaping Reply) {
        let reply = once(reply)
        guard let call = WireCall(rawValue: name) else {
            reply(.failure(BridgeError("core/unavailable", "no native handler for \(name)")))
            return
        }
        guard let handler = lock.withLock({ registrations[call.product]?.handlers.table[call] }) else {
            reply(.failure(BridgeError(
                "core/unavailable", "\(name) needs \(call.product.rawValue), which this build does not carry")))
            return
        }
        do {
            try guarded { try handler(args, reply) }
        } catch {
            reply(.failure(error as? BridgeError ?? BridgeError("core/host-error", sdk: error)))
        }
    }

    @MainActor
    public static func guarded(_ work: () throws -> Void) throws {
        var thrown: Error?
        let raised = NSHFBExceptionName {
            do { try work() } catch { thrown = error }
        }
        if let raised { throw BridgeError("core/host-error", "the Firebase SDK raised \(raised)") }
        if let thrown { throw thrown }
    }

    private static func once(_ reply: @escaping Reply) -> Reply {
        let lock = NSLock()
        var answered = false
        return { result in
            let first = lock.withLock {
                defer { answered = true }
                return !answered
            }
            if first { reply(result) }
        }
    }

    static func setCallbacks(_ complete: @escaping Complete, _ emit: @escaping Emit) {
        lock.withLock { self.complete = complete }
        setSink { event, payload in
            if let json = try? JSONText.encode(payload) { emit(event, json) }
        }
    }

    @MainActor
    static func call(_ id: UInt64, _ name: String, _ json: String) {
        guard let complete = lock.withLock({ self.complete }) else { return }
        clientSpeaksProtocol2 = true
        call(name, Data(json.utf8)) { result in
            switch result {
            case .success(let value): complete(id, true, value)
            case .failure(let error): complete(id, false, error.json)
            }
        }
    }
}

extension BridgeError {
    public static let notConfigured = BridgeError(
        "core/not-configured", "Firebase is not configured; call initializeApp first")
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
