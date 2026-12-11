import DeviceCheck
import FirebaseAppCheck
import FirebaseCore
import Foundation
import NshFirebaseBridge

public final class AppCheckFactory: NSObject, AppCheckProviderFactory, @unchecked Sendable {
    public static let shared = AppCheckFactory()

    private let lock = NSLock()
    private var providers: [String: SwitchingAppCheckProvider] = [:]
    private var chosenAttestation: AppCheckProviderFactory?

    public var attestation: AppCheckProviderFactory? {
        get { lock.withLock { chosenAttestation } }
        set { lock.withLock { chosenAttestation = newValue } }
    }

    public func createProvider(with app: FirebaseApp) -> AppCheckProvider? {
        let provider = SwitchingAppCheckProvider(app: app)
        lock.withLock { providers[app.name] = provider }
        return provider
    }

    func provider(for app: FirebaseApp) -> SwitchingAppCheckProvider? {
        lock.withLock { providers[app.name] }
    }
}

final class SwitchingAppCheckProvider: NSObject, AppCheckProvider, @unchecked Sendable {
    private let app: FirebaseApp
    private let lock = NSLock()
    private var chosen: AppCheckProvider?
    private var debug: AppCheckProvider?

    init(app: FirebaseApp) {
        self.app = app
    }

    var isReady: Bool {
        current != nil
    }

    func use(_ provider: AppCheckProvider) {
        lock.withLock {
            chosen = provider
            debug = nil
        }
    }

    func useDebug(_ wanted: Bool) {
        lock.withLock {
            if !wanted {
                debug = nil
            } else if debug == nil {
                debug = AppCheckDebugProvider(app: app)
            }
        }
    }

    private var current: AppCheckProvider? {
        lock.withLock {
            if let debug { return debug }
            if chosen == nil {
                chosen = AppCheckFactory.shared.attestation?.createProvider(with: app)
            }
            return chosen
        }
    }

    func getToken(completion handler: @escaping (AppCheckToken?, Error?) -> Void) {
        guard let current else { return handler(nil, Self.missing) }
        current.getToken(completion: handler)
    }

    func getLimitedUseToken(completion handler: @escaping (AppCheckToken?, Error?) -> Void) {
        guard let current else { return handler(nil, Self.missing) }
        if current.getLimitedUseToken?(completion: handler) == nil {
            current.getToken(completion: handler)
        }
    }

    private static let missing = BridgeError(
        "app-check/provider-not-ready", "App Check has no provider on this device")
}

public final class DefaultAttestationFactory: NSObject, AppCheckProviderFactory {
    public func createProvider(with app: FirebaseApp) -> AppCheckProvider? {
        #if targetEnvironment(simulator)
            return AppCheckDebugProvider(app: app)
        #else
            return DeviceCheckProvider(app: app)
        #endif
    }
}

enum AppCheckProviders {
    @MainActor
    static func make(_ name: String, _ app: FirebaseApp, siteKey: String?) throws -> AppCheckProvider? {
        switch name {
        case "debug":
            return AppCheckDebugProvider(app: app)
        case "deviceCheck":
            return DeviceCheckProvider(app: app)
        case "appAttest":
            guard DCAppAttestService.shared.isSupported else { throw unsupported }
            return AppAttestProvider(app: app)
        case "appAttestWithDeviceCheckFallback":
            return DCAppAttestService.shared.isSupported
                ? AppAttestProvider(app: app) : DeviceCheckProvider(app: app)
        case "recaptcha", "recaptchaEnterprise":
            return try recaptcha(app, siteKey)
        case "playIntegrity":
            throw unsupported
        default:
            throw BridgeError("core/invalid-argument", "unknown App Check provider")
        }
    }

    @MainActor
    private static func recaptcha(_ app: FirebaseApp, _ siteKey: String?) throws -> AppCheckProvider? {
        #if os(iOS)
            guard let siteKey, !siteKey.isEmpty else {
                throw BridgeError("core/invalid-argument", "the reCAPTCHA provider needs a siteKey")
            }
            var provider: AppCheckProvider?
            do {
                try Bridge.guarded { provider = RecaptchaProvider(app: app, siteKey: siteKey) }
            } catch {
                throw unsupported
            }
            return provider
        #else
            throw unsupported
        #endif
    }

    private static let unsupported = BridgeError(
        "app-check/attestation-unsupported", "this device or build does not support that provider")
}
