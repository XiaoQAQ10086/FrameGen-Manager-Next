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

test('preload feedbackHistory forwards payload argument', () => {
  const source = fs.readFileSync(path.resolve(__dirname, '..', 'preload.js'), 'utf8');
  assert.match(source, /feedbackHistory:\s*\(payload\)\s*=>\s*ipcRenderer\.invoke\('fgm:feedbackHistory',\s*payload\)/);
});
