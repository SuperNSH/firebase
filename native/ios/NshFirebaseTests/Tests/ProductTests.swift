import FirebaseAppCheck
import FirebaseCore
import FirebaseCrashlytics
import FirebaseRemoteConfig
import XCTest

@testable import NshFirebase
@testable import NshFirebaseAnalytics
@testable import NshFirebaseAppCheck
@testable import NshFirebaseBridge
@testable import NshFirebaseCrashlytics
@testable import NshFirebaseRemoteConfig

@MainActor
final class ProductTests: XCTestCase {
    private let options: [String: Any] = [
        "apiKey": "AIzaSyFAKE-nsh-firebase-demo-0000000000", "appId": "1:123456789012:ios:abc123def456",
        "projectId": "demo-nsh",
    ]

    override func setUp() async throws {
        _ = NshFirebase.shared
        Bridge.isConfigured = { true }
        AppCheckFactory.shared.attestation = nil
        _ = try call("firebase.core.configure", ["app": "second", "options": options])
    }

    override func tearDown() async throws {
        Bridge.isConfigured = { FirebaseApp.app() != nil }
        Bridge.clientSpeaksProtocol2 = false
        AppCheckFactory.shared.attestation = NshFirebase.shared.appCheckProviderFactory
    }

    private func call(_ name: String, _ args: [String: Any] = [:]) throws -> [String: Any] {
        var result: Result<String, BridgeError>?
        let answered = expectation(description: name)
        let json = try JSONSerialization.data(withJSONObject: args)
        Bridge.call(name, json) {
            result = $0
            answered.fulfill()
        }
        wait(for: [answered], timeout: 10)
        let text = try XCTUnwrap(result).get()
        return try XCTUnwrap(JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String: Any])
    }

    private func code(_ name: String, _ args: [String: Any] = [:]) -> String? {
        do {
            _ = try call(name, args)
            return nil
        } catch {
            return (error as? BridgeError)?.code
        }
    }

    func testASecondAppIsConfiguredOnceAndNeverChanged() {
        XCTAssertNil(code("firebase.core.configure", ["app": "second", "options": options]))
        XCTAssertEqual(
            code("firebase.core.configure", [
                "app": "second", "options": options.merging(["projectId": "demo-other"]) { $1 },
            ]), "core/config-mismatch")
        XCTAssertEqual(
            code("firebase.core.configure", ["app": "not a name", "options": options]),
            "core/invalid-argument")
        XCTAssertEqual(code("firebase.remote-config.info", ["app": "nowhere"]), "core/not-configured")
    }

    func testAutomaticDataCollectionIsSetPerApp() throws {
        _ = try call("firebase.core.setAutomaticDataCollectionEnabled", ["app": "second", "enabled": false])
        XCTAssertEqual(FirebaseApp.app(name: "second")?.isDataCollectionDefaultEnabled, false)
        _ = try call("firebase.core.setAutomaticDataCollectionEnabled", ["app": "second", "enabled": true])
        XCTAssertEqual(FirebaseApp.app(name: "second")?.isDataCollectionDefaultEnabled, true)
    }

    func testRemoteConfigDefaultsReadBack() throws {
        let map: [String: Any] = ["greeting": "hello", "on": true, "retries": 3]
        _ = try call("firebase.remote-config.setDefaults", ["app": "second", "map": map])
        let all = try call("firebase.remote-config.getAll", ["app": "second"])
        XCTAssertEqual(
            all["values"] as? [String: [String: String]],
            [
                "greeting": ["value": "hello", "source": "default"],
                "on": ["value": "true", "source": "default"],
                "retries": ["value": "3", "source": "default"],
            ])
        let missing = try call("firebase.remote-config.get", ["app": "second", "key": "nothing"])
        XCTAssertEqual(missing as? [String: String], ["source": "static"])
        let legacy = try call("firebase.remote-config.getDefaults", ["app": "second"])
        XCTAssertEqual(legacy["map"] as? NSDictionary, map as NSDictionary)
        Bridge.clientSpeaksProtocol2 = true
        let bare = try call("firebase.remote-config.getDefaults", ["app": "second"])
        XCTAssertEqual(bare as NSDictionary, map as NSDictionary)
    }

    func testRemoteConfigSettingsReachTheSdk() throws {
        _ = try call("firebase.remote-config.configure", ["app": "second", "minimumFetchIntervalMs": 5000])
        _ = try call("firebase.remote-config.configure", ["app": "second", "fetchTimeoutMs": 7000])
        let app = try XCTUnwrap(FirebaseApp.app(name: "second"))
        let settings = RemoteConfig.remoteConfig(app: app).configSettings
        XCTAssertEqual(settings.minimumFetchInterval, 5)
        XCTAssertEqual(settings.fetchTimeout, 7)
        let info = try call("firebase.remote-config.info", ["app": "second"])
        XCTAssertEqual(info as? [String: String], ["lastFetchStatus": "no_fetch_yet"])
    }

    func testMissingDefaultsResourceIsAnError() {
        XCTAssertEqual(
            code("firebase.remote-config.setDefaultsFromResource", ["app": "second", "name": "nothing"]),
            "remote-config/fetch-failed")
    }

    func testRemoteConfigErrorsHaveTheContractsCodes() {
        func code(_ domain: String, _ code: Int, _ info: [String: Any] = [:]) -> String {
            RemoteConfigCalls.failure(NSError(domain: domain, code: code, userInfo: info)).code
        }
        XCTAssertEqual(
            code(RemoteConfigErrorDomain, RemoteConfigError.throttled.rawValue), "remote-config/throttled")
        XCTAssertEqual(
            code(
                RemoteConfigErrorDomain, RemoteConfigError.internalError.rawValue,
                [NSUnderlyingErrorKey: NSError(domain: NSURLErrorDomain, code: NSURLErrorTimedOut)]),
            "remote-config/fetch-timeout")
        XCTAssertEqual(
            code(
                RemoteConfigErrorDomain, RemoteConfigError.internalError.rawValue,
                [NSLocalizedDescriptionKey: "Internal Error. Status code: 403"]),
            "remote-config/forbidden")
        XCTAssertEqual(
            code(RemoteConfigErrorDomain, RemoteConfigError.unknown.rawValue), "remote-config/fetch-failed")
        let update = { (code: RemoteConfigUpdateError.Code) in
            RemoteConfigCalls.updateFailure(
                NSError(domain: RemoteConfigUpdateErrorDomain, code: code.rawValue)
            ).code
        }
        XCTAssertEqual(update(.notFetched), "remote-config/not-fetched")
        XCTAssertEqual(update(.messageInvalid), "remote-config/message-invalid")
        XCTAssertEqual(update(.streamError), "remote-config/stream-error")
    }

    func testACustomSignalIsAStringANumberOrNothing() throws {
        let signals = try RemoteConfigCalls.customSignals(
            .object(["a": .string("x"), "b": .int(1), "c": .double(1.5), "d": .null]))
        XCTAssertEqual(Set(signals.keys), ["a", "b", "c", "d"])
        XCTAssertThrowsError(try RemoteConfigCalls.customSignals(.object(["a": .array([])])))
        XCTAssertThrowsError(try RemoteConfigCalls.customSignals(.string("a")))
    }

    func testTheAppCheckFactoryIsInstalledBeforeFirebaseIsConfigured() throws {
        let app = try XCTUnwrap(FirebaseApp.app(name: "second"))
        XCTAssertNotNil(AppCheck.appCheck(app: app))
        XCTAssertNotNil(AppCheckFactory.shared.provider(for: app))
    }

    func testAppCheckChoosesItsProviderAfterFirebaseIsConfigured() throws {
        _ = try call(
            "firebase.core.configure",
            ["app": "check", "options": options.merging(["appId": "1:123456789012:ios:abc123def457"]) { $1 }])
        XCTAssertEqual(code("firebase.appCheck.getToken", ["app": "check"]), "app-check/provider-not-ready")
        for (provider, expected) in [
            ("playIntegrity", "app-check/attestation-unsupported"),
            ("appAttest", "app-check/attestation-unsupported"),
            ("recaptchaEnterprise", "core/invalid-argument"),
            ("nothing", "core/invalid-argument"),
        ] {
            XCTAssertEqual(
                code("firebase.appCheck.activate", ["app": "check", "provider": provider, "autoRefresh": false]),
                expected, provider)
        }
        XCTAssertEqual(
            code("firebase.appCheck.activate", [
                "app": "check", "provider": "recaptcha", "siteKey": "fake", "autoRefresh": false,
            ]), "app-check/attestation-unsupported")
        XCTAssertNil(
            code("firebase.appCheck.activate", ["app": "check", "provider": "debug", "autoRefresh": true]))
        let app = try XCTUnwrap(FirebaseApp.app(name: "check"))
        XCTAssertEqual(AppCheck.appCheck(app: app)?.isTokenAutoRefreshEnabled, true)
        XCTAssertEqual(AppCheckFactory.shared.provider(for: app)?.isReady, true)
        _ = try call("firebase.appCheck.setAutoRefresh", ["app": "check", "enabled": false])
        XCTAssertEqual(AppCheck.appCheck(app: app)?.isTokenAutoRefreshEnabled, false)
    }

    func testAppCheckErrorsHaveTheContractsCodes() {
        func code(_ code: Int, _ info: [String: Any] = [:]) -> String {
            AppCheckCalls.failure(NSError(domain: AppCheckErrorDomain, code: code, userInfo: info)).code
        }
        XCTAssertEqual(code(AppCheckErrorCode.unsupported.rawValue), "app-check/attestation-unsupported")
        XCTAssertEqual(
            code(0, [NSLocalizedFailureReasonErrorKey: "Too many attempts."]), "app-check/throttled")
        XCTAssertEqual(code(1), "app-check/token-error")
        XCTAssertEqual(
            code(0, [NSUnderlyingErrorKey: BridgeError("app-check/provider-not-ready", "none")]),
            "app-check/provider-not-ready")
    }

    func testAStackBecomesFrames() {
        let frames = CrashReport.frames(
            inStack: "Error: no\n    at load (app/main.tsx:12:7)\n    at app/b.ts:3:1\nsave@app/c.ts:9:2\nnoise")
        XCTAssertEqual(frames.map(\.method), ["load", "<anonymous>", "save"])
        XCTAssertEqual(frames.map(\.file), ["app/main.tsx", "app/b.ts", "app/c.ts"])
        XCTAssertEqual(frames.map(\.line), [12, 3, 9])
    }

    func testACrashReportKeepsWhatTheAppSaid() {
        let report = CrashReport(CrashlyticsRecordErrorArgs(
            message: "broke", code: .int(41), name: "LoadError",
            frames: [WireStackFrame(file: "a.ts", line: 1, method: "f")], fatal: true, reason: "loading",
            information: ["one"]))
        XCTAssertEqual(report.model.stackTrace.count, 1)
        XCTAssertEqual(report.reason, "broke. Error thrown loading.")
        XCTAssertTrue(report.fatal)
        XCTAssertEqual(report.information, ["one"])
        XCTAssertEqual(report.error.domain, "LoadError")
        XCTAssertEqual(report.error.code, 41)
    }

    func testTheSdkStillRecordsFatalErrorsOnDemand() {
        XCTAssertTrue(
            Crashlytics.instancesRespond(to: NSSelectorFromString("recordOnDemandExceptionModel:")))
        let model = ExceptionModel(name: "a", reason: "b")
        for name in ["setIsFatal:", "setOnDemand:"] {
            XCTAssertTrue(model.responds(to: NSSelectorFromString(name)), name)
        }
    }

    func testAnalyticsParametersTakeTheTypesTheSdkTakes() {
        let cleaned = AnalyticsArguments.parameters([
            "quantity": 2.7, "none": NSNull(), "success": "yes", "extend_session": 1,
            "items": [["index": "3", "item_name": "a"]],
        ])
        XCTAssertNil(cleaned["none"])
        XCTAssertEqual(cleaned["quantity"] as? Int, 2)
        XCTAssertEqual(cleaned["success"] as? Int, 1)
        XCTAssertEqual(cleaned["extend_session"] as? Bool, true)
        let item = (cleaned["items"] as? [[String: Any]])?.first
        XCTAssertEqual(item?["index"] as? Int, 3)
        XCTAssertEqual(item?["item_name"] as? String, "a")
    }

    func testAHashIsTheBytesOfItsHex() throws {
        let hash = try AnalyticsArguments.sha256(String(repeating: "0f", count: 32))
        XCTAssertEqual(hash, Data(repeating: 15, count: 32))
        XCTAssertThrowsError(try AnalyticsArguments.sha256("0f"))
    }
}
