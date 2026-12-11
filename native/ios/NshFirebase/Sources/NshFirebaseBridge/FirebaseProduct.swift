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

extension WireCall {
    public var product: FirebaseProduct {
        switch self {
        case .coreCapabilities,
            .coreConfigure,
            .coreSetAutomaticDataCollectionEnabled:
            return .core
        case .messagingToken,
            .messagingDeleteToken,
            .messagingPermission,
            .messagingRequestPermission,
            .messagingRegisterForRemoteMessages,
            .messagingUnregisterForRemoteMessages,
            .messagingIsRegisteredForRemoteMessages,
            .messagingGetApnsToken,
            .messagingSetApnsToken,
            .messagingInitialMessage,
            .messagingSetForegroundPresentation,
            .messagingSubscribe,
            .messagingUnsubscribe,
            .messagingIsAutoInitEnabled,
            .messagingSetAutoInitEnabled,
            .messagingRegister,
            .messagingUnregister,
            .messagingSetDeliveryMetricsExport,
            .messagingIsDeliveryMetricsExport,
            .messagingBackgroundDone,
            .messagingShow,
            .messagingClose,
            .messagingSetBadge:
            return .messaging
        case .analyticsLogEvent,
            .analyticsSetUserId,
            .analyticsSetUserProperty,
            .analyticsLogScreenView,
            .analyticsSetConsent,
            .analyticsSetCollectionEnabled,
            .analyticsSetSessionTimeout,
            .analyticsResetData,
            .analyticsSetDefaultEventParameters,
            .analyticsAppInstanceId,
            .analyticsSessionId,
            .analyticsLogTransaction,
            .analyticsInitiateOnDeviceConversion:
            return .analytics
        case .crashlyticsLog,
            .crashlyticsSetUserId,
            .crashlyticsSetCustomKey,
            .crashlyticsSendUnsentReports,
            .crashlyticsDidCrashDuringPreviousExecution,
            .crashlyticsRecordError,
            .crashlyticsCrash,
            .crashlyticsSetCollectionEnabled,
            .crashlyticsIsCollectionEnabled,
            .crashlyticsCheckForUnsentReports,
            .crashlyticsDeleteUnsentReports:
            return .crashlytics
        case .perfStartTrace,
            .perfStopTrace,
            .perfStartHttpMetric,
            .perfStopHttpMetric,
            .perfSetCollectionEnabled,
            .perfIsCollectionEnabled,
            .perfSetInstrumentationEnabled,
            .perfRecordHttpMetric:
            return .perf
        case .remoteConfigSetDefaults,
            .remoteConfigGetDefaults,
            .remoteConfigGet,
            .remoteConfigFetchAndActivate,
            .remoteConfigConfigure,
            .remoteConfigFetch,
            .remoteConfigActivate,
            .remoteConfigEnsureInitialized,
            .remoteConfigGetAll,
            .remoteConfigInfo,
            .remoteConfigSetCustomSignals,
            .remoteConfigSetDefaultsFromResource,
            .remoteConfigStartUpdates,
            .remoteConfigStopUpdates:
            return .remoteConfig
        case .installationsGetId,
            .installationsGetToken,
            .installationsDelete:
            return .installations
        case .appCheckActivate,
            .appCheckGetToken,
            .appCheckSetAutoRefresh:
            return .appCheck
        case .inAppMessagingTriggerEvent,
            .inAppMessagingSetSuppressed,
            .inAppMessagingSetDataCollectionEnabled,
            .inAppMessagingStatus,
            .inAppMessagingSetCustomDisplay,
            .inAppMessagingReport:
            return .inAppMessaging
        case .appDistributionIsTesterSignedIn,
            .appDistributionSignInTester,
            .appDistributionSignOutTester,
            .appDistributionCheckForUpdate:
            return .appDistribution
        case .authVerifyPhone:
            return .phoneAuth
        case .authAppleSignIn,
            .authGameCenter:
            return .authUi
        case .authOpenSession:
            return .session
        case .authSecureGet,
            .authSecureSet,
            .authSecureDelete:
            return .secureStore
        case .storageCopyUri:
            return .files
        }
    }
}
