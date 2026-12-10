import XCTest

@testable import NshFirebase

@MainActor
final class DispatchTests: XCTestCase {
    private func dispatch(_ name: String, _ data: Any? = nil) -> (value: Any?, error: String?)? {
        var answers: [(value: Any?, error: String?)] = []
        NshFirebase.shared.dispatch(name: name, data: data) { answers.append(($0, $1)) }
        XCTAssertEqual(answers.count, 1, name)
        return answers.first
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
        ]
        for name in NshFirebase.handlerNames where !local.contains(name) {
            XCTAssertTrue(dispatch(name)?.error?.contains("not configured") == true, name)
        }
    }

    func testSettingDebugViewHasAnAnswer() {
        XCTAssertTrue(NshFirebase.handlerNames.contains("firebase.analytics.setDebugViewEnabled"))
        XCTAssertNotNil(dispatch("firebase.analytics.setDebugViewEnabled", ["enabled": true])?.error)
    }

    func testTheAppCheckFactoryIsInstalledBeforeFirebaseIsConfigured() {
        var order: [String] = []
        NshFirebase.shared.start(
            installAppCheck: { _ in order.append("factory") },
            configure: { order.append("configure") })
        XCTAssertEqual(order, ["factory", "configure"])
    }

    func testFetchStatusesUseTheContractsSpelling() {
        XCTAssertEqual(NshFirebase.fetchStatusName(.noFetchYet), "no_fetch_yet")
        XCTAssertEqual(NshFirebase.fetchStatusName(.success), "success")
        XCTAssertEqual(NshFirebase.fetchStatusName(.failure), "failure")
        XCTAssertEqual(NshFirebase.fetchStatusName(.throttled), "throttled")
    }

    func testActivatedSaysWhetherTheConfigChanged() {
        for changed in [true, false] {
            var answer: [String: Any]?
            NshFirebase.fetchAndActivate(
                fetch: { $0(nil) }, activate: { $0(changed, nil) }, lastFetchStatus: { .success }
            ) { value, _ in answer = value as? [String: Any] }
            XCTAssertEqual(answer?["activated"] as? Bool, changed)
            XCTAssertEqual(answer?["lastFetchStatus"] as? String, "success")
        }
    }

    func testAFailedFetchRejectsWithoutActivating() {
        var failure: String?
        NshFirebase.fetchAndActivate(
            fetch: { $0(CocoaError(.fileNoSuchFile)) },
            activate: { _ in XCTFail("a failed fetch must not activate") },
            lastFetchStatus: { .failure }
        ) { _, error in failure = error }
        XCTAssertNotNil(failure)
    }
}
