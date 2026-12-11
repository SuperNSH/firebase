import FirebaseCore
import FirebaseInstallations
import Foundation

enum Core {
    static let handlers: [String: Handler] = [
        "firebase.core.capabilities": capabilities,
        "firebase.core.configure": configure,
        "firebase.installations.getId": installationId,
    ]

    @MainActor
    private static func capabilities(_ args: [String: Any], _ reply: @escaping Reply) {
        var value: [String: Any] = [
            "protocol": 2,
            "platform": "ios",
            "sdkVersion": FirebaseVersion(),
            "products": Bridge.products,
            "features": [String](),
            "configured": FirebaseApp.app() != nil,
        ]
        value["applicationId"] = Bundle.main.bundleIdentifier
        reply(.success(value))
    }

    @MainActor
    private static func configure(_ args: [String: Any], _ reply: @escaping Reply) {
        guard let given = args["options"] as? [String: Any],
            let appId = text(given, "appId"),
            let apiKey = text(given, "apiKey"),
            let projectId = text(given, "projectId")
        else {
            reply(.failure(BridgeError(
                "core/invalid-argument", "configure needs apiKey, appId and projectId")))
            return
        }
        if let current = FirebaseApp.app()?.options {
            if current.googleAppID == appId, current.apiKey == apiKey, current.projectID == projectId {
                reply(.success(["configured": true]))
            } else {
                reply(.failure(BridgeError(
                    "core/config-mismatch", "Firebase is already configured for another app")))
            }
            return
        }
        let senderId = text(given, "messagingSenderId") ?? projectNumber(inAppId: appId)
        let options = FirebaseOptions(googleAppID: appId, gcmSenderID: senderId)
        options.apiKey = apiKey
        options.projectID = projectId
        options.storageBucket = text(given, "storageBucket")
        options.databaseURL = text(given, "databaseURL")
        if let bundleId = Bundle.main.bundleIdentifier { options.bundleID = bundleId }
        Bridge.catching(reply) {
            FirebaseApp.configure(options: options)
            reply(.success(["configured": true]))
        }
    }

    private static func text(_ object: [String: Any], _ key: String) -> String? {
        guard let value = object[key] as? String, !value.isEmpty else { return nil }
        return value
    }

    private static func projectNumber(inAppId appId: String) -> String {
        appId.split(separator: ":").dropFirst().first.map(String.init) ?? ""
    }

    @MainActor
    private static func installationId(_ args: [String: Any], _ reply: @escaping Reply) {
        Bridge.withApp(reply) {
            Installations.installations().installationID { id, error in
                if let id {
                    reply(.success(["id": id]))
                } else {
                    reply(.failure(BridgeError(sdk: error)))
                }
            }
        }
    }
}
