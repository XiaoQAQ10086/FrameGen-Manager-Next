const fs = require('node:fs');
const path = require('node:path');
const { execFileSync } = require('node:child_process');

const uiRoot = path.resolve(__dirname, '..');
const files = [
  path.join(uiRoot, 'main.js'),
  path.join(uiRoot, 'preload.js'),
];

for (const dir of ['main', 'renderer', 'scripts', 'test']) {
  const fullDir = path.join(uiRoot, dir);
  if (!fs.existsSync(fullDir)) continue;
  for (const entry of fs.readdirSync(fullDir).sort()) {
    if (entry.endsWith('.js')) files.push(path.join(fullDir, entry));
  }
}

for (const file of files) {
  execFileSync(process.execPath, ['--check', file], { stdio: 'inherit' });
}

console.log(`syntax check OK (${files.length} JS files)`);
