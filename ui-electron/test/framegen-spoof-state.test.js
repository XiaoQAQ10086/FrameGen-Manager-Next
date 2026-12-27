const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

let mod;
test.before(async () => {
  mod = await import(pathToFileURL(path.resolve(__dirname, '../renderer/framegen-state.js')).href);
});

const DUAL_ADAPTERS = [
  {
    index: 0,
    displayName: 'NVIDIA GeForce RTX 3090',
    driverName: 'NVIDIA GeForce RTX 3090',
    driverIndex: '0002',
    instancePath: 'SYSTEM\\CurrentControlSet\\Enum\\PCI\\VEN_10DE&DEV_2204\\4&2222&0&0009',
    dedicatedVramMb: 24576,
  },
  {
    index: 1,
    displayName: 'NVIDIA GeForce RTX 2060',
    driverName: 'NVIDIA GeForce RTX 2060',
    driverIndex: '0001',
    instancePath: 'SYSTEM\\CurrentControlSet\\Enum\\PCI\\VEN_10DE&DEV_1F08\\4&1111&0&0008',
    dedicatedVramMb: 6144,
  },
];

test('multi-GPU spoof defaults to primary adapter and formats VRAM labels', () => {
  const result = mod.resolveSpoofPanelState({
    adapters: DUAL_ADAPTERS,
    liveName: 'NVIDIA GeForce RTX 3090',
    applied: null,
  });

  assert.equal(result.isMultiGpu, true);
  assert.equal(result.selectedAdapter.index, 0);
  assert.equal(result.selectedLabel, 'NVIDIA GeForce RTX 3090 (24 GB)');
  assert.equal(result.current, 'NVIDIA GeForce RTX 3090');
  assert.equal(result.canApply, true);
  assert.equal(result.otherAdapterSpoofed, false);
});

test('identical dual GPUs disambiguate labels with driver index', () => {
  const twins = [
    {
      index: 0,
      displayName: 'NVIDIA GeForce RTX 3070',
      driverName: 'NVIDIA GeForce RTX 3070',
      driverIndex: '0001',
      instancePath: 'PCI\\SLOT1',
      dedicatedVramMb: 8192,
    },
    {
      index: 1,
      displayName: 'NVIDIA GeForce RTX 3070',
      driverName: 'NVIDIA GeForce RTX 3070',
      driverIndex: '0002',
      instancePath: 'PCI\\SLOT2',
      dedicatedVramMb: 8192,
    },
  ];

  assert.equal(mod.formatSpoofAdapterLabel(twins[0], twins), 'NVIDIA GeForce RTX 3070 (8 GB) #0001');
  assert.equal(mod.formatSpoofAdapterLabel(twins[1], twins), 'NVIDIA GeForce RTX 3070 (8 GB) #0002');
});

test('upgraded multi-GPU user with spoofed secondary GPU auto-selects it and restores exact instance', () => {
  const spoof = {
    adapters: DUAL_ADAPTERS,
    liveName: 'NVIDIA GeForce RTX 3090',
    applied: {
      appliedName: 'NVIDIA GeForce RTX 5090',
      driverName: 'NVIDIA GeForce RTX 2060',
      originalDeviceDesc: '@oem1.inf;NVIDIA GeForce RTX 2060',
      instancePath: DUAL_ADAPTERS[1].instancePath.toLowerCase(),
      adapterIndex: 1,
    },
  };

  // Initial render auto-focuses the already-spoofed secondary card.
  const initial = mod.resolveSpoofPanelState(spoof, '');
  assert.equal(initial.selectedAdapter.index, 1);
  assert.equal(initial.isSelectedSpoofed, true);
  assert.equal(initial.current, 'NVIDIA GeForce RTX 5090');
  assert.equal(initial.driver, 'NVIDIA GeForce RTX 2060');
  assert.equal(initial.canApply, true);
  assert.equal(initial.restoreTarget.index, 1);
  assert.equal(initial.restoreTarget.instancePath, DUAL_ADAPTERS[1].instancePath);

  // Switching selector to the primary GPU shows primary's own name, blocks apply,
  // and keeps restore targeting the spoofed secondary GPU.
  const switched = mod.resolveSpoofPanelState(spoof, DUAL_ADAPTERS[0].instancePath);
  assert.equal(switched.selectedAdapter.index, 0);
  assert.equal(switched.isSelectedSpoofed, false);
  assert.equal(switched.otherAdapterSpoofed, true);
  assert.equal(switched.canApply, false);
  assert.equal(switched.current, 'NVIDIA GeForce RTX 3090');
  assert.equal(switched.restoreTarget.index, 1);
  assert.equal(switched.restoreTarget.instancePath, DUAL_ADAPTERS[1].instancePath);
});

test('single-GPU layout stays clean without multi-GPU selector', () => {
  const result = mod.resolveSpoofPanelState({
    adapters: [DUAL_ADAPTERS[0]],
    liveName: 'NVIDIA GeForce RTX 3090',
    applied: null,
  });

  assert.equal(result.isMultiGpu, false);
  assert.equal(result.canApply, true);
  assert.equal(result.current, 'NVIDIA GeForce RTX 3090');
});
