// swift-tools-version: 6.1
import PackageDescription

let package = Package(
    name: "NshFirebase",
    platforms: [
        .iOS(.v15),
    ],
    products: [
        .library(name: "NshFirebase", targets: ["NshFirebase"]),
        .library(
            name: "NshFirebaseNative",
            targets: [
                "NshFirebaseBridge",
                "NshFirebaseAnalytics",
                "NshFirebaseCrashlytics",
                "NshFirebaseMessaging",
            ]),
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
                .product(name: "FirebaseCore", package: "firebase-ios-sdk"),
                .product(name: "FirebaseMessaging", package: "firebase-ios-sdk"),
                .product(name: "FirebaseAnalytics", package: "firebase-ios-sdk"),
                .product(
                    name: "FirebasePerformance", package: "firebase-ios-sdk",
                    condition: .when(platforms: [.iOS])),
                .product(name: "FirebaseFirestore", package: "firebase-ios-sdk"),
                .product(name: "FirebaseRemoteConfig", package: "firebase-ios-sdk"),
                .product(name: "FirebaseCrashlytics", package: "firebase-ios-sdk"),
                .product(name: "FirebaseInstallations", package: "firebase-ios-sdk"),
                .product(name: "FirebaseAppCheck", package: "firebase-ios-sdk"),
                .product(name: "FirebaseFunctions", package: "firebase-ios-sdk"),
            ],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(name: "NshFirebaseShim"),
        .target(
            name: "NshFirebaseBridge",
            dependencies: [
                "NshFirebaseShim",
                .product(name: "FirebaseCore", package: "firebase-ios-sdk"),
                .product(name: "FirebaseInstallations", package: "firebase-ios-sdk"),
            ],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(
            name: "NshFirebaseAnalytics",
            dependencies: [
                "NshFirebaseBridge",
                .product(name: "FirebaseAnalytics", package: "firebase-ios-sdk"),
            ],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(
            name: "NshFirebaseCrashlytics",
            dependencies: [
                "NshFirebaseBridge",
                .product(name: "FirebaseCrashlytics", package: "firebase-ios-sdk"),
            ],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        .target(
            name: "NshFirebaseMessaging",
            dependencies: [
                "NshFirebaseBridge",
                .product(name: "FirebaseMessaging", package: "firebase-ios-sdk"),
            ],
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
