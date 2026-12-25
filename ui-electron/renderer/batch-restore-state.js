/**
 * Pure selection and summary state for the One-Click Batch Restore modal.
 */

export const CATEGORY_ORDER = [
  'framegen',
  'frayxel',
  'smooth-motion',
  'dlss5',
  'anr',
  'reframework',
  'gpu-spoof',
];

export function gameItemKey(gameId, category) {
  return `game:${gameId}:${category}`;
}

export function systemItemKey(category, adapterIndex = 0) {
  return `system:${category}:${adapterIndex}`;
}

/**
 * Builds the initial modal model with every reachable game item and every
 * applied system modification checked by default.
 */
export function createBatchRestoreState(inventory = {}) {
  const games = Array.isArray(inventory.games) ? inventory.games : [];
  const systemItems = Array.isArray(inventory.systemItems) ? inventory.systemItems : [];
  const selected = new Set();

  for (const game of games) {
    if (!game.reachable) continue;
    for (const item of game.items || []) {
      selected.add(gameItemKey(game.id, item.category));
    }
  }
  for (const sys of systemItems) {
    selected.add(systemItemKey(sys.category, sys.adapterIndex ?? 0));
  }

  return { games, systemItems, selected };
}

export function isGameItemChecked(model, gameId, category) {
  return model.selected.has(gameItemKey(gameId, category));
}

export function isSystemItemChecked(model, category, adapterIndex = 0) {
  return model.selected.has(systemItemKey(category, adapterIndex));
}

export function getCategoryStats(model) {
  const map = new Map();
  const ensure = (category) => {
    if (!map.has(category)) {
      map.set(category, { category, total: 0, selectable: 0, selected: 0 });
    }
    return map.get(category);
  };

  for (const game of model.games) {
    for (const item of game.items || []) {
      const stat = ensure(item.category);
      stat.total += 1;
      if (game.reachable) {
        stat.selectable += 1;
        if (isGameItemChecked(model, game.id, item.category)) {
          stat.selected += 1;
        }
      }
    }
  }

  for (const sys of model.systemItems) {
    const stat = ensure(sys.category);
    stat.total += 1;
    stat.selectable += 1;
    if (isSystemItemChecked(model, sys.category, sys.adapterIndex ?? 0)) {
      stat.selected += 1;
    }
  }

  return [...map.values()]
    .sort((left, right) => {
      const a = CATEGORY_ORDER.indexOf(left.category);
      const b = CATEGORY_ORDER.indexOf(right.category);
      return (a === -1 ? 99 : a) - (b === -1 ? 99 : b);
    })
    .map((stat) => ({
      ...stat,
      allChecked: stat.selectable > 0 && stat.selected === stat.selectable,
      indeterminate: stat.selected > 0 && stat.selected < stat.selectable,
    }));
}

export function getGameState(model, game) {
  const items = game.items || [];
  const total = items.length;
  if (!game.reachable || total === 0) {
    return { reachable: Boolean(game.reachable), total, selected: 0, allChecked: false, indeterminate: false };
  }
  let selected = 0;
  for (const item of items) {
    if (isGameItemChecked(model, game.id, item.category)) selected += 1;
  }
  return {
    reachable: true,
    total,
    selected,
    allChecked: selected === total,
    indeterminate: selected > 0 && selected < total,
  };
}

export function getSummaryCounts(model) {
  let totalSelectable = 0;
  let selectedCount = 0;
  let selectedGamesCount = 0;
  let unreachableGamesCount = 0;

  for (const game of model.games) {
    if (!game.reachable) {
      unreachableGamesCount += 1;
      continue;
    }
    let gameSelected = 0;
    for (const item of game.items || []) {
      totalSelectable += 1;
      if (isGameItemChecked(model, game.id, item.category)) {
        selectedCount += 1;
        gameSelected += 1;
      }
    }
    if (gameSelected > 0) selectedGamesCount += 1;
  }

  for (const sys of model.systemItems) {
    totalSelectable += 1;
    if (isSystemItemChecked(model, sys.category, sys.adapterIndex ?? 0)) {
      selectedCount += 1;
    }
  }

  return {
    totalSelectable,
    selectedCount,
    selectedGamesCount,
    unreachableGamesCount,
    allChecked: totalSelectable > 0 && selectedCount === totalSelectable,
    indeterminate: selectedCount > 0 && selectedCount < totalSelectable,
  };
}

export function toggleAll(model, checked) {
  model.selected.clear();
  if (!checked) return;
  for (const game of model.games) {
    if (!game.reachable) continue;
    for (const item of game.items || []) {
      model.selected.add(gameItemKey(game.id, item.category));
    }
  }
  for (const sys of model.systemItems) {
    model.selected.add(systemItemKey(sys.category, sys.adapterIndex ?? 0));
  }
}

export function toggleCategory(model, category, checked) {
  for (const game of model.games) {
    if (!game.reachable) continue;
    for (const item of game.items || []) {
      if (item.category !== category) continue;
      const key = gameItemKey(game.id, item.category);
      if (checked) model.selected.add(key);
      else model.selected.delete(key);
    }
  }
  for (const sys of model.systemItems) {
    if (sys.category !== category) continue;
    const key = systemItemKey(sys.category, sys.adapterIndex ?? 0);
    if (checked) model.selected.add(key);
    else model.selected.delete(key);
  }
}

export function toggleGame(model, gameId, checked) {
  const game = model.games.find((entry) => entry.id === gameId);
  if (!game || !game.reachable) return;
  for (const item of game.items || []) {
    const key = gameItemKey(game.id, item.category);
    if (checked) model.selected.add(key);
    else model.selected.delete(key);
  }
}

export function toggleGameItem(model, gameId, category, checked) {
  const game = model.games.find((entry) => entry.id === gameId);
  if (!game || !game.reachable) return;
  const key = gameItemKey(gameId, category);
  if (checked) model.selected.add(key);
  else model.selected.delete(key);
}

export function toggleSystemItem(model, category, adapterIndex, checked) {
  const key = systemItemKey(category, adapterIndex ?? 0);
  if (checked) model.selected.add(key);
  else model.selected.delete(key);
}

export function buildExecuteTargets(model) {
  const targets = [];
  for (const game of model.games) {
    if (!game.reachable) continue;
    for (const item of game.items || []) {
      if (!isGameItemChecked(model, game.id, item.category)) continue;
      targets.push({
        category: item.category,
        gameName: game.name,
        targetDir: game.targetDirectory,
        exePath: game.exePath || null,
        adapterIndex: null,
      });
    }
  }
  for (const sys of model.systemItems) {
    const adapterIndex = sys.adapterIndex ?? 0;
    if (!isSystemItemChecked(model, sys.category, adapterIndex)) continue;
    targets.push({
      category: sys.category,
      gameName: sys.appliedName || sys.category,
      targetDir: null,
      exePath: null,
      adapterIndex,
    });
  }
  return targets;
}

export function summarizeExecution(report = {}) {
  const results = Array.isArray(report.results) ? report.results : [];
  const counts = {
    total: results.length,
    restored: 0,
    conflict: 0,
    failed: 0,
    skipped: 0,
    cancelled: 0,
    rebootRequired: Boolean(report.rebootRequired),
  };
  for (const entry of results) {
    if (entry.status === 'restored') counts.restored += 1;
    else if (entry.status === 'conflict') counts.conflict += 1;
    else if (entry.status === 'failed') counts.failed += 1;
    else if (entry.status === 'skipped') counts.skipped += 1;
    else if (entry.status === 'cancelled') counts.cancelled += 1;
  }
  return counts;
}
