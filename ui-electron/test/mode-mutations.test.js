const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const rendererDir = path.resolve(__dirname, '..', 'renderer');

// Commands explicitly handled via conditional invalidation in core.js.
const CONDITIONAL_MODE_MUTATIONS = new Set([
  'assets.reconcile',
]);

// Commands that only read data or mutate state outside `gameModes` badges.
// Any new mutating command MUST be added to `MODE_MUTATIONS` in renderer/core.js
// instead of being blindly placed here.
const READ_ONLY_OR_NON_MODE_COMMANDS = new Set([
  'announcements.fetch',
  'anr.checkOnline',
  'anr.current',
  'assets.inventory',
  'batchRestore.inspect',
  'cover',
  'covers',
  'diagnostics.export',
  'dlss5.deleteModel',
  'dlss5.importModel',
  'dlss5.inspectMany',
  'dlss5.modelStatus',
  'dlss5.processHotkeyQueue',
  'dlss5.selectModel',
  'dlss5.setHotkey',
  'feedback.bundle',
  'frayxel.packInfo',
  'gameModes',
  'gpu',
  'gpuSpoof.inspect',
  'launch',
  'library.list',
  'library.removed',
  'logs.clear',
  'logs.tail',
  'openFolder',
  'openHags',
  'openPath',
  'operation.cancel',
  'operation.progress',
  'packs.check',
  'paths',
  'pickExecutable',
  'proxyStatus',
  'restartComputer',
  'settings.get',
  'settings.set',
  'sm.packInfo',
  'update.check',
  'update.download',
  'update.install',
  'version',
]);

function loadModeMutationsRegex() {
  const coreJs = fs.readFileSync(path.join(rendererDir, 'core.js'), 'utf8');
  const match = coreJs.match(/const MODE_MUTATIONS\s*=\s*\/([^/\n]+)\/;/);
  assert.ok(match, 'expected MODE_MUTATIONS regex in renderer/core.js');
  return new RegExp(match[1]);
}

function collectRendererCommands() {
  const commands = new Set();
  for (const name of fs.readdirSync(rendererDir).filter((file) => file.endsWith('.js'))) {
    const content = fs.readFileSync(path.join(rendererDir, name), 'utf8');
    for (const match of content.matchAll(/\bcall\(\s*['"]([^'"]+)['"]/g)) {
      commands.add(match[1]);
    }
  }
  return [...commands].sort();
}

test('mode mutations: every renderer call() command is classified and cache-safe', () => {
  const regex = loadModeMutationsRegex();
  const commands = collectRendererCommands();
  assert.ok(commands.length > 0, 'expected renderer commands');

  const unclassified = [];
  for (const cmd of commands) {
    const isMutation = regex.test(cmd);
    const isConditional = CONDITIONAL_MODE_MUTATIONS.has(cmd);
    const isReadOnly = READ_ONLY_OR_NON_MODE_COMMANDS.has(cmd);
    assert.equal(
      isMutation && isReadOnly,
      false,
      `command "${cmd}" cannot be both in MODE_MUTATIONS and READ_ONLY_OR_NON_MODE_COMMANDS`,
    );
    if (!isMutation && !isConditional && !isReadOnly) {
      unclassified.push(cmd);
    }
  }

  assert.deepEqual(
    unclassified,
    [],
    `Unclassified renderer command(s) — add mode-mutating commands to MODE_MUTATIONS in renderer/core.js: ${unclassified.join(', ')}`,
  );
});

test('mode mutations: core deployment and library write commands invalidate modesCache', () => {
  const regex = loadModeMutationsRegex();
  const mustInvalidate = [
    'deploy',
    'restore',
    'batchRestore.execute',
    'sm.enable',
    'sm.disable',
    'sm.restore',
    'sm.updateConfig',
    'frayxel.deploy',
    'frayxel.updateConfig',
    'frayxel.restore',
    'dlss5.install',
    'dlss5.uninstall',
    'anr.deploy',
    'anr.restore',
    'anr.download',
    'anr.import',
    'packs.install',
    'assets.revertPack',
    'library.scan',
    'library.addManual',
    'library.remove',
    'library.restoreRemoved',
    'library.forget',
    'library.setGraphicsApi',
    'library.setTargetOverride',
    'gpuSpoof.apply',
    'gpuSpoof.restore',
  ];
  const missing = mustInvalidate.filter((cmd) => !regex.test(cmd));
  assert.deepEqual(missing, [], `MODE_MUTATIONS missed: ${missing.join(', ')}`);
});
