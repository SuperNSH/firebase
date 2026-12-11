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
            ],
            path: "Tests",
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [.unsafeFlags(["-ObjC"])]
        ),
    ]
)
