import UIKit
import XCTest

@testable import NshFirebaseAuthUi
@testable import NshFirebaseInAppMessaging

private struct Refused: Error {}

@MainActor
final class SignInAndMessageTests: XCTestCase {
    func testEveryGameCenterCallIsAnsweredByTheOneHandler() {
        var installs = 0
        var finish: ((Error?) -> Void)?
        var signedIn = false
        let player = SharedSignIn(isSignedIn: { signedIn }) {
            installs += 1
            finish = $0
        }
        var answers: [Bool] = []
        player.wait { answers.append($0 == nil) }
        player.wait { answers.append($0 == nil) }
        XCTAssertEqual(installs, 1)
        XCTAssertEqual(answers, [])
        finish?(Refused())
        XCTAssertEqual(answers, [false, false])
        player.wait { answers.append($0 == nil) }
        XCTAssertEqual(answers, [false, false, false])
        signedIn = true
        finish?(nil)
        player.wait { answers.append($0 == nil) }
        XCTAssertEqual(answers, [false, false, false, true])
        XCTAssertEqual(installs, 1)
    }

    func testAppleNamePartsStaySeparate() {
        var name = PersonNameComponents()
        name.givenName = "Ada"
        name.familyName = "Lovelace"
        let reply = AppleSignIn.reply(
            idToken: "id-token", authorizationCode: Data("code".utf8), name: name, email: nil)
        XCTAssertEqual(reply.givenName, "Ada")
        XCTAssertEqual(reply.familyName, "Lovelace")
        XCTAssertEqual(reply.authorizationCode, "code")
        XCTAssertNil(reply.middleName)
    }

    func testAMessageShowsItsImage() throws {
        let image = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4)).pngData {
            UIColor.red.setFill()
            $0.fill(CGRect(x: 0, y: 0, width: 4, height: 4))
        }
        var pressed: [String] = []
        let controller = MessageViewController(
            title: "Title", body: "Body", image: image,
            buttons: [.init(title: "Open") { pressed.append("open") }])
        controller.loadViewIfNeeded()
        let shown = try XCTUnwrap(Self.views(controller.view, UIImageView.self).first)
        XCTAssertNotNil(shown.image)
        XCTAssertTrue(
            Self.views(controller.view, UIButton.self).contains { $0.title(for: .normal) == "Open" })
        controller.press(0)
        XCTAssertEqual(pressed, ["open"])
    }

    private static func views<T: UIView>(_ view: UIView, _ kind: T.Type) -> [T] {
        view.subviews.flatMap { views($0, kind) } + [view].compactMap { $0 as? T }
    }
}
