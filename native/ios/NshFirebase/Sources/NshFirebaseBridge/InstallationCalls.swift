import FirebaseCore
import FirebaseInstallations
import Foundation

enum InstallationCalls {
    @MainActor private static var observer: NSObjectProtocol?
    @MainActor private static var deleting: Set<String> = []

    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.on(.installationsGetId) {
            (args: InstallationsGetIdArgs, answer: Answer<InstallationsGetIdReply>) in
            let app = try Bridge.app(args.app)
            deleting.remove(app.name)
            Installations.installations(app: app).installationID { id, error in
                if let id {
                    answer(InstallationsGetIdReply(id: id))
                } else {
                    answer.fail(BridgeError("installations/request-failed", sdk: error))
                }
            }
        }
        handlers.on(.installationsGetToken) {
            (args: InstallationsGetTokenArgs, answer: Answer<InstallationsGetTokenReply>) in
            let app = try Bridge.app(args.app)
            deleting.remove(app.name)
            Installations.installations(app: app).authTokenForcingRefresh(args.forceRefresh ?? false) {
                result, error in
                if let result {
                    answer(InstallationsGetTokenReply(
                        token: result.authToken, expiresAtMs: result.expirationDate.milliseconds))
                } else {
                    answer.fail(BridgeError("installations/request-failed", sdk: error))
                }
            }
        }
        handlers.on(.installationsDelete) { (args: InstallationsDeleteArgs, answer: Answer<Empty>) in
            let app = try Bridge.app(args.app)
            let name = app.name
            deleting.insert(name)
            Installations.installations(app: app).delete { error in
                if error != nil {
                    DispatchQueue.main.async {
                        MainActor.assumeIsolated { _ = deleting.remove(name) }
                    }
                }
                answer.done(error) { BridgeError("installations/request-failed", sdk: $0) }
            }
        }
        return handlers
    }

    @MainActor
    static func observe() {
        guard observer == nil else { return }
        observer = NotificationCenter.default.addObserver(
            forName: .InstallationIDDidChange, object: nil, queue: .main
        ) { notification in
            let name = notification.userInfo?[InstallationIDDidChangeAppNameKey] as? String
            MainActor.assumeIsolated { changed(name) }
        }
    }

    @MainActor
    private static func changed(_ name: String?) {
        guard let name, deleting.remove(name) == nil, let app = try? Bridge.app(Bridge.label(name)) else {
            return
        }
        Installations.installations(app: app).installationID { id, _ in
            if let id {
                Bridge.emit(
                    .installationsIdChanged, InstallationsIdChangedEvent(app: Bridge.label(name), id: id))
            }
        }
    }
}

extension Date {
    public var milliseconds: Int64 {
        Int64((timeIntervalSince1970 * 1000).rounded())
    }
}
