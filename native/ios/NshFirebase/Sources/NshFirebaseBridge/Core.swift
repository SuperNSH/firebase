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
        if FirebaseApp.app() != nil {
            reply(.success(["configured": true]))
            return
        }
        guard let given = args["options"] as? [String: Any],
            let appId = given["appId"] as? String,
            let senderId = given["messagingSenderId"] as? String,
            let apiKey = given["apiKey"] as? String,
            let projectId = given["projectId"] as? String
        else {
            reply(.failure(BridgeError(
                "core/invalid-argument",
                "configure needs apiKey, appId, projectId and messagingSenderId")))
            return
        }
        let options = FirebaseOptions(googleAppID: appId, gcmSenderID: senderId)
        options.apiKey = apiKey
        options.projectID = projectId
        options.storageBucket = given["storageBucket"] as? String
        options.databaseURL = given["databaseURL"] as? String
        if let bundleId = Bundle.main.bundleIdentifier { options.bundleID = bundleId }
        Bridge.catching(reply) {
            FirebaseApp.configure(options: options)
            reply(.success(["configured": true]))
        }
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
