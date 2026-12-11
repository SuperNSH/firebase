import FirebaseAnalytics
import FirebaseRemoteConfig
import XCTest

@testable import NshFirebase
@testable import NshFirebaseBridge
@testable import NshFirebaseRemoteConfig

@MainActor
final class DispatchTests: XCTestCase {
    private func dispatch(_ name: String, _ data: Any? = nil) -> (value: Any?, error: String?)? {
        var answers: [(value: Any?, error: String?)] = []
        NshFirebase.shared.dispatch(name: name, data: data) { answers.append(($0, $1)) }
        XCTAssertEqual(answers.count, 1, name)
        return answers.first
    }

    private func dispatchConfigured(
        _ name: String, _ data: [String: Any], replacing selector: String, with block: Any
    ) throws {
        let method = try XCTUnwrap(
            class_getClassMethod(Analytics.self, NSSelectorFromString(selector)), selector)
        let original = method_setImplementation(
            method, imp_implementationWithBlock(block))
        let wasConfigured = NshFirebase.shared.isConfigured
        NshFirebase.shared.isConfigured = { true }
        defer {
            method_setImplementation(method, original)
            NshFirebase.shared.isConfigured = wasConfigured
        }
        XCTAssertNil(dispatch(name, data)?.error)
    }

    func testConsentWordsReachTheAnalyticsSdk() throws {
        var sent: [String: String]?
        let record: @convention(block) (AnyObject, NSDictionary) -> Void = { _, consent in
            sent = consent as? [String: String]
        }
        try dispatchConfigured(
            "firebase.analytics.setConsent",
            ["analyticsStorage": "denied", "adStorage": "granted", "adUserData": NSNull()],
            replacing: "setConsent:", with: record)
        XCTAssertEqual(
            sent,
            [
                ConsentType.analyticsStorage.rawValue: ConsentStatus.denied.rawValue,
                ConsentType.adStorage.rawValue: ConsentStatus.granted.rawValue,
            ])
    }

    func testAUserPropertyReachesTheAnalyticsSdk() throws {
        var sent: [String?] = []
        let record: @convention(block) (AnyObject, NSString?, NSString) -> Void = { _, value, name in
            sent = [name as String, value as String?]
        }
        try dispatchConfigured(
            "firebase.analytics.setUserProperty", ["key": "tier", "value": "gold"],
            replacing: "setUserPropertyString:forName:", with: record)
        XCTAssertEqual(sent, ["tier", "gold"])
    }

    func testAScreenViewReachesTheAnalyticsSdk() throws {
        var event: String?
        var params: [String: String]?
        let record: @convention(block) (AnyObject, NSString, NSDictionary?) -> Void = { _, name, values in
            event = name as String
            params = values as? [String: String]
        }
        try dispatchConfigured(
            "firebase.analytics.logScreenView",
            ["screenName": "Inventory", "screenClass": "InventoryScreen"],
            replacing: "logEventWithName:parameters:", with: record)
        XCTAssertEqual(event, "screen_view")
        XCTAssertEqual(params, ["screen_name": "Inventory", "screen_class": "InventoryScreen"])
    }

    func testRemoteConfigRejectsWhenFirebaseIsNotConfigured() {
        XCTAssertTrue(
            dispatch("firebase.remote-config.get", ["key": "a"])?.error?.contains("not configured") == true)
    }

    func testFirestoreRejectsWhenFirebaseIsNotConfigured() {
        XCTAssertTrue(
            dispatch("firebase.firestore.getDoc", ["path": "a/b"])?.error?.contains("not configured") == true)
    }

    func testCrashlyticsRejectsWhenFirebaseIsNotConfigured() {
        XCTAssertTrue(
            dispatch("firebase.crashlytics.log", ["message": "a"])?.error?.contains("not configured") == true)
    }

    func testAppCheckRejectsWhenFirebaseIsNotConfigured() {
        XCTAssertTrue(
            dispatch("firebase.appCheck.getToken", ["debug": true])?.error?.contains("not configured") == true)
    }

    func testEveryHandlerThatNeedsFirebaseRejectsWhenItIsNotConfigured() {
        let local: Set<String> = [
            "firebase.messaging.permission", "firebase.messaging.requestPermission",
            "firebase.messaging.show", "firebase.messaging.close", "firebase.messaging.setBadge",
            "firebase.core.capabilities", "firebase.core.configure",
        ]
        for name in NshFirebase.handlerNames where !local.contains(name) {
            XCTAssertTrue(dispatch(name)?.error?.contains("not configured") == true, name)
        }
    }

    func testSettingDebugViewHasAnAnswer() {
        XCTAssertTrue(NshFirebase.handlerNames.contains("firebase.analytics.setDebugViewEnabled"))
        XCTAssertNotNil(dispatch("firebase.analytics.setDebugViewEnabled", ["enabled": true])?.error)
    }

    func testAnHttpMetricThatCannotBeRecordedSaysSo() {
        let wasConfigured = NshFirebase.shared.isConfigured
        NshFirebase.shared.isConfigured = { true }
        defer { NshFirebase.shared.isConfigured = wasConfigured }
        let event: [String: Any] = [
            "url": "https://demo-nsh.firebaseio.com/.json", "method": "GET",
            "status": 200, "durationMs": 120,
        ]
        for missing in ["durationMs", "status"] {
            let answer = dispatch(
                "firebase.perf.recordHttpMetric", event.merging([missing: NSNull()]) { $1 })
            XCTAssertNil(answer?.error, missing)
            XCTAssertEqual(answer?.value as? [String: Bool], ["recorded": false], missing)
        }
    }

    func testFetchStatusesUseTheContractsSpelling() {
        XCTAssertEqual(RemoteConfigCalls.fetchStatusName(.noFetchYet), "no_fetch_yet")
        XCTAssertEqual(RemoteConfigCalls.fetchStatusName(.success), "success")
        XCTAssertEqual(RemoteConfigCalls.fetchStatusName(.failure), "failure")
        XCTAssertEqual(RemoteConfigCalls.fetchStatusName(.throttled), "throttled")
    }

    func testActivatedSaysWhetherTheConfigChanged() {
        for changed in [true, false] {
            var answer: Result<Bool, BridgeError>?
            RemoteConfigCalls.fetchAndActivate(
                fetch: { $0(.success, nil) }, activate: { $0(changed, nil) }
            ) { answer = $0 }
            XCTAssertEqual(try? answer?.get(), changed)
        }
    }

    func testAFailedFetchRejectsWithoutActivating() {
        for (status, error) in [
            (RemoteConfigFetchStatus.failure, CocoaError(.fileNoSuchFile) as Error?), (.throttled, nil),
            (.failure, nil),
        ] {
            var failure: BridgeError?
            RemoteConfigCalls.fetchAndActivate(
                fetch: { $0(status, error) },
                activate: { _ in XCTFail("a failed fetch must not activate") }
            ) { if case .failure(let error) = $0 { failure = error } }
            XCTAssertNotNil(failure)
        }
    }
}
