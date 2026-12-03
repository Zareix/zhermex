const { contextBridge, ipcRenderer } = require("electron")

contextBridge.exposeInMainWorld("zhermexDesktop", {
  // AppShell version check: desktop version vs the server's /health version.
  getVersion: () => ipcRenderer.invoke("desktop:get-version"),
  // AuthGate: persist the token minted by /auth/login in the OS keychain.
  saveToken: (token) => ipcRenderer.invoke("desktop:save-token", token),
  // Sidebar "Sign out": drop the local token and reopen the onboarding window.
  logout: () => ipcRenderer.invoke("desktop:logout"),
})
