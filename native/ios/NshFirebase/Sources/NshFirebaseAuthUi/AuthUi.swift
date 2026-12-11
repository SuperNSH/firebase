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
        let fullName = credential.fullName
            .map { PersonNameComponentsFormatter().string(from: $0) }
            .flatMap { $0.isEmpty ? nil : $0 }
        answer(
            AuthAppleSignInReply(
                idToken: idToken,
                authorizationCode: credential.authorizationCode.flatMap { String(data: $0, encoding: .utf8) },
                fullName: fullName, email: credential.email))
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

enum GameCenterSignIn {
    @MainActor
    static func start(_ answer: Answer<AuthGameCenterReply>) {
        let player = GKLocalPlayer.local
        if player.isAuthenticated {
            sign(player, answer)
            return
        }
        player.authenticateHandler = { screen, error in
            if let screen {
                MainActor.assumeIsolated { present(screen) }
            } else if player.isAuthenticated {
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
    #else
        @MainActor
        private static func present(_ screen: NSViewController) {
            AuthUiCalls.anchor().contentViewController?.presentAsSheet(screen)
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
