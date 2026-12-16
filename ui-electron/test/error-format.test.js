const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const errorFormatUrl = pathToFileURL(path.join(__dirname, '..', 'renderer', 'error-format.js')).href;
const l10nUrl = pathToFileURL(path.join(__dirname, '..', 'renderer', 'l10n.js')).href;

const ALL_RUST_ERROR_CODES = [
  'Unknown',
  'InvalidArgument',
  'InvalidPath',
  'UnsafePath',
  'FileNotFound',
  'FileLocked',
  'GameRunning',
  'GpuUnsupported',
  'NetworkError',
  'AccessDenied',
  'Conflict',
  'ManifestMissing',
  'PackInvalid',
  'PackNotFound',
  'PackHashMismatch',
  'InvalidPe',
  'NvApiUnavailable',
  'NvApiCallFailed',
  'OperationCancelled',
  'OperationTimedOut',
  'UpdateNotFound',
  'Internal',
];

test('every Rust ErrorCode and Electron bridge code formats into non-raw localized text', async () => {
  const { formatErrorMessage } = await import(errorFormatUrl);
  const { setLanguage, t } = await import(l10nUrl);

  const rustErrorSrc = fs.readFileSync(
    path.resolve(__dirname, '..', '..', 'rust', 'crates', 'fgm-domain', 'src', 'error.rs'),
    'utf8',
  );
  for (const code of ALL_RUST_ERROR_CODES) {
    assert.match(rustErrorSrc, new RegExp(`\\b${code}\\b`), `expected ${code} in error.rs`);
  }

  for (const locale of ['zh', 'en']) {
    setLanguage(locale);
    for (const code of [...ALL_RUST_ERROR_CODES, 'BridgeError', 'ElevationCancelled', 'ElevationFailed']) {
      const msg = formatErrorMessage({
        command: 'deploy',
        payload: {},
        error: { code, context: [] },
        t,
      });
      assert.ok(msg.length > 0, `empty message for ${code}`);
      assert.notEqual(msg, code, `raw code leaked for ${code} in ${locale}`);
      assert.notEqual(msg, 'errUnknown', `missing l10n key for ${code} in ${locale}`);
    }
  }
});

test('formats FileNotFound, Conflict, AccessDenied and InvalidArgument context details', async () => {
  const { formatErrorMessage } = await import(errorFormatUrl);
  const { setLanguage, t } = await import(l10nUrl);
  setLanguage('zh');

  const missingDir = formatErrorMessage({
    command: 'sm.disable',
    error: {
      code: 'FileNotFound',
      context: [['path', 'D:\\Games\\RE2'], ['reason', 'target directory does not exist']],
    },
    t,
  });
  assert.match(missingDir, /目标目录不存在/);
  assert.match(missingDir, /D:\\Games\\RE2/);

  const modeConflict = formatErrorMessage({
    command: 'sm.enable',
    error: { code: 'Conflict', context: [['owner', 'anr']] },
    t,
  });
  assert.match(modeConflict, /ANR/);
  assert.match(modeConflict, /冲突/);

  const launchAdmin = formatErrorMessage({
    command: 'launch',
    error: { code: 'AccessDenied', context: [['reason', 'elevation required']] },
    t,
  });
  assert.match(launchAdmin, /管理员/);

  const xboxLaunch = formatErrorMessage({
    command: 'launch',
    error: { code: 'InvalidArgument', context: [['reason', 'Xbox games must be started from the Xbox app']] },
    t,
  });
  assert.match(xboxLaunch, /Xbox/);

  const fallbackConflict = formatErrorMessage({
    command: 'sm.enable',
    error: { code: 'Conflict', context: [['reason', 'frame generation is already deployed to this directory']] },
    t,
  });
  assert.doesNotMatch(fallbackConflict, /^Conflict$/);
  assert.match(fallbackConflict, /帧生成|冲突/);

  const duplicateReShade = formatErrorMessage({
    command: 'dlss5.install',
    error: {
      code: 'Conflict',
      context: [['existingModule', 'dxgi.dll'], ['module', 'd3d12.dll']],
    },
    t,
  });
  assert.match(duplicateReShade, /dxgi\.dll/);
  assert.match(duplicateReShade, /d3d12\.dll/);
  assert.match(duplicateReShade, /ReShade/);

  const layoutChanged = formatErrorMessage({
    command: 'packs.install',
    error: {
      code: 'PackInvalid',
      context: [['packId', 'reframework'], ['layoutChanged', 'true']],
    },
    t,
  });
  assert.match(layoutChanged, /结构/);
  assert.match(layoutChanged, /reframework/);

  const minAppReq = formatErrorMessage({
    command: 'packs.install',
    error: {
      code: 'PackInvalid',
      context: [['packId', 'framegen.sm86'], ['minAppVersion', '3.0.0']],
    },
    t,
  });
  assert.match(minAppReq, /3\.0\.0/);
});
