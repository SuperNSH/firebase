import AuthenticationServices
import CommonCrypto
import Foundation
import GameKit
import NshFirebaseBridge

#if os(iOS)
    import UIKit
#elseif os(macOS)
    import AppKit
#endif

@_cdecl("nshfb_register_auth_ui")
public func nshfbRegisterAuthUi() {
    Bridge.register(.authUi, AuthUiCalls.handlers)
}

enum AuthUiCalls {
    static var handlers: Handlers {
        var handlers = Handlers()
        handlers.on(.authAppleSignIn, needsApp: false) {
            (args: AuthAppleSignInArgs, answer: Answer<AuthAppleSignInReply>) in
            AppleSignIn.start(args, answer)
        }
        handlers.on(.authGameCenter, needsApp: false) { (_: Empty, answer: Answer<AuthGameCenterReply>) in
            GameCenterSignIn.start(answer)
        }
        return handlers
    }

    @MainActor
    static func anchor() -> ASPresentationAnchor {
        #if os(iOS)
            let windows = UIApplication.shared.connectedScenes
                .compactMap { $0 as? UIWindowScene }
                .flatMap(\.windows)
            return windows.first { $0.isKeyWindow } ?? windows.first ?? ASPresentationAnchor()
        #else
            return NSApplication.shared.keyWindow ?? NSApplication.shared.windows.first ?? ASPresentationAnchor()
        #endif
    }
}

final class AppleSignIn: NSObject, ASAuthorizationControllerDelegate,
    ASAuthorizationControllerPresentationContextProviding
{
    private static var running: AppleSignIn?
    private let answer: Answer<AuthAppleSignInReply>

    private init(_ answer: Answer<AuthAppleSignInReply>) {
        self.answer = answer
    }

    @MainActor
    static func start(_ args: AuthAppleSignInArgs, _ answer: Answer<AuthAppleSignInReply>) {
        let request = ASAuthorizationAppleIDProvider().createRequest()
        request.requestedScopes = (args.scopes ?? []).compactMap(scope)
        if let nonce = args.nonce { request.nonce = sha256(nonce) }
        running?.answer.fail(BridgeError("core/cancelled", "a newer Apple sign-in replaced this one"))
        let signIn = AppleSignIn(answer)
        running = signIn
        let controller = ASAuthorizationController(authorizationRequests: [request])
        controller.delegate = signIn
        controller.presentationContextProvider = signIn
        controller.performRequests()
    }

    private static func scope(_ name: String) -> ASAuthorization.Scope? {
        switch name {
        case "email": return .email
        case "name", "fullName": return .fullName
        default: return nil
        }
    }

    private static func sha256(_ text: String) -> String {
        let data = Data(text.utf8)
        var digest = [UInt8](repeating: 0, count: Int(CC_SHA256_DIGEST_LENGTH))
        data.withUnsafeBytes { _ = CC_SHA256($0.baseAddress, CC_LONG(data.count), &digest) }
        return digest.map { String(format: "%02x", $0) }.joined()
    }

    func authorizationController(
        controller: ASAuthorizationController, didCompleteWithAuthorization authorization: ASAuthorization
    ) {
        defer { finish() }
        guard let credential = authorization.credential as? ASAuthorizationAppleIDCredential,
            let idToken = credential.identityToken.flatMap({ String(data: $0, encoding: .utf8) })
        else {
            answer.fail(BridgeError("auth/internal-error", "Apple returned no identity token"))
            return
        }
        answer(
            Self.reply(
                idToken: idToken, authorizationCode: credential.authorizationCode, name: credential.fullName,
                email: credential.email))
    }

    static func reply(
        idToken: String, authorizationCode: Data?, name: PersonNameComponents?, email: String?
    ) -> AuthAppleSignInReply {
        let fullName = name
            .map { PersonNameComponentsFormatter().string(from: $0) }
            .flatMap { $0.isEmpty ? nil : $0 }
        return AuthAppleSignInReply(
            idToken: idToken,
            authorizationCode: authorizationCode.flatMap { String(data: $0, encoding: .utf8) },
            fullName: fullName, email: email, namePrefix: name?.namePrefix, givenName: name?.givenName,
            middleName: name?.middleName, familyName: name?.familyName, nameSuffix: name?.nameSuffix,
            nickname: name?.nickname)
    }

    func authorizationController(controller: ASAuthorizationController, didCompleteWithError error: Error) {
        defer { finish() }
        let cancelled = (error as? ASAuthorizationError)?.code == .canceled
        let code = cancelled ? "core/cancelled" : "auth/internal-error"
        answer.fail(BridgeError(code, "Apple sign-in did not finish", sdk: error))
    }

    func presentationAnchor(for controller: ASAuthorizationController) -> ASPresentationAnchor {
        MainActor.assumeIsolated { AuthUiCalls.anchor() }
    }

    private func finish() {
        if Self.running === self { Self.running = nil }
    }
}

@MainActor
final class SharedSignIn {
    typealias Finish = (Error?) -> Void

    private let isSignedIn: () -> Bool
    private let install: (@escaping Finish) -> Void
    private var installed = false
    private var waiting: [Finish] = []
    private var ended: Error??

    init(isSignedIn: @escaping () -> Bool, install: @escaping (@escaping Finish) -> Void) {
        self.isSignedIn = isSignedIn
        self.install = install
    }

    func wait(_ answer: @escaping Finish) {
        if isSignedIn() { return answer(nil) }
        if let ended { return answer(ended) }
        waiting.append(answer)
        guard !installed else { return }
        installed = true
        install { [weak self] error in self?.finish(error) }
    }

    private func finish(_ error: Error?) {
        ended = .some(error)
        let answering = waiting
        waiting = []
        for answer in answering { answer(error) }
    }
}

enum GameCenterSignIn {
    @MainActor
    private static let signIn = SharedSignIn(isSignedIn: { GKLocalPlayer.local.isAuthenticated }) { finish in
        GKLocalPlayer.local.authenticateHandler = { screen, error in
            MainActor.assumeIsolated {
                if let screen {
                    GameCenterSignIn.present(screen)
                } else {
                    GameCenterSignIn.dismiss()
                    finish(error)
                }
            }
        }
    }

    @MainActor
    static func start(_ answer: Answer<AuthGameCenterReply>) {
        signIn.wait { error in
            let player = GKLocalPlayer.local
            if player.isAuthenticated {
                sign(player, answer)
            } else {
                let code = error == nil ? "core/cancelled" : "auth/internal-error"
                answer.fail(BridgeError(code, "Game Center did not sign the player in", sdk: error))
            }
        }
    }

    #if os(iOS)
        @MainActor
        private static func present(_ screen: UIViewController) {
            var top = AuthUiCalls.anchor().rootViewController
            while let presented = top?.presentedViewController { top = presented }
            top?.present(screen, animated: true)
        }

        @MainActor
        private static func dismiss() {}
    #else
        @MainActor
        private static var sheet: NSWindow?

        @MainActor
        private static func present(_ screen: NSViewController) {
            let window = AuthUiCalls.anchor()
            if let root = window.contentViewController {
                root.presentAsSheet(screen)
            } else {
                let holder = NSWindow(contentViewController: screen)
                sheet = holder
                window.beginSheet(holder)
            }
        }

        @MainActor
        private static func dismiss() {
            if let holder = sheet { holder.sheetParent?.endSheet(holder) }
            sheet = nil
        }
    #endif

    private static func sign(_ player: GKLocalPlayer, _ answer: Answer<AuthGameCenterReply>) {
        player.fetchItems { publicKeyURL, signature, salt, timestamp, error in
            guard let publicKeyURL, let signature, let salt, error == nil else {
                answer.fail(BridgeError("auth/internal-error", "Game Center gave no identity signature", sdk: error))
                return
            }
            answer(
                AuthGameCenterReply(
                    playerId: player.teamPlayerID, teamPlayerId: player.teamPlayerID,
                    gamePlayerId: player.gamePlayerID, publicKeyUrl: publicKeyURL.absoluteString,
                    signature: signature.base64EncodedString(), salt: salt.base64EncodedString(),
                    timestamp: Int64(timestamp), displayName: player.displayName))
        }
    }
}
