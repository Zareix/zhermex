import Prism from 'prismjs'

// Ensure Prism is reachable on globalThis before side-effect language definitions execute
// on Hermes (where `window` is absent and Prism's internal `_self` falls back to `{}`).
const globalRecord = globalThis as Record<string, unknown>
globalRecord.Prism = Prism

export { Prism }
