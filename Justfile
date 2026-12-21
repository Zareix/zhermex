set dotenv-load := true

# List available recipes
default:
    @just --list

# Install frontend dependencies (Bun only)
web-install:
    cd web && bun install

# Build embedded frontend into web/dist
build-web:
    cd web && bun install --frozen-lockfile || bun install
    cd web && bun run build

# Build full release binary with embedded webapp
build: build-web
    cargo build --release --bin zhermex

# Build debug binary (reuses existing web/dist)
build-debug:
    cargo build --bin zhermex

# Run backend API server in dev mode
dev-api:
    cargo run --bin zhermex -- serve

# Run frontend Vite dev server (proxies /api -> 127.0.0.1:8787)
dev-web:
    cd web && bun run dev

# Run backend + frontend together in dev mode
dev:
    #!/usr/bin/env bash
    set -euo pipefail
    trap 'kill 0' EXIT
    cargo run --bin zhermex -- serve &
    (cd web && bun run dev) &
    wait

# Run all Rust tests and frontend typecheck
test:
    cargo test --workspace
    cd web && bun run typecheck

# Check formatting, clippy and TS types
check:
    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cd web && bun run format:check
    cd web && bun run lint
    cd web && bun run typecheck

# Format Rust and frontend code
fmt:
    cargo fmt --all
    cd web && bun run format

# Clean build artifacts
clean:
    cargo clean
    rm -rf web/dist

# Format Swift sources for mobile (Apple swift-format)
mobile-fmt:
    env -u SDKROOT -u DEVELOPER_DIR -u CC -u CXX -u LD -u NIX_LDFLAGS -u NIX_CFLAGS_COMPILE swift format format -i -p -r --configuration mobile/.swift-format mobile/Packages/ZhermexCore/Sources mobile/Packages/ZhermexCore/Tests mobile/ios/Shared mobile/ios/Zhermex mobile/ios/ZhermexWidgets

# Check Swift formatting (swift-format) and lint (swift-format lint + SwiftLint)
mobile-check:
    #!/usr/bin/env bash
    set -euo pipefail
    CLEAN_ENV=(env -u SDKROOT -u DEVELOPER_DIR -u CC -u CXX -u LD -u NIX_LDFLAGS -u NIX_CFLAGS_COMPILE)
    SWIFT_DIRS=(mobile/Packages/ZhermexCore/Sources mobile/Packages/ZhermexCore/Tests mobile/ios/Shared mobile/ios/Zhermex mobile/ios/ZhermexWidgets)
    unformatted=()
    while IFS= read -r -d '' file; do
      if ! diff -q "$file" <("${CLEAN_ENV[@]}" swift format format --configuration mobile/.swift-format "$file") >/dev/null; then
        unformatted+=("$file")
      fi
    done < <(find "${SWIFT_DIRS[@]}" -name '*.swift' -print0)
    if ((${#unformatted[@]} > 0)); then
      printf 'Unformatted Swift files (run `just mobile-fmt`):\n' >&2
      printf '  %s\n' "${unformatted[@]}" >&2
      exit 1
    fi
    "${CLEAN_ENV[@]}" swift format lint --strict -p -r --configuration mobile/.swift-format "${SWIFT_DIRS[@]}"
    (cd mobile && swiftlint lint --strict --config .swiftlint.yml)

# Run Swift unit tests for mobile (ZhermexCore)
mobile-test:
    env -u SDKROOT -u DEVELOPER_DIR -u CC -u CXX -u LD -u NIX_LDFLAGS -u NIX_CFLAGS_COMPILE swift test --package-path mobile/Packages/ZhermexCore -Xswiftc -warnings-as-errors

# Build native SwiftUI iOS app for simulator (Debug)
mobile-ios-build:
    env -u SDKROOT -u DEVELOPER_DIR -u CC -u CXX -u LD -u NIX_LDFLAGS -u NIX_CFLAGS_COMPILE xcodebuild -project mobile/ios/Zhermex.xcodeproj -scheme Zhermex -configuration Debug -destination 'generic/platform=iOS Simulator' -derivedDataPath mobile/ios/.build build

# Build native SwiftUI iOS app for simulator (Release)
mobile-ios-release:
    env -u SDKROOT -u DEVELOPER_DIR -u CC -u CXX -u LD -u NIX_LDFLAGS -u NIX_CFLAGS_COMPILE xcodebuild -project mobile/ios/Zhermex.xcodeproj -scheme Zhermex -configuration Release -destination 'generic/platform=iOS Simulator' -derivedDataPath mobile/ios/.build build

# Open iOS project in Xcode
mobile-open:
    open mobile/ios/Zhermex.xcodeproj

# Install desktop (Electron) client dependencies
desktop-install:
    cd desktop && bun install

# Run the Electron desktop client (rebuilds web/dist first)
desktop: build-web
    cd desktop && bun install && bunx electron .

# Export OpenAPI 3.1 JSON specification for the wiki
openapi:
    cargo run --bin zhermex -- openapi -o wiki/openapi.json

# Install wiki (Fumadocs) dependencies
wiki-install:
    cd wiki && (bun install --frozen-lockfile || bun install)

# Run Fumadocs wiki dev server (http://localhost:3000/zhermex/en)
wiki-dev:
    cd wiki && bun run dev

# Build static Fumadocs wiki into wiki/out
wiki-build:
    cd wiki && (bun install --frozen-lockfile || bun install)
    cd wiki && bun run build

# Check wiki types, lint, and formatting
wiki-check:
    cd wiki && bun run types:check
    cd wiki && bun run lint
    cd wiki && bun run format:check
