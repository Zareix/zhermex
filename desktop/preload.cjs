const { contextBridge, ipcRenderer } = require("electron")

contextBridge.exposeInMainWorld("zhermexDesktop", {
  // AppShell version check: desktop version vs the server's /health version.
  getVersion: () => ipcRenderer.invoke("desktop:get-version"),
  // AuthGate: persist the token minted by /auth/login in the OS keychain.
  saveToken: (token) => ipcRenderer.invoke("desktop:save-token", token),
  // Sidebar "Sign out": drop the local token and reopen the onboarding window.
  logout: () => ipcRenderer.invoke("desktop:logout"),
  // Auto-update banner: last known state + live pushes from the shell.
  getUpdateStatus: () => ipcRenderer.invoke("desktop:get-update-status"),
  installUpdate: () => ipcRenderer.invoke("desktop:install-update"),
  onUpdateStatus: (callback) => {
    const listener = (_event, status) => callback(status)
    ipcRenderer.on("desktop:update-status", listener)
    return () => ipcRenderer.removeListener("desktop:update-status", listener)
  },
})
