const { contextBridge, ipcRenderer } = require("electron")

contextBridge.exposeInMainWorld("zhermexDesktop", {
  // AuthGate: persist the token minted by /auth/login in the OS keychain.
  saveToken: (token) => ipcRenderer.invoke("desktop:save-token", token),
  // Sidebar "Sign out": drop the local token and reopen the onboarding window.
  logout: () => ipcRenderer.invoke("desktop:logout"),
})
