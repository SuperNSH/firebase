import XCTest

@testable import NshFirebase
@testable import NshFirebaseBridge

final class VectorTests: XCTestCase {
    private struct Wire: Decodable {
        struct Entry: Decodable {
            let name: String
            let platforms: [String]?
            let hostOnly: Bool?
        }

        let calls: [Entry]
        let events: [Entry]
    }

    private let contract = URL(fileURLWithPath: #filePath)
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().deletingLastPathComponent()
        .deletingLastPathComponent().appendingPathComponent("contract")

    private func types(_ call: WireCall) -> (args: Codable.Type, reply: Codable.Type) {
        switch call {
        case .coreCapabilities: return (Empty.self, CoreCapabilitiesReply.self)
        case .coreConfigure: return (CoreConfigureArgs.self, CoreConfigureReply.self)
        case .coreSetAutomaticDataCollectionEnabled: return (CoreSetAutomaticDataCollectionEnabledArgs.self, Empty.self)
        case .messagingToken: return (MessagingTokenArgs.self, MessagingTokenReply.self)
        case .messagingDeleteToken: return (MessagingDeleteTokenArgs.self, Empty.self)
        case .messagingPermission: return (Empty.self, MessagingPermissionReply.self)
        case .messagingRequestPermission: return (MessagingRequestPermissionArgs.self, MessagingRequestPermissionReply.self)
        case .messagingRegisterForRemoteMessages: return (Empty.self, Empty.self)
        case .messagingUnregisterForRemoteMessages: return (Empty.self, Empty.self)
        case .messagingIsRegisteredForRemoteMessages: return (Empty.self, MessagingIsRegisteredForRemoteMessagesReply.self)
        case .messagingGetApnsToken: return (Empty.self, MessagingGetApnsTokenReply.self)
        case .messagingSetApnsToken: return (MessagingSetApnsTokenArgs.self, Empty.self)
        case .messagingInitialMessage: return (Empty.self, MessagingInitialMessageReply.self)
        case .messagingSetForegroundPresentation: return (MessagingSetForegroundPresentationArgs.self, Empty.self)
        case .messagingSubscribe: return (MessagingSubscribeArgs.self, MessagingSubscribeReply.self)
        case .messagingUnsubscribe: return (MessagingUnsubscribeArgs.self, MessagingUnsubscribeReply.self)
        case .messagingIsAutoInitEnabled: return (Empty.self, MessagingIsAutoInitEnabledReply.self)
        case .messagingSetAutoInitEnabled: return (MessagingSetAutoInitEnabledArgs.self, Empty.self)
        case .messagingRegister: return (Empty.self, Empty.self)
        case .messagingUnregister: return (Empty.self, Empty.self)
        case .messagingSetDeliveryMetricsExport: return (MessagingSetDeliveryMetricsExportArgs.self, Empty.self)
        case .messagingIsDeliveryMetricsExport: return (Empty.self, MessagingIsDeliveryMetricsExportReply.self)
        case .messagingBackgroundDone: return (MessagingBackgroundDoneArgs.self, Empty.self)
        case .messagingShow: return (MessagingShowArgs.self, MessagingShowReply.self)
        case .messagingClose: return (MessagingCloseArgs.self, Empty.self)
        case .messagingSetBadge: return (MessagingSetBadgeArgs.self, MessagingSetBadgeReply.self)
        case .analyticsLogEvent: return (AnalyticsLogEventArgs.self, Empty.self)
        case .analyticsSetUserId: return (AnalyticsSetUserIdArgs.self, Empty.self)
        case .analyticsSetUserProperty: return (AnalyticsSetUserPropertyArgs.self, Empty.self)
        case .analyticsLogScreenView: return (AnalyticsLogScreenViewArgs.self, Empty.self)
        case .analyticsSetConsent: return (AnalyticsSetConsentArgs.self, Empty.self)
        case .analyticsSetCollectionEnabled: return (AnalyticsSetCollectionEnabledArgs.self, Empty.self)
        case .analyticsSetSessionTimeout: return (AnalyticsSetSessionTimeoutArgs.self, Empty.self)
        case .analyticsResetData: return (Empty.self, Empty.self)
        case .analyticsSetDefaultEventParameters: return (AnalyticsSetDefaultEventParametersArgs.self, Empty.self)
        case .analyticsAppInstanceId: return (Empty.self, AnalyticsAppInstanceIdReply.self)
        case .analyticsSessionId: return (Empty.self, AnalyticsSessionIdReply.self)
        case .analyticsLogTransaction: return (AnalyticsLogTransactionArgs.self, Empty.self)
        case .analyticsInitiateOnDeviceConversion: return (AnalyticsInitiateOnDeviceConversionArgs.self, Empty.self)
        case .crashlyticsLog: return (CrashlyticsLogArgs.self, Empty.self)
        case .crashlyticsSetUserId: return (CrashlyticsSetUserIdArgs.self, Empty.self)
        case .crashlyticsSetCustomKey: return (CrashlyticsSetCustomKeyArgs.self, Empty.self)
        case .crashlyticsSendUnsentReports: return (Empty.self, Empty.self)
        case .crashlyticsDidCrashDuringPreviousExecution: return (Empty.self, CrashlyticsDidCrashDuringPreviousExecutionReply.self)
        case .crashlyticsRecordError: return (CrashlyticsRecordErrorArgs.self, Empty.self)
        case .crashlyticsCrash: return (Empty.self, Empty.self)
        case .crashlyticsSetCollectionEnabled: return (CrashlyticsSetCollectionEnabledArgs.self, Empty.self)
        case .crashlyticsIsCollectionEnabled: return (Empty.self, CrashlyticsIsCollectionEnabledReply.self)
        case .crashlyticsCheckForUnsentReports: return (Empty.self, CrashlyticsCheckForUnsentReportsReply.self)
        case .crashlyticsDeleteUnsentReports: return (Empty.self, Empty.self)
        case .perfStartTrace: return (PerfStartTraceArgs.self, PerfStartTraceReply.self)
        case .perfStopTrace: return (PerfStopTraceArgs.self, Empty.self)
        case .perfStartHttpMetric: return (PerfStartHttpMetricArgs.self, PerfStartHttpMetricReply.self)
        case .perfStopHttpMetric: return (PerfStopHttpMetricArgs.self, Empty.self)
        case .perfSetCollectionEnabled: return (PerfSetCollectionEnabledArgs.self, Empty.self)
        case .perfIsCollectionEnabled: return (Empty.self, PerfIsCollectionEnabledReply.self)
        case .perfSetInstrumentationEnabled: return (PerfSetInstrumentationEnabledArgs.self, Empty.self)
        case .perfRecordHttpMetric: return (PerfRecordHttpMetricArgs.self, Empty.self)
        case .remoteConfigSetDefaults: return (RemoteConfigSetDefaultsArgs.self, Empty.self)
        case .remoteConfigGetDefaults: return (RemoteConfigGetDefaultsArgs.self, WireJSON.self)
        case .remoteConfigGet: return (RemoteConfigGetArgs.self, RemoteConfigGetReply.self)
        case .remoteConfigFetchAndActivate: return (RemoteConfigFetchAndActivateArgs.self, RemoteConfigFetchAndActivateReply.self)
        case .remoteConfigConfigure: return (RemoteConfigConfigureArgs.self, Empty.self)
        case .remoteConfigFetch: return (RemoteConfigFetchArgs.self, RemoteConfigFetchReply.self)
        case .remoteConfigActivate: return (RemoteConfigActivateArgs.self, RemoteConfigActivateReply.self)
        case .remoteConfigEnsureInitialized: return (RemoteConfigEnsureInitializedArgs.self, Empty.self)
        case .remoteConfigGetAll: return (RemoteConfigGetAllArgs.self, RemoteConfigGetAllReply.self)
        case .remoteConfigInfo: return (RemoteConfigInfoArgs.self, RemoteConfigInfoReply.self)
        case .remoteConfigSetCustomSignals: return (RemoteConfigSetCustomSignalsArgs.self, Empty.self)
        case .remoteConfigSetDefaultsFromResource: return (RemoteConfigSetDefaultsFromResourceArgs.self, Empty.self)
        case .remoteConfigStartUpdates: return (RemoteConfigStartUpdatesArgs.self, Empty.self)
        case .remoteConfigStopUpdates: return (RemoteConfigStopUpdatesArgs.self, Empty.self)
        case .installationsGetId: return (InstallationsGetIdArgs.self, InstallationsGetIdReply.self)
        case .installationsGetToken: return (InstallationsGetTokenArgs.self, InstallationsGetTokenReply.self)
        case .installationsDelete: return (InstallationsDeleteArgs.self, Empty.self)
        case .appCheckActivate: return (AppCheckActivateArgs.self, Empty.self)
        case .appCheckGetToken: return (AppCheckGetTokenArgs.self, AppCheckGetTokenReply.self)
        case .appCheckSetAutoRefresh: return (AppCheckSetAutoRefreshArgs.self, Empty.self)
        case .inAppMessagingTriggerEvent: return (InAppMessagingTriggerEventArgs.self, Empty.self)
        case .inAppMessagingSetSuppressed: return (InAppMessagingSetSuppressedArgs.self, Empty.self)
        case .inAppMessagingSetDataCollectionEnabled: return (InAppMessagingSetDataCollectionEnabledArgs.self, Empty.self)
        case .inAppMessagingStatus: return (Empty.self, InAppMessagingStatusReply.self)
        case .inAppMessagingSetCustomDisplay: return (InAppMessagingSetCustomDisplayArgs.self, Empty.self)
        case .inAppMessagingReport: return (InAppMessagingReportArgs.self, Empty.self)
        case .appDistributionIsTesterSignedIn: return (Empty.self, AppDistributionIsTesterSignedInReply.self)
        case .appDistributionSignInTester: return (Empty.self, Empty.self)
        case .appDistributionSignOutTester: return (Empty.self, Empty.self)
        case .appDistributionCheckForUpdate: return (Empty.self, AppDistributionCheckForUpdateReply.self)
        case .authVerifyPhone: return (AuthVerifyPhoneArgs.self, AuthVerifyPhoneReply.self)
        case .authAppleSignIn: return (AuthAppleSignInArgs.self, AuthAppleSignInReply.self)
        case .authGameCenter: return (Empty.self, AuthGameCenterReply.self)
        case .authOpenSession: return (AuthOpenSessionArgs.self, AuthOpenSessionReply.self)
        case .authSecureGet: return (AuthSecureGetArgs.self, AuthSecureGetReply.self)
        case .authSecureSet: return (AuthSecureSetArgs.self, Empty.self)
        case .authSecureDelete: return (AuthSecureDeleteArgs.self, Empty.self)
        case .storageCopyUri: return (StorageCopyUriArgs.self, StorageCopyUriReply.self)
        }
    }

    private func payloadType(_ event: WireEvent) -> Codable.Type {
        switch event {
        case .messagingMessage: return WireRemoteMessage.self
        case .messagingPress: return MessagingPressEvent.self
        case .messagingTokenRefreshed: return MessagingTokenRefreshedEvent.self
        case .messagingBackgroundMessage: return MessagingBackgroundMessageEvent.self
        case .messagingDeletedMessages: return Empty.self
        case .messagingMessageSent: return MessagingMessageSentEvent.self
        case .messagingSendError: return MessagingSendErrorEvent.self
        case .messagingRegistered: return MessagingRegisteredEvent.self
        case .messagingUnregistered: return Empty.self
        case .messagingOpenSettings: return MessagingOpenSettingsEvent.self
        case .remoteConfigUpdated: return RemoteConfigUpdatedEvent.self
        case .remoteConfigUpdateError: return RemoteConfigUpdateErrorEvent.self
        case .installationsIdChanged: return InstallationsIdChangedEvent.self
        case .appCheckTokenChanged: return AppCheckTokenChangedEvent.self
        case .inAppMessagingDisplay: return InAppMessagingDisplayEvent.self
        case .inAppMessagingImpression: return InAppMessagingImpressionEvent.self
        case .inAppMessagingClicked: return InAppMessagingClickedEvent.self
        case .inAppMessagingDismissed: return InAppMessagingDismissedEvent.self
        case .inAppMessagingDisplayError: return InAppMessagingDisplayErrorEvent.self
        case .authCodeAutoRetrieved: return AuthCodeAutoRetrievedEvent.self
        case .authCodeAutoRetrievalTimeout: return AuthCodeAutoRetrievalTimeoutEvent.self
        }
    }

    private func vectors() throws -> [(file: String, vector: [String: Any])] {
        let files = try XCTUnwrap(
            FileManager.default.enumerator(
                at: contract.appendingPathComponent("vectors"), includingPropertiesForKeys: nil))
        return try files.compactMap { $0 as? URL }.filter { $0.pathExtension == "json" }.map { url in
            let json = try JSONSerialization.jsonObject(with: Data(contentsOf: url))
            return (url.lastPathComponent, try XCTUnwrap(json as? [String: Any], url.path))
        }
    }

    private func data(_ json: Any) throws -> Data {
        try JSONSerialization.data(withJSONObject: json, options: .fragmentsAllowed)
    }

    private func withoutNulls(_ json: Any) -> Any {
        if let object = json as? [String: Any] {
            return object.filter { !($0.value is NSNull) }.mapValues(withoutNulls)
        }
        if let list = json as? [Any] { return list.map(withoutNulls) }
        return json
    }

    private func assertRoundTrip(_ type: Codable.Type, _ json: Any, _ name: String) throws {
        let value = try JSONDecoder().decode(type, from: data(json))
        let back = try JSONSerialization.jsonObject(
            with: JSONEncoder().encode(value), options: .fragmentsAllowed)
        XCTAssertEqual(back as? NSDictionary, withoutNulls(json) as? NSDictionary, name)
    }

    func testEveryCallVectorDecodesAndComesBackTheSame() throws {
        var seen: Set<WireCall> = []
        for (_, vector) in try vectors() {
            guard let name = vector["name"] as? String, let call = WireCall(rawValue: name) else { continue }
            seen.insert(call)
            let shapes = types(call)
            for args in try XCTUnwrap(vector["args"] as? [Any], name) {
                try assertRoundTrip(shapes.args, args, name)
            }
            for reply in try XCTUnwrap(vector["replies"] as? [Any], name) {
                try assertRoundTrip(shapes.reply, reply, name)
            }
            for error in try XCTUnwrap(vector["errors"] as? [[String: String]], name) {
                let made = BridgeError(error["code"] ?? "", error["message"] ?? "")
                let json = try JSONSerialization.jsonObject(with: Data(made.json.utf8))
                XCTAssertEqual(json as? [String: String], error, name)
            }
        }
        XCTAssertEqual(seen, Set(WireCall.allCases))
    }

    func testEveryEventVectorDecodesAndComesBackTheSame() throws {
        var seen: Set<WireEvent> = []
        for (_, vector) in try vectors() {
            guard let name = vector["name"] as? String, let event = WireEvent(rawValue: name) else { continue }
            seen.insert(event)
            for payload in try XCTUnwrap(vector["payloads"] as? [Any], name) {
                try assertRoundTrip(payloadType(event), payload, name)
            }
        }
        XCTAssertEqual(seen, Set(WireEvent.allCases))
    }

    func testEveryVectorIsNamedOrBelongsToAnotherPlatform() throws {
        let wire = try JSONDecoder().decode(
            Wire.self, from: Data(contentsOf: contract.appendingPathComponent("wire.json")))
        let known = Set(WireCall.allCases.map(\.rawValue) + WireEvent.allCases.map(\.rawValue))
        let elsewhere = Set((wire.calls + wire.events).filter { entry in
            entry.hostOnly == true
                || (entry.platforms.map { !$0.contains("ios") && !$0.contains("macos") } ?? false)
        }.map(\.name))
        let all = try vectors()
        XCTAssertGreaterThan(all.count, 100)
        for (file, vector) in all {
            let name = try XCTUnwrap(vector["name"] as? String, file)
            XCTAssertTrue(known.contains(name) || elsewhere.contains(name), name)
        }
    }

    @MainActor
    func testEveryCallOfALinkedProductHasAHandler() {
        _ = NshFirebase.shared
        let linked: [FirebaseProduct] = [
            .core, .installations, .messaging, .analytics, .crashlytics, .perf, .remoteConfig, .appCheck,
        ]
        for product in linked {
            XCTAssertEqual(
                Bridge.calls(of: product), Set(WireCall.allCases.filter { $0.product == product }),
                product.rawValue)
        }
    }
}
