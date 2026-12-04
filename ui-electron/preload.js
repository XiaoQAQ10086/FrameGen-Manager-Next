const { contextBridge, ipcRenderer } = require('electron');

contextBridge.exposeInMainWorld('fgm', {
  call: (name, payload) => ipcRenderer.invoke('fgm:call', name, payload),
  openUrl: (url) => ipcRenderer.invoke('fgm:openUrl', url),
  quit: () => ipcRenderer.invoke('fgm:quit'),
  windowControl: (action) => ipcRenderer.invoke('fgm:window', action),
  setWindowTheme: (theme) => ipcRenderer.invoke('fgm:theme', theme),
  perf: (entry) => ipcRenderer.send('fgm:perf', entry),
  feedbackSubmit: (payload) => ipcRenderer.invoke('fgm:feedbackSubmit', payload),
  feedbackHistory: (payload) => ipcRenderer.invoke('fgm:feedbackHistory', payload),
  feedbackDelete: (id) => ipcRenderer.invoke('fgm:feedbackDelete', id),
});
