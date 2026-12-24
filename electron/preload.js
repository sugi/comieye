const { contextBridge, ipcRenderer } = require("electron");

contextBridge.exposeInMainWorld("comieyeWindow", { chooseFolders: (title) => ipcRenderer.invoke("choose-folders", title) });
