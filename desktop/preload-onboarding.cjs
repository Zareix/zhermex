const { contextBridge, ipcRenderer } = require("electron")

contextBridge.exposeInMainWorld("desktopOnboarding", {
  connect: (payload) => ipcRenderer.invoke("desktop:connect", payload),
})
