public enum FirebaseProduct: String, CaseIterable, Sendable {
    case core
    case installations
    case messaging
    case analytics
    case crashlytics
    case perf
    case remoteConfig = "remote-config"
    case appCheck
    case inAppMessaging
    case appDistribution
    case phoneAuth = "phone-auth"
    case authUi = "auth-ui"
    case session
    case secureStore = "secure-store"
    case files

    enum Kind {
        case base, product, feature
    }

    var kind: Kind {
        switch self {
        case .core:
            return .base
        case .installations, .messaging, .analytics, .crashlytics, .perf, .remoteConfig, .appCheck,
            .inAppMessaging, .appDistribution:
            return .product
        case .phoneAuth, .authUi, .session, .secureStore, .files:
            return .feature
        }
    }
}
