import XCTest

@testable import NshFirebase
@testable import NshFirebaseBridge

@MainActor
final class HostTests: XCTestCase {
    override func setUp() async throws {
        NshFirebase.shared.sendEvent = { _, _ in }
        NshFirebase.shared.sendEvent = nil
    }

    override func tearDown() async throws {
        NshFirebase.shared.sendEvent = nil
        Bridge.clientSpeaksProtocol2 = false
    }

    private func answer(_ name: String, _ data: Any? = nil) -> (value: Any?, error: String?) {
        var answers: [(value: Any?, error: String?)] = []
        let answered = expectation(description: name)
        NshFirebase.shared.dispatch(name: name, data: data) {
            answers.append(($0, $1))
            if answers.count == 1 { answered.fulfill() }
        }
        wait(for: [answered], timeout: 5)
        return answers.first ?? (nil, nil)
    }

    private func code(_ error: String?) throws -> String? {
        let error = try XCTUnwrap(error)
        XCTAssertTrue(error.hasPrefix("nshfb2:"), error)
        let json = Data(error.dropFirst("nshfb2:".count).utf8)
        return (try JSONSerialization.jsonObject(with: json) as? [String: Any])?["code"] as? String
    }

    func testEveryCallOfTheLinkedProductsHasAHandler() {
        let prefixes = [
            "core", "messaging", "analytics", "crashlytics", "perf", "remote-config", "installations", "appCheck",
        ].map { "firebase.\($0)." }
        let names = Set(NshFirebase.handlerNames)
        XCTAssertEqual(names.count, NshFirebase.handlerNames.count)
        for call in WireCall.allCases where prefixes.contains(where: call.rawValue.hasPrefix) {
            XCTAssertTrue(names.contains(call.rawValue), call.rawValue)
        }
    }

    func testCapabilitiesListEveryLinkedProduct() throws {
        let reply = try XCTUnwrap(answer("firebase.core.capabilities").value as? [String: Any])
        XCTAssertEqual(
            reply["products"] as? [String],
            ["analytics", "appCheck", "crashlytics", "installations", "messaging", "perf", "remote-config"])
        XCTAssertEqual(reply["protocol"] as? Int, wireProtocol)
        XCTAssertEqual(reply["platform"] as? String, "ios")
        XCTAssertEqual(reply["configured"] as? Bool, false)
    }

    func testAFailureCarriesItsCode() throws {
        XCTAssertEqual(
            try code(answer("firebase.remote-config.get", ["key": "a"]).error), "core/not-configured")
        XCTAssertEqual(try code(answer("firebase.nothing.here").error), "core/unavailable")
    }

    func testAnApiKeyTheSdkWouldCrashOnIsRefused() throws {
        let error = answer(
            "firebase.core.configure",
            ["options": ["apiKey": "short", "appId": "1:1:ios:1", "projectId": "demo-nsh"]]
        ).error
        XCTAssertEqual(try code(error), "core/invalid-argument")
        XCTAssertFalse(error?.contains("short") == true)
    }

    func testAnEventSentBeforeTheHostListensArrivesOnce() {
        NshFirebase.shared.onRemoteMessage([
            "gcm.message_id": "early-1", "aps": ["content-available": 1], "word": "kept",
        ])
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        var events: [(name: String, payload: [String: Any])] = []
        NshFirebase.shared.sendEvent = { events.append(($0, $1 as? [String: Any] ?? [:])) }
        NshFirebase.shared.sendEvent = { events.append(($0, $1 as? [String: Any] ?? [:])) }
        RunLoop.main.run(until: Date().addingTimeInterval(0.2))
        XCTAssertEqual(events.map(\.name), ["firebase.messaging.message"])
        XCTAssertEqual(events.first?.payload["messageId"] as? String, "early-1")
        XCTAssertEqual(events.first?.payload["data"] as? [String: String], ["word": "kept"])
        XCTAssertEqual(events.first?.payload["contentAvailable"] as? Bool, true)
        XCTAssertTrue(events.first?.payload["notification"] is NSNull)
    }

    func testAnExceptionFromTheSdkIsAnError() throws {
        let error = answer(
            "firebase.core.configure",
            [
                "app": "malformed",
                "options": [
                    "apiKey": "AIzaSyFAKE-nsh-firebase-demo-0000000000", "appId": "not-an-app-id",
                    "projectId": "demo-nsh",
                ],
            ]
        ).error
        XCTAssertEqual(try code(error), "core/host-error")
    }
}
