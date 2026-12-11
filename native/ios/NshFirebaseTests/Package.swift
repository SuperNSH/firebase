// swift-tools-version: 6.1
import PackageDescription

let package = Package(
    name: "NshFirebaseTests",
    platforms: [
        .iOS(.v15),
    ],
    dependencies: [
        .package(path: "../NshFirebase"),
    ],
    targets: [
        .testTarget(
            name: "NshFirebaseTests",
            dependencies: [
                .product(name: "NshFirebase", package: "NshFirebase"),
                .product(name: "NshFirebaseNative", package: "NshFirebase"),
                .product(name: "NshFirebaseAppDistribution", package: "NshFirebase"),
                .product(name: "NshFirebaseAuthUi", package: "NshFirebase"),
                .product(name: "NshFirebaseInAppMessaging", package: "NshFirebase"),
                .product(name: "NshFirebasePhoneAuth", package: "NshFirebase"),
            ],
            path: "Tests",
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [.unsafeFlags(["-ObjC"])]
        ),
    ]
)
