// swift-tools-version: 6.2
import PackageDescription

let package = Package(
  name: "ZhermexCore",
  platforms: [
    .iOS(.v26),
    .macOS(.v15),
  ],
  products: [
    .library(
      name: "ZhermexCore",
      targets: ["ZhermexCore"]
    )
  ],
  targets: [
    .target(
      name: "ZhermexCore",
      swiftSettings: [
        .swiftLanguageMode(.v6)
      ]
    ),
    .testTarget(
      name: "ZhermexCoreTests",
      dependencies: ["ZhermexCore"],
      swiftSettings: [
        .swiftLanguageMode(.v6)
      ]
    ),
  ]
)
