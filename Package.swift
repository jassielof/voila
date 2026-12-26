// swift-tools-version: 6.4
// The swift-tools-version declares the minimum version of Swift required to build this package.

import PackageDescription

let rustLibDir = "\(Context.packageDirectory)/Native/typst-syntax-ffi/target/release"

let package = Package(
    name: "Voila",
    platforms: [.macOS(.v15)],
    products: [
        .executable(
            name: "voila",
            targets: ["Voila"]
        ),
    ],
    dependencies: [
        .package(path: "../Vivace"),
    ],
    targets: [
        .target(
            name: "CTypstSyntax",
            path: "Sources/CTypstSyntax",
            publicHeadersPath: "include",
            linkerSettings: [
                .unsafeFlags(["-L\(rustLibDir)"]),
                .linkedLibrary("typst_syntax_ffi"),
                .linkedLibrary("ntdll", .when(platforms: [.windows])),
                .linkedLibrary("userenv", .when(platforms: [.windows])),
                .linkedLibrary("bcrypt", .when(platforms: [.windows])),
                .linkedLibrary("ws2_32", .when(platforms: [.windows])),
            ]
        ),
        .executableTarget(
            name: "Voila",
            dependencies: [
                "CTypstSyntax",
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
