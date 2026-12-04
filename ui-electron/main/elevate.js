const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');

function argValue(prefix) {
  const found = process.argv.find((arg) => arg.startsWith(prefix));
  return found ? found.slice(prefix.length) : '';
}

function getElevatedSpoofMode() {
  return argValue('--elevated-spoof=');
}

function runElevatedSpoof({ app, native, mode }) {
  const adapterIndex = Number(argValue('--spoof-adapter=') || 0);
  const preset = Buffer.from(argValue('--spoof-preset='), 'base64').toString('utf8');
  const restoreMode = argValue('--spoof-mode=') || 'backup';
  const resultPath = argValue('--spoof-result=');
  (async () => {
    let result;
    try {
      const name = mode === 'restore' ? 'gpuSpoof.restore' : 'gpuSpoof.apply';
      const payload = mode === 'restore'
        ? { adapterIndex, mode: restoreMode }
        : { adapterIndex, preset };
      result = JSON.parse(await native.invoke(name, payload));
    } catch (error) {
      result = { ok: false, code: 'BridgeError', message: String(error?.message || error) };
    }
    try {
      if (resultPath) fs.writeFileSync(resultPath, JSON.stringify(result), 'utf8');
    } catch {}
    app.exit(result && result.ok ? 0 : 1);
  })();
}

function psQuote(value) {
  return `'${String(value).replace(/'/g, "''")}'`;
}

// GPU name spoofing writes HKLM, so the main process cannot do it without an
// elevated token. Relaunch ourselves in a headless elevated mode, wait for the
// result file, and hand the result back to the renderer.
function elevateSpoof({ app, packaged, appRoot, name, payload }) {
  return new Promise((resolve) => {
    const baseDir = process.env.FGM_DATA_DIR || app.getPath('temp');
    const tempDir = fs.mkdtempSync(path.join(baseDir, 'fgm-spoof-'));
    const resultPath = path.join(tempDir, 'result.json');
    const mode = name === 'gpuSpoof.restore' ? 'restore' : 'apply';
    const rawIndex = Number(payload?.adapterIndex);
    const adapterIndex = Number.isInteger(rawIndex) && rawIndex >= 0 ? rawIndex : 0;
    const restoreMode = payload?.mode === 'driver' ? 'driver' : 'backup';
    const args = [
      `--elevated-spoof=${mode}`,
      `--spoof-adapter=${adapterIndex}`,
      `--spoof-preset=${Buffer.from(String(payload?.preset || ''), 'utf8').toString('base64')}`,
      `--spoof-mode=${restoreMode}`,
      `--spoof-result=${resultPath}`,
    ];
    const commandArgs = packaged ? args : [appRoot, ...args];
    const argList = commandArgs
      .map((arg) => psQuote(arg.includes(' ') || arg.includes('"') ? `"${arg.replace(/"/g, '\\"')}"` : arg))
      .join(',');
    const script = `$ErrorActionPreference='Stop'; try { $p = Start-Process -FilePath ${psQuote(process.execPath)} -ArgumentList @(${argList}) -Verb RunAs -PassThru -Wait; exit $p.ExitCode } catch { exit 1223 }`;
    const child = spawn('powershell.exe', ['-NoProfile', '-NonInteractive', '-Command', script], {
      windowsHide: true,
      stdio: 'ignore',
    });
    child.on('error', () => {
      try {
        fs.rmSync(tempDir, { recursive: true, force: true });
      } catch {}
      resolve({ ok: false, code: 'ElevationFailed', message: 'administrator elevation failed' });
    });
    child.on('close', (code) => {
      let parsed = null;
      try {
        parsed = JSON.parse(fs.readFileSync(resultPath, 'utf8'));
      } catch {}
      try {
        fs.rmSync(tempDir, { recursive: true, force: true });
      } catch {}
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

module.exports = { getElevatedSpoofMode, runElevatedSpoof, elevateSpoof };
