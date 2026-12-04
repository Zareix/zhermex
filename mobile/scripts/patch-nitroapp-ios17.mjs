// nitro-ui's generated `.nitro/app/Package.swift` hardcodes `.iOS(.v16)`,
// but the app deploys at iOS 17 and the vendored BotAvatarsKit requires 17
// (Observation framework). Run after every `nitro-ui prepare`.
import { readFileSync, writeFileSync } from 'node:fs'

const path = new URL('../.nitro/app/Package.swift', import.meta.url)
const original = readFileSync(path, 'utf8')
const patched = original.replace('platforms: [.iOS(.v16)]', 'platforms: [.iOS(.v17)]')
if (patched !== original) {
  writeFileSync(path, patched)
  console.log('[patch-nitroapp-ios17] bumped NitroUIApp platforms to iOS 17')
}
