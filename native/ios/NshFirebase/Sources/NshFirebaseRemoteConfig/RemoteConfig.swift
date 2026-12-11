import FirebaseCore
import FirebaseRemoteConfig
import Foundation
import NshFirebaseBridge

@_cdecl("nshfb_register_remote_config")
public func nshfbRegisterRemoteConfig() {
    Bridge.register(.remoteConfig, RemoteConfigCalls.handlers)
}

enum RemoteConfigCalls {
    private struct Settings {
        var minimumFetchInterval: TimeInterval = 43_200
        var fetchTimeout: TimeInterval = 60
    }

    @MainActor private static var settings: [String: Settings] = [:]
    @MainActor private static var defaults: [String: [String: Any]] = [:]
    @MainActor private static var updates: [String: ConfigUpdateListenerRegistration] = [:]

    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.onObject(.remoteConfigSetDefaults) { args, answer in
            guard let map = args["map"] as? [String: Any] else {
                throw BridgeError("core/invalid-argument", "firebase.remote-config.setDefaults needs a map")
            }
            let app = try Bridge.app(args["app"] as? String)
            setDefaults(map, app)
            answer([:])
        }
        handlers.on(.remoteConfigSetDefaultsFromResource) {
            (args: RemoteConfigSetDefaultsFromResourceArgs, answer: Answer<Empty>) in
            let app = try Bridge.app(args.app)
            guard let path = Bundle.main.path(forResource: args.name, ofType: "plist"),
                let map = NSDictionary(contentsOfFile: path) as? [String: Any]
            else {
                throw BridgeError("remote-config/fetch-failed", "the app carries no such defaults resource")
            }
            setDefaults(map.filter { JSONSerialization.isValidJSONObject([$0.value]) }, app)
            answer()
        }
        handlers.onObject(.remoteConfigGetDefaults) { args, answer in
            let map = currentDefaults(try Bridge.app(args["app"] as? String))
            answer(Bridge.clientSpeaksProtocol2 ? map : ["map": map])
        }
        handlers.on(.remoteConfigGet) { (args: RemoteConfigGetArgs, answer: Answer<RemoteConfigGetReply>) in
            let value = try remoteConfig(args.app).configValue(forKey: args.key)
            answer(RemoteConfigGetReply(
                value: value.source == .static ? nil : value.stringValue, source: name(value.source)))
        }
        handlers.on(.remoteConfigGetAll) {
            (args: RemoteConfigGetAllArgs, answer: Answer<RemoteConfigGetAllReply>) in
            let config = try remoteConfig(args.app)
            let keys = Set(config.allKeys(from: .default)).union(config.allKeys(from: .remote))
            let values = keys.map { key in
                let value = config.configValue(forKey: key)
                return (key, WireConfigValue(value: value.stringValue, source: name(value.source)))
            }
            answer(RemoteConfigGetAllReply(values: Dictionary(uniqueKeysWithValues: values)))
        }
        handlers.on(.remoteConfigConfigure) { (args: RemoteConfigConfigureArgs, answer: Answer<Empty>) in
            let app = try Bridge.app(args.app)
            var chosen = settings[app.name] ?? Settings()
            if let ms = args.minimumFetchIntervalMs { chosen.minimumFetchInterval = TimeInterval(ms) / 1000 }
            if let ms = args.fetchTimeoutMs { chosen.fetchTimeout = TimeInterval(ms) / 1000 }
            settings[app.name] = chosen
            let sdk = RemoteConfigSettings()
            sdk.minimumFetchInterval = chosen.minimumFetchInterval
            sdk.fetchTimeout = chosen.fetchTimeout
            RemoteConfig.remoteConfig(app: app).configSettings = sdk
            answer()
        }
        handlers.on(.remoteConfigInfo) { (args: RemoteConfigInfoArgs, answer: Answer<RemoteConfigInfoReply>) in
            let config = try remoteConfig(args.app)
            answer(RemoteConfigInfoReply(
                lastFetchStatus: fetchStatusName(config.lastFetchStatus), fetchTimeMs: fetchTime(config)))
        }
        handlers.on(.remoteConfigFetch) { (args: RemoteConfigFetchArgs, answer: Answer<RemoteConfigFetchReply>) in
            let config = try remoteConfig(args.app)
            let done: (RemoteConfigFetchStatus, Error?) -> Void = { status, error in
                if let failed = fetchFailure(status, error) { return answer.fail(failed) }
                answer(RemoteConfigFetchReply(
                    lastFetchStatus: fetchStatusName(config.lastFetchStatus),
                    fetchTimeMs: fetchTime(config)))
            }
            if let seconds = args.expirationSeconds {
                config.fetch(withExpirationDuration: TimeInterval(seconds), completionHandler: done)
            } else {
                config.fetch(completionHandler: done)
            }
        }
        handlers.on(.remoteConfigActivate) {
            (args: RemoteConfigActivateArgs, answer: Answer<RemoteConfigActivateReply>) in
            try remoteConfig(args.app).activate { changed, error in
                if let error { return answer.fail(failure(error)) }
                answer(RemoteConfigActivateReply(activated: changed))
            }
        }
        handlers.on(.remoteConfigFetchAndActivate) {
            (args: RemoteConfigFetchAndActivateArgs, answer: Answer<RemoteConfigFetchAndActivateReply>) in
            let config = try remoteConfig(args.app)
            fetchAndActivate(
                fetch: { done in config.fetch { done($0, $1) } },
                activate: { done in config.activate { done($0, $1) } }
            ) { result in
                switch result {
                case .success(let changed):
                    answer(RemoteConfigFetchAndActivateReply(
                        activated: changed, lastFetchStatus: fetchStatusName(config.lastFetchStatus),
                        fetchTimeMs: fetchTime(config)))
                case .failure(let error):
                    answer.fail(error)
                }
            }
        }
        handlers.on(.remoteConfigEnsureInitialized) {
            (args: RemoteConfigEnsureInitializedArgs, answer: Answer<Empty>) in
            try remoteConfig(args.app).ensureInitialized { answer.done($0, failure) }
        }
        handlers.on(.remoteConfigSetCustomSignals) {
            (args: RemoteConfigSetCustomSignalsArgs, answer: Answer<Empty>) in
            let config = try remoteConfig(args.app)
            let signals = try customSignals(args.signals)
            Task { @MainActor in
                do {
                    try await config.setCustomSignals(signals)
                    answer()
                } catch {
                    answer.fail(failure(error))
                }
            }
        }
        handlers.on(.remoteConfigStartUpdates) { (args: RemoteConfigStartUpdatesArgs, answer: Answer<Empty>) in
            let app = try Bridge.app(args.app)
            if updates[app.name] == nil { updates[app.name] = listen(app) }
            answer()
        }
        handlers.on(.remoteConfigStopUpdates) { (args: RemoteConfigStopUpdatesArgs, answer: Answer<Empty>) in
            updates.removeValue(forKey: try Bridge.app(args.app).name)?.remove()
            answer()
        }
        return handlers
    }

    @MainActor
    private static func remoteConfig(_ app: String?) throws -> RemoteConfig {
        RemoteConfig.remoteConfig(app: try Bridge.app(app))
    }

    @MainActor
    private static func setDefaults(_ map: [String: Any], _ app: FirebaseApp) {
        defaults[app.name] = map
        RemoteConfig.remoteConfig(app: app).setDefaults(sdkDefaults(map))
    }

    @MainActor
    private static func currentDefaults(_ app: FirebaseApp) -> [String: Any] {
        if let map = defaults[app.name] { return map }
        let config = RemoteConfig.remoteConfig(app: app)
        return Dictionary(uniqueKeysWithValues: config.allKeys(from: .default).map {
            ($0, config.configValue(forKey: $0, source: .default).stringValue)
        })
    }

    static func sdkDefaults(_ map: [String: Any]) -> [String: NSObject] {
        map.compactMapValues { value in
            switch value {
            case let number as NSNumber where CFGetTypeID(number) == CFBooleanGetTypeID():
                return (number.boolValue ? "true" : "false") as NSString
            case let number as NSNumber: return number
            case let word as String: return word as NSString
            case is [Any], is [String: Any]:
                return (try? JSONSerialization.data(withJSONObject: value)).map { $0 as NSData }
            default: return nil
            }
        }
    }

    static func customSignals(_ signals: WireJSON) throws -> [String: CustomSignalValue?] {
        guard case .object(let map) = signals else {
            throw BridgeError("core/invalid-argument", "firebase.remote-config.setCustomSignals needs a map")
        }
        var chosen: [String: CustomSignalValue?] = [:]
        for (key, value) in map {
            switch value {
            case .null: chosen.updateValue(nil, forKey: key)
            case .string(let word): chosen.updateValue(.string(word), forKey: key)
            case .int(let number): chosen.updateValue(.integer(Int(number)), forKey: key)
            case .double(let number): chosen.updateValue(.double(number), forKey: key)
            default:
                throw BridgeError("core/invalid-argument", "a custom signal is a string, a number or null")
            }
        }
        return chosen
    }

    private static func listen(_ app: FirebaseApp) -> ConfigUpdateListenerRegistration {
        let label = Bridge.label(app.name)
        return RemoteConfig.remoteConfig(app: app).addOnConfigUpdateListener { update, error in
            if let update {
                Bridge.emit(
                    .remoteConfigUpdated,
                    RemoteConfigUpdatedEvent(app: label, keys: update.updatedKeys.sorted()))
            } else if let error {
                let failed = updateFailure(error)
                Bridge.emit(
                    .remoteConfigUpdateError,
                    RemoteConfigUpdateErrorEvent(app: label, code: failed.code, message: failed.message))
            }
        }
    }

    static func fetchAndActivate(
        fetch: (@escaping (RemoteConfigFetchStatus, Error?) -> Void) -> Void,
        activate: @escaping (@escaping (Bool, Error?) -> Void) -> Void,
        _ done: @escaping (Result<Bool, BridgeError>) -> Void
    ) {
        fetch { status, error in
            if let failed = fetchFailure(status, error) { return done(.failure(failed)) }
            activate { changed, error in
                if let error { return done(.failure(failure(error))) }
                done(.success(changed))
            }
        }
    }

    static func fetchStatusName(_ status: RemoteConfigFetchStatus) -> String {
        switch status {
        case .success: return "success"
        case .failure: return "failure"
        case .throttled: return "throttled"
        case .noFetchYet: return "no_fetch_yet"
        @unknown default: return "failure"
        }
    }

    private static func fetchTime(_ config: RemoteConfig) -> Int64? {
        config.lastFetchTime.flatMap { $0.milliseconds > 0 ? $0.milliseconds : nil }
    }

    private static func name(_ source: RemoteConfigSource) -> String {
        switch source {
        case .remote: return "remote"
        case .default: return "default"
        default: return "static"
        }
    }

    static func fetchFailure(_ status: RemoteConfigFetchStatus, _ error: Error?) -> BridgeError? {
        if let error { return failure(error) }
        switch status {
        case .success: return nil
        case .throttled: return BridgeError("remote-config/throttled", "the fetch was throttled")
        default: return BridgeError("remote-config/fetch-failed", "the fetch did not succeed")
        }
    }

    static func failure(_ error: Error) -> BridgeError {
        let error = error as NSError
        let cause = error.userInfo[NSUnderlyingErrorKey] as? NSError ?? error
        let code: String
        if error.domain == RemoteConfigErrorDomain, error.code == RemoteConfigError.throttled.rawValue {
            code = "remote-config/throttled"
        } else if cause.domain == NSURLErrorDomain, cause.code == NSURLErrorTimedOut {
            code = "remote-config/fetch-timeout"
        } else if error.localizedDescription.contains("Status code: 403") {
            code = "remote-config/forbidden"
        } else {
            code = "remote-config/fetch-failed"
        }
        return BridgeError(code, sdk: error)
    }

    static func updateFailure(_ error: Error) -> BridgeError {
        let error = error as NSError
        let code: String
        switch (error.domain, error.code) {
        case (RemoteConfigUpdateErrorDomain, RemoteConfigUpdateError.notFetched.rawValue):
            code = "remote-config/not-fetched"
        case (RemoteConfigUpdateErrorDomain, RemoteConfigUpdateError.messageInvalid.rawValue):
            code = "remote-config/message-invalid"
        default:
            code = error.localizedDescription.contains("403")
                ? "remote-config/forbidden" : "remote-config/stream-error"
        }
        return BridgeError(code, "Remote Config updates failed", sdk: error)
    }
}
