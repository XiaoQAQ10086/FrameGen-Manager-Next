const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

test('app_en.arb and app_zh.arb have identical message keys', () => {
  const root = path.resolve(__dirname, '..');
  const en = JSON.parse(fs.readFileSync(path.join(root, 'l10n', 'app_en.arb'), 'utf8'));
  const zh = JSON.parse(fs.readFileSync(path.join(root, 'l10n', 'app_zh.arb'), 'utf8'));
  const enKeys = Object.keys(en).filter((key) => !key.startsWith('@')).sort();
  const zhKeys = Object.keys(zh).filter((key) => !key.startsWith('@')).sort();
  assert.deepEqual(enKeys, zhKeys);
});

test('every literal t(...) key used in renderer exists in app_zh.arb', () => {
  const root = path.resolve(__dirname, '..');
  const zh = JSON.parse(fs.readFileSync(path.join(root, 'l10n', 'app_zh.arb'), 'utf8'));
  const rendererDir = path.join(root, 'renderer');
  const missing = [];
  for (const name of fs.readdirSync(rendererDir)) {
    if (!name.endsWith('.js') || name === 'l10n.js') continue;
    const source = fs.readFileSync(path.join(rendererDir, name), 'utf8');
    for (const match of source.matchAll(/\bt\(\s*'([A-Za-z0-9_]+)'/g)) {
      if (!(match[1] in zh)) missing.push(`${name}:${match[1]}`);
    }
  }
  assert.deepEqual(missing, []);
});

test('preload feedbackHistory forwards payload argument', () => {
  const source = fs.readFileSync(path.resolve(__dirname, '..', 'preload.js'), 'utf8');
  assert.match(source, /feedbackHistory:\s*\(payload\)\s*=>\s*ipcRenderer\.invoke\('fgm:feedbackHistory',\s*payload\)/);
});

test('deploy.js declares explicit value attributes on all proxy options so auto labels cannot corrupt proxySlot', () => {
  const source = fs.readFileSync(path.resolve(__dirname, '..', 'renderer', 'deploy.js'), 'utf8');
  const proxyBlock = source.match(/<select data-option="proxy">([\s\S]*?)<\/select>/);
  assert.ok(proxyBlock, 'expected proxy <select> in deploy.js');
  const options = [...proxyBlock[1].matchAll(/<option\b([^>]*)>/g)];
  assert.equal(options.length, 6);
  for (const [, attrs] of options) {
    assert.match(attrs, /\bvalue="[a-z0-9]+\.dll"/i, `missing explicit value attribute on proxy option: <option${attrs}>`);
  }
});

test('dlss5.js imports isDlss5Deployed used during wall rendering', () => {
  const source = fs.readFileSync(path.resolve(__dirname, '..', 'renderer', 'dlss5.js'), 'utf8');
  assert.match(source, /import\s*\{[\s\S]*\bisDlss5Deployed\b[\s\S]*\}\s*from\s*'\.\/dlss5-state\.js';/);
});

test('core.js invalidates gameModes cache on frayxel deploy/updateConfig/restore and markModesDirty', () => {
  const source = fs.readFileSync(path.resolve(__dirname, '..', 'renderer', 'core.js'), 'utf8');
  const match = source.match(/const MODE_MUTATIONS = \/(.+)\/;/);
  assert.ok(match, 'expected MODE_MUTATIONS regex in core.js');
  const regex = new RegExp(match[1]);
  for (const cmd of ['frayxel.deploy', 'frayxel.updateConfig', 'frayxel.restore', 'sm.updateConfig']) {
    assert.ok(regex.test(cmd), `MODE_MUTATIONS must match ${cmd}`);
  }
  assert.match(source, /export function markModesDirty\(\)\s*\{\s*invalidateModes\(\);/);
});
