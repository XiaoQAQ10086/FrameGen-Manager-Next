const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const stateUrl = pathToFileURL(path.join(__dirname, '..', 'renderer', 'assets-manager-state.js')).href;

test('formatAssetSize formats bytes across units', async () => {
  const { formatAssetSize } = await import(stateUrl);
  assert.equal(formatAssetSize(0), '0 B');
  assert.equal(formatAssetSize(512), '512 B');
  assert.equal(formatAssetSize(2048), '2.0 KB');
  assert.equal(formatAssetSize(5 * 1024 * 1024), '5.0 MB');
  assert.equal(formatAssetSize(2 * 1024 * 1024 * 1024), '2.00 GB');
});

test('isAnrUpdateAvailable normalizes FG-/v prefixes and detects newer tags', async () => {
  const { isAnrUpdateAvailable } = await import(stateUrl);
  assert.equal(isAnrUpdateAvailable('V.B20', 'FG-V.B20'), false);
  assert.equal(isAnrUpdateAvailable('FG-V.B20', 'V.B20'), false);
  assert.equal(isAnrUpdateAvailable('V.B20', 'FG-V.B21'), true);
  assert.equal(isAnrUpdateAvailable(null, 'FG-V.B21'), true);
  assert.equal(isAnrUpdateAvailable('V.B20', ''), false);
});

test('mergePackUpdateInfo and summarizeAssetOverview aggregate packs, ANR, and models', async () => {
  const { mergePackUpdateInfo, summarizeAssetOverview } = await import(stateUrl);
  const inventory = {
    packs: [
      { id: 'framegen.sm86', fileCount: 10, totalBytes: 1000 },
      { id: 'smooth-motion.fluxmotion', fileCount: 2, totalBytes: 2000 },
      { id: 'reframework', fileCount: 1, totalBytes: 3000 },
      { id: 'dlss5.reshade-gitc', fileCount: 115, totalBytes: 4000 },
    ],
    anr: { installed: true, version: 'V.B20', fileCount: 20, totalBytes: 5000 },
    dlss5Models: { fileCount: 1, totalBytes: 6000, models: [{ id: 'a', name: 'model.dll' }] },
  };
  const report = {
    updates: [{ id: 'framegen.sm86', newVersion: '0.4.4', downloadBytes: 100, reusedBytes: 900 }],
    requiresAppUpdate: [{ id: 'reframework', newVersion: '2.0.0', minAppVersion: '3.0.0' }],
  };

  const merged = mergePackUpdateInfo(inventory.packs, report);
  assert.equal(merged[0].update.newVersion, '0.4.4');
  assert.equal(merged[2].requiresAppUpdate.minAppVersion, '3.0.0');

  const summary = summarizeAssetOverview(inventory, report, { version: 'FG-V.B21' });
  assert.equal(summary.groupCount, 6);
  assert.equal(summary.totalFiles, 149);
  assert.equal(summary.totalBytes, 21000);
  assert.equal(summary.packUpdatesReady, 1);
  assert.equal(summary.anrNeedsUpdate, true);
  assert.equal(summary.updatesReady, 2);
  assert.equal(summary.appUpgradeCount, 1);

  const stableSummary = summarizeAssetOverview(
    {
      ...inventory,
      reframeworkChannel: 'stable',
      reframeworkStable: { fileCount: 10, totalBytes: 50000 },
    },
    report,
    { version: 'FG-V.B21' },
  );
  assert.equal(stableSummary.totalFiles, 158);
  assert.equal(stableSummary.totalBytes, 68000);
});
