import Foundation
import NshFirebaseBridge

#if os(iOS)
    import FirebaseAppDistribution
#endif

@_cdecl("nshfb_register_app_distribution")
public func nshfbRegisterAppDistribution() {
    #if os(iOS)
        Bridge.register(.appDistribution, AppDistributionCalls.handlers)
    #endif
}

#if os(iOS)
    enum AppDistributionCalls {
        static var handlers: Handlers {
            var handlers = Handlers()
            handlers.on(.appDistributionIsTesterSignedIn) {
                (_: Empty, answer: Answer<AppDistributionIsTesterSignedInReply>) in
                let signedIn = AppDistribution.appDistribution().isTesterSignedIn
                answer(AppDistributionIsTesterSignedInReply(signedIn: signedIn))
            }
            handlers.on(.appDistributionSignInTester) { (_: Empty, answer: Answer<Empty>) in
                AppDistribution.appDistribution().signInTester { error in
                    answer.done(error) { failure($0, "app-distribution/tester-sign-in-error") }
                }
            }
            handlers.on(.appDistributionSignOutTester) { (_: Empty, answer: Answer<Empty>) in
                AppDistribution.appDistribution().signOutTester()
                answer()
            }
            handlers.on(.appDistributionCheckForUpdate) {
                (_: Empty, answer: Answer<AppDistributionCheckForUpdateReply>) in
                let distribution = AppDistribution.appDistribution()
                // why: the SDK opens its sign-in alert and browser flow when no tester is signed in.
                guard distribution.isTesterSignedIn else {
                    throw BridgeError("app-distribution/tester-sign-in-error", "no tester is signed in")
                }
                distribution.checkForUpdate { release, error in
                    if let error {
                        answer.fail(failure(error, "app-distribution/check-update-error"))
                        return
                    }
                    answer(AppDistributionCheckForUpdateReply(release: release.map(wire)))
                }
            }
            return handlers
        }

        private static func wire(_ release: AppDistributionRelease) -> WireAppRelease {
            WireAppRelease(
                displayVersion: release.displayVersion, buildVersion: release.buildVersion,
                releaseNotes: release.releaseNotes, downloadURL: release.downloadURL.absoluteString,
                isExpired: release.isExpired)
        }

        private static func failure(_ error: Error, _ code: String) -> BridgeError {
            let error = error as NSError
            guard error.domain == AppDistributionErrorDomain else { return BridgeError(code, sdk: error) }
            switch AppDistributionError.Code(rawValue: error.code) {
            case .authenticationCancelled:
                return BridgeError("core/cancelled", "the tester cancelled sign-in", sdk: error)
            case .networkFailure:
                return BridgeError("core/network", "App Distribution could not be reached", sdk: error)
            case .authenticationFailure:
                return BridgeError(
                    "app-distribution/tester-sign-in-error", "the tester could not sign in", sdk: error)
            default:
                return BridgeError(code, sdk: error)
            }
        }
    }
#endif
