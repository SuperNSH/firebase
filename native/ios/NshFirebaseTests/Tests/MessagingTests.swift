import UserNotifications
import XCTest

@testable import NshFirebaseBridge
@testable import NshFirebaseMessaging

@MainActor
final class MessagingTests: XCTestCase {
    private var events: [(name: String, payload: [String: Any])] = []

    override func setUp() async throws {
        Bridge.setSink { _, _ in }
        Bridge.setSink { [weak self] name, payload in self?.events.append((name, payload)) }
    }

    override func tearDown() async throws {
        Bridge.setSink(nil)
        Bridge.clientSpeaksProtocol2 = false
        MessagingCenter.shared.attachPush(nil)
        MessagingTests.finished = [:]
    }

    nonisolated(unsafe) static var finished: [UInt64: UInt8] = [:]

    private let userInfo: [AnyHashable: Any] = [
        "gcm.message_id": "m-1", "google.c.a.ts": "1767258000", "google.c.sender.id": "123456789012",
        "collapse_key": "k", "message_type": "gcm", "word": "a", "count": 2, "nested": ["b": 1],
        "google.c.a.m_l": "label", "fcm_options": ["image": "https://demo-nsh.test/a.png"],
        "aps": [
            "alert": [
                "title": "T", "body": "B", "title-loc-key": "tk", "title-loc-args": ["ta"],
                "loc-key": "bk", "loc-args": ["ba"], "subtitle": "S", "subtitle-loc-key": "sk",
                "subtitle-loc-args": ["sa"],
            ],
            "badge": 3, "sound": ["name": "ping", "critical": 1, "volume": 0.5],
            "category": "c", "thread-id": "t", "mutable-content": 1,
        ],
    ]

    func testAMessageCarriesEveryFieldTheContractNames() throws {
        let payload = RemoteMessage.payload(userInfo)
        let message = try JSONDecoder().decode(
            WireRemoteMessage.self, from: JSONSerialization.data(withJSONObject: payload))
        XCTAssertEqual(message.messageId, "m-1")
        XCTAssertEqual(message.data, ["word": "a", "count": "2", "nested": #"{"b":1}"#])
        XCTAssertEqual(message.sentTime, 1_767_258_000_000)
        XCTAssertEqual(message.from, "123456789012")
        XCTAssertEqual(message.collapseKey, "k")
        XCTAssertEqual(message.messageType, "gcm")
        XCTAssertEqual(message.category, "c")
        XCTAssertEqual(message.threadId, "t")
        XCTAssertEqual(message.mutableContent, true)
        XCTAssertNil(message.contentAvailable)
        XCTAssertEqual(message.fcmOptions?.analyticsLabel, "label")
        XCTAssertEqual(message.fcmOptions?.imageUrl, "https://demo-nsh.test/a.png")
        let notification = try XCTUnwrap(message.notification)
        XCTAssertEqual(notification.title, "T")
        XCTAssertEqual(notification.body, "B")
        XCTAssertEqual(notification.titleLocKey, "tk")
        XCTAssertEqual(notification.titleLocArgs, ["ta"])
        XCTAssertEqual(notification.bodyLocKey, "bk")
        XCTAssertEqual(notification.bodyLocArgs, ["ba"])
        XCTAssertEqual(notification.ios?.subtitle, "S")
        XCTAssertEqual(notification.ios?.subtitleLocKey, "sk")
        XCTAssertEqual(notification.ios?.subtitleLocArgs, ["sa"])
        XCTAssertEqual(notification.ios?.badge, "3")
        XCTAssertEqual(
            notification.ios?.sound,
            .object(["name": .string("ping"), "critical": .bool(true), "volume": .double(0.5)]))
    }

    func testADataMessageSaysItHasNoNotification() {
        let payload = RemoteMessage.payload(["gcm.message_id": "m", "aps": ["content-available": 1]])
        XCTAssertTrue(payload["notification"] is NSNull)
        XCTAssertEqual(payload["contentAvailable"] as? Bool, true)
        XCTAssertNil(payload["category"])
    }

    func testAPressIsTheOpenedNotificationAndNothingElse() {
        let center = MessagingCenter()
        center.pressed("n-1", UNNotificationDismissActionIdentifier, userInfo)
        XCTAssertTrue(events.isEmpty)
        center.pressed("n-2", UNNotificationDefaultActionIdentifier, userInfo)
        center.pressed("local", UNNotificationDefaultActionIdentifier, [:])
        XCTAssertEqual(events.map(\.name), ["firebase.messaging.press", "firebase.messaging.press"])
        XCTAssertEqual(events[0].payload["id"] as? String, "n-2")
        XCTAssertEqual((events[0].payload["message"] as? [String: Any])?["messageId"] as? String, "m-1")
        XCTAssertNil(events[1].payload["message"])
    }

    func testTheInitialMessageIsGivenOnce() {
        let center = MessagingCenter()
        center.pressed("n", UNNotificationDefaultActionIdentifier, userInfo)
        XCTAssertEqual(center.takeInitial()?["messageId"] as? String, "m-1")
        XCTAssertNil(center.takeInitial())
        center.pressed("n", UNNotificationDefaultActionIdentifier, userInfo)
        XCTAssertNil(center.takeInitial())
    }

    func testATokenRefreshNeverCarriesAnEmptyToken() {
        MessagingCenter.shared.tokenRefreshed(nil)
        MessagingCenter.shared.tokenRefreshed("")
        XCTAssertTrue(events.isEmpty)
        MessagingCenter.shared.tokenRefreshed("fake-token")
        XCTAssertEqual(events.map(\.name), ["firebase.messaging.tokenRefreshed"])
    }

    func testAForegroundMessageIsHiddenUntilTheAppAsks() {
        let center = MessagingCenter()
        XCTAssertEqual(center.presentation(userInfo), [.badge, .sound, .list, .banner])
        Bridge.clientSpeaksProtocol2 = true
        XCTAssertEqual(center.presentation(userInfo), [])
        XCTAssertEqual(center.presentation([:]), [.badge, .sound, .list, .banner])
        center.setForeground(MessagingSetForegroundPresentationArgs(alert: true, badge: false, sound: true))
        XCTAssertEqual(center.presentation(userInfo), [.banner, .list, .sound])
    }

    func testABackgroundMessageCompletesOnce() {
        let center = MessagingCenter()
        var results: [MessagingCenter.BackgroundResult] = []
        let id = center.beginBackground { results.append($0) }
        center.backgroundDone(id, .newData)
        center.backgroundDone(id, .failed)
        XCTAssertEqual(results, [.newData])
    }

    func testAMessageThatIsNotFromFcmStillCompletes() {
        var results: [MessagingCenter.BackgroundResult] = []
        MessagingCenter().received(["aps": [:] as [String: Any]]) { results.append($0) }
        XCTAssertEqual(results, [.noData])
        XCTAssertTrue(events.isEmpty)
    }

    func testOpeningSettingsIsAnEvent() {
        MessagingCenter().openSettings(nil)
        XCTAssertEqual(events.map(\.name), ["firebase.messaging.openSettings"])
    }

    func testAPushFromNshThatIsNotFromFcmFinishesAtOnce() {
        MessagingCenter.shared.attachPush { token, code in MessagingTests.finished[token] = code }
        "{\"aps\":{}}".withCString { nshfbPushBackground($0, 7) }
        XCTAssertEqual(MessagingTests.finished, [7: 1])
        XCTAssertTrue(events.isEmpty)
    }

    func testAForegroundPushFromNshIsAMessage() {
        Bridge.clientSpeaksProtocol2 = true
        let json = #"{"gcm.message_id":"m-nsh","aps":{"alert":{"title":"T"}}}"#
        json.withCString { nshfbPushNotification($0) }
        XCTAssertEqual(events.map(\.name), ["firebase.messaging.message"])
        XCTAssertEqual(events.first?.payload["messageId"] as? String, "m-nsh")
        XCTAssertEqual(json.withCString { nshfbPushPresentation($0) }, 0)
        XCTAssertEqual("{}".withCString { nshfbPushPresentation($0) }, 0b1111)
    }

    func testAPressFromNshIsAPressWithItsMessage() {
        "n-nsh".withCString { id in
            #"{"gcm.message_id":"m-press","aps":{}}"#.withCString { nshfbPushPressed(id, $0) }
        }
        XCTAssertEqual(events.map(\.name), ["firebase.messaging.press"])
        XCTAssertEqual(events[0].payload["id"] as? String, "n-nsh")
        XCTAssertEqual((events[0].payload["message"] as? [String: Any])?["messageId"] as? String, "m-press")
    }

    func testPresentationBitsAreBannerListSoundBadge() {
        XCTAssertEqual(PushForwarding.bits([]), 0)
        XCTAssertEqual(PushForwarding.bits([.banner, .sound]), 0b0101)
        XCTAssertEqual(PushForwarding.bits([.list, .badge]), 0b1010)
        XCTAssertEqual(PushForwarding.code(.newData), 0)
        XCTAssertEqual(PushForwarding.code(.failed), 2)
    }

    func testTopicNames() throws {
        XCTAssertEqual(try MessagingCalls.topicName("news"), "news")
        XCTAssertEqual(try MessagingCalls.topicName("/topics/news"), "news")
        for bad in ["", "a b", "a/b", String(repeating: "a", count: 901)] {
            XCTAssertThrowsError(try MessagingCalls.topicName(bad)) {
                XCTAssertEqual(($0 as? BridgeError)?.code, "messaging/invalid-topic")
            }
        }
    }

    func testAnApnsTokenIsHex() {
        XCTAssertEqual(MessagingCalls.bytes("00ff10"), Data([0, 255, 16]))
        XCTAssertNil(MessagingCalls.bytes("0"))
        XCTAssertNil(MessagingCalls.bytes("zz"))
    }

    func testPermissionOptionsFollowTheFlags() {
        XCTAssertEqual(
            Permissions.options(MessagingRequestPermissionArgs()), [.alert, .badge, .sound, .carPlay])
        XCTAssertEqual(
            Permissions.options(MessagingRequestPermissionArgs(
                alert: false, badge: false, carPlay: false, criticalAlert: true, provisional: true,
                sound: false, providesAppNotificationSettings: true)),
            [.criticalAlert, .provisional, .providesAppNotificationSettings])
        XCTAssertEqual(Permissions.permission(.provisional), "granted")
        XCTAssertEqual(Permissions.status(.provisional), "provisional")
    }
}
