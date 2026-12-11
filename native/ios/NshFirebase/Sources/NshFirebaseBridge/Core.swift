import FirebaseCore
import Foundation

enum Core {
    static let defaultApp = "[DEFAULT]"
    static let sdkDefaultApp = "__FIRAPP_DEFAULT"

    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.on(.coreCapabilities, needsApp: false) {
            (_: Empty, answer: Answer<CoreCapabilitiesReply>) in
            Bridge.clientSpeaksProtocol2 = true
            answer(CoreCapabilitiesReply(
                protocol: Int64(wireProtocol), platform: platform, sdkVersion: FirebaseVersion(),
                products: Bridge.products, features: Bridge.features,
                applicationId: Bundle.main.bundleIdentifier, configured: Bridge.isConfigured()))
        }
        handlers.on(.coreConfigure, needsApp: false) {
            (args: CoreConfigureArgs, answer: Answer<CoreConfigureReply>) in
            try configure(args)
            answer(CoreConfigureReply(configured: true))
        }
        handlers.on(.coreSetAutomaticDataCollectionEnabled) {
            (args: CoreSetAutomaticDataCollectionEnabledArgs, answer: Answer<Empty>) in
            try Bridge.app(args.app).isDataCollectionDefaultEnabled = args.enabled
            answer()
        }
        return handlers
    }

    private static var platform: String {
        #if os(macOS)
            return "macos"
        #else
            return "ios"
        #endif
    }

    @MainActor
    private static func configure(_ args: CoreConfigureArgs) throws {
        let given = args.options
        guard !given.appId.isEmpty, !given.projectId.isEmpty, isApiKey(given.apiKey) else {
            throw BridgeError("core/invalid-argument", "configure needs a valid apiKey, appId and projectId")
        }
        let name = args.app.flatMap { $0 == defaultApp ? nil : $0 }
        if let name, !isAppName(name) {
            throw BridgeError("core/invalid-argument", "an app name takes letters, digits, - and _")
        }
        if let current = name.map(FirebaseApp.app(name:)) ?? FirebaseApp.app() {
            let options = current.options
            guard options.googleAppID == given.appId, options.apiKey == given.apiKey,
                options.projectID == given.projectId
            else {
                throw BridgeError("core/config-mismatch", "Firebase is already configured for another app")
            }
            return
        }
        let options = firebaseOptions(given)
        Bridge.configure {
            if let name {
                FirebaseApp.configure(name: name, options: options)
            } else {
                FirebaseApp.configure(options: options)
            }
        }
    }

    static func firebaseOptions(_ given: WireConfigureOptions) -> FirebaseOptions {
        let options = FirebaseOptions(
            googleAppID: given.appId,
            gcmSenderID: text(given.messagingSenderId) ?? projectNumber(inAppId: given.appId))
        options.apiKey = given.apiKey
        options.projectID = given.projectId
        options.storageBucket = text(given.storageBucket)
        options.databaseURL = text(given.databaseURL)
        options.clientID = text(given.clientId)
        options.appGroupID = text(given.appGroupId)
        if let bundleId = text(given.bundleId) ?? Bundle.main.bundleIdentifier {
            options.bundleID = bundleId
        }
        return options
    }

    static func isApiKey(_ key: String) -> Bool {
        key.range(of: "^A[A-Za-z0-9_-]{38}$", options: .regularExpression) != nil
    }

    private static func isAppName(_ name: String) -> Bool {
        name.range(of: "^[A-Za-z0-9_-]+$", options: .regularExpression) != nil
    }

    private static func text(_ value: String?) -> String? {
        value.flatMap { $0.isEmpty ? nil : $0 }
    }

    private static func projectNumber(inAppId appId: String) -> String {
        appId.split(separator: ":").dropFirst().first.map(String.init) ?? ""
    }
}
