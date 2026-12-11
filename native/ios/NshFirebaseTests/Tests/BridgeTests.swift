import XCTest

@testable import NshFirebaseBridge

@MainActor
final class BridgeTests: XCTestCase {
    override func tearDown() async throws {
        Bridge.setSink(nil)
        Bridge.isConfigured = { false }
        Bridge.clientSpeaksProtocol2 = false
    }

    func testAnAnswerCountsOnce() {
        var results: [String] = []
        var late: Answer<Empty>?
        var handlers = Handlers()
        handlers.on(.authOpenSession, needsApp: false) { (_: Empty, answer: Answer<Empty>) in
            answer()
            answer.fail(BridgeError("core/host-error", "late"))
            late = answer
        }
        Bridge.register(.session, handlers)
        Bridge.call("firebase.auth.openSession", Data("{}".utf8)) { result in
            switch result {
            case .success(let json): results.append(json)
            case .failure(let error): results.append(error.code)
            }
        }
        late?.callAsFunction()
        XCTAssertEqual(results, ["{}"])
        XCTAssertTrue(Bridge.features.contains("session"))
        XCTAssertFalse(Bridge.products.contains("session"))
    }

    func testACallFromTheNativeModuleGetsTheNewDefaults() {
        Bridge.setCallbacks({ _, _, _ in }, { _, _ in })
        XCTAssertFalse(Bridge.clientSpeaksProtocol2)
        Bridge.call(1, "firebase.nothing.here", "{}")
        XCTAssertTrue(Bridge.clientSpeaksProtocol2)
    }

    func testArgumentsThatDoNotDecodeNameTheFieldAndNotItsValue() {
        Bridge.isConfigured = { true }
        var failure: BridgeError?
        Bridge.call("firebase.core.setAutomaticDataCollectionEnabled", Data(#"{"enabled":"secret"}"#.utf8)) {
            if case .failure(let error) = $0 { failure = error }
        }
        XCTAssertEqual(failure?.code, "core/invalid-argument")
        XCTAssertTrue(failure?.message.contains("enabled") == true)
        XCTAssertFalse(failure?.json.contains("secret") == true)
    }

    func testAnSdkErrorIsItsDomainAndCode() {
        let error = NSError(
            domain: "dev.nsh.test", code: 7, userInfo: [NSLocalizedDescriptionKey: "private words"])
        let json = BridgeError("core/host-error", sdk: error).json
        XCTAssertTrue(json.contains("dev.nsh.test"))
        XCTAssertFalse(json.contains("private words"))
    }

    func testOnlyTheNewestQueuedEventsAreKept() {
        Bridge.setSink { _, _ in }
        Bridge.setSink(nil)
        for index in 0..<120 { Bridge.emit(.messagingMessage, ["index": index]) }
        var seen: [Int] = []
        Bridge.setSink { _, payload in seen.append(payload["index"] as? Int ?? -1) }
        XCTAssertEqual(seen, Array(20..<120))
    }

    func testAnApiKeyIsCheckedTheWayTheSdkChecksIt() {
        XCTAssertTrue(Core.isApiKey("AIzaSyFAKE-nsh-firebase-demo-0000000000"))
        XCTAssertFalse(Core.isApiKey("BIzaSyFAKE-nsh-firebase-demo-0000000000"))
        XCTAssertFalse(Core.isApiKey("AIzaSyFAKE"))
        XCTAssertFalse(Core.isApiKey("AIzaSyFAKE nsh firebase demo 0000000000"))
    }

    func testTheOptionsReachTheSdk() {
        let options = Core.firebaseOptions(WireConfigureOptions(
            apiKey: "k", appId: "1:42:ios:a", projectId: "demo-nsh", databaseURL: "https://demo-nsh.test",
            clientId: "client", bundleId: "dev.nsh.other", appGroupId: "group.dev.nsh"))
        XCTAssertEqual(options.gcmSenderID, "42")
        XCTAssertEqual(options.databaseURL, "https://demo-nsh.test")
        XCTAssertEqual(options.clientID, "client")
        XCTAssertEqual(options.bundleID, "dev.nsh.other")
        XCTAssertEqual(options.appGroupID, "group.dev.nsh")
    }
}
