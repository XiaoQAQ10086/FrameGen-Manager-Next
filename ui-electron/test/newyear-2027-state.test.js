const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

let mod;
test.before(async () => {
  mod = await import(pathToFileURL(path.resolve(__dirname, '../renderer/newyear-2027-state.js')).href);
});

test('Hello 2027 window activates strictly on Jan 1-7, 2027 local time or preview mode', () => {
  assert.equal(mod.isNewYear2027Window(new Date(2026, 11, 31, 23, 59, 59), false), false);
  assert.equal(mod.isNewYear2027Window(new Date(2027, 0, 1, 0, 0, 0), false), true);
  assert.equal(mod.isNewYear2027Window(new Date(2027, 0, 7, 23, 59, 59), false), true);
  assert.equal(mod.isNewYear2027Window(new Date(2027, 0, 8, 0, 0, 0), false), false);
  assert.equal(mod.isNewYear2027Window(new Date(2026, 11, 30, 12, 0, 0), true), true);
});

test('summarizeNewYearStats formats GPU label and counts boosted games', () => {
  const stats = mod.summarizeNewYearStats({
    gpu: { name: 'NVIDIA GeForce RTX 3070' },
    games: [{ id: 'g1' }, { id: 'g2' }, { id: 'g3' }],
    modes: {
      g1: { framegen: 'installed' },
      g2: { frayxel: 'installed' },
      g3: { framegen: 'notDeployed', smoothMotion: 'off' },
    },
  });

  assert.equal(stats.shortGpuName, 'RTX 3070');
  assert.equal(stats.gameCount, 3);
  assert.equal(stats.activeCount, 2);
});
