import FirebaseAppCheck
import FirebaseCore
import Foundation

final class SwitchingAppCheckProvider: NSObject, AppCheckProvider, @unchecked Sendable {
    private let app: FirebaseApp
    private let attestation: AppCheckProviderFactory
    private let lock = NSLock()
    private var current: AppCheckProvider?
    private var debug = false

    init(app: FirebaseApp, attestation: AppCheckProviderFactory) {
        self.app = app
        self.attestation = attestation
    }

    func useDebug(_ wanted: Bool) {
        lock.withLock {
            guard wanted != debug else { return }
            debug = wanted
            current = nil
        }
    }

    private func provider() -> AppCheckProvider? {
        lock.withLock {
            if current == nil {
                let factory: AppCheckProviderFactory = debug ? AppCheckDebugProviderFactory() : attestation
                current = factory.createProvider(with: app)
            }
            return current
        }
    }

    func getToken(completion handler: @escaping (AppCheckToken?, Error?) -> Void) {
        guard let provider = provider() else { return handler(nil, Self.missing) }
        provider.getToken(completion: handler)
    }

    func getLimitedUseToken(completion handler: @escaping (AppCheckToken?, Error?) -> Void) {
        guard let provider = provider() else { return handler(nil, Self.missing) }
        if provider.getLimitedUseToken?(completion: handler) == nil {
            provider.getToken(completion: handler)
        }
    }

    private static let missing = HandlerError(message: "App Check has no provider on this device")
}

final class AppCheckFactory: NSObject, AppCheckProviderFactory {
    private let attestation: AppCheckProviderFactory
    private(set) var provider: SwitchingAppCheckProvider?

    init(attestation: AppCheckProviderFactory) {
        self.attestation = attestation
    }

    func createProvider(with app: FirebaseApp) -> AppCheckProvider? {
        let provider = SwitchingAppCheckProvider(app: app, attestation: attestation)
        self.provider = provider
        return provider
    }
}

final class DefaultAttestationFactory: NSObject, AppCheckProviderFactory {
    func createProvider(with app: FirebaseApp) -> AppCheckProvider? {
        #if targetEnvironment(simulator)
            return AppCheckDebugProvider(app: app)
        #else
            return DeviceCheckProvider(app: app)
        #endif
    }
}
