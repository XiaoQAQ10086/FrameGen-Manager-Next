const { pathToFileURL } = require('node:url');
const { performance } = require('node:perf_hooks');
const { canElevate, elevateCommand, retryBatchRestoreElevated } = require('./elevate');

const SYNC_BRIDGE_COMMANDS = new Set(['operation.progress', 'operation.cancel']);

function registerCoreIpc({
  app,
  ipcMain,
  shell,
  native,
  packaged,
  appRoot,
  perfEnabled,
  writePerf,
  appendMainLog,
}) {
  ipcMain.on('fgm:perf', (_event, entry) => {
    if (entry && typeof entry.name === 'string') {
      writePerf('renderer', entry.name, entry.at, entry.detail);
    }
  });

  ipcMain.handle('fgm:call', async (_event, name, payload) => {
    const callStart = perfEnabled ? performance.now() : 0;
    let callOk = true;
    try {
      if (name === 'version') {
        return { ok: true, data: native.version() };
      }
      const text = SYNC_BRIDGE_COMMANDS.has(name) && typeof native.invokeSync === 'function'
        ? native.invokeSync(name, payload || {})
        : await native.invoke(name, payload || {});
      let data = JSON.parse(text);
      if (data && data.ok === false && data.code === 'AccessDenied' && canElevate(name)) {
        data = await elevateCommand({ app, packaged, appRoot, name, payload: payload || {} });
        if (data && data.ok === false) {
          const reason = Array.isArray(data.context)
            ? (data.context.find((entry) => Array.isArray(entry) && entry[0] === 'reason')?.[1] || '')
            : String(data.message || '');
          appendMainLog('warn', 'elevated command failed', {
            command: name,
            code: String(data.code || ''),
            reason: String(reason).slice(0, 300),
          });
        }
      }
      if (name === 'batchRestore.execute' && data && data.ok === true) {
        data = await retryBatchRestoreElevated({ app, packaged, appRoot, payload: payload || {}, data });
      }
      if (data && data.ok === false) {
        callOk = false;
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

  ipcMain.handle('fgm:openUrl', async (_event, url) => {
    let parsed;
    try {
      parsed = new URL(String(url));
    } catch {
      throw new Error('Invalid URL');
    }
    if (parsed.protocol !== 'https:') {
      throw new Error(`Disallowed URL protocol: ${parsed.protocol}`);
    }
    const safeUrl = parsed.toString();
    try {
      await shell.openExternal(safeUrl);
    } catch (error) {
      if (process.platform === 'win32') {
        const { execFile } = require('node:child_process');
        await new Promise((resolve, reject) => {
          execFile('rundll32.exe', ['url.dll,FileProtocolHandler', safeUrl], { windowsHide: true }, (err) => {
            if (err) reject(err);
            else resolve();
          });
        });
        return;
      }
      throw error;
    }
  });

  ipcMain.handle('fgm:quit', () => app.exit(0));
}

module.exports = { registerCoreIpc };
