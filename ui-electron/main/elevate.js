const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');

const ELEVATED_COMMANDS = new Set([
  'gpuSpoof.apply',
  'gpuSpoof.restore',
  'deploy',
  'restore',
  'frayxel.deploy',
  'frayxel.updateConfig',
  'frayxel.restore',
  'sm.enable',
  'sm.updateConfig',
  'sm.disable',
  'sm.restore',
  'dlss5.install',
  'dlss5.uninstall',
  'dlss5.setHotkey',
  'anr.deploy',
  'anr.restore',
  'batchRestore.execute',
]);

function argValue(prefix) {
  const found = process.argv.find((arg) => arg.startsWith(prefix));
  return found ? found.slice(prefix.length) : '';
}

function getElevatedMode() {
  if (argValue('--elevated-command=') === '1') return 'command';
  const spoof = argValue('--elevated-spoof=');
  return spoof ? `spoof:${spoof}` : '';
}

function writeResult(resultPath, result) {
  try {
    if (resultPath) fs.writeFileSync(resultPath, JSON.stringify(result), 'utf8');
  } catch {}
}

function runElevatedMode({ app, native, mode, onError }) {
  app.disableHardwareAcceleration();
  if (mode === 'command') {
    const requestPath = argValue('--elevated-request=');
    const resultPath = argValue('--elevated-result=');
    app.whenReady().then(async () => {
      let result;
      try {
        const req = JSON.parse(fs.readFileSync(requestPath, 'utf8'));
        if (!ELEVATED_COMMANDS.has(req.name)) {
          throw new Error(`disallowed elevated command: ${req.name}`);
        }
        if (req.dataDir) process.env.FGM_DATA_DIR = req.dataDir;
        if (req.packsDir) process.env.FGM_PACKS_DIR = req.packsDir;
        if (req.portable) process.env.FGM_PORTABLE = req.portable;
        result = JSON.parse(await native.invoke(req.name, req.payload || {}));
      } catch (error) {
        onError?.('elevated command', error);
        result = { ok: false, code: 'BridgeError', message: String(error?.message || error) };
      }
      writeResult(resultPath, result);
      app.exit(result && result.ok ? 0 : 1);
    }).catch((error) => {
      onError?.('elevated ready', error);
      writeResult(resultPath, {
        ok: false,
        code: 'ElevationFailed',
        message: String(error?.message || error),
      });
      app.exit(1);
    });
    return;
  }

  const spoofMode = mode.startsWith('spoof:') ? mode.slice(6) : mode;
  const adapterIndex = Number(argValue('--spoof-adapter=') || 0);
  const preset = Buffer.from(argValue('--spoof-preset='), 'base64').toString('utf8');
  const restoreMode = argValue('--spoof-mode=') || 'backup';
  const resultPath = argValue('--spoof-result=');
  app.whenReady().then(async () => {
    let result;
    try {
      const name = spoofMode === 'restore' ? 'gpuSpoof.restore' : 'gpuSpoof.apply';
      const payload = spoofMode === 'restore'
        ? { adapterIndex, mode: restoreMode }
        : { adapterIndex, preset };
      result = JSON.parse(await native.invoke(name, payload));
    } catch (error) {
      onError?.('elevated spoof', error);
      result = { ok: false, code: 'BridgeError', message: String(error?.message || error) };
    }
    writeResult(resultPath, result);
    app.exit(result && result.ok ? 0 : 1);
  }).catch((error) => {
    onError?.('elevated spoof ready', error);
    writeResult(resultPath, {
      ok: false,
      code: 'ElevationFailed',
      message: String(error?.message || error),
    });
    app.exit(1);
  });
}

function psQuote(value) {
  return `'${String(value).replace(/'/g, "''")}'`;
}

function spawnElevated({ packaged, args, tempDir, resultPath }) {
  return new Promise((resolve) => {
    const devElectronDir = path.resolve(__dirname, '..');
    const commandArgs = packaged ? args : [devElectronDir, ...args];
    const argList = commandArgs
      .map((arg) => psQuote(arg.includes(' ') || arg.includes('"') ? `"${arg.replace(/"/g, '\\"')}"` : arg))
      .join(',');
    const script = `$ErrorActionPreference='Stop'; try { $p = Start-Process -FilePath ${psQuote(process.execPath)} -ArgumentList @(${argList}) -Verb RunAs -PassThru -Wait; exit $p.ExitCode } catch { exit 1223 }`;
    const encoded = Buffer.from(script, 'utf16le').toString('base64');
    const child = spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-EncodedCommand', encoded], {
      windowsHide: true,
      stdio: 'ignore',
    });
    child.on('error', () => {
      try { fs.rmSync(tempDir, { recursive: true, force: true }); } catch {}
      resolve({ ok: false, code: 'ElevationFailed', message: 'administrator elevation failed' });
    });
    child.on('close', (code) => {
      let parsed = null;
      try { parsed = JSON.parse(fs.readFileSync(resultPath, 'utf8')); } catch {}
      try { fs.rmSync(tempDir, { recursive: true, force: true }); } catch {}
      if (parsed) {
        resolve(parsed);
        return;
      }
      resolve({
        ok: false,
        code: code === 1223 ? 'ElevationCancelled' : 'ElevationFailed',
        message: code === 1223
          ? 'administrator elevation was cancelled'
          : 'administrator elevation failed',
      });
    });
  });
}

function canElevate(name) {
  return ELEVATED_COMMANDS.has(name);
}

// Relaunches ourselves in a headless elevated mode when an operation fails
// with AccessDenied (e.g. HKLM GPU spoofing or protected XboxGames folders).
function elevateCommand({ app, packaged, appRoot, name, payload }) {
  if (!ELEVATED_COMMANDS.has(name)) {
    return Promise.resolve({ ok: false, code: 'AccessDenied', message: 'access denied' });
  }
  const baseDir = process.env.FGM_DATA_DIR || app.getPath('temp');
  fs.mkdirSync(baseDir, { recursive: true });
  const tempDir = fs.mkdtempSync(path.join(baseDir, 'fgm-elevate-'));
  const requestPath = path.join(tempDir, 'request.json');
  const resultPath = path.join(tempDir, 'result.json');
  fs.writeFileSync(
    requestPath,
    JSON.stringify({
      name,
      payload: payload || {},
      dataDir: process.env.FGM_DATA_DIR || '',
      packsDir: process.env.FGM_PACKS_DIR || '',
      portable: process.env.FGM_PORTABLE || '',
    }),
    'utf8',
  );
  const args = [
    '--elevated-command=1',
    `--elevated-request=${requestPath}`,
    `--elevated-result=${resultPath}`,
  ];
  return spawnElevated({ app, packaged, appRoot, args, tempDir, resultPath });
}

// Retries only the AccessDenied entries of a batchRestore.execute call inside
// a single elevated helper so protected game folders + HKLM GPU spoof prompt
// UAC at most once.
async function retryBatchRestoreElevated({ app, packaged, appRoot, payload, data }) {
  if (data?.cancelled) return data;
  const results = Array.isArray(data?.results) ? data.results : null;
  const items = Array.isArray(payload?.items) ? payload.items : null;
  if (!results || !items || results.length !== items.length) return data;

  const deniedIndexes = [];
  for (let i = 0; i < results.length; i += 1) {
    if (results[i]?.status === 'failed' && results[i]?.errorCode === 'AccessDenied') {
      deniedIndexes.push(i);
    }
  }
  if (!deniedIndexes.length) return data;

  const elevated = await elevateCommand({
    app,
    packaged,
    appRoot,
    name: 'batchRestore.execute',
    payload: { ...payload, items: deniedIndexes.map((index) => items[index]) },
  });

  if (elevated?.ok && Array.isArray(elevated.results) && elevated.results.length === deniedIndexes.length) {
    const merged = results.slice();
    for (let j = 0; j < deniedIndexes.length; j += 1) {
      merged[deniedIndexes[j]] = elevated.results[j];
    }
    return {
      ...data,
      results: merged,
      rebootRequired: Boolean(data.rebootRequired || elevated.rebootRequired),
    };
  }

  const code = elevated?.code || 'ElevationFailed';
  const reason = String(elevated?.message || 'administrator elevation failed');
  const merged = results.slice();
  for (const index of deniedIndexes) {
    merged[index] = {
      ...merged[index],
      errorCode: code,
      errorContext: [['reason', reason]],
    };
  }
  return { ...data, results: merged };
}

module.exports = {
  canElevate,
  elevateCommand,
  getElevatedMode,
  retryBatchRestoreElevated,
  runElevatedMode,
};
