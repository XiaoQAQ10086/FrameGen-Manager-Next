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
  const { allowedProxiesForApi, autoProxy, formatConflictSummary } = await import(stateUrl);

  assert.deepEqual(allowedProxiesForApi('dx12'), ['dxgi.dll', 'd3d12.dll']);
  assert.deepEqual(allowedProxiesForApi('dx11'), ['dxgi.dll', 'd3d11.dll']);
  assert.deepEqual(allowedProxiesForApi('dx10'), ['dxgi.dll', 'd3d10.dll']);
  assert.deepEqual(allowedProxiesForApi('dx9'), ['d3d9.dll']);
  assert.deepEqual(allowedProxiesForApi('opengl'), ['opengl32.dll']);
  assert.deepEqual(allowedProxiesForApi('vulkan'), []);

  assert.equal(autoProxy('dx12', new Set(['dxgi.dll']), stubT), 'd3d12.dll');
  assert.equal(autoProxy('dx11', new Set(['dxgi.dll']), stubT), 'd3d11.dll');
  assert.equal(autoProxy('dx12', new Map([['dxgi.dll', 'framegen'], ['d3d12.dll', 'other']]), stubT), '');
  assert.equal(autoProxy('vulkan', new Set(), stubT), 'optionOff');

  assert.equal(formatConflictSummary([], stubT), 'dlss5Uninstalled');
  const summary = formatConflictSummary(['a.fx', 'b.fx', 'c.fx', 'd.fx'], stubT);
  assert.ok(summary.includes('a.fx, b.fx, c.fx (+1)'));
});

test('buildProxySelectState filters proxies by API, disables occupied slots, and resets stale selection', async () => {
  const { buildProxySelectState } = await import(stateUrl);
  const ownerLabel = (owner) => `owner:${owner}`;

  const dx12 = buildProxySelectState('dx12', new Map([['dxgi.dll', 'framegen']]), 'd3d12.dll', stubT, ownerLabel);
  assert.equal(dx12.disabled, false);
  assert.equal(dx12.allOccupied, false);
  assert.equal(dx12.selectedValue, 'd3d12.dll');
  assert.deepEqual(dx12.options.map((opt) => [opt.value, opt.disabled]), [
    ['auto', false],
    ['dxgi.dll', true],
    ['d3d12.dll', false],
  ]);
  assert.ok(dx12.options[1].label.includes('owner:framegen'));

  // Switching from DX12 (d3d12.dll) to DX11 drops d3d12.dll and resets selection to auto.
  const dx11 = buildProxySelectState('dx11', new Map(), 'd3d12.dll', stubT, ownerLabel);
  assert.equal(dx11.selectedValue, 'auto');
  assert.deepEqual(dx11.options.map((opt) => opt.value), ['auto', 'dxgi.dll', 'd3d11.dll']);

  // All compatible slots occupied flags allOccupied and disables every entry.
  const allBusy = buildProxySelectState(
    'dx12',
    new Map([['dxgi.dll', 'framegen'], ['d3d12.dll', 'other']]),
    'auto',
    stubT,
    ownerLabel,
  );
  assert.equal(allBusy.allOccupied, true);
  assert.equal(allBusy.selectedValue, 'auto');
  assert.ok(allBusy.options.every((opt) => opt.disabled));
  assert.ok(allBusy.occupiedSummary.includes('dxgi.dll'));
  assert.ok(allBusy.occupiedSummary.includes('d3d12.dll'));

  // Vulkan and unknown APIs disable the proxy selector.
  const vulkan = buildProxySelectState('vulkan', new Map(), 'dxgi.dll', stubT, ownerLabel);
  assert.equal(vulkan.disabled, true);
  assert.equal(vulkan.selectedValue, 'auto');
  assert.equal(vulkan.options.length, 1);

  const unknown = buildProxySelectState('', new Map(), 'dxgi.dll', stubT, ownerLabel);
  assert.equal(unknown.disabled, true);
  assert.equal(unknown.selectedValue, 'auto');
});

test('autoProxy and buildProxySelectState prefer reusing an existing ReShade proxy slot', async () => {
  const { autoProxy, buildProxySelectState } = await import(stateUrl);
  const ownerLabel = (owner) => `owner:${owner}`;

  // Residual ReShade on d3d12.dll is reused instead of installing a second ReShade on dxgi.dll.
  assert.equal(autoProxy('dx12', new Map(), stubT, new Set(['d3d12.dll'])), 'd3d12.dll');
  const dx12 = buildProxySelectState('dx12', new Map(), 'auto', stubT, ownerLabel, new Set(['d3d12.dll']));
  assert.equal(dx12.allOccupied, false);
  assert.match(dx12.options[0].label, /d3d12\.dll/);
  assert.equal(dx12.options[1].disabled, false);
  assert.equal(dx12.options[2].disabled, false);

  // Residual ReShade on dxgi.dll stays on dxgi.dll instead of falling back to d3d12.dll.
  assert.equal(autoProxy('dx12', new Map(), stubT, new Set(['dxgi.dll'])), 'dxgi.dll');
});
