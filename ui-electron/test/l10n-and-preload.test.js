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
