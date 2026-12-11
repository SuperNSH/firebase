import XCTest

@testable import NshFirebase

final class HandlerArgumentsTests: XCTestCase {
    func testConsentReadsTheWordsTheClientsSend() throws {
        let consent = try HandlerArguments.consent([
            "analyticsStorage": "denied", "adStorage": "granted",
            "adUserData": NSNull(), "adPersonalization": "denied",
        ] as [String: Any])
        XCTAssertEqual(
            consent,
            [.analyticsStorage: .denied, .adStorage: .granted, .adPersonalization: .denied])
    }

    func testConsentStillReadsBooleans() throws {
        let consent = try HandlerArguments.consent(["adUserData": false, "adStorage": true])
        XCTAssertEqual(consent, [.adUserData: .denied, .adStorage: .granted])
    }

    func testConsentRefusesAWordItDoesNotKnow() {
        XCTAssertThrowsError(try HandlerArguments.consent(["adStorage": "no", "adUserData": "denied"]))
    }

    func testConsentWithNothingToSetIsRefused() {
        XCTAssertThrowsError(try HandlerArguments.consent(nil))
        XCTAssertThrowsError(try HandlerArguments.consent(["adStorage": NSNull()]))
    }

    func testUserPropertyTakesItsNameFromEitherKey() throws {
        XCTAssertEqual(try HandlerArguments.userProperty(["key": "tier", "value": "gold"]).name, "tier")
        XCTAssertEqual(try HandlerArguments.userProperty(["name": "tier", "value": "gold"]).name, "tier")
        XCTAssertThrowsError(try HandlerArguments.userProperty(["value": "gold"]))
    }

    func testUserPropertyValuesBecomeText() throws {
        let json = #"{"name":"p","word":"gold","whole":5,"part":1.5,"yes":true,"one":1,"none":null}"#
        let values = try XCTUnwrap(
            JSONSerialization.jsonObject(with: Data(json.utf8)) as? [String: Any])
        func value(_ key: String) throws -> String? {
            try HandlerArguments.userProperty(["name": "p", "value": values[key] ?? NSNull()]).value
        }
        XCTAssertEqual(try value("word"), "gold")
        XCTAssertEqual(try value("whole"), "5")
        XCTAssertEqual(try value("part"), "1.5")
        XCTAssertEqual(try value("yes"), "true")
        XCTAssertEqual(try value("one"), "1")
        XCTAssertNil(try value("none"))
    }

    func testScreenViewReadsTheKeysTheClientsSend() throws {
        let params = try HandlerArguments.screenView([
            "screenName": "Inventory", "screenClass": "InventoryScreen",
        ])
        XCTAssertEqual(
            params as? [String: String],
            ["screen_name": "Inventory", "screen_class": "InventoryScreen"])
    }

    func testScreenViewStillReadsTheOldKeys() throws {
        let params = try HandlerArguments.screenView(["name": "mini", "class": "App"])
        XCTAssertEqual(params as? [String: String], ["screen_name": "mini", "screen_class": "App"])
    }

    func testScreenViewWithoutANameIsRefused() {
        XCTAssertThrowsError(try HandlerArguments.screenView(["screenClass": NSNull()]))
    }

    private let event: [String: Any] = [
        "url": "https://demo-nsh.firebaseio.com/.json", "method": "get", "status": 200,
        "durationMs": 120.5, "requestBytes": NSNull(), "responseBytes": 24,
    ]

    func testAnHttpMetricKeepsTheMeasuredDuration() throws {
        let metric = try HandlerArguments.httpMetric(event)
        XCTAssertEqual(metric.duration, 0.1205, accuracy: 0.000_001)
        XCTAssertEqual(metric.method, "GET")
        XCTAssertEqual(metric.status, 200)
        XCTAssertNil(metric.requestBytes)
        XCTAssertEqual(metric.responseBytes, 24)
    }

    func testAnHttpMetricThatCannotBeTimedIsRefused() {
        let bad: [(String, Any)] = [
            ("durationMs", NSNull()), ("durationMs", -1), ("durationMs", 300_001),
            ("status", NSNull()), ("url", ""), ("method", NSNull()),
        ]
        for (key, value) in bad {
            XCTAssertThrowsError(
                try HandlerArguments.httpMetric(event.merging([key: value]) { $1 }), key)
        }
    }

    func testAnHttpMetricIsDroppedWhenTheTimerWasLate() throws {
        let metric = try HandlerArguments.httpMetric(event)
        XCTAssertTrue(metric.matches(elapsed: 0.125))
        XCTAssertFalse(metric.matches(elapsed: 0.0))
        XCTAssertFalse(metric.matches(elapsed: 4))
    }
}
