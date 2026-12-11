import FirebaseAppCheck
import FirebaseCore
import Foundation
import NshFirebaseBridge

@_cdecl("nshfb_register_app_check")
public func nshfbRegisterAppCheck() {
    Bridge.register(
        .appCheck, AppCheckCalls.handlers,
        beforeConfigure: { AppCheck.setAppCheckProviderFactory(AppCheckFactory.shared) },
        afterConfigure: { AppCheckCalls.observe() })
}

enum AppCheckCalls {
    @MainActor private static var observer: NSObjectProtocol?

    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.on(.appCheckActivate) { (args: AppCheckActivateArgs, answer: Answer<Empty>) in
            let app = try Bridge.app(args.app)
            let appCheck = try instance(app)
            guard let provider = AppCheckFactory.shared.provider(for: app) else { throw notReady }
            provider.use(try makeProvider(args, app))
            appCheck.isTokenAutoRefreshEnabled = args.autoRefresh
            answer()
        }
        handlers.on(.appCheckSetAutoRefresh) { (args: AppCheckSetAutoRefreshArgs, answer: Answer<Empty>) in
            try instance(try Bridge.app(args.app)).isTokenAutoRefreshEnabled = args.enabled
            answer()
        }
        handlers.on(.appCheckGetToken) { (args: AppCheckGetTokenArgs, answer: Answer<AppCheckGetTokenReply>) in
            let app = try Bridge.app(args.app)
            let appCheck = try instance(app)
            let provider = AppCheckFactory.shared.provider(for: app)
            if let debug = args.debug {
                guard let provider else { throw notReady }
                provider.useDebug(debug)
            }
            if let provider, !provider.isReady { throw notReady }
            let done: (AppCheckToken?, Error?) -> Void = { token, error in
                if let token {
                    answer(AppCheckGetTokenReply(
                        token: token.token, expiresAtMs: token.expirationDate.milliseconds))
                } else {
                    answer.fail(failure(error))
                }
            }
            if args.limitedUse == true {
                appCheck.limitedUseToken(completion: done)
            } else {
                appCheck.token(forcingRefresh: args.forceRefresh ?? false, completion: done)
            }
        }
        return handlers
    }

    private static let notReady = BridgeError(
        "app-check/provider-not-ready",
        "App Check has no provider; activate one, and configure Firebase through this package")

    @MainActor
    private static func instance(_ app: FirebaseApp) throws -> AppCheck {
        guard let appCheck = AppCheck.appCheck(app: app) else { throw notReady }
        return appCheck
    }

    @MainActor
    private static func makeProvider(_ args: AppCheckActivateArgs, _ app: FirebaseApp) throws -> AppCheckProvider {
        if args.provider == "debug", let token = args.debugToken, !token.isEmpty {
            setenv("FIRAAppCheckDebugToken", token, 1)
        }
        guard let provider = try AppCheckProviders.make(args.provider, app, siteKey: args.siteKey) else {
            throw BridgeError("app-check/token-error", "the App Check provider needs the app's full options")
        }
        return provider
    }

    @MainActor
    static func observe() {
        guard observer == nil else { return }
        observer = NotificationCenter.default.addObserver(
            forName: .AppCheckTokenDidChange, object: nil, queue: .main
        ) { notification in
            let name = notification.userInfo?[AppCheckAppNameNotificationKey] as? String
            MainActor.assumeIsolated { changed(name) }
        }
    }

    @MainActor
    private static func changed(_ name: String?) {
        guard let name, let app = try? Bridge.app(Bridge.label(name)) else { return }
        AppCheck.appCheck(app: app)?.token(forcingRefresh: false) { token, _ in
            guard let token else { return }
            Bridge.emit(
                .appCheckTokenChanged,
                AppCheckTokenChangedEvent(
                    app: Bridge.label(name), token: token.token,
                    expiresAtMs: token.expirationDate.milliseconds))
        }
    }

    static func failure(_ error: Error?) -> BridgeError {
        guard let error = error as NSError? else {
            return BridgeError("app-check/token-error", sdk: nil)
        }
        if let cause = (error as Error) as? BridgeError ?? error.userInfo[NSUnderlyingErrorKey] as? BridgeError {
            return cause
        }
        if error.domain == AppCheckErrorDomain, error.code == AppCheckErrorCode.unsupported.rawValue {
            return BridgeError("app-check/attestation-unsupported", sdk: error)
        }
        if error.localizedFailureReason?.hasPrefix("Too many attempts") == true {
            return BridgeError("app-check/throttled", sdk: error)
        }
        return BridgeError("app-check/token-error", sdk: error)
    }
}
