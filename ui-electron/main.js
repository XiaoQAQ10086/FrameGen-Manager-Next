const { app, BrowserWindow, ipcMain, nativeTheme, screen, shell } = require('electron');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');
const { performance } = require('node:perf_hooks');

app.commandLine.appendSwitch('js-flags', '--max-semi-space-size=8');
app.commandLine.appendSwitch('disable-background-networking');
app.commandLine.appendSwitch('disable-component-update');
app.commandLine.appendSwitch('disable-features', 'Autofill,Translate,MediaRouter');

const packaged = app.isPackaged;
if (!packaged) app.commandLine.appendSwitch('force-renderer-accessibility');
const appRoot = packaged ? path.dirname(process.execPath) : path.resolve(__dirname, '..');
const portable = packaged && fs.existsSync(path.join(appRoot, 'portable.flag'));
const localData = path.join(process.env.LOCALAPPDATA || appRoot, 'FrameGen-Manager-Next');

function migrateData(source, target) {
  if (!fs.existsSync(source)) return;
  const names = ['config', 'library', 'logs', 'state', 'cache', 'backups', 'packs'];
  fs.mkdirSync(target, { recursive: true });
  for (const name of names) {
    const from = path.join(source, name);
    const to = path.join(target, name);
    if (!fs.existsSync(from) || fs.existsSync(to)) continue;
    try {
      fs.renameSync(from, to);
    } catch {
      try {
        fs.cpSync(from, to, { recursive: true });
      } catch {}
    }
  }
}

if (packaged) {
  // Portable C# 2.x kept state in <app>\data; portable Electron uses
  // <app>\userdata. Installed builds share %LOCALAPPDATA%\FrameGen-Manager-Next
  // with C# 2.x, so old deployments stay visible after the upgrade.
  if (portable) migrateData(path.join(appRoot, 'data'), path.join(appRoot, 'userdata'));
  else {
    migrateData(path.join(appRoot, 'data'), localData);
    migrateData(path.join(appRoot, 'userdata'), localData);
  }
}
process.env.FGM_DATA_DIR ||= packaged
  ? (portable ? path.join(appRoot, 'userdata') : localData)
  : path.join(__dirname, 'data');
process.env.FGM_PACKS_DIR ||= path.join(appRoot, 'packs');

const LIGHT_WINDOW_BACKGROUND = '#F3F6FB';
const DARK_WINDOW_BACKGROUND = '#0D141F';

function settingsTheme() {
  try {
    const settings = JSON.parse(
      fs.readFileSync(path.join(process.env.FGM_DATA_DIR, 'config', 'app.json'), 'utf8'),
    );
    return settings.theme === 'dark' || settings.theme === 'light' ? settings.theme : 'system';
  } catch {
    return 'system';
  }
}

function themedWindowBackground(theme = settingsTheme()) {
  const dark = theme === 'dark' || (theme === 'system' && nativeTheme.shouldUseDarkColors);
  return dark ? DARK_WINDOW_BACKGROUND : LIGHT_WINDOW_BACKGROUND;
}

const native = require(path.join(__dirname, 'native', 'fgm_node.node'));
const { getElevatedSpoofMode, runElevatedSpoof, elevateSpoof } = require('./main/elevate');
const { registerFeedbackHandlers } = require('./main/feedback');

const elevatedSpoofMode = getElevatedSpoofMode();
if (elevatedSpoofMode) {
  runElevatedSpoof({ app, native, mode: elevatedSpoofMode });
}

// One window per user session. A second launch focuses the existing window
// instead of creating another Chromium profile user and competing for locks.
const primaryInstance = elevatedSpoofMode ? true : app.requestSingleInstanceLock();
if (!primaryInstance) {
  app.exit(0);
} else {
  app.on('second-instance', () => {
    const window = BrowserWindow.getAllWindows()[0];
    if (!window) return;
    if (window.isMinimized()) window.restore();
    window.show();
    window.focus();
  });
}

const perfEnabled = process.env.FGM_PERF === '1';
const perfPath = () => path.join(process.env.FGM_DATA_DIR, 'logs', 'perf.log');

function writePerf(source, name, at, detail) {
  if (!perfEnabled) return;
  try {
    fs.mkdirSync(path.dirname(perfPath()), { recursive: true });
    const entry = { source, name, at: Math.round(Number(at) * 1000) / 1000, wall: Date.now() };
    if (detail && Object.keys(detail).length) entry.detail = detail;
    fs.appendFileSync(perfPath(), `${JSON.stringify(entry)}
`);
  } catch {}
}

writePerf('main', 'process-start', 0);

const windowStatePath = () => path.join(process.env.FGM_DATA_DIR, 'config', 'window.json');
const normalBounds = new WeakMap();
const windowRounding = new WeakMap();

function savedBounds() {
  try {
    return JSON.parse(fs.readFileSync(windowStatePath(), 'utf8'));
  } catch {
    return null;
  }
}

function visibleBounds(bounds) {
  if (!bounds || !Number.isFinite(bounds.x) || !Number.isFinite(bounds.y)) return null;
  const width = Math.max(1360, Number(bounds.width) || 1360);
  const height = Math.max(820, Number(bounds.height) || 880);
  const visible = screen.getAllDisplays().some((display) => {
    const area = display.workArea;
    return bounds.x + 80 < area.x + area.width
      && bounds.x + width - 80 > area.x
      && bounds.y + 40 < area.y + area.height
      && bounds.y + height - 40 > area.y;
  });
  return visible ? { x: bounds.x, y: bounds.y, width, height } : null;
}

function saveBounds(window) {
  if (normalBounds.has(window) || window.isMinimized() || window.isMaximized()) return;
  const bounds = window.getBounds();
  try {
    fs.mkdirSync(path.dirname(windowStatePath()), { recursive: true });
    fs.writeFileSync(windowStatePath(), JSON.stringify(bounds));
  } catch {}
}

function windowHandle(window) {
  return Number(window.getNativeWindowHandle().readBigUInt64LE(0));
}

function applyWindowCorners(window) {
  if (process.platform !== 'win32' || typeof native.setRoundedCorners !== 'function') return;
  if (windowRounding.has(window)) return;
  // Windows 11 can round the frame through DWM. Windows 10 cannot do this
  // reliably: SetWindowRgn leaves drag trails, so keep square corners there.
  const hwnd = windowHandle(window);
  windowRounding.set(window, native.setRoundedCorners(hwnd) ? 'dwm' : 'square');
}

function createWindow() {
  const bounds = visibleBounds(savedBounds());
  const window = new BrowserWindow({
    width: bounds?.width || 1360,
    height: bounds?.height || 880,
    ...(bounds ? { x: bounds.x, y: bounds.y } : {}),
    minWidth: 1360,
    minHeight: 820,
    backgroundColor: themedWindowBackground(),
    frame: false,
    show: false,
    title: 'FrameGen Manager-Next',
    icon: path.join(__dirname, 'renderer', 'app.png'),
    webPreferences: {
      preload: path.join(__dirname, 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      sandbox: true,
      spellcheck: false,
      webgl: false,
      devTools: !packaged,
    },
  });
  window.setMenu(null);
  applyWindowCorners(window);
  const indexHtmlPath = path.resolve(__dirname, 'renderer', 'index.html');
  window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
  window.webContents.on('will-navigate', (event, targetUrl) => {
    try {
      const parsed = new URL(targetUrl);
      if (parsed.protocol === 'file:' && path.resolve(decodeURIComponent(parsed.pathname).replace(/^\/([A-Za-z]:)/, '$1')) === indexHtmlPath) {
        return;
      }
    } catch {}
    event.preventDefault();
  });
  window.webContents.session.setPermissionRequestHandler((_wc, _permission, callback) => callback(false));
  const query = {};
  if (process.env.FGM_PROTO_DEMO) query.demo = process.env.FGM_PROTO_DEMO;
  if (process.env.FGM_PROTO_PAGE) query.page = process.env.FGM_PROTO_PAGE;
  if (process.env.FGM_PROTO_LANG) query.lang = process.env.FGM_PROTO_LANG;
  if (perfEnabled) query.perf = '1';
  if (process.env.FGM_PERF_NAV === '1') query.perfnav = '1';
  writePerf('main', 'window-created', performance.now());
  window.loadFile(path.join(__dirname, 'renderer', 'index.html'), { query });
  window.webContents.on('dom-ready', () => writePerf('main', 'dom-ready', performance.now()));
  window.webContents.on('did-finish-load', () => writePerf('main', 'did-finish-load', performance.now()));
  window.webContents.on('console-message', (_event, level, message) => {
    console.log('renderer', level, message);
  });
  window.once('ready-to-show', () => {
    writePerf('main', 'ready-to-show', performance.now());
    if (!bounds) window.center();
    applyWindowCorners(window);
    window.show();
  });
  let saveTimer = null;
  const scheduleSave = () => {
    clearTimeout(saveTimer);
    saveTimer = setTimeout(() => saveBounds(window), 800);
  };
  window.on('resize', () => {
    scheduleSave();
    applyWindowCorners(window);
  });
  window.on('move', scheduleSave);
  let lastCacheTrim = 0;
  window.on('minimize', () => {
    const now = Date.now();
    if (now - lastCacheTrim < 60_000) return;
    lastCacheTrim = now;
    window.webContents.session.clearCache().catch(() => {});
  });
  window.on('close', () => saveBounds(window));
}

ipcMain.on('fgm:perf', (_event, entry) => {
  if (entry && typeof entry.name === 'string') writePerf('renderer', entry.name, entry.at, entry.detail);
});

ipcMain.handle('fgm:call', async (_event, name, payload) => {
  const callStart = perfEnabled ? performance.now() : 0;
  let callOk = true;
  try {
    if (name === 'version') {
      return { ok: true, data: native.version() };
    }
    const text = await native.invoke(name, payload || {});
    let data = JSON.parse(text);
    if (
      data
      && data.ok === false
      && data.code === 'AccessDenied'
      && (name === 'gpuSpoof.apply' || name === 'gpuSpoof.restore')
    ) {
      data = await elevateSpoof({ app, packaged, appRoot, name, payload: payload || {} });
    }
    if (data && data.ok === false) {
      return {
        ok: false,
        error: {
          code: data.code || 'BridgeError',
          message: data.message || data.code || 'operation failed',
          context: data.context || [],
        },
      };
    }
    if (name === 'cover' && data.path) {
      data.url = pathToFileURL(data.path).href;
    }
    if (name === 'covers' && Array.isArray(data.covers)) {
      for (const cover of data.covers) {
        if (cover.path) cover.url = pathToFileURL(cover.path).href;
      }
    }
    return { ok: true, data };
  } catch (error) {
    callOk = false;
    return {
      ok: false,
      error: { code: error?.code || 'BridgeError', message: String(error?.message || error) },
    };
  } finally {
    if (perfEnabled) writePerf('ipc', name, performance.now() - callStart, { ok: callOk });
  }
});


registerFeedbackHandlers({ ipcMain, app, rootDir: __dirname });

ipcMain.handle('fgm:openUrl', (_event, url) => {
  let parsed;
  try {
    parsed = new URL(String(url));
  } catch {
    throw new Error('Invalid URL');
  }
  if (parsed.protocol !== 'https:') {
    throw new Error(`Disallowed URL protocol: ${parsed.protocol}`);
  }
  return shell.openExternal(parsed.toString());
});

ipcMain.handle('fgm:quit', () => app.exit(0));

ipcMain.handle('fgm:theme', (event, theme) => {
  const window = BrowserWindow.fromWebContents(event.sender);
  if (!window) return false;
  window.setBackgroundColor(themedWindowBackground(theme === 'dark' ? 'dark' : 'light'));
  if (process.platform === 'win32') {
    // Repaint the edge pixels that the page's dark background does not cover.
    applyWindowCorners(window);
    if (typeof window.webContents.invalidate === 'function') window.webContents.invalidate();
  }
  return true;
});

ipcMain.handle('fgm:window', (event, action) => {
  const window = BrowserWindow.fromWebContents(event.sender);
  if (!window) return;
  if (action === 'minimize') {
    window.minimize();
  } else if (action === 'maximize') {
    if (normalBounds.has(window)) {
      window.setBounds(normalBounds.get(window));
      normalBounds.delete(window);
      applyWindowCorners(window);
    } else {
      normalBounds.set(window, window.getBounds());
      window.setBounds(screen.getDisplayMatching(window.getBounds()).workArea);
      applyWindowCorners(window);
    }
  } else if (action === 'unmaximize') {
    if (normalBounds.has(window)) {
      window.setBounds(normalBounds.get(window));
      normalBounds.delete(window);
      applyWindowCorners(window);
    }
  } else if (action === 'close') {
    window.close();
  }
});

if (!elevatedSpoofMode && primaryInstance) app.whenReady().then(() => {
  createWindow();
  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});

if (!elevatedSpoofMode && primaryInstance) app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.exit(0);
});
