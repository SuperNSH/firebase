import FirebaseAnalytics
import FirebaseAppCheck
import FirebaseCore
import FirebaseCrashlytics
import FirebaseFirestore
import FirebaseFunctions
import FirebaseInstallations
import FirebaseMessaging
import FirebaseRemoteConfig
import Foundation
    @preconcurrency import UserNotifications
#if os(iOS)
    import FirebasePerformance
    import UIKit
#endif

@MainActor
public final class NshFirebase: NSObject, UNUserNotificationCenterDelegate, MessagingDelegate {
    public static let shared = NshFirebase()

    public var sendEvent: (@MainActor (String, Any?) -> Void)?

    public var onActivity: (@MainActor (String) -> Void)?

    public static let handlerNames: [String] = [
        "firebase.messaging.token",
        "firebase.messaging.permission",
        "firebase.messaging.requestPermission",
        "firebase.messaging.show",
        "firebase.messaging.close",
        "firebase.messaging.setBadge",
        "firebase.messaging.subscribe",
        "firebase.messaging.unsubscribe",
        "firebase.analytics.logEvent",
        "firebase.analytics.setUserId",
        "firebase.analytics.setUserProperty",
        "firebase.analytics.logScreenView",
        "firebase.analytics.setConsent",
        "firebase.analytics.setDebugViewEnabled",
        "firebase.perf.startTrace",
        "firebase.perf.stopTrace",
        "firebase.perf.recordHttpMetric",
        "firebase.firestore.getDoc",
        "firebase.firestore.setDoc",
        "firebase.firestore.addDoc",
        "firebase.firestore.deleteDoc",
        "firebase.firestore.runQuery",
        "firebase.remote-config.setDefaults",
        "firebase.remote-config.getDefaults",
        "firebase.remote-config.fetchAndActivate",
        "firebase.remote-config.get",
        "firebase.crashlytics.log",
        "firebase.crashlytics.setUserId",
        "firebase.crashlytics.setCustomKey",
        "firebase.crashlytics.recordError",
        "firebase.crashlytics.sendUnsentReports",
        "firebase.crashlytics.didCrashDuringPreviousExecution",
        "firebase.installations.getId",
        "firebase.installations.getToken",
        "firebase.appCheck.getToken",
        "firebase.functions.call",
    ]

    private static let handlersWithoutFirebase: Set<String> = [
        "firebase.messaging.permission",
        "firebase.messaging.requestPermission",
        "firebase.messaging.show",
        "firebase.messaging.close",
        "firebase.messaging.setBadge",
    ]

    public var appCheckProviderFactory: AppCheckProviderFactory = DefaultAttestationFactory()

    private var appCheck: AppCheckFactory?

    var isConfigured: () -> Bool = { FirebaseApp.app() != nil }

    private nonisolated(unsafe) var previousCenterDelegate: UNUserNotificationCenterDelegate?
    private nonisolated(unsafe) var previousMessagingDelegate: MessagingDelegate?

    private nonisolated(unsafe) var lastWillPresentMessageId: String?

    #if os(iOS)
        private var traces: [String: Trace] = [:]
    #endif

    public func configure(from plist: URL) throws {
        guard FirebaseApp.app() == nil else { return }
        guard let options = FirebaseOptions(contentsOfFile: plist.path) else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [
                NSLocalizedDescriptionKey: "not a readable GoogleService-Info.plist: \(plist.path)",
            ])
        }
        start(
            installAppCheck: { AppCheck.setAppCheckProviderFactory($0) },
            configure: { FirebaseApp.configure(options: options) })

        #if os(iOS)
            Performance.sharedInstance().isInstrumentationEnabled = true
            Performance.sharedInstance().isDataCollectionEnabled = true
        #endif

        previousMessagingDelegate = Messaging.messaging().delegate
        Messaging.messaging().delegate = self
        let center = UNUserNotificationCenter.current()
        previousCenterDelegate = center.delegate
        center.delegate = self
        log("configured")
    }

    func start(installAppCheck: (AppCheckProviderFactory) -> Void, configure: () -> Void) {
        let factory = AppCheckFactory(attestation: appCheckProviderFactory)
        appCheck = factory
        installAppCheck(factory)
        configure()
    }

    public func setAPNSToken(_ deviceToken: Data) {
        Messaging.messaging().setAPNSToken(deviceToken, type: .unknown)
        log("apns token set")
    }

    public func apnsRegistrationFailed(_ error: Error) {
        log("apns registration failed: \(error.localizedDescription)")
    }

    public func onRemoteMessage(_ userInfo: [AnyHashable: Any]) {
        guard userInfo["gcm.message_id"] != nil else { return }
        #if os(iOS)
            let aps = userInfo["aps"] as? [String: Any]
            let alerting = aps?["alert"] != nil
            let contentAvailable = (aps?["content-available"] as? NSNumber)?.boolValue == true
            if alerting, !contentAvailable, UIApplication.shared.applicationState != .background {
                return
            }
        #endif
        Task { @MainActor in
            self.emitMessage(userInfo)
        }
    }

    public func dispatch(
        name: String, data: Any?,
        reply: @escaping (_ value: Any?, _ error: String?) -> Void
    ) {
        log(name)
        if Self.handlerNames.contains(name), !Self.handlersWithoutFirebase.contains(name),
            !isConfigured()
        {
            reply(nil, "\(name): Firebase is not configured; call configure(from:) first")
            return
        }
        switch name {
        case "firebase.messaging.token":
            guard let senderId = FirebaseApp.app()?.options.gcmSenderID else {
                reply(nil, "Firebase is not configured; call configure(from:) first")
                return
            }
            Messaging.messaging().retrieveFCMToken(forSenderID: senderId) { token, error in
                if let token {
                    reply(["token": token], nil)
                } else {
                    reply(nil, "fcm token unavailable: \(error?.localizedDescription ?? "no error given")")
                }
            }
        case "firebase.messaging.permission":
            permission(ask: false, reply)
        case "firebase.messaging.requestPermission":
            permission(ask: true, reply)
        case "firebase.messaging.show":
            show(data, reply)
        case "firebase.messaging.close":
            close(data, reply)
        case "firebase.messaging.setBadge":
            setBadge(data, reply)
        case "firebase.messaging.subscribe":
            topic(data, reply, subscribe: true)
        case "firebase.messaging.unsubscribe":
            topic(data, reply, subscribe: false)
        case "firebase.analytics.logEvent":
            let params = (data as? [String: Any])?["params"] as? [String: Any]
            guard let eventName = string(data, "name") else {
                reply(nil, "firebase.analytics.logEvent needs a name"); return
            }
            Analytics.logEvent(eventName, parameters: params)
            reply(nil, nil)
        case "firebase.analytics.setUserId":
            let userId = (data as? [String: Any])?["userId"] as? String
            Analytics.setUserID(userId)
            reply(nil, nil)
        case "firebase.analytics.setUserProperty":
            parsed(reply) {
                let (propertyName, value) = try HandlerArguments.userProperty(data)
                Analytics.setUserProperty(value, forName: propertyName)
                reply(nil, nil)
            }
        case "firebase.analytics.logScreenView":
            parsed(reply) {
                Analytics.logEvent(
                    AnalyticsEventScreenView, parameters: try HandlerArguments.screenView(data))
                reply(["logged": true], nil)
            }
        case "firebase.analytics.setDebugViewEnabled":
            reply(
                nil,
                "firebase.analytics.setDebugViewEnabled: an app cannot switch DebugView; "
                    + "launch it with -FIRDebugEnabled or -FIRDebugDisabled")
        case "firebase.analytics.setConsent":
            setConsent(data, reply)
        case "firebase.perf.startTrace":
            #if os(iOS)
                guard let traceName = string(data, "name") else {
                    reply(nil, "firebase.perf.startTrace needs a name"); return
                }
                guard (1...100).contains(traceName.count),
                    !traceName.hasPrefix("_"), !traceName.hasSuffix("_"),
                    traceName == traceName.trimmingCharacters(in: .whitespaces)
                else {
                    reply(nil, "firebase.perf.startTrace: invalid trace name \(traceName)"); return
                }
                guard let trace = Performance.startTrace(name: traceName) else {
                    reply(nil, "Firebase Performance could not start trace \(traceName)"); return
                }
                let id = UUID().uuidString
                traces[id] = trace
                reply(["id": id], nil)
            #else
                reply(nil, "Firebase Performance is iOS-only")
            #endif
        case "firebase.perf.stopTrace":
            #if os(iOS)
                let id = string(data, "id") ?? ""
                guard let trace = traces.removeValue(forKey: id) else {
                    reply(nil, "unknown trace id \(id)"); return
                }
                trace.stop()
                reply(nil, nil)
            #else
                reply(nil, "Firebase Performance is iOS-only")
            #endif
        case "firebase.perf.recordHttpMetric":
            #if os(iOS)
                recordHttpMetric(data, reply)
            #else
                reply(nil, "Firebase Performance is iOS-only")
            #endif
        case "firebase.firestore.getDoc",
             "firebase.firestore.setDoc",
             "firebase.firestore.addDoc",
             "firebase.firestore.deleteDoc",
             "firebase.firestore.runQuery":
            firestore(name, data, reply)
        case "firebase.remote-config.setDefaults",
             "firebase.remote-config.getDefaults",
             "firebase.remote-config.fetchAndActivate",
             "firebase.remote-config.get":
            remoteConfig(name, data, reply)
        case "firebase.crashlytics.log",
             "firebase.crashlytics.setUserId",
             "firebase.crashlytics.setCustomKey",
             "firebase.crashlytics.recordError",
             "firebase.crashlytics.sendUnsentReports",
             "firebase.crashlytics.didCrashDuringPreviousExecution":
            crashlytics(name, data, reply)
        case "firebase.installations.getId":
            Installations.installations().installationID { fid, error in
                if let fid {
                    reply(["id": fid], nil)
                } else {
                    reply(nil, "firebase/installations: getId failed: \(error?.localizedDescription ?? "no error given")")
                }
            }
        case "firebase.installations.getToken":
            Installations.installations().authToken { result, error in
                if let result {
                    reply(["token": result.authToken], nil)
                } else {
                    reply(nil, "firebase/installations: getToken failed: \(error?.localizedDescription ?? "no error given")")
                }
            }
        case "firebase.appCheck.getToken":
            appCheckGetToken(data, reply)
        case "firebase.functions.call":
            functionsCall(data, reply)
        default:
            reply(nil, "no handler for \(name)")
        }
    }

    private func permission(ask: Bool, _ reply: @escaping (Any?, String?) -> Void) {
        let center = UNUserNotificationCenter.current()
        let report: (UNNotificationSettings) -> Void = { settings in
            let permission: String
            switch settings.authorizationStatus {
            case .notDetermined: permission = "default"
            case .denied: permission = "denied"
            default: permission = "granted"
            }
            reply(["permission": permission], nil)
        }
        if ask {
            center.requestAuthorization(options: [.alert, .sound, .badge]) { _, error in
                if let error {
                    Task { @MainActor in self.log(error.localizedDescription) }
                    reply(["permission": "unavailable"], nil)
                } else {
                    center.getNotificationSettings { report($0) }
                }
            }
        } else {
            center.getNotificationSettings { report($0) }
        }
    }

    private func show(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        let args = data as? [String: Any] ?? [:]
        guard let id = args["id"] as? String,
            let title = args["title"] as? String,
            let body = args["body"] as? String
        else {
            reply(nil, "firebase.messaging.show needs id, title and body"); return
        }
        let silent = args["silent"] as? Bool ?? false
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        if !silent { content.sound = .default }
        let request = UNNotificationRequest(identifier: id, content: content, trigger: nil)
        UNUserNotificationCenter.current().add(request) { error in
            if let error {
                Task { @MainActor in self.log(error.localizedDescription) }
                reply(["shown": false], nil)
            } else {
                reply(["shown": true], nil)
            }
        }
    }

    private func close(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        guard let id = string(data, "id") else {
            reply(nil, "firebase.messaging.close needs an id"); return
        }
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: [id])
        center.removeDeliveredNotifications(withIdentifiers: [id])
        reply(nil, nil)
    }

    private func setBadge(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        let count = (data as? [String: Any])?["count"] as? Int ?? 0
        let center = UNUserNotificationCenter.current()
        if #available(iOS 16.0, macOS 13.0, *) {
            center.setBadgeCount(count) { error in
                reply(nil, error?.localizedDescription)
            }
        } else {
            #if os(iOS)
                UIApplication.shared.applicationIconBadgeNumber = count
            #endif
            reply(nil, nil)
        }
    }

    private func topic(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void, subscribe: Bool) {
        guard let name = string(data, "topic") else {
            reply(nil, "topic handlers need a topic"); return
        }
        let done: (Error?) -> Void = { error in
            if let error {
                reply(nil, "fcm topic \(name): \(error.localizedDescription)")
            } else {
                reply(["topic": name], nil)
            }
        }
        let messaging = Messaging.messaging()
        if subscribe {
            messaging.subscribe(toTopic: name, completion: done)
        } else {
            messaging.unsubscribe(fromTopic: name, completion: done)
        }
    }

    private func setConsent(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        parsed(reply) {
            let consent = try HandlerArguments.consent(data)
            Analytics.setConsent(consent)
            reply(["set": consent.count], nil)
        }
    }

    private func parsed(_ reply: (Any?, String?) -> Void, _ run: () throws -> Void) {
        do {
            try run()
        } catch {
            reply(nil, error.localizedDescription)
        }
    }

    #if os(iOS)
        private func recordHttpMetric(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
            guard HandlerArguments.canRecordHttpMetric(data) else {
                reply(["recorded": false], nil)
                return
            }
            parsed(reply) {
                let args = try HandlerArguments.httpMetric(data)
                let methods: [String: HTTPMethod] = [
                    "GET": .get, "POST": .post, "PUT": .put, "DELETE": .delete,
                    "HEAD": .head, "PATCH": .patch, "OPTIONS": .options, "TRACE": .trace,
                    "CONNECT": .connect,
                ]
                guard let method = methods[args.method] else {
                    throw HandlerError(message: "unknown http method \(args.method)")
                }
                guard let metric = HTTPMetric(url: args.url, httpMethod: method) else {
                    throw HandlerError(message: "Firebase Performance could not create the metric")
                }
                metric.responseCode = args.status
                if let sent = args.requestBytes { metric.requestPayloadSize = sent }
                if let received = args.responseBytes { metric.responsePayloadSize = received }
                let started = Date()
                metric.start()
                // why: the SDK takes no duration, it only times start to stop.
                DispatchQueue.main.asyncAfter(deadline: .now() + args.duration) {
                    guard args.matches(elapsed: Date().timeIntervalSince(started)) else {
                        reply(nil, "firebase.perf.recordHttpMetric: the app was too busy to time the metric")
                        return
                    }
                    metric.stop()
                    reply(["recorded": true], nil)
                }
            }
        }
    #endif

    private func firestore(_ name: String, _ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        let args = data as? [String: Any] ?? [:]
        let db = Firestore.firestore()
        switch name {
        case "firebase.firestore.getDoc":
            guard let path = string(data, "path") else {
                reply(nil, "firebase.firestore.getDoc needs a path"); return
            }
            db.document(path).getDocument { snapshot, error in
                if let error {
                    reply(nil, "firebase/firestore: getDoc \(path) failed: \(error.localizedDescription)")
                    return
                }
                reply([
                    "exists": snapshot?.exists ?? false,
                    "data": snapshot?.data() ?? NSNull(),
                ], nil)
            }
        case "firebase.firestore.setDoc":
            guard let path = string(data, "path"),
                let docData = args["data"] as? [String: Any]
            else {
                reply(nil, "firebase.firestore.setDoc needs a path and a data object"); return
            }
            let merge = args["merge"] as? Bool ?? false
            let done: (Error?) -> Void = { error in
                if let error {
                    reply(nil, "firebase/firestore: setDoc \(path) failed: \(error.localizedDescription)")
                } else {
                    reply([:], nil)
                }
            }
            merge
                ? db.document(path).setData(docData, merge: true, completion: done)
                : db.document(path).setData(docData, completion: done)
        case "firebase.firestore.addDoc":
            guard let collectionPath = string(data, "collectionPath"),
                let docData = args["data"] as? [String: Any]
            else {
                reply(nil, "firebase.firestore.addDoc needs a collectionPath and a data object"); return
            }
            let document = db.collection(collectionPath).document()
            document.setData(docData) { error in
                if let error {
                    reply(nil, "firebase/firestore: addDoc \(collectionPath) failed: \(error.localizedDescription)")
                } else {
                    reply(["id": document.documentID], nil)
                }
            }
        case "firebase.firestore.deleteDoc":
            guard let path = string(data, "path") else {
                reply(nil, "firebase.firestore.deleteDoc needs a path"); return
            }
            db.document(path).delete { error in
                if let error {
                    reply(nil, "firebase/firestore: deleteDoc \(path) failed: \(error.localizedDescription)")
                } else {
                    reply([:], nil)
                }
            }
        case "firebase.firestore.runQuery":
            guard let collectionPath = string(data, "collectionPath") else {
                reply(nil, "firebase.firestore.runQuery needs a collectionPath"); return
            }
            var query: Query = db.collection(collectionPath)
            if let cond = args["where"] as? [String: Any] {
                guard let field = cond["field"] as? String, let op = cond["op"] as? String else {
                    reply(nil, "firebase/firestore: runQuery where needs a field and an op"); return
                }
                let value = cond["value"] ?? NSNull()
                switch op {
                case "==": query = query.whereField(field, isEqualTo: value)
                case "!=": query = query.whereField(field, isNotEqualTo: value)
                case "<": query = query.whereField(field, isLessThan: value)
                case "<=": query = query.whereField(field, isLessThanOrEqualTo: value)
                case ">": query = query.whereField(field, isGreaterThan: value)
                case ">=": query = query.whereField(field, isGreaterThanOrEqualTo: value)
                case "array-contains": query = query.whereField(field, arrayContains: value)
                case "in", "not-in", "array-contains-any":
                    guard let values = value as? [Any] else {
                        reply(nil, "firebase/firestore: where op \(op) needs an array value"); return
                    }
                    switch op {
                    case "in": query = query.whereField(field, in: values)
                    case "not-in": query = query.whereField(field, notIn: values)
                    default: query = query.whereField(field, arrayContainsAny: values)
                    }
                default:
                    reply(nil, "firebase/firestore: unknown where op \(op)"); return
                }
            }
            if let order = args["orderBy"] as? [String: Any], let field = order["field"] as? String {
                query = order["direction"] as? String == "desc"
                    ? query.order(by: field, descending: true)
                    : query.order(by: field)
            }
            if let limit = args["limit"] as? NSNumber {
                query = query.limit(to: limit.intValue)
            }
            query.getDocuments { snapshot, error in
                if let error {
                    reply(nil, "firebase/firestore: runQuery \(collectionPath) failed: \(error.localizedDescription)")
                    return
                }
                let docs = snapshot?.documents.map { doc in
                    ["id": doc.documentID, "data": doc.data()]
                } ?? []
                reply(["docs": docs], nil)
            }
        default:
            reply(nil, "no handler for \(name)")
        }
    }

    private func remoteConfig(_ name: String, _ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        let config = RemoteConfig.remoteConfig()
        switch name {
        case "firebase.remote-config.setDefaults":
            guard let map = (data as? [String: Any])?["map"] as? [String: Any] else {
                reply(nil, "firebase.remote-config.setDefaults needs a map"); return
            }
            let nsDefaults = map.mapValues { ($0 as? NSObject) ?? NSString(string: "\($0)") }
            config.setDefaults(nsDefaults)
            reply([:], nil)
        case "firebase.remote-config.getDefaults":
            var map: [String: Any] = [:]
            for key in config.allKeys(from: .default) {
                map[key] = config.configValue(forKey: key, source: .default).jsonValue ?? NSNull()
            }
            reply(["map": map], nil)
        case "firebase.remote-config.fetchAndActivate":
            Self.fetchAndActivate(
                fetch: { done in
                    config.fetch { status, error in
                        done(error ?? (status == .success ? nil : HandlerError(message: "the fetch did not succeed")))
                    }
                },
                activate: { done in config.activate { changed, error in done(changed, error) } },
                lastFetchStatus: { config.lastFetchStatus },
                reply)
        case "firebase.remote-config.get":
            guard let key = string(data, "key") else {
                reply(nil, "firebase.remote-config.get needs a key"); return
            }
            let value = config.configValue(forKey: key)
            reply(["value": value.source == .static ? nil : value.stringValue], nil)
        default:
            reply(nil, "no handler for \(name)")
        }
    }

    nonisolated static func fetchAndActivate(
        fetch: (@escaping (Error?) -> Void) -> Void,
        activate: @escaping (@escaping (Bool, Error?) -> Void) -> Void,
        lastFetchStatus: @escaping () -> RemoteConfigFetchStatus,
        _ reply: @escaping (Any?, String?) -> Void
    ) {
        let failed = { (error: Error) in
            reply(nil, "firebase/remote-config: fetchAndActivate failed: \(error.localizedDescription)")
        }
        fetch { error in
            if let error { return failed(error) }
            activate { changed, error in
                if let error { return failed(error) }
                reply([
                    "activated": changed,
                    "lastFetchStatus": fetchStatusName(lastFetchStatus()),
                ], nil)
            }
        }
    }

    nonisolated static func fetchStatusName(_ status: RemoteConfigFetchStatus) -> String {
        switch status {
        case .success: return "success"
        case .failure: return "failure"
        case .throttled: return "throttled"
        case .noFetchYet: return "no_fetch_yet"
        @unknown default: return "unknown"
        }
    }

    private func crashlytics(_ name: String, _ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        let args = data as? [String: Any] ?? [:]
        let crashlytics = Crashlytics.crashlytics()
        switch name {
        case "firebase.crashlytics.log":
            guard let message = args["message"] as? String else {
                reply(nil, "firebase.crashlytics.log needs a message"); return
            }
            crashlytics.log(message)
            reply([:], nil)
        case "firebase.crashlytics.setUserId":
            crashlytics.setUserID(args["id"] as? String)
            reply([:], nil)
        case "firebase.crashlytics.setCustomKey":
            guard let key = args["key"] as? String else {
                reply(nil, "firebase.crashlytics.setCustomKey needs a key"); return
            }
            crashlytics.setCustomValue(args["value"], forKey: key)
            reply([:], nil)
        case "firebase.crashlytics.recordError":
            guard let message = args["message"] as? String else {
                reply(nil, "firebase.crashlytics.recordError needs a message"); return
            }
            let code = (args["code"] as? NSNumber)?.intValue ?? 0
            if let stack = args["stack"] as? String {
                crashlytics.log(stack)
            }
            crashlytics.record(error: NSError(
                domain: "dev.nsh.firebase.crashlytics", code: code,
                userInfo: [NSLocalizedDescriptionKey: message]))
            reply([:], nil)
        case "firebase.crashlytics.sendUnsentReports":
            crashlytics.sendUnsentReports()
            reply([:], nil)
        case "firebase.crashlytics.didCrashDuringPreviousExecution":
            reply(["crashed": crashlytics.didCrashDuringPreviousExecution()], nil)
        default:
            reply(nil, "no handler for \(name)")
        }
    }

    private func appCheckGetToken(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        let debug = (data as? [String: Any])?["debug"] as? Bool == true
        if debug, appCheck?.provider == nil {
            reply(
                nil,
                "firebase/app-check: the debug provider must be installed before Firebase is configured; "
                    + "call configure(from:) instead of FirebaseApp.configure")
            return
        }
        appCheck?.provider?.useDebug(debug)
        AppCheck.appCheck().token(forcingRefresh: false) { token, error in
            if let token {
                reply(["token": token.token], nil)
            } else {
                reply(nil, "firebase/app-check: getToken failed: \(error?.localizedDescription ?? "no error given")")
            }
        }
    }

    private func functionsCall(_ data: Any?, _ reply: @escaping (Any?, String?) -> Void) {
        guard let name = string(data, "name") else {
            reply(nil, "firebase.functions.call needs a name"); return
        }
        let payload = (data as? [String: Any])?["data"]
        Functions.functions().httpsCallable(name).call(payload) { result, error in
            if let error {
                reply(nil, "firebase/functions: call \(name) failed: \(error.localizedDescription)")
                return
            }
            reply(["result": result?.data ?? NSNull()], nil)
        }
    }

    private func messageDict(_ userInfo: [AnyHashable: Any]) -> [String: Any] {
        var message: [String: Any] = [:]
        var data: [String: Any] = [:]
        for (key, value) in userInfo {
            let name = key as? String ?? String(describing: key)
            switch name {
            case "gcm.message_id", "google.message_id", "message_id":
                message["messageId"] = value
            case "message_type":
                message["messageType"] = value
            case "collapse_key":
                message["collapseKey"] = value
            case "from", "google.c.sender.id":
                message["from"] = value
            case "to", "google.to":
                message["to"] = value
            case "google.c.a.ts":
                if let seconds = sentTimeSeconds(value) {
                    message["sentTime"] = NSNumber(value: seconds * 1000)
                }
            default:
                if name != "aps" && !name.hasPrefix("gcm.") && !name.hasPrefix("google.") {
                    data[name] = value
                }
            }
        }
        message["data"] = data
        var notification: [String: Any] = [:]
        if let aps = userInfo["aps"] as? [String: Any] {
            if let alert = aps["alert"] as? String {
                notification["title"] = alert
            } else if let alert = aps["alert"] as? [String: Any] {
                if let title = alert["title"] { notification["title"] = title }
                if let body = alert["body"] { notification["body"] = body }
            }
        }
        if !notification.isEmpty { message["notification"] = notification }
        return message
    }

    private func sentTimeSeconds(_ value: Any) -> Int64? {
        let text: String?
        switch value {
        case let string as String: text = string
        case let number as NSNumber: text = number.stringValue
        default: text = nil
        }
        guard let text, !text.isEmpty,
            text.unicodeScalars.allSatisfy({ (48...57).contains($0.value) })
        else { return nil }
        let seconds = Int64(text) ?? 0
        return (seconds > 0 && seconds <= Int64.max / 1000) ? seconds : nil
    }

    private func emitMessage(_ userInfo: [AnyHashable: Any]) {
        sendEvent?("firebase.messaging.message", messageDict(userInfo))
        log("message received")
    }

    private func emitPress(_ identifier: String) {
        sendEvent?("firebase.messaging.press", ["id": identifier])
        log("press \(identifier)")
    }

    nonisolated private func forwardWillPresent(
        _ center: UNUserNotificationCenter, _ notification: UNNotification,
        _ completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) -> Bool {
        guard
            let previous = previousCenterDelegate,
            previous.responds(
                to: #selector(
                    UNUserNotificationCenterDelegate.userNotificationCenter(
                        _:willPresent:withCompletionHandler:)))
        else { return false }
        previous.userNotificationCenter?(
            center, willPresent: notification, withCompletionHandler: completionHandler)
        return true
    }

    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        let userInfo = notification.request.content.userInfo
        let contentAvailable = (userInfo["aps"] as? [String: Any])?["content-available"]
        if userInfo["gcm.message_id"] != nil, (contentAvailable as? NSNumber)?.boolValue != true {
            let messageId = userInfo["gcm.message_id"] as? String
            var repeated = false
            if #available(iOS 18.0, *) {
                if #unavailable(iOS 18.1) {
                    if messageId == lastWillPresentMessageId {
                        repeated = true
                    } else {
                        lastWillPresentMessageId = messageId
                    }
                }
            }
            if !repeated {
                Task { @MainActor in self.emitMessage(userInfo) }
            }
        }
        if forwardWillPresent(center, notification, completionHandler) { return }
        completionHandler([.badge, .sound, .list, .banner])
    }

    nonisolated public func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        let identifier = response.notification.request.identifier
        Task { @MainActor in self.emitPress(identifier) }
        if
            let previous = previousCenterDelegate,
            previous.responds(
                to: #selector(
                    UNUserNotificationCenterDelegate.userNotificationCenter(
                        _:didReceive:withCompletionHandler:)))
        {
            previous.userNotificationCenter?(
                center, didReceive: response, withCompletionHandler: completionHandler)
        } else {
            completionHandler()
        }
    }

    nonisolated public func messaging(
        _ messaging: Messaging, didReceiveRegistrationToken fcmToken: String?
    ) {
        let token = fcmToken ?? ""
        Task { @MainActor in
            self.sendEvent?("firebase.messaging.tokenRefreshed", ["token": token])
            self.log("token refreshed")
        }
        previousMessagingDelegate?.messaging?(messaging, didReceiveRegistrationToken: fcmToken)
    }

    private func log(_ line: String) {
        onActivity?(line)
    }

    private func string(_ data: Any?, _ key: String) -> String? {
        (data as? [String: Any])?[key] as? String
    }
}
