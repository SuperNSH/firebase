import FirebaseAuth
import FirebaseCore
import Foundation
import NshFirebaseBridge

#if os(iOS)
    import UIKit
#endif

@_cdecl("nshfb_register_phone_auth")
public func nshfbRegisterPhoneAuth() {
    #if os(iOS)
        Bridge.register(.phoneAuth, PhoneAuthCalls.handlers, afterConfigure: { PhoneAuthCalls.attach() })
    #endif
}

@_cdecl("nshfb_phone_auth_apns_token")
public func nshfbPhoneAuthApnsToken(_ bytes: UnsafePointer<UInt8>, _ count: Int) {
    #if os(iOS)
        let token = Data(bytes: bytes, count: count)
        PhoneAuthCalls.onMain { PhoneAuthCalls.setApnsToken(token) }
    #endif
}

@_cdecl("nshfb_phone_auth_notification")
public func nshfbPhoneAuthNotification(_ payload: UnsafePointer<CChar>) {
    #if os(iOS)
        let data = Data(String(cString: payload).utf8)
        let userInfo = (try? JSONSerialization.jsonObject(with: data)) as? [AnyHashable: Any] ?? [:]
        PhoneAuthCalls.onMain { PhoneAuthCalls.notification(userInfo) }
    #endif
}

#if os(iOS)
    enum PhoneAuthCalls {
        private static var apnsToken: Data?
        private static var forwardsLinks = false
        private static var namedAuths: [String: Auth] = [:]

        private static var auths: [Auth] {
            (FirebaseApp.app() == nil ? [] : [Auth.auth()]) + Array(namedAuths.values)
        }

        static var handlers: Handlers {
            var handlers = Handlers()
            handlers.on(.authVerifyPhone) { (args: AuthVerifyPhoneArgs, answer: Answer<AuthVerifyPhoneReply>) in
                let app = try Bridge.app(args.app)
                // why: verifyPhoneNumber calls fatalError when Info.plist claims none of its callback schemes.
                guard claimsCallbackScheme(app.options) else {
                    throw BridgeError(
                        "auth/missing-url-scheme", "the app claims no app-<app id> URL scheme for phone sign-in")
                }
                let auth = Auth.auth(app: app)
                if app.name != FirebaseApp.app()?.name { namedAuths[app.name] = auth }
                attach()
                let provider = PhoneAuthProvider.provider(auth: auth)
                provider.verifyPhoneNumber(args.phoneNumber, uiDelegate: nil) { verificationID, error in
                    if let error {
                        answer.fail(failure(error))
                    } else if let verificationID {
                        answer(AuthVerifyPhoneReply(verificationId: verificationID))
                    } else {
                        answer.fail(BridgeError("auth/internal-error", "phone sign-in gave no verification id"))
                    }
                }
            }
            return handlers
        }

        static func onMain(_ work: @escaping @MainActor () -> Void) {
            if Thread.isMainThread {
                MainActor.assumeIsolated { work() }
            } else {
                DispatchQueue.main.async { MainActor.assumeIsolated { work() } }
            }
        }

        static func claimsCallbackScheme(_ options: FirebaseOptions) -> Bool {
            let types = Bundle.main.object(forInfoDictionaryKey: "CFBundleURLTypes") as? [[String: Any]] ?? []
            let claimed = Set(types.flatMap { $0["CFBundleURLSchemes"] as? [String] ?? [] }.map { $0.lowercased() })
            var wanted = ["app-" + options.googleAppID.replacingOccurrences(of: ":", with: "-")]
            if let clientID = options.clientID {
                wanted.append(clientID.components(separatedBy: ".").reversed().joined(separator: "."))
            }
            return wanted.contains { claimed.contains($0.lowercased()) }
        }

        @MainActor
        static func attach() {
            guard !auths.isEmpty else { return }
            if let apnsToken { auths.forEach { $0.setAPNSToken(apnsToken, type: .unknown) } }
            forwardLinks()
        }

        @MainActor
        static func setApnsToken(_ token: Data) {
            apnsToken = token
            auths.forEach { $0.setAPNSToken(token, type: .unknown) }
        }

        @MainActor
        static func notification(_ userInfo: [AnyHashable: Any]) {
            _ = auths.contains { $0.canHandleNotification(userInfo) }
        }

        @MainActor
        private static func forwardLinks() {
            guard !forwardsLinks, let delegate = UIApplication.shared.connectedScenes.first?.delegate,
                let type = object_getClass(delegate)
            else { return }
            let selector = #selector(UISceneDelegate.scene(_:openURLContexts:))
            guard let method = class_getInstanceMethod(type, selector) else { return }
            forwardsLinks = true
            typealias Open = @convention(c) (AnyObject, Selector, UIScene, NSSet) -> Void
            let original = unsafeBitCast(method_getImplementation(method), to: Open.self)
            // why: NSH's scene delegate is the only place iOS hands links to, and it offers no observer.
            let forwarding: @convention(block) (AnyObject, UIScene, NSSet) -> Void = { owner, scene, contexts in
                let rest = contexts.allObjects.filter { context in
                    guard let url = (context as? UIOpenURLContext)?.url else { return true }
                    return !auths.contains { $0.canHandle(url) }
                }
                if !rest.isEmpty { original(owner, selector, scene, NSSet(array: rest)) }
            }
            method_setImplementation(method, imp_implementationWithBlock(forwarding))
        }

        static func failure(_ error: Error) -> BridgeError {
            let error = error as NSError
            guard error.domain == AuthErrors.domain, let code = AuthErrorCode(rawValue: error.code) else {
                return BridgeError("auth/internal-error", sdk: error)
            }
            switch code {
            case .invalidPhoneNumber:
                return BridgeError("auth/invalid-phone-number", "the phone number is not valid", sdk: error)
            case .missingPhoneNumber:
                return BridgeError("auth/missing-phone-number", "the phone number is empty", sdk: error)
            case .quotaExceeded:
                return BridgeError("auth/quota-exceeded", "the SMS quota is used up", sdk: error)
            case .tooManyRequests:
                return BridgeError("auth/too-many-requests", "too many requests from this device", sdk: error)
            case .appNotAuthorized:
                return BridgeError("auth/app-not-authorized", "this app may not use phone sign-in", sdk: error)
            case .notificationNotForwarded:
                return BridgeError(
                    "auth/notification-not-forwarded", "the silent push did not reach phone sign-in", sdk: error)
            case .captchaCheckFailed:
                return BridgeError("auth/captcha-check-failed", "the reCAPTCHA check failed", sdk: error)
            case .webContextCancelled:
                return BridgeError("core/cancelled", "the user closed the reCAPTCHA page", sdk: error)
            case .networkError:
                return BridgeError("core/network", "phone sign-in could not reach Firebase", sdk: error)
            default:
                return BridgeError("auth/internal-error", sdk: error)
            }
        }
    }
#endif
