const { app, BrowserWindow } = require('electron');
app.whenReady().then(() => {
  const win = new BrowserWindow({
    width: 1280,
    height: 720,
    show: false,
    title: 'OP.GG Electron Benchmark',
    webPreferences: {
      contextIsolation: false,
      nodeIntegration: false,
      webSecurity: false,
      backgroundThrottling: false,
    },
  });
  win.loadURL('http://127.0.0.1:5178/index.html');
  win.webContents.on('did-finish-load', () => console.log('electron benchmark loaded'));
});
app.on('window-all-closed', () => {});
