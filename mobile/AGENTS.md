# Zhermex iOS App (SwiftUI)

Native iOS 26+ SwiftUI client written in Swift 6 (`SWIFT_DEFAULT_ACTOR_ISOLATION = MainActor` on the app target).

## Structure

- `Packages/ZhermexCore/` — Pure Swift 6 SPM library (Codable models, `ZhermexAPIClient`, resilient `SessionStreamStore` + `SessionStreamClient` SSE engine, streaming `MarkdownParser` + `SyntaxHighlighter`, Keychain + UserDefaults `SettingsStore`, deep links, tool & duration helpers) with Swift Testing suite (`just mobile-test`).
- `ThinkingOrbsKit` & `BotAvatarsKit` — Remote SwiftPM products from `https://github.com/Jakubantalik/Libraries.dev` (branch `main`).
- `ios/Zhermex.xcodeproj` — Xcode project using `PBXFileSystemSynchronizedRootGroup` on `ios/Zhermex/` (any `.swift` file added under `ios/Zhermex/` is picked up automatically).
- `ios/Zhermex/App/` — `@main ZhermexApp`, `AuthStore`, `AppRouter`, `Theme` (Stone Light/Dark/System palette).
- `ios/Zhermex/Components/` — Shared SwiftUI components (`MarkdownContentView`, `SelectTextSheet`, `MermaidDiagramView`, `MathContentView`, `HtmlAttachmentView`, `CollapsibleBlock`, `ToolCallGroupView`, `GlassButton`, `ZhermexBotAvatar`, `ZhermexThinkingOrb`, `RemoteAttachmentImage`, `ToolIconView`).
- `ios/Zhermex/Resources/` — Offline self-contained HTML renderers (`mermaid-renderer.html` powered by `pele`, `math-renderer.html` powered by `katex` with inlined `.woff2` fonts), regenerated from workspace `node_modules` via `bun mobile/scripts/build-renderers.mjs`.
- `ios/Zhermex/Features/` — `Auth/`, `Chat/`, `Crons/`, `Settings/` views & sheets.
- `ios/Zhermex/Intents/` — Siri Shortcuts / App Intents (`AskZhermexIntent`, `OpenNewChatIntent`, `OpenSessionIntent`).
- `ios/Zhermex/App/LiveActivityManager.swift` — Live Activities ActivityKit (run start/update/end, push token registration, foreground local updates, APNs background relay).
- `ios/ZhermexWidgets/` — Widget Extension target `com.raphaelgc.zhermex.widgets` (Lock Screen + Dynamic Island Live Activity views).
- `ios/Shared/RunActivityAttributes.swift` — `ActivityAttributes` + `ContentState` shared between the app and widget targets.

## Commands

```bash
just mobile-fmt          # Format Swift sources with Apple swift-format (mobile/.swift-format)
just mobile-check        # Verify swift-format + swift-format lint + SwiftLint (--strict)
just mobile-test         # Run ZhermexCore Swift Testing suite (-warnings-as-errors)
just mobile-ios-build    # Build Debug for iOS Simulator (SWIFT_TREAT_WARNINGS_AS_ERRORS=YES)
just mobile-ios-release  # Build Release for iOS Simulator (SWIFT_TREAT_WARNINGS_AS_ERRORS=YES)
just mobile-open         # Open Zhermex.xcodeproj in Xcode
```
