// Zhermex desktop client — thin Electron shell.
// Serves the bundled webapp (web/dist) over a private `app://zhermex` protocol and
// proxies /api/v1/* to the remote Zhermex server with the stored Bearer token.
// No CORS is involved (same origin); the proxy is the only place the stored token
// is attached (the webapp still sees the token of its own /auth/login calls).
const { app, BrowserWindow, Menu, dialog, ipcMain, net, protocol, safeStorage, session, shell } = require("electron")
const { autoUpdater } = require("electron-updater")
const path = require("node:path")
const fs = require("node:fs")
const fsp = require("node:fs/promises")

const DIST_DIR = app.isPackaged
  ? path.join(process.resourcesPath, "web-dist")
  : path.join(__dirname, "..", "web", "dist")
const SCHEME = "app"
const HOST = "zhermex" // app://zhermex/
const DEEP_LINK_SCHEME = "zhermex"
const PROFILE_SLUG_RE = /^[a-zA-Z0-9_-]{1,64}$/

// Parses `zhermex://` deep links (shared with iOS) into an internal webapp path.
function parseDeepLinkToAppPath(rawUrl) {
  if (typeof rawUrl !== "string") return null
  const trimmed = rawUrl.trim()
  if (!/^zhermex:\/\//i.test(trimmed)) return null

  const withoutScheme = trimmed.slice("zhermex://".length)
  const hashIdx = withoutScheme.indexOf("#")
  const withoutHash = hashIdx >= 0 ? withoutScheme.slice(0, hashIdx) : withoutScheme
  const queryIdx = withoutHash.indexOf("?")
  const pathPart = queryIdx >= 0 ? withoutHash.slice(0, queryIdx) : withoutHash
  const queryPart = queryIdx >= 0 ? withoutHash.slice(queryIdx + 1) : ""

  const safeDecode = (s) => {
    try {
      return decodeURIComponent(s.replace(/\+/g, " "))
    } catch {
      return s
    }
  }

  const segments = pathPart
    .split("/")
    .map((s) => safeDecode(s).trim())
    .filter(Boolean)

  const params = new URLSearchParams(queryPart)
  const rawProfile = params.get("profile")?.trim() ?? ""
  const profileQuery =
    rawProfile && PROFILE_SLUG_RE.test(rawProfile)
      ? `?profile=${encodeURIComponent(rawProfile)}`
      : ""

  const route = (segments[0] ?? "new").toLowerCase()
  if (route === "session" || (route === "chat" && segments.length >= 2)) {
    const sid = (segments[1] ?? params.get("id") ?? params.get("session_id") ?? "").trim()
    if (!sid || sid.includes("/") || sid === "." || sid === "..") return null
    return `/sessions/${encodeURIComponent(sid)}${profileQuery}`
  }
  if (route === "new" || route === "chat") {
    const sid = (params.get("session_id") ?? "").trim()
    if (sid && !sid.includes("/") && sid !== "." && sid !== "..") {
      return `/sessions/${encodeURIComponent(sid)}${profileQuery}`
    }
    return `/${profileQuery}`
  }
  return null
}

function findDeepLinkArg(argv) {
  if (!Array.isArray(argv)) return null
  return argv.find((arg) => typeof arg === "string" && /^zhermex:\/\//i.test(arg.trim())) ?? null
}

const MIME = {
  ".html": "text/html",
  ".js": "text/javascript",
  ".mjs": "text/javascript",
  ".css": "text/css",
  ".json": "application/json",
  ".svg": "image/svg+xml",
  ".png": "image/png",
  ".ico": "image/x-icon",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
  ".ttf": "font/ttf",
  ".wasm": "application/wasm",
  ".txt": "text/plain",
}

// --- Local config (userData): server URL in clear, token encrypted by safeStorage ---

const configPath = () => path.join(app.getPath("userData"), "config.json")

function readConfig() {
  try {
    const parsed = JSON.parse(fs.readFileSync(configPath(), "utf8"))
    return parsed && typeof parsed === "object" ? parsed : {}
  } catch {
    return {}
  }
}

function writeConfig(config) {
  fs.mkdirSync(app.getPath("userData"), { recursive: true })
  const file = configPath()
  const tmp = `${file}.tmp`
  // 0600: the file holds the server URL (which the proxy sends the token to) and,
  // without a keychain, the token itself. Rename so a crash never truncates it.
  fs.writeFileSync(tmp, JSON.stringify(config, null, 2), { mode: 0o600 })
  fs.renameSync(tmp, file)
  cachedState = null
}

// Cached config + decrypted token: the proxy would otherwise do a sync disk read
// and a keychain decrypt on the main thread for every single API request.
let cachedState = null

function loadState() {
  if (cachedState) return cachedState
  const config = readConfig()
  let token = null
  if (config.token_enc && safeStorage.isEncryptionAvailable()) {
    try {
      token = safeStorage.decryptString(Buffer.from(config.token_enc, "base64"))
    } catch {
      // fall through: treat as logged out
    }
  }
  if (!token) token = typeof config.token === "string" && config.token ? config.token : null
  cachedState = { config, token }
  return cachedState
}

function getToken() {
  return loadState().token
}

function storeToken(token) {
  const config = readConfig()
  if (safeStorage.isEncryptionAvailable()) {
    config.token_enc = safeStorage.encryptString(token).toString("base64")
    delete config.token
  } else {
    // shortcut: plaintext fallback, OS without a keychain, upgrade to safeStorage when available
    config.token = token
  }
  writeConfig(config)
}

// Best effort: a token we drop locally must not stay usable on the server.
function revokeToken({ config, token }) {
  if (!token || !config.serverUrl) return
  net
    .fetch(`${config.serverUrl}/api/v1/auth/logout`, {
      method: "POST",
      headers: { authorization: `Bearer ${token}` },
      signal: AbortSignal.timeout(5000),
    })
    .catch(() => {}) // offline: nothing better to do, the token still has its server TTL
}

// --- Requests: static files + API proxy ---

async function handleRequest(req) {
  const url = new URL(req.url)
  let pathname
  try {
    pathname = decodeURIComponent(url.pathname)
  } catch {
    pathname = url.pathname // malformed escape: let it 404 instead of failing the request
  }
  if (pathname.startsWith("/api/")) return proxyApi(req, url)
  if (pathname === "/onboarding") {
    const html = await fsp.readFile(path.join(__dirname, "onboarding.html"))
    return new Response(html, { headers: { "content-type": "text/html" } })
  }
  return serveStatic(pathname)
}

async function serveStatic(pathname) {
  let rel = pathname.replace(/^\/+/, "") || "index.html"
  if (rel.endsWith("/")) rel += "index.html"
  let file = path.normalize(path.join(DIST_DIR, rel))
  if (!file.startsWith(DIST_DIR + path.sep)) return new Response("Forbidden", { status: 403 })
  let buf
  try {
    buf = await fsp.readFile(file)
  } catch {
    // SPA fallback: any unknown route serves the app shell
    file = path.join(DIST_DIR, "index.html")
    try {
      buf = await fsp.readFile(file)
    } catch {
      return new Response("Run `just build-web` to generate web/dist first.", { status: 500 })
    }
  }
  const type = MIME[path.extname(file).toLowerCase()] ?? "application/octet-stream"
  return new Response(buf, { headers: { "content-type": type } })
}

const FORWARD_HEADERS = ["content-type", "accept", "x-zhermex-profile"]
const HOP_HEADERS = ["content-encoding", "content-length", "transfer-encoding"]

async function proxyApi(req, url) {
  const { config, token } = loadState()
  if (!config.serverUrl) {
    return new Response("Desktop client is not configured", { status: 503 })
  }
  const headers = new Headers()
  for (const name of FORWARD_HEADERS) {
    const value = req.headers.get(name)
    if (value) headers.set(name, value)
  }
  if (token) headers.set("authorization", `Bearer ${token}`)
  // req.signal: abort the upstream call when the renderer goes away, instead of
  // leaving the upstream request (and its body stream) open.
  const init = { method: req.method, headers, signal: req.signal }
  if (req.method !== "GET" && req.method !== "HEAD") {
    init.body = req.body
    init.duplex = "half"
  }
  let res
  try {
    res = await net.fetch(config.serverUrl + url.pathname + url.search, init)
  } catch (err) {
    console.error("API proxy error:", err)
    // 599: pseudo status understood by the webapp as "server unreachable" (offline banner)
    return new Response("Zhermex server unreachable", { status: 599 })
  }
  const out = new Headers()
  for (const [key, value] of res.headers) {
    if (!HOP_HEADERS.includes(key.toLowerCase())) out.set(key, value)
  }
  return new Response(res.body, { status: res.status, statusText: res.statusText, headers: out })
}

// --- Onboarding: validate URL, login, mint a durable API token, store it ---

async function apiFetch(method, url, body, bearer) {
  const headers = { "content-type": "application/json" }
  if (bearer) headers.authorization = `Bearer ${bearer}`
  const res = await net.fetch(url, {
    method,
    headers,
    body: body ? JSON.stringify(body) : undefined,
    signal: AbortSignal.timeout(20_000), // a hung server must not freeze the onboarding UI
  })
  const data = await res.json().catch(() => null)
  if (!res.ok) {
    throw new Error(data?.error ?? `Server responded ${res.status}`)
  }
  return data
}

const LOOPBACK = ["localhost", "127.0.0.1", "[::1]"]

// Returns the normalized base URL, or throws a message meant for the onboarding form.
function parseServerUrl(raw) {
  const input = String(raw ?? "").trim()
  if (input.length > 2048) throw new Error("Server URL is too long")
  let url
  try {
    url = new URL(input)
  } catch {
    throw new Error("Enter a valid server URL, e.g. https://zhermex.example.com")
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") {
    throw new Error("Enter a server URL starting with http:// or https://")
  }
  // Plain http would send the password in clear text; only allow it on this machine.
  if (url.protocol === "http:" && !LOOPBACK.includes(url.hostname)) {
    throw new Error("Use https:// for a remote server — http:// sends your password in clear text.")
  }
  return url.href.replace(/\/+$/, "") // canonical form: what gets stored and fetched
}

ipcMain.handle("desktop:connect", async (_event, payload) => {
  const { serverUrl, username, password } = payload ?? {}
  const previous = loadState()
  try {
    const base = parseServerUrl(serverUrl)
    if (typeof username !== "string" || typeof password !== "string") {
      throw new Error("Enter your username and password")
    }
    if (!username.trim() || !password) throw new Error("Enter your username and password")

    const status = await apiFetch("GET", `${base}/api/v1/auth/status`)
    if (status?.needs_setup) {
      throw new Error("This server has no account yet — run `zhermex init` / finish setup first.")
    }
    const login = await apiFetch("POST", `${base}/api/v1/auth/login`, {
      username: username.trim(),
      password,
      label: "desktop",
    })
    const created = await apiFetch(
      "POST",
      `${base}/api/v1/auth/tokens`,
      { label: "desktop" },
      login.token,
    )
    if (typeof created?.token !== "string" || !created.token) {
      throw new Error("The server did not return an API token")
    }
    storeToken(created.token)
    writeConfig({ ...readConfig(), serverUrl: base })
    // Switching servers: the token minted for the previous one should not stay valid.
    if (previous.config.serverUrl && previous.config.serverUrl !== base) revokeToken(previous)

    const win = mainWindow
    onboardingWindow?.close()
    // A window already showing the old server must drop its in-memory state.
    if (win) win.webContents.reload()
    else createMainWindow()
    return { username: login.user?.username ?? username.trim() }
  } catch (err) {
    if (err instanceof TypeError) {
      throw new Error("Could not reach the server — check the URL and your connection.")
    }
    throw err
  }
})

ipcMain.handle("desktop:get-version", () => app.getVersion())

ipcMain.handle("desktop:save-token", (_event, token) => {
  // Renderer-supplied: only accept a plausible session token, and only once a
  // server is configured (otherwise there is nothing to authenticate against).
  if (typeof token !== "string" || !token || token.length > 4096) return
  if (!loadState().config.serverUrl) return
  storeToken(token)
})

ipcMain.handle("desktop:logout", () => {
  revokeToken(loadState())
  const config = readConfig()
  delete config.token_enc
  delete config.token
  writeConfig(config)
  if (mainWindow) {
    mainWindow.destroy()
    mainWindow = null
  }
  if (onboardingWindow) {
    onboardingWindow.destroy()
    onboardingWindow = null
  }
  createOnboardingWindow(false)
})

// --- Auto-update (electron-updater over GitHub Releases, issue #23) ---

// Update state mirrored to the renderer (UpdateBanner) via webContents.send;
// get-update-status lets the renderer catch up on mount if it missed a push.
let updateStatus = { state: "idle" }
let updateVersion = null

function broadcastUpdate(status) {
  updateStatus = status
  mainWindow?.webContents.send("desktop:update-status", status)
}

function initAutoUpdater() {
  if (process.env.ZHERMEX_DESKTOP_FAKE_UPDATE) {
    // shortcut: env-only dev helper, no UI surface — canned statuses to exercise the banner
    const version = process.env.ZHERMEX_DESKTOP_FAKE_UPDATE
    setTimeout(() => broadcastUpdate({ state: "available", version }), 500)
    setTimeout(() => broadcastUpdate({ state: "downloading", version, percent: 40 }), 2000)
    setTimeout(() => broadcastUpdate({ state: "downloaded", version }), 3500)
    return
  }
  // Packaged builds only: the installers and the embedded app-update.yml
  // (generated by electron-builder from package.json#build.publish) don't exist in dev.
  if (!app.isPackaged) return
  // Download as soon as a release is found; autoInstallOnAppQuit (default) then
  // applies it on next quit even if the user never clicks "Restart to update".
  autoUpdater.autoDownload = true
  autoUpdater.on("update-available", ({ version }) => {
    updateVersion = version
    broadcastUpdate({ state: "available", version })
  })
  autoUpdater.on("download-progress", ({ percent }) => {
    if (updateStatus.state === "available" || updateStatus.state === "downloading") {
      broadcastUpdate({ state: "downloading", version: updateVersion, percent: Math.round(percent) })
    }
  })
  autoUpdater.on("update-downloaded", ({ version }) => broadcastUpdate({ state: "downloaded", version }))
  autoUpdater.on("update-not-available", () => broadcastUpdate({ state: "idle" }))
  autoUpdater.on("error", (err) => console.error("Auto-update error:", err))
  // Unauthenticated GitHub API (60 req/h/IP): startup + every 4h is safe.
  const check = () => autoUpdater.checkForUpdates().catch((err) => console.error("Update check failed:", err))
  check()
  setInterval(check, 4 * 60 * 60 * 1000)
}

async function checkForUpdatesFromMenu() {
  if (!app.isPackaged) {
    await dialog.showMessageBox({
      type: "info",
      message: "Updates are only checked in packaged builds.",
    })
    return
  }
  try {
    const result = await autoUpdater.checkForUpdates()
    if (result?.updateInfo?.version && result.updateInfo.version !== app.getVersion()) {
      await dialog.showMessageBox({
        type: "info",
        message: `Zhermex ${result.updateInfo.version} is available.`,
        detail: "It downloads automatically and you'll be prompted to restart when ready.",
      })
    } else {
      await dialog.showMessageBox({ type: "info", message: "You're up to date." })
    }
  } catch (err) {
    console.error("Update check failed:", err)
    await dialog.showMessageBox({
      type: "error",
      message: "Couldn't check for updates.",
      detail: String(err?.message ?? err),
    })
  }
}

ipcMain.handle("desktop:get-update-status", () => updateStatus)

ipcMain.handle("desktop:install-update", () => {
  if (updateStatus.state !== "downloaded") return
  try {
    autoUpdater.quitAndInstall()
  } catch (err) {
    console.error("Failed to install update:", err)
  }
})

// --- Windows ---

let mainWindow = null
let onboardingWindow = null
let pendingDeepLink = parseDeepLinkToAppPath(findDeepLinkArg(process.argv))

function handleDeepLink(rawUrl) {
  const targetPath = parseDeepLinkToAppPath(rawUrl)
  if (!targetPath) return
  if (mainWindow && !mainWindow.isDestroyed()) {
    mainWindow
      .loadURL(`app://${HOST}${targetPath}`)
      .catch((err) => console.error("Failed to open deep link:", err))
    if (mainWindow.isMinimized()) mainWindow.restore()
    mainWindow.focus()
    return
  }
  pendingDeepLink = targetPath
  if (app.isReady()) {
    const config = readConfig()
    if (getToken() && config.serverUrl) createMainWindow()
  }
}

// Dev/E2E helper: save a screenshot of the window once painted, then quit.
function maybeDebugCapture(win, name) {
  const dir = process.env.ZHERMEX_DESKTOP_SCREENSHOT
  if (!dir) return
  setTimeout(() => {
    win.webContents
      .capturePage()
      .then((img) => {
        fs.writeFileSync(path.join(dir, `${name}.png`), img.toPNG())
      })
      .catch((err) => console.error("capture failed:", err))
      .finally(() => setTimeout(() => app.quit(), 500))
  }, 3000)
}

// Explicit rather than relying on Electron defaults: the renderer only ever needs
// the preload bridge, never Node.
const WEB_PREFERENCES = {
  contextIsolation: true,
  nodeIntegration: false,
  sandbox: true,
}

// A page loaded in these windows keeps their preload bridge: never let remote
// content replace the app. External links go to the system browser instead.
function lockDownWebContents(contents) {
  const openExternal = (target) => {
    if (/^https?:\/\//.test(target)) shell.openExternal(target).catch(() => {})
  }
  const guard = (event, target) => {
    if (target.startsWith(`app://${HOST}/`)) return
    event.preventDefault()
    openExternal(target)
  }
  contents.on("will-navigate", guard)
  contents.on("will-redirect", guard)
  contents.setWindowOpenHandler(({ url: target }) => {
    openExternal(target)
    return { action: "deny" }
  })
}

function createMainWindow() {
  if (mainWindow) {
    mainWindow.focus()
    return
  }
  mainWindow = new BrowserWindow({
    width: 1280,
    height: 820,
    minWidth: 420,
    minHeight: 480,
    // macOS: no title bar (traffic lights only); the web app provides drag regions.
    ...(process.platform === "darwin" ? { titleBarStyle: "hiddenInset" } : {}),
    title: "Zhermex",
    show: false,
    webPreferences: { ...WEB_PREFERENCES, preload: path.join(__dirname, "preload.cjs") },
  })
  mainWindow.once("ready-to-show", () => {
    mainWindow.show()
    maybeDebugCapture(mainWindow, "desktop-main")
  })
  mainWindow.on("closed", () => {
    mainWindow = null
  })
  lockDownWebContents(mainWindow.webContents)
  const initialPath = pendingDeepLink ?? "/"
  pendingDeepLink = null
  // Unhandled rejections are fatal in the main process: a failed load must not
  // take the app down (e.g. web/dist not built).
  mainWindow
    .loadURL(`app://${HOST}${initialPath}`)
    .catch((err) => console.error("Failed to load app:", err))
}

function createOnboardingWindow(cancelable) {
  if (onboardingWindow) {
    onboardingWindow.focus()
    return
  }
  const config = readConfig()
  const params = new URLSearchParams({
    cancelable: cancelable ? "1" : "0",
    server: config.serverUrl ?? "",
  })
  onboardingWindow = new BrowserWindow({
    width: 460,
    height: 580,
    resizable: false,
    minimizable: false,
    maximizable: false,
    fullscreenable: false,
    title: "Connect to Zhermex",
    show: false,
    webPreferences: {
      ...WEB_PREFERENCES,
      preload: path.join(__dirname, "preload-onboarding.cjs"),
    },
  })
  onboardingWindow.setMenuBarVisibility(false)
  onboardingWindow.once("ready-to-show", () => {
    onboardingWindow.show()
    maybeDebugCapture(onboardingWindow, "desktop-onboarding")
  })
  onboardingWindow.on("closed", () => {
    onboardingWindow = null
  })
  lockDownWebContents(onboardingWindow.webContents)
  onboardingWindow
    .loadURL(`app://${HOST}/onboarding?${params.toString()}`)
    .catch((err) => console.error("Failed to load onboarding:", err))
}

function buildMenu() {
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      {
        label: app.name,
        submenu: [
          { role: "about" },
          { label: "Check for Updates…", click: () => checkForUpdatesFromMenu() },
          { type: "separator" },
          { role: "hide" },
          { role: "unhide" },
          { type: "separator" },
          { role: "quit" },
        ],
      },
      {
        label: "Connection",
        submenu: [
          {
            label: "Switch Server…",
            accelerator: "CmdOrCtrl+,",
            click: () => createOnboardingWindow(true),
          },
        ],
      },
      { role: "editMenu" },
      { role: "viewMenu" },
      { role: "windowMenu" },
    ]),
  )
}

// --- Boot ---

protocol.registerSchemesAsPrivileged([
  { scheme: SCHEME, privileges: { standard: true, secure: true, supportFetchAPI: true, stream: true } },
])

// Resolve userData BEFORE the single-instance lock: the lock is keyed on the
// userData path, so a dev/E2E instance (ZHERMEX_DESKTOP_USER_DATA) must not
// collide with an installed production app.
const envUserData = process.env.ZHERMEX_DESKTOP_USER_DATA
if (envUserData) app.setPath("userData", envUserData)

// Register custom URL protocol (`zhermex://`) for notification & OS deep links.
if (process.defaultApp && process.argv.length >= 2) {
  app.setAsDefaultProtocolClient(DEEP_LINK_SCHEME, process.execPath, [
    path.resolve(process.argv[1]),
  ])
} else {
  app.setAsDefaultProtocolClient(DEEP_LINK_SCHEME)
}

// macOS delivers protocol URLs via open-url (including cold launches before ready).
app.on("open-url", (event, rawUrl) => {
  event.preventDefault()
  handleDeepLink(rawUrl)
})

// A second instance would race the first one on config.json and show duplicate
// windows: focus the existing window instead (and forward any zhermex:// URL).
const singleInstance = app.requestSingleInstanceLock()
if (!singleInstance) app.quit()
else {
  app.on("second-instance", (_event, argv) => {
    const deepLink = findDeepLinkArg(argv)
    if (deepLink) {
      handleDeepLink(deepLink)
      return
    }
    const win = mainWindow ?? onboardingWindow
    if (!win) return
    if (win.isMinimized()) win.restore()
    win.focus()
  })
}

app.whenReady().then(() => {
  if (!singleInstance) return
  // Test/E2E hook: isolate userData and pre-seed the connection without onboarding.
  // shortcut: env-only dev helper, no UI surface
  let config = readConfig()
  const envServer = process.env.ZHERMEX_DESKTOP_SERVER_URL
  if (envServer && !config.serverUrl) {
    config = { ...config, serverUrl: envServer.trim().replace(/\/+$/, "") }
    writeConfig(config)
  }
  const bootstrapToken = process.env.ZHERMEX_DESKTOP_BOOTSTRAP_TOKEN
  if (bootstrapToken && !getToken()) storeToken(bootstrapToken)

  // Local content only: camera, mic, geolocation, notifications… stay denied.
  session.defaultSession.setPermissionRequestHandler((_contents, permission, callback) =>
    callback(permission === "clipboard-sanitized-write"),
  )

  protocol.handle(SCHEME, handleRequest)
  buildMenu()

  config = readConfig()
  if (getToken() && config.serverUrl) createMainWindow()
  else createOnboardingWindow(false)

  initAutoUpdater()

  app.on("activate", () => {
    if (mainWindow || onboardingWindow) return
    const current = readConfig()
    if (getToken() && current.serverUrl) createMainWindow()
    else createOnboardingWindow(false)
  })
})

app.on("window-all-closed", () => {
  if (process.platform !== "darwin") app.quit()
})
