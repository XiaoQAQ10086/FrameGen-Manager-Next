const test = require('node:test');
const assert = require('node:assert/strict');

const stateModPromise = import('../renderer/batch-restore-state.js');

function sampleInventory() {
  return {
    games: [
      {
        id: 'g1',
        name: 'CyberGame',
        targetDirectory: 'D:\\Games\\CyberGame',
        exePath: 'D:\\Games\\CyberGame\\game.exe',
        origin: 'library',
        reachable: true,
        items: [
          { category: 'framegen', version: '0.4.3', legacy: false },
          { category: 'dlss5', version: '1.0.0', legacy: false },
        ],
      },
      {
        id: 'g2',
        name: 'RemovedGame',
        targetDirectory: 'D:\\Games\\RemovedGame',
        exePath: 'D:\\Games\\RemovedGame\\rem.exe',
        origin: 'removed',
        reachable: true,
        items: [
          { category: 'dlss5', version: '1.0.0', legacy: false },
          { category: 'smooth-motion', version: null, legacy: false },
        ],
      },
      {
        id: 'g3',
        name: 'OfflineGame',
        targetDirectory: 'E:\\OfflineGame',
        exePath: null,
        origin: 'library',
        reachable: false,
        items: [
          { category: 'framegen', version: '0.3.0', legacy: true },
        ],
      },
    ],
    systemItems: [
      {
        category: 'gpu-spoof',
        appliedName: 'NVIDIA GeForce RTX 5090',
        driverName: 'NVIDIA GeForce RTX 4090',
        adapterIndex: 0,
        elevated: false,
      },
    ],
  };
}

test('createBatchRestoreState checks all reachable items and system items by default', async () => {
  const mod = await stateModPromise;
  const model = mod.createBatchRestoreState(sampleInventory());
  const summary = mod.getSummaryCounts(model);

  assert.equal(summary.totalSelectable, 5);
  assert.equal(summary.selectedCount, 5);
  assert.equal(summary.selectedGamesCount, 2);
  assert.equal(summary.unreachableGamesCount, 1);
  assert.equal(summary.allChecked, true);
  assert.equal(summary.indeterminate, false);

  // Unreachable item must not be checked.
  assert.equal(mod.isGameItemChecked(model, 'g3', 'framegen'), false);
});

test('category toggles and game toggles stay bidirectionally synchronized', async () => {
  const mod = await stateModPromise;
  const model = mod.createBatchRestoreState(sampleInventory());

  // Uncheck DLSS 5 across all games.
  mod.toggleCategory(model, 'dlss5', false);
  assert.equal(mod.isGameItemChecked(model, 'g1', 'dlss5'), false);
  assert.equal(mod.isGameItemChecked(model, 'g2', 'dlss5'), false);
  assert.equal(mod.isGameItemChecked(model, 'g1', 'framegen'), true);

  const g1State = mod.getGameState(model, model.games[0]);
  assert.equal(g1State.allChecked, false);
  assert.equal(g1State.indeterminate, true);

  // Re-check only g1's DLSS 5 -> dlss5 category becomes indeterminate.
  mod.toggleGameItem(model, 'g1', 'dlss5', true);
  const dlss5Stat = mod.getCategoryStats(model).find((s) => s.category === 'dlss5');
  assert.equal(dlss5Stat.selected, 1);
  assert.equal(dlss5Stat.selectable, 2);
  assert.equal(dlss5Stat.indeterminate, true);

  // Uncheck entire game g2 -> removes its remaining smooth-motion selection.
  mod.toggleGame(model, 'g2', false);
  assert.equal(mod.isGameItemChecked(model, 'g2', 'smooth-motion'), false);

  const targets = mod.buildExecuteTargets(model);
  assert.deepEqual(
    targets.map((t) => `${t.category}:${t.gameName}`),
    ['framegen:CyberGame', 'dlss5:CyberGame', 'gpu-spoof:NVIDIA GeForce RTX 5090'],
  );
});

test('toggleAll clears and restores only reachable items and summarizes execution', async () => {
  const mod = await stateModPromise;
  const model = mod.createBatchRestoreState(sampleInventory());

  mod.toggleAll(model, false);
  assert.equal(mod.getSummaryCounts(model).selectedCount, 0);
  assert.equal(mod.buildExecuteTargets(model).length, 0);

  mod.toggleAll(model, true);
  assert.equal(mod.getSummaryCounts(model).selectedCount, 5);

  const counts = mod.summarizeExecution({
    rebootRequired: true,
    results: [
      { status: 'restored' },
      { status: 'conflict' },
      { status: 'failed' },
      { status: 'skipped' },
      { status: 'cancelled' },
    ],
  });
  assert.deepEqual(counts, {
    total: 5,
    restored: 1,
    conflict: 1,
    failed: 1,
    skipped: 1,
    cancelled: 1,
    rebootRequired: true,
  });
});
