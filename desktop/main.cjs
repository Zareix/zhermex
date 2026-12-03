// Zhermex desktop client — thin Electron shell.
// Serves the bundled webapp (web/dist) over a private `app://zhermex` protocol and
// proxies /api/v1/* to the remote Zhermex server with the stored Bearer token.
// The token never reaches the renderer and no CORS is involved (same origin).
const { app, BrowserWindow, Menu, ipcMain, net, protocol, safeStorage, shell } = require("electron")
const path = require("node:path")
const fs = require("node:fs")
const fsp = require("node:fs/promises")

const DIST_DIR = app.isPackaged
  ? path.join(process.resourcesPath, "web-dist")
  : path.join(__dirname, "..", "web", "dist")
const SCHEME = "app"
const HOST = "zhermex" // app://zhermex/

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
    return JSON.parse(fs.readFileSync(configPath(), "utf8"))
  } catch {
    return {}
  }
}

function writeConfig(config) {
  fs.mkdirSync(app.getPath("userData"), { recursive: true })
  fs.writeFileSync(configPath(), JSON.stringify(config, null, 2))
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

function getToken() {
  const config = readConfig()
  if (config.token_enc && safeStorage.isEncryptionAvailable()) {
    try {
      return safeStorage.decryptString(Buffer.from(config.token_enc, "base64"))
    } catch {
      // fall through: treat as logged out
    }
  }
  return typeof config.token === "string" && config.token ? config.token : null
}

// --- Requests: static files + API proxy ---

async function handleRequest(req) {
  const url = new URL(req.url)
  const pathname = decodeURIComponent(url.pathname)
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
  if (!file.startsWith(DIST_DIR)) return new Response("Forbidden", { status: 403 })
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
  const config = readConfig()
  if (!config.serverUrl) {
    return new Response("Desktop client is not configured", { status: 503 })
  }
  const headers = new Headers()
  for (const name of FORWARD_HEADERS) {
    const value = req.headers.get(name)
    if (value) headers.set(name, value)
  }
  const token = getToken()
  if (token) headers.set("authorization", `Bearer ${token}`)
  const init = { method: req.method, headers }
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
  })
  const data = await res.json().catch(() => null)
  if (!res.ok) {
    throw new Error(data?.error ?? `Server responded ${res.status}`)
  }
  return data
}

ipcMain.handle("desktop:connect", async (_event, payload) => {
  const { serverUrl, username, password } = payload ?? {}
  const base = String(serverUrl ?? "").trim().replace(/\/+$/, "")
  try {
    if (!/^https?:\/\//.test(base)) {
      throw new Error("Enter a server URL starting with http:// or https://")
    }
    if (!username || !password) throw new Error("Enter your username and password")

    const status = await apiFetch("GET", `${base}/api/v1/auth/status`)
    if (status?.needs_setup) {
      throw new Error("This server has no account yet — run `zhermex init` / finish setup first.")
    }
    const login = await apiFetch("POST", `${base}/api/v1/auth/login`, {
      username,
      password,
      label: "desktop",
    })
    const created = await apiFetch(
      "POST",
      `${base}/api/v1/auth/tokens`,
      { label: "desktop" },
      login.token,
    )
    storeToken(created.token)
    writeConfig({ ...readConfig(), serverUrl: base })

    onboardingWindow?.close()
    createMainWindow()
    return { username: login.user?.username ?? username }
  } catch (err) {
    if (err instanceof TypeError) {
      throw new Error("Could not reach the server — check the URL and your connection.")
    }
    throw err
  }
})

ipcMain.handle("desktop:save-token", (_event, token) => {
  if (typeof token === "string" && token) storeToken(token)
})

ipcMain.handle("desktop:logout", () => {
  const config = readConfig()
  delete config.token_enc
  delete config.token
  writeConfig(config)
  if (mainWindow) {
    mainWindow.destroy()
    mainWindow = null
  }
  createOnboardingWindow(false)
})

// --- Windows ---

let mainWindow = null
let onboardingWindow = null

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
    title: "Zhermex",
    show: false,
    webPreferences: { preload: path.join(__dirname, "preload.cjs") },
  })
  mainWindow.once("ready-to-show", () => {
    mainWindow.show()
    maybeDebugCapture(mainWindow, "desktop-main")
  })
  mainWindow.on("closed", () => {
    mainWindow = null
  })
  // Open external links in the system browser, never inside the app window.
  mainWindow.webContents.setWindowOpenHandler(({ url: target }) => {
    if (/^https?:\/\//.test(target)) shell.openExternal(target)
    return { action: "deny" }
  })
  mainWindow.loadURL(`app://${HOST}/`)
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
    webPreferences: { preload: path.join(__dirname, "preload-onboarding.cjs") },
  })
  onboardingWindow.setMenuBarVisibility(false)
  onboardingWindow.once("ready-to-show", () => {
    onboardingWindow.show()
    maybeDebugCapture(onboardingWindow, "desktop-onboarding")
  })
  onboardingWindow.on("closed", () => {
    onboardingWindow = null
  })
  onboardingWindow.loadURL(`app://${HOST}/onboarding?${params.toString()}`)
}

function buildMenu() {
  Menu.setApplicationMenu(
    Menu.buildFromTemplate([
      {
        label: app.name,
        submenu: [
          { role: "about" },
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

app.whenReady().then(() => {
  // Test/E2E hook: isolate userData and pre-seed the connection without onboarding.
  // shortcut: env-only dev helper, no UI surface
  const envUserData = process.env.ZHERMEX_DESKTOP_USER_DATA
  if (envUserData) app.setPath("userData", envUserData)
  let config = readConfig()
  const envServer = process.env.ZHERMEX_DESKTOP_SERVER_URL
  if (envServer && !config.serverUrl) {
    config = { ...config, serverUrl: envServer.trim().replace(/\/+$/, "") }
    writeConfig(config)
  }
  const bootstrapToken = process.env.ZHERMEX_DESKTOP_BOOTSTRAP_TOKEN
  if (bootstrapToken && !getToken()) storeToken(bootstrapToken)

  protocol.handle(SCHEME, handleRequest)
  buildMenu()

  config = readConfig()
  if (getToken() && config.serverUrl) createMainWindow()
  else createOnboardingWindow(false)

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
