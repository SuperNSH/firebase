// swift-tools-version: 6.1
import PackageDescription

let iOSOnly: TargetDependencyCondition? = .when(platforms: [.iOS])
let swift5: [SwiftSetting] = [.swiftLanguageMode(.v5)]

func firebase(_ name: String, _ condition: TargetDependencyCondition? = nil) -> Target.Dependency {
    .product(name: name, package: "firebase-ios-sdk", condition: condition)
}

let package = Package(
    name: "NshFirebase",
    platforms: [
        .iOS(.v15),
        .macOS(.v14),
    ],
    products: [
        .library(name: "NshFirebase", targets: ["NshFirebase"]),
        .library(
            name: "NshFirebaseNative",
            targets: [
                "NshFirebaseBridge",
                "NshFirebaseAnalytics",
                "NshFirebaseAppCheck",
                "NshFirebaseCrashlytics",
                "NshFirebaseMessaging",
                "NshFirebasePerf",
                "NshFirebaseRemoteConfig",
            ]),
        .library(name: "NshFirebaseAppDistribution", targets: ["NshFirebaseAppDistribution"]),
        .library(name: "NshFirebaseAuthUi", targets: ["NshFirebaseAuthUi"]),
        .library(name: "NshFirebaseInAppMessaging", targets: ["NshFirebaseInAppMessaging"]),
        .library(name: "NshFirebasePhoneAuth", targets: ["NshFirebasePhoneAuth"]),
    ],
    dependencies: [
        .package(
            url: "https://github.com/firebase/firebase-ios-sdk.git", exact: "13.1.1",
            traits: ["Firestore"]),
    ],
    targets: [
        .target(
            name: "NshFirebase",
            dependencies: [
                "NshFirebaseBridge",
                "NshFirebaseAnalytics",
                "NshFirebaseAppCheck",
                "NshFirebaseCrashlytics",
                "NshFirebaseMessaging",
                "NshFirebasePerf",
                "NshFirebaseRemoteConfig",
                firebase("FirebaseCore"),
                firebase("FirebaseMessaging"),
                firebase("FirebaseFirestore"),
                firebase("FirebaseAppCheck"),
                firebase("FirebaseFunctions"),
            ],
            swiftSettings: swift5
        ),
        .target(name: "NshFirebaseShim"),
        .target(
            name: "NshFirebaseBridge",
            dependencies: [
                "NshFirebaseShim",
                firebase("FirebaseCore"),
                firebase("FirebaseInstallations"),
            ],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebaseAnalytics",
            dependencies: ["NshFirebaseBridge", firebase("FirebaseAnalytics")],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebaseAppCheck",
            dependencies: ["NshFirebaseBridge", firebase("FirebaseAppCheck")],
            swiftSettings: swift5,
            linkerSettings: [.linkedFramework("DeviceCheck")]
        ),
        .target(
            name: "NshFirebaseAppDistribution",
            dependencies: [
                "NshFirebaseBridge",
                firebase("FirebaseAppDistribution-Beta", iOSOnly),
            ],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebaseAuthUi",
            dependencies: ["NshFirebaseBridge"],
            swiftSettings: swift5,
            linkerSettings: [
                .linkedFramework("AuthenticationServices"),
                .linkedFramework("GameKit"),
            ]
        ),
        .target(
            name: "NshFirebaseCrashlytics",
            dependencies: ["NshFirebaseBridge", firebase("FirebaseCrashlytics")],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebaseInAppMessaging",
            dependencies: [
                "NshFirebaseBridge",
                firebase("FirebaseInAppMessaging-Beta", iOSOnly),
            ],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebaseMessaging",
            dependencies: ["NshFirebaseBridge", firebase("FirebaseMessaging")],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebasePerf",
            dependencies: ["NshFirebaseBridge", firebase("FirebasePerformance", iOSOnly)],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebasePhoneAuth",
            dependencies: ["NshFirebaseBridge", firebase("FirebaseAuth")],
            swiftSettings: swift5
        ),
        .target(
            name: "NshFirebaseRemoteConfig",
            dependencies: ["NshFirebaseBridge", firebase("FirebaseRemoteConfig")],
            swiftSettings: swift5
        ),
    ]
)
