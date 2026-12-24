const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("comieyeWindow", { chooseFolders: () => ipcRenderer.invoke("choose-folders") });
