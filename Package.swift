// swift-tools-version: 6.4
// The swift-tools-version declares the minimum version of Swift required to build this package.

import PackageDescription

let package = Package(
    name: "Voila",
    platforms: [.macOS(.v15)],
    dependencies: [
        .package(path: "../Vivace"),
    ],
    targets: [
        // Targets are the basic building blocks of a package, defining a module or a test suite.
        // Targets can depend on other targets in this package and products from dependencies.
        .executableTarget(
            name: "Voila",
            dependencies: [
                .product(name: "Vivace", package: "Vivace"),
                .product(name: "Vivid", package: "Vivace"),
            ],
            swiftSettings: [
                .enableUpcomingFeature("ApproachableConcurrency"),
            ],
        ),
        .testTarget(
            name: "VoilaTests",
            dependencies: [
                "Voila",
                .product(name: "Vivace", package: "Vivace"),
                .product(name: "Vivid", package: "Vivace"),
            ],
            swiftSettings: [
                .enableUpcomingFeature("ApproachableConcurrency"),
            ],
        ),
    ]
)
