const fs = require('node:fs');
const path = require('node:path');
const { performance } = require('node:perf_hooks');

const LIGHT_WINDOW_BACKGROUND = '#F3F6FB';
const DARK_WINDOW_BACKGROUND = '#0D141F';

function createWindowController({
  BrowserWindow,
  ipcMain,
  nativeTheme,
  screen,
  native,
  packaged,
  perfEnabled,
  rootDir,
  bootSettings,
  writePerf,
}) {
  const windowStatePath = () => path.join(process.env.FGM_DATA_DIR, 'config', 'window.json');
  const normalBounds = new WeakMap();
  const windowRounding = new WeakMap();

  function settingsTheme() {
    return bootSettings.theme === 'dark' || bootSettings.theme === 'light'
      ? bootSettings.theme
      : 'system';
  }

  function themedWindowBackground(theme = settingsTheme()) {
    const dark = theme === 'dark' || (theme === 'system' && nativeTheme.shouldUseDarkColors);
    return dark ? DARK_WINDOW_BACKGROUND : LIGHT_WINDOW_BACKGROUND;
  }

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
      icon: path.join(rootDir, 'renderer', 'app.png'),
      webPreferences: {
        preload: path.join(rootDir, 'preload.js'),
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
    const indexHtmlPath = path.resolve(rootDir, 'renderer', 'index.html');
    window.webContents.setWindowOpenHandler(() => ({ action: 'deny' }));
    window.webContents.on('will-navigate', (event, targetUrl) => {
      try {
        const parsed = new URL(targetUrl);
        const resolved = path.resolve(
          decodeURIComponent(parsed.pathname).replace(/^\/([A-Za-z]:)/, '$1'),
        );
        if (parsed.protocol === 'file:' && resolved === indexHtmlPath) {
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
    if (process.env.FGM_NEWYEAR_PREVIEW === '1' || process.argv.includes('--newyear-preview')) {
      query.newyear = '2027';
    }
    writePerf('main', 'window-created', performance.now());
    window.loadFile(path.join(rootDir, 'renderer', 'index.html'), { query });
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

  function registerWindowIpc() {
    ipcMain.handle('fgm:theme', (event, theme) => {
      const window = BrowserWindow.fromWebContents(event.sender);
      if (!window) return false;
      window.setBackgroundColor(themedWindowBackground(theme === 'dark' ? 'dark' : 'light'));
      if (process.platform === 'win32') {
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
  }

  return { createWindow, registerWindowIpc };
}

module.exports = { createWindowController };
