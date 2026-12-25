const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const repoRoot = path.resolve(__dirname, '..', '..');
const uiRoot = path.resolve(__dirname, '..');

function parseRustDispatchCommands() {
  const src = fs.readFileSync(
    path.join(repoRoot, 'rust', 'crates', 'fgm-ffi', 'src', 'rust_api.rs'),
    'utf8',
  );
  const commands = new Set();
  for (const match of src.matchAll(/^\s*"([a-zA-Z0-9._-]+)"\s*=>/gm)) {
    commands.add(match[1]);
  }
  assert.ok(commands.size >= 40, `expected >= 40 FFI commands, found ${commands.size}`);
  return commands;
}

test('contract: version is synchronized across Cargo.toml, package.json, package-lock.json and installer-electron.iss', () => {
  const cargoToml = fs.readFileSync(path.join(repoRoot, 'rust', 'Cargo.toml'), 'utf8');
  const cargoMatch = cargoToml.match(/\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"/m);
  assert.ok(cargoMatch, 'missing workspace.package.version in rust/Cargo.toml');

  const pkg = JSON.parse(fs.readFileSync(path.join(uiRoot, 'package.json'), 'utf8'));
  const pkgLock = JSON.parse(fs.readFileSync(path.join(uiRoot, 'package-lock.json'), 'utf8'));
  const iss = fs.readFileSync(path.join(repoRoot, 'build', 'installer-electron.iss'), 'utf8');
  const issMatch = iss.match(/^#define\s+AppVersion\s+"([^"]+)"/m);
  assert.ok(issMatch, 'missing #define AppVersion in build/installer-electron.iss');

  const expected = cargoMatch[1];
  assert.equal(pkg.version, expected, 'ui-electron/package.json version mismatch');
  assert.equal(pkgLock.version, expected, 'ui-electron/package-lock.json root version mismatch');
  assert.equal(pkgLock.packages?.['']?.version, expected, 'package-lock.json packages[""] version mismatch');
  assert.equal(issMatch[1], expected, 'build/installer-electron.iss AppVersion mismatch');
});

test('contract: every ELEVATED_COMMANDS entry and renderer call() command exists in rust_api.rs', () => {
  const dispatched = parseRustDispatchCommands();

  const elevateSrc = fs.readFileSync(path.join(uiRoot, 'main', 'elevate.js'), 'utf8');
  const setMatch = elevateSrc.match(/const ELEVATED_COMMANDS\s*=\s*new Set\(\[([\s\S]*?)\]\);/);
  assert.ok(setMatch, 'expected ELEVATED_COMMANDS set in main/elevate.js');
  const elevated = [...setMatch[1].matchAll(/'([^']+)'/g)].map((m) => m[1]);
  assert.ok(elevated.length > 0, 'ELEVATED_COMMANDS should not be empty');
  const missingElevated = elevated.filter((cmd) => !dispatched.has(cmd));
  assert.deepEqual(
    missingElevated,
    [],
    `ELEVATED_COMMANDS contains unknown Rust FFI command(s): ${missingElevated.join(', ')}`,
  );

  const rendererDir = path.join(uiRoot, 'renderer');
  const missingRenderer = [];
  for (const name of fs.readdirSync(rendererDir).filter((file) => file.endsWith('.js'))) {
    const src = fs.readFileSync(path.join(rendererDir, name), 'utf8');
    for (const match of src.matchAll(/\bcall\(\s*['"]([^'"]+)['"]/g)) {
      if (!dispatched.has(match[1])) {
        missingRenderer.push(`${name}: ${match[1]}`);
      }
    }
  }
  assert.deepEqual(
    missingRenderer,
    [],
    `Renderer calls unknown Rust FFI command(s): ${missingRenderer.join(', ')}`,
  );
});

test('contract: every tracked packs/*/pack.json manifest is valid schema v1', () => {
  const packsDir = path.join(repoRoot, 'packs');
  const entries = fs.readdirSync(packsDir, { withFileTypes: true }).filter((e) => e.isDirectory());
  assert.ok(entries.length >= 4, `expected >= 4 tracked pack directories, found ${entries.length}`);
  for (const entry of entries) {
    const manifestPath = path.join(packsDir, entry.name, 'pack.json');
    assert.ok(fs.existsSync(manifestPath), `missing pack.json in packs/${entry.name}`);
    const pack = JSON.parse(fs.readFileSync(manifestPath, 'utf8'));
    assert.equal(pack.schemaVersion, 1, `${entry.name}: schemaVersion must be 1`);
    assert.equal(pack.id, entry.name, `${entry.name}: pack.id must match folder name`);
    assert.ok(typeof pack.version === 'string' && pack.version.length > 0, `${entry.name}: version required`);
    assert.ok(Array.isArray(pack.files) && pack.files.length > 0, `${entry.name}: files must be non-empty`);
  }
});
