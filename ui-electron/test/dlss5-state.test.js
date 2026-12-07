const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const stateUrl = pathToFileURL(path.join(__dirname, '..', 'renderer', 'dlss5-state.js')).href;
const stubT = (key, params) => (params ? `${key}:${JSON.stringify(params)}` : key);

test('dlss5ActionMeta locks only fully installed state and unlocks redeploy states', async () => {
  const { dlss5ActionMeta } = await import(stateUrl);

  const installed = dlss5ActionMeta({ state: 'installed', modelPresent: true }, stubT);
  assert.equal(installed.locked, true);
  assert.equal(installed.disabled, true);
  assert.equal(installed.canUninstall, true);

  for (const state of ['installedWithoutManifest', 'partial', 'conflict']) {
    const meta = dlss5ActionMeta({ state, modelPresent: true }, stubT);
    assert.equal(meta.locked, false, state);
    assert.equal(meta.disabled, false, state);
    assert.equal(meta.canUninstall, true, state);
    assert.equal(meta.label, 'dlss5DeployAgain', state);
  }

  const outdated = dlss5ActionMeta({ state: 'outdated', modelPresent: true }, stubT);
  assert.equal(outdated.disabled, false);
  assert.equal(outdated.label, 'dlss5Update');

  const noModel = dlss5ActionMeta({ state: 'notDeployed', modelPresent: false }, stubT);
  assert.equal(noModel.disabled, true);
  assert.equal(noModel.canUninstall, false);
});

test('tileStateTag distinguishes warning states from installed', async () => {
  const { tileStateTag } = await import(stateUrl);

  assert.deepEqual(tileStateTag({ state: 'installed' }, stubT), ['ok', 'dlss5Deployed']);
  assert.deepEqual(tileStateTag({ state: 'installedWithoutManifest' }, stubT), ['warn', 'dlss5StateNoManifest']);
  assert.deepEqual(tileStateTag({ state: 'partial' }, stubT), ['warn', 'dlss5StatePartial']);
  assert.deepEqual(tileStateTag({ state: 'notDeployed' }, stubT), ['', 'dlss5NotDeployed']);
});

test('autoProxy avoids occupied slots and formats conflict summaries', async () => {
  const { autoProxy, formatConflictSummary } = await import(stateUrl);

  assert.equal(autoProxy('dx12', new Set(['dxgi.dll']), stubT), 'd3d12.dll');
  assert.equal(autoProxy('dx11', new Set(['dxgi.dll']), stubT), 'd3d11.dll');
  assert.equal(autoProxy('vulkan', new Set(), stubT), 'optionOff');

  assert.equal(formatConflictSummary([], stubT), 'dlss5Uninstalled');
  const summary = formatConflictSummary(['a.fx', 'b.fx', 'c.fx', 'd.fx'], stubT);
  assert.ok(summary.includes('a.fx, b.fx, c.fx (+1)'));
});
