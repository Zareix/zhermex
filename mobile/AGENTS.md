# Zhermex iOS App (SwiftUI)

Native iOS 26+ SwiftUI client written in Swift 6 (`SWIFT_DEFAULT_ACTOR_ISOLATION = MainActor` on the app target).

## Structure

- `Packages/ZhermexCore/` — Pure Swift 6 SPM library (Codable models, `ZhermexAPIClient`, resilient `SessionStreamStore` + `SessionStreamClient` SSE engine, streaming `MarkdownParser` + `SyntaxHighlighter`, Keychain + UserDefaults `SettingsStore`, deep links, tool & duration helpers) with Swift Testing suite (`just mobile-test`).
- `ThinkingOrbsKit` & `BotAvatarsKit` — Remote SwiftPM products from `https://github.com/Jakubantalik/Libraries.dev` (branch `main`).
- `ios/Zhermex.xcodeproj` — Xcode project using `PBXFileSystemSynchronizedRootGroup` on `ios/Zhermex/` (any `.swift` file added under `ios/Zhermex/` is picked up automatically).
- `ios/Zhermex/App/` — `@main ZhermexApp`, `AuthStore`, `AppRouter`, `Theme` (Stone Light/Dark/System palette).
- `ios/Zhermex/Components/` — Shared SwiftUI components (`MarkdownContentView`, `CollapsibleBlock`, `GlassButton`, `ZhermexBotAvatar`, `ZhermexThinkingOrb`, `RemoteAttachmentImage`, `ToolIconView`).
- `ios/Zhermex/Features/` — `Auth/`, `Chat/`, `Crons/`, `Settings/` views & sheets.
- `ios/Zhermex/Intents/` — Siri Shortcuts / App Intents (`AskZhermexIntent`, `OpenNewChatIntent`, `OpenSessionIntent`).

## Commands

```bash
just mobile-test         # Run ZhermexCore Swift Testing suite
just mobile-ios-build    # Build Debug for iOS Simulator
just mobile-ios-release  # Build Release for iOS Simulator
just mobile-open         # Open Zhermex.xcodeproj in Xcode
```
