process.env.UV_THREADPOOL_SIZE ||= '8';
const { app, BrowserWindow, ipcMain, nativeTheme, screen, shell } = require('electron');
const fs = require('node:fs');
const path = require('node:path');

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
if (portable) process.env.FGM_PORTABLE = '1';
process.env.FGM_PACKS_DIR ||= path.join(appRoot, 'packs');

function readAppSettings() {
  try {
    return JSON.parse(
      fs.readFileSync(path.join(process.env.FGM_DATA_DIR, 'config', 'app.json'), 'utf8'),
    );
  } catch {
    return {};
  }
}

// Keep GPU compositing enabled by default for native high-refresh-rate scrolling.
// Disable partial swap & MPO video overlays to break NVIDIA global FXAA/sharpening
// feedback loops, while keeping software rendering available as an opt-in fallback.
const bootSettings = readAppSettings();
const useSoftwareRendering =
  process.env.FGM_GPU !== '1'
  && (process.env.FGM_SW_RENDER === '1' || bootSettings.softwareRendering === true);
if (useSoftwareRendering) {
  app.disableHardwareAcceleration();
} else {
  app.commandLine.appendSwitch('ui-disable-partial-swap');
  app.commandLine.appendSwitch('disable-direct-composition-video-overlays');
}

const native = require(path.join(__dirname, 'native', 'fgm_node.node'));
const { getElevatedMode, runElevatedMode } = require('./main/elevate');
const { registerFeedbackHandlers } = require('./main/feedback');
const { registerCoreIpc } = require('./main/ipc');
const { createWindowController } = require('./main/window');

const logPath = () => path.join(process.env.FGM_DATA_DIR || localData, 'logs', 'fgm.log');

function appendMainLog(level, message, fields = {}) {
  try {
    const file = logPath();
    fs.mkdirSync(path.dirname(file), { recursive: true });
    const ts = Date.now();
    fs.appendFileSync(file, `${JSON.stringify({ fields, level, message, op: ts, ts })}\n`, 'utf8');
  } catch {}
}

process.on('uncaughtException', (error) => {
  appendMainLog('error', 'main uncaughtException', { reason: String(error?.stack || error).slice(0, 400) });
});
process.on('unhandledRejection', (reason) => {
  appendMainLog('error', 'main unhandledRejection', { reason: String(reason?.stack || reason).slice(0, 400) });
});
app.on('render-process-gone', (_event, _wc, details) => {
  appendMainLog('error', 'render process gone', {
    reason: String(details?.reason || ''),
    exitCode: String(details?.exitCode ?? ''),
  });
});
app.on('child-process-gone', (_event, details) => {
  if (details?.reason === 'clean-exit') return;
  appendMainLog('error', 'child process gone', {
    type: String(details?.type || ''),
    reason: String(details?.reason || ''),
    exitCode: String(details?.exitCode ?? ''),
  });
});

const elevatedMode = getElevatedMode();
if (elevatedMode) {
  runElevatedMode({
    app,
    native,
    mode: elevatedMode,
    onError: (stage, error) => appendMainLog('error', 'elevated mode error', {
      stage,
      reason: String(error?.stack || error).slice(0, 400),
    }),
  });
}

// One window per user session. A second launch focuses the existing window
// instead of creating another Chromium profile user and competing for locks.
const primaryInstance = elevatedMode ? true : app.requestSingleInstanceLock();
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
    fs.appendFileSync(perfPath(), `${JSON.stringify(entry)}\n`);
  } catch {}
}

writePerf('main', 'process-start', 0);

const { createWindow, registerWindowIpc } = createWindowController({
  BrowserWindow,
  ipcMain,
  nativeTheme,
  screen,
  native,
  packaged,
  perfEnabled,
  rootDir: __dirname,
  bootSettings,
  writePerf,
});

registerCoreIpc({
  app,
  ipcMain,
  shell,
  native,
  packaged,
  appRoot,
  perfEnabled,
  writePerf,
  appendMainLog,
});
registerWindowIpc();
registerFeedbackHandlers({ ipcMain, app, rootDir: __dirname });

if (!elevatedMode && primaryInstance) {
  app.whenReady().then(() => {
    createWindow();
    app.on('activate', () => {
      if (BrowserWindow.getAllWindows().length === 0) createWindow();
    });
  });
  app.on('window-all-closed', () => {
    if (process.platform !== 'darwin') app.exit(0);
  });
}
