---
title: Rust API
summary: The crate-root exports and public modules of each nsh-firebase crate.
---

These are the items at each crate root. Public modules hold more. `nsh-firebase-cli` is the `nsh-firebase` command, not a library.

## nsh_firebase_ai

`AI`, `AIError`, `AIOptions`, `ActivityHandling`, `Backend`, `BackendType`, `BlockReason`, `ChatSession`, `CitationMetadata`, `Content`, `ContentRequest`, `CustomErrorData`, `FileData`, `FinishReason`, `FunctionCall`, `FunctionCallingMode`, `FunctionDeclaration`, `FunctionReference`, `FunctionResponse`, `GenerateContentRequest`, `GenerateContentStreamResult`, `GenerativeContentBlob`, `GenerativeModel`, `HarmBlockMethod`, `HarmBlockThreshold`, `HarmCategory`, `HarmProbability`, `HarmSeverity`, `ImageConfigAspectRatio`, `ImageConfigImageSize`, `InferenceMode`, `JsonSchema`, `Language`, `LiveGenerativeModel`, `LiveModelParams`, `LiveServerContent`, `LiveServerMessage`, `LiveSession`, `LiveSessionResumptionUpdate`, `MediaResolution`, `MessageInput`, `Modality`, `ModelParams`, `Outcome`, `Part`, `RequestOptions`, `ResponseModality`, `Role`, `SafetySetting`, `Schema`, `SchemaParams`, `SchemaType`, `Sensitivity`, `ServerErrorKind`, `StartChatParams`, `StartTemplateChatParams`, `TemplateChatSession`, `TemplateFunctionDeclaration`, `TemplateGenerativeModel`, `TemplateRequest`, `TemplateTool`, `TemplateToolConfig`, `ThinkingLevel`, `Tool`, `Transcription`, `TurnCoverage`, `UrlRetrievalStatus`, `ai_error_code`, `get_ai`, `get_generative_model`, `get_live_generative_model`, `get_template_generative_model`

Modules: `mime_types`, `vertexai`

## nsh_firebase_analytics

`AdImpressionParams`, `AddPaymentInfoParams`, `AddShippingInfoParams`, `AddToCartParams`, `AddToWishlistParams`, `Analytics`, `AnalyticsConfig`, `AnalyticsEvent`, `Batch`, `BeginCheckoutParams`, `CampaignDetailsParams`, `Clock`, `CollectorTransport`, `Consent`, `ConsentStatus`, `EarnVirtualCurrencyParams`, `EngineStorage`, `FirebaseAnalytics`, `FirebaseAnalyticsObserver`, `GenerateLeadParams`, `InAppPurchaseParams`, `InMemoryTransport`, `Item`, `JoinGroupParams`, `KeyValueStorage`, `LevelEndParams`, `LevelStartParams`, `LevelUpParams`, `LoginParams`, `ManualClock`, `MeasurementProtocolTransport`, `MemoryStorage`, `NativeAnalytics`, `PostScoreParams`, `PurchaseParams`, `RefundParams`, `RemoveFromCartParams`, `SDK_VERSION`, `SearchParams`, `SelectContentParams`, `SelectItemParams`, `SelectPromotionParams`, `SetCheckoutOptionParams`, `ShareParams`, `SignUpParams`, `SpendVirtualCurrencyParams`, `SystemClock`, `Transport`, `UnlockAchievementParams`, `ViewCartParams`, `ViewItemListParams`, `ViewItemParams`, `ViewPromotionParams`, `ViewSearchResultsParams`, `collector_request`, `ensure_client_id`, `get_analytics`, `initialize_analytics`, `is_supported`, `mp_collect_request`, `mp_collect_url`, `validate_event_name`, `validate_params`, `validate_user_property`

Modules: `client`, `clock`, `events`, `model`, `observer`, `queue`, `storage`, `transport`, `validate`

## nsh_firebase_app_check

`APP_CHECK_BASE`, `ATTESTATION_UNSUPPORTED`, `AppCheck`, `AppCheckOptions`, `AppCheckProvider`, `AppCheckToken`, `Attestation`, `Clock`, `CustomProvider`, `CustomToken`, `EXCHANGE_FAILED`, `EngineStore`, `Exchange`, `FetchExchange`, `GetTokenOptions`, `INVALID_ARGUMENT`, `INVALID_DEBUG_TOKEN`, `INVALID_RESPONSE`, `KeyValueStore`, `ManualClock`, `MemoryStore`, `NATIVE_GET_TOKEN`, `NEEDS_ATTESTATION`, `NativeAppCheck`, `PROVIDER_NOT_READY`, `PlatformProvider`, `RecordingExchange`, `SDK_VERSION`, `SystemClock`, `THROTTLED`, `TOKEN_ERROR`, `get_app_check`, `initialize_app_check`

Modules: `app_check`, `clock`, `error`, `provider`, `store`, `transport`, `wire`

## nsh_firebase_app_distribution

`AppDistribution`, `AppDistributionRelease`, `get_app_distribution`

## nsh_firebase_auth

`ActionCodeInfo`, `ActionCodeOperation`, `ActionCodeSettings`, `ActionCodeUrl`, `AdditionalUserInfo`, `AndroidActionCodeSettings`, `AppleAuthProvider`, `AppleFullPersonName`, `ApplicationVerifier`, `Auth`, `AuthCredential`, `AuthSettings`, `AuthUser`, `ConfirmationResult`, `Credential`, `EmailAuthCredential`, `EmailAuthProvider`, `EmulatorConfig`, `EngineStore`, `FacebookAuthProvider`, `FactorId`, `FederatedAuthProvider`, `GameCenterAuthCredential`, `GameCenterAuthProvider`, `GithubAuthProvider`, `GoogleAuthProvider`, `IdTokenResult`, `KeyValueStore`, `MemoryStore`, `MicrosoftAuthProvider`, `MultiFactorAssertion`, `MultiFactorInfo`, `MultiFactorResolver`, `MultiFactorSession`, `MultiFactorUser`, `OAuthCredential`, `OAuthProvider`, `OidcAuthProvider`, `OperationType`, `PasswordPolicy`, `PasswordStrengthOptions`, `PasswordValidationStatus`, `PhoneAuthCredential`, `PhoneAuthProvider`, `PhoneAuthSnapshot`, `PhoneAuthState`, `PhoneMultiFactorGenerator`, `PlayGamesAuthProvider`, `ProfileUpdate`, `REFRESH_MARGIN_MS`, `RecaptchaChallenge`, `RecaptchaOptions`, `RecaptchaVerifier`, `SDK_VERSION`, `SamlAuthProvider`, `ToAuthCredential`, `TotpMultiFactorGenerator`, `TotpSecret`, `TwitterAuthProvider`, `UserCredential`, `UserInfo`, `UserMetadata`, `VerifyPhoneOptions`, `YahooAuthProvider`, `get_auth`, `initialize_auth`, `parse_action_code_url`, `provider_id`, `recaptcha_view`, `sign_in_method`

Modules: `action`, `auth`, `constants`, `credentials`, `error`, `mfa`, `modular`, `native`, `phone`, `policy`, `providers`, `recaptcha`, `settings`, `store`, `user`, `web`, `wire`

## nsh_firebase_core

`AppCheckTokenRequest`, `AuthScheme`, `Capabilities`, `EmulatedService`, `EmulatorEndpoint`, `EmulatorOptions`, `EventBus`, `EventHub`, `FirebaseApp`, `FirebaseAppConfig`, `FirebaseError`, `FirebaseHost`, `FirebaseOptions`, `FirebaseService`, `HostChannel`, `HostListener`, `ListenerId`, `LogEntry`, `LogLevel`, `NativeHost`, `PureHost`, `RequestHeaderOptions`, `SDK_VERSION`, `Subscription`, `TokenFuture`, `TokenResult`, `WireCall`, `call`, `call_or`, `clear_log_listener`, `default_host`, `delete_app`, `from_config`, `get_app`, `get_apps`, `initialize_app`, `initialize_app_with`, `is_native_supported`, `join_url`, `lock`, `on_log`, `random_bytes`, `send`, `send_within`, `set_default_host`, `set_log_level`, `socket_request`

Modules: `app`, `bus`, `error`, `events`, `host`, `logging`, `options`, `redact`, `stream`, `subscription`, `sync`, `tiered`, `tokens`, `transport`, `utils`, `wire`, `wire_gen`

## nsh_firebase_crashlytics

`Crashlytics`, `ErrorFrame`, `NEEDS_NATIVE_TIER`, `RecordError`, `SDK_VERSION`, `UNAVAILABLE`, `crash_boundary`, `get_crashlytics`, `install_panic_hook`, `is_supported`, `wire`

Modules: `crashlytics`, `panic`, `types`

## nsh_firebase_data_connect

`AnyValue`, `CACHE_MISS`, `CODEC_FAILED`, `CacheSettings`, `CacheStorage`, `CallerSdkType`, `ConnectorConfig`, `DataConnectError`, `DataConnectFieldPathSegment`, `DataConnectListIndexPathSegment`, `DataConnectOperationFailureResponse`, `DataConnectOperationFailureResponseErrorInfo`, `DataConnectSettings`, `DataSource`, `EmulatorSettings`, `FirebaseDataConnect`, `INVALID_ARGUMENT`, `MutationRef`, `OTHER`, `OperationResult`, `Optional`, `OptionalState`, `PARTIAL_ERROR`, `PathSegment`, `QueryFetchPolicy`, `QueryOptions`, `QueryRef`, `QueryResult`, `Timestamp`, `UNAUTHORIZED`, `get_data_connect`

Modules: `cache`, `data_connect`, `error`, `values`, `wire`

## nsh_firebase_database

`DataSnapshot`, `Database`, `DatabaseReference`, `EngineReconnect`, `EventType`, `FirebaseList`, `FirebaseListOptions`, `FirebaseSortedList`, `FrameParser`, `HttpStreams`, `ListenHandle`, `ListenSignals`, `ListenStatus`, `Listener`, `ListenerOptions`, `MockUserToken`, `ORDER_KEY`, `ORDER_PRIORITY`, `ORDER_VALUE`, `OnDisconnect`, `Order`, `Query`, `QueryConstraint`, `QueryConstraintType`, `QueryParams`, `ReconnectClock`, `ReconnectPolicy`, `SDK_VERSION`, `SseEvent`, `StreamSink`, `StreamTask`, `StreamTransport`, `ThenableReference`, `ThreadReconnect`, `TransactionOptions`, `TransactionOutcome`, `TransactionResult`, `WRITE_CANCELLED`, `apply_event`, `child`, `connect_database_emulator`, `enable_logging`, `encode_component`, `end_at`, `end_before`, `equal_to`, `force_long_polling`, `force_web_sockets`, `get`, `get_database`, `get_server_time`, `go_offline`, `go_online`, `increment`, `keep_synced`, `limit_to_first`, `limit_to_last`, `off`, `on_child_added`, `on_child_changed`, `on_child_moved`, `on_child_removed`, `on_disconnect`, `on_value`, `order_by_child`, `order_by_key`, `order_by_priority`, `order_by_value`, `purge_outstanding_writes`, `push`, `push_id`, `query`, `r#ref`, `ref_from_url`, `remove`, `run_transaction`, `server_timestamp`, `set`, `set_logging_enabled`, `set_persistence_cache_size_bytes`, `set_persistence_enabled`, `set_priority`, `set_with_priority`, `sort_children`, `start_after`, `start_at`, `start_listen`, `update`

Modules: `database`, `list`, `listener`, `push`, `query`, `snapshot`, `sse`

## nsh_firebase_firestore

`AggregateField`, `AggregateFunction`, `AggregateOptions`, `AggregateQuery`, `AggregateQuerySnapshot`, `AliasedAggregate`, `AliasedExpression`, `Bytes`, `CollectionReference`, `DEFAULT_DATABASE`, `Direction`, `DistanceMeasure`, `DocSnapshot`, `DocumentChange`, `DocumentChangeType`, `DocumentReference`, `DocumentSnapshot`, `EMULATOR_PORT`, `Expression`, `FieldPath`, `FieldValue`, `Fields`, `Filter`, `FindNearestOptions`, `Firestore`, `FirestoreDataConverter`, `FirestoreQuery`, `FirestoreSettings`, `GeoPoint`, `IntoArguments`, `IntoExpression`, `IntoFieldPath`, `IntoSubject`, `ListenStats`, `LoadBundleTask`, `LoadBundleTaskProgress`, `MockUserToken`, `OrderBy`, `Ordering`, `PRODUCTION_BASE`, `PersistentCacheIndexManager`, `Pipeline`, `PipelineExecuteOptions`, `PipelineResult`, `PipelineSnapshot`, `PipelineSource`, `Query`, `QueryDoc`, `QuerySnapshot`, `SampleOptions`, `SearchOptions`, `Selectable`, `SerdeConverter`, `SetOptions`, `SnapshotListenOptions`, `SnapshotMetadata`, `SortDirection`, `TaskState`, `Timestamp`, `Transaction`, `TransactionOptions`, `Value`, `VectorValue`, `WhereFilter`, `WhereOp`, `WithConverter`, `WriteBatch`, `decode_value`, `encode_value`, `get_firestore`, `initialize_firestore`

Modules: `firestore`, `pipelines`, `wire`

## nsh_firebase_functions

`ABORTED`, `ALREADY_EXISTS`, `CANCELLED`, `CallableStream`, `DATA_LOSS`, `DEADLINE_EXCEEDED`, `DEFAULT_REGION`, `DEFAULT_TIMEOUT`, `EMULATOR_PORT`, `FAILED_PRECONDITION`, `FAILED_TO_PARSE_WRAPPED_NUMBER`, `Functions`, `FunctionsConfig`, `FunctionsError`, `HttpsCallable`, `HttpsCallableOptions`, `INTERNAL`, `INVALID_ARGUMENT`, `NOT_FOUND`, `OK`, `OUT_OF_RANGE`, `PERMISSION_DENIED`, `RESOURCE_EXHAUSTED`, `TokenProvider`, `UNAUTHENTICATED`, `UNAVAILABLE`, `UNIMPLEMENTED`, `UNKNOWN`, `UNSUPPORTED_TYPE`, `callable_url`, `error_for_response`, `get_functions`, `request_body`, `result_from_response`

Modules: `functions`, `serializer`, `stream`, `wire`

## nsh_firebase_in_app_messaging

`Campaign`, `ClickEvent`, `DismissEvent`, `DismissType`, `DisplayErrorEvent`, `ImpressionEvent`, `InAppMessage`, `InAppMessageAction`, `InAppMessageText`, `InAppMessageType`, `InAppMessaging`, `Report`, `Status`, `get_in_app_messaging`

## nsh_firebase_installations

`DELETE`, `DELETE_PENDING_REGISTRATION`, `EngineStore`, `GET_ID`, `GET_TOKEN`, `ID_CHANGED`, `INSTALLATIONS_API_URL`, `INTERNAL_AUTH_VERSION`, `INTERNAL_ERROR`, `INVALID_RESPONSE`, `Installations`, `KeyValueStore`, `MISSING_APP_CONFIG`, `MemoryStore`, `REGISTER_IN_PROGRESS`, `REQUEST_FAILED`, `SDK_VERSION`, `TOKEN_EXPIRATION_BUFFER_MS`, `VALID_FID_PATTERN`, `endpoint`, `generate_fid`, `get_installations`, `is_valid_fid`

Modules: `error`, `fid`, `installations`, `store`, `wire`

## nsh_firebase_messaging

`ApnsTokenType`, `AuthorizationStatus`, `BackgroundResult`, `Event`, `FcmOptions`, `ForegroundPresentationOptions`, `IosPermissions`, `MessageNotification`, `MessagePriority`, `Messaging`, `NEEDS_NATIVE_TIER`, `NotificationAndroid`, `NotificationAndroidPriority`, `NotificationAndroidVisibility`, `NotificationChannel`, `NotificationIos`, `NotificationSettings`, `Permission`, `RemoteMessage`, `RemoteMessageNotification`, `SendErrorEvent`, `TokenOptions`, `get_messaging`, `wire`

Modules: `messaging`, `types`

## nsh_firebase_native

`Events`, `FirebaseNative`, `NativeError`, `NativeEvent`, `available`, `call`, `capabilities`, `install`, `subscribe`

## nsh_firebase_perf

`Aggregate`, `BatchingTransport`, `DEFAULT_CAPACITY`, `HttpLineTransport`, `HttpMetric`, `INITIATOR`, `Monitor`, `MonitorFilter`, `MonitorId`, `NetworkEvent`, `PerfRecord`, `PerfTransport`, `Perfmon`, `SDK_VERSION`, `ScreenTrace`, `Trace`, `TraceRecord`, `aggregate`, `aggregates_by_host`, `aggregates_by_path`, `get_performance`, `instrumented_send`, `is_supported`, `measured_send`, `next_event_id`, `percentile`, `redact_url`, `rows`, `split_host_path`

Modules: `aggregate`, `event`, `instrument`, `monitor`, `perf`, `view`

## nsh_firebase_phone_number_verification

`PhoneNumberVerification`, `VerificationSupportResult`, `VerifiedPhoneNumberTokenResult`, `get_phone_number_verification`, `pnv_error_code`

## nsh_firebase_remote_config

`Clock`, `ConfigUpdate`, `ConfigUpdateObserver`, `CustomSignals`, `FETCH_FAILED`, `FETCH_FAILURE`, `FETCH_SUCCESS`, `FETCH_THROTTLED`, `FETCH_TIMEOUT`, `FORBIDDEN`, `FetchAndActivateResult`, `FetchResponse`, `INVALID_TEMPLATE`, `MESSAGE_INVALID`, `ManualClock`, `NATIVE_FETCH_AND_ACTIVATE`, `NATIVE_GET`, `NATIVE_GET_DEFAULTS`, `NATIVE_SET_DEFAULTS`, `NOT_FETCHED`, `NO_FETCH_YET`, `NativeRemoteConfig`, `RemoteConfig`, `RemoteConfigClient`, `RemoteConfigCondition`, `RemoteConfigInfo`, `RemoteConfigOptions`, `RemoteConfigParameter`, `RemoteConfigSettings`, `RemoteConfigTemplate`, `RemoteConfigValue`, `SDK_VERSION`, `STREAM_ERROR`, `SystemClock`, `THROTTLED`, `Transport`, `UNAVAILABLE`, `ValueSource`, `get_remote_config`, `get_remote_config_with`, `parse_template`

Modules: `client`, `clock`, `codes`, `template`, `transport`

## nsh_firebase_storage

`BUCKET_NOT_FOUND`, `CANCELED`, `CANNOT_SLICE_BLOB`, `CHUNK_SIZE`, `DownloadTask`, `FILE_NOT_FOUND`, `FirebaseStorage`, `INVALID_ARGUMENT`, `INVALID_CHECKSUM`, `INVALID_URL`, `ListOptions`, `ListResult`, `MAX_CHUNK_SIZE`, `MetadataField`, `NO_DEFAULT_BUCKET`, `NO_DOWNLOAD_TOKEN`, `OBJECT_NOT_FOUND`, `ObjectMetadata`, `PROJECT_NOT_FOUND`, `QUOTA_EXCEEDED`, `RETRY_LIMIT_EXCEEDED`, `SERVER_FILE_WRONG_SIZE`, `SettableMetadata`, `StorageListResult`, `StorageRef`, `StorageStream`, `StorageTask`, `StringFormat`, `TaskSnapshot`, `TaskState`, `UNAUTHENTICATED`, `UNAUTHORIZED`, `UNAUTHORIZED_APP`, `UNKNOWN`, `UploadProgress`, `UploadState`, `UploadTask`

Modules: `storage`, `upload`, `wire`
