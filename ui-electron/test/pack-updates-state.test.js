const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const stateUrl = pathToFileURL(path.join(__dirname, '..', 'renderer', 'pack-updates-state.js')).href;

test('formatPackBytes formats zero, KB and MB cleanly', async () => {
  const { formatPackBytes } = await import(stateUrl);
  assert.equal(formatPackBytes(0), '0 B');
  assert.equal(formatPackBytes(512), '512 B');
  assert.equal(formatPackBytes(4096), '4 KB');
  assert.equal(formatPackBytes(28 * 1024 * 1024), '28.0 MB');
});

test('summarizePackCheck distinguishes compatible updates from major app-gated updates', async () => {
  const { summarizePackCheck, packUpdateSignature } = await import(stateUrl);

  assert.equal(summarizePackCheck({ updates: [], requiresAppUpdate: [] }).mode, 'none');

  const majorOnly = summarizePackCheck({
    updates: [],
    requiresAppUpdate: [{ id: 'framegen.sm86', newVersion: '0.5.0', minAppVersion: '2.7.0' }],
  });
  assert.equal(majorOnly.mode, 'appUpgradeRequired');
  assert.equal(majorOnly.primary.minAppVersion, '2.7.0');

  const compat = summarizePackCheck({
    updates: [{ id: 'framegen.sm86', newVersion: '0.4.3-bugfix3', downloadBytes: 1024 }],
    requiresAppUpdate: [{ id: 'dlss5.reshade-gitc', newVersion: '8.0.0', minAppVersion: '2.8.0' }],
  });
  assert.equal(compat.mode, 'compatible');
  assert.equal(compat.primary.id, 'framegen.sm86');

  const sig = packUpdateSignature(compat);
  assert.ok(sig.includes('c:framegen.sm86@0.4.3-bugfix3'));
  assert.ok(sig.includes('b:dlss5.reshade-gitc@8.0.0>=2.8.0'));
});
