import {
  $, call, confirmAction, hideProgress, showProgress, state, syncRemovedCount, toast,
} from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { openBatchRestoreModal } from './batch-restore.js';
import { checkPackUpdatesNow } from './pack-updates.js';
import { showRemoved } from './removed.js';
import { openSmConfigModal } from './sm-config.js';
import {
  FLUXMOTION_ISSUES_URL, FLUXMOTION_REPO_URL, LEGACY_SM_REPO_URL, normalizeSmEngine,
  renderSmCompatPanel, renderSmEnginePanel, renderSmGameCard, renderSmNotesPanel, renderSmSourcePanel,
} from './sm-view.js';

let statuses = new Map();
let modes = {};
let packInfo = null;
let serial = 0;
let cachedKey = '';
let cachedAt = 0;

function currentEngine() {
  return normalizeSmEngine(state.settings?.smoothMotionEngine ?? packInfo?.engine);
}

function outdatedFluxGameCount() {
  return state.games.filter((game) => {
    const mode = modes[game.id];
    return mode?.smoothMotionEngine === 'fluxmotion' && mode?.smoothMotionComponent === 'outdated';
  }).length;
}

function renderSidebar(root) {
  const engine = currentEngine();
  renderSmCompatPanel($('[data-role="compat"]', root), engine);
  renderSmEnginePanel($('[data-role="engine"]', root), {
    engine,
    packInfo,
    outdatedFluxCount: outdatedFluxGameCount(),
  });
  renderSmSourcePanel($('[data-role="source"]', root), engine);
  renderSmNotesPanel($('[data-role="notes"]', root), engine);
}

export async function renderSm(root) {
  const current = ++serial;
  root.innerHTML = `
    <section class="page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${t('navSmoothMotion')}</h1>
          <div class="sub" data-role="status">${t('libraryStatusLoading')}</div>
        </div>
        <div class="lh-actions">
          <button class="btn restore-all" data-action="batch-restore" type="button">${t('batchRestoreButton')}</button>
          <button class="btn" data-action="add" type="button">${t('addGame')}</button>
          <button class="btn hidden" data-action="removed" type="button">${t('removedTitle')}</button>
          <button class="btn scan" data-action="scan" type="button">${t('scanGames')}</button>
        </div>
      </header>
      <main class="layout">
        <aside class="side">
          <section class="panel" data-role="engine"></section>
          <section class="panel" data-role="compat"></section>
          <section class="panel" data-role="source"></section>
          <section class="panel" data-role="notes"></section>
        </aside>
        <section class="content">
          <div class="game-list" data-role="games">
            <div class="gcard skeleton-card"><div class="sk-cover"></div><div class="sk-body"><i></i><i></i><i></i></div></div>
          </div>
        </section>
      </main>
    </section>`;

  renderSidebar(root);
  const key = state.games.map((game) => game.renderExe || game.id).join('|');
  const cacheHit = statuses.size > 0 && cachedKey === key && current === serial && state.section === 'smooth-motion';
  if (cacheHit) {
    renderGames(root);
    renderSidebar(root);
    bind(root);
    syncRemovedCount(root);
    root.dataset.ready = '1';
    if (Date.now() - cachedAt < 10000) return;
    load().then(() => {
      if (current === serial && state.section === 'smooth-motion') {
        renderGames(root);
        renderSidebar(root);
      }
    });
    return;
  }
  await load();
  cachedKey = key;
  if (current !== serial || state.section !== 'smooth-motion') return;
  renderGames(root);
  renderSidebar(root);
  bind(root);
  syncRemovedCount(root);
  root.dataset.ready = '1';
}

async function load() {
  try {
    const [modeReply, infoReply] = await Promise.all([
      call('gameModes', {}),
      call('sm.packInfo').catch(() => null),
    ]);
    if (infoReply?.ok) packInfo = infoReply;
    modes = Object.fromEntries((modeReply.modes || []).map((mode) => [mode.gameId, mode]));
    const next = new Map();
    for (const game of state.games) {
      if (typeof game.renderExe !== 'string' || game.renderExe.length === 0) continue;
      const mode = modes[game.id] || {};
      next.set(game.id, {
        enabled: mode.smoothMotion === 'on' ? true : (mode.smoothMotion === 'off' ? false : null),
        profiles: mode.smoothMotionProfiles || [],
        ours: Boolean(mode.smoothMotionOurs),
        detail: mode.smoothMotionDetail || null,
      });
    }
    statuses = next;
    cachedAt = Date.now();
  } catch (error) {
    toast(`${t('smOperationFailed')}: ${error.message}`, 'error');
  }
}

function statusFor(game) {
  return statuses.get(game.id) || {};
}

function renderGames(root) {
  if (state.section !== 'smooth-motion') return;
  const list = $('[data-role="games"]', root);
  if (!state.games.length) {
    list.innerHTML = '';
    $('[data-role="status"]', root).textContent = t('gameLibraryEmpty');
    return;
  }
  const selectedEngine = currentEngine();
  list.innerHTML = state.games
    .map((game) => renderSmGameCard(game, { status: statusFor(game), mode: modes[game.id] || {}, selectedEngine }))
    .join('');
  $('[data-role="status"]', root).textContent = t('smChecked', { count: state.games.length });
  loadCovers();
}

async function refreshAll(root) {
  cachedAt = 0;
  await load();
  renderGames(root);
  renderSidebar(root);
}

async function setEngine(root, nextEngine) {
  const next = normalizeSmEngine(nextEngine);
  if (currentEngine() === next) return;
  const current = (await call('settings.get'))?.settings || state.settings || {};
  const updated = { ...current, smoothMotionEngine: next };
  await call('settings.set', updated);
  state.settings = updated;
  if (packInfo) packInfo.engine = next;
  renderSidebar(root);
  renderGames(root);
  toast(t('smEngineSwitched', {
    engine: next === 'fluxmotion' ? t('smEngineFluxmotion') : t('smEngineLegacy'),
  }));
}

async function syncGames(root, targetDir = null) {
  showProgress(t('smSyncingGames'));
  try {
    const reply = await call('sm.syncGames', targetDir ? { targetDir } : {});
    const items = reply.items || [];
    const updated = items.filter((item) => item.status === 'updated').length;
    const skipped = items.filter((item) => item.status === 'skipped').length;
    const failed = items.filter((item) => item.status === 'failed').length;
    await refreshAll(root);
    if (failed > 0 || skipped > 0) {
      toast(t('smSyncPartialSummary', { updated, skipped, failed }), failed > 0 ? 'error' : 'info');
    } else if (updated > 0) {
      toast(t('smSyncDone', { updated, version: reply.packVersion || '' }));
    } else {
      toast(t('smSyncUpToDate'));
    }
  } finally {
    hideProgress();
  }
}

async function enableGame(root, game, engine) {
  showProgress(t('smEnable'));
  try {
    await call('sm.enable', {
      game: game.name,
      exePath: game.renderExe,
      targetDir: game.targetDirectory,
      engine,
    });
    await refreshAll(root);
    toast(t('smEnabledDone'));
  } catch (error) {
    if (error.code === 'Conflict' && engine === 'fluxmotion') {
      const openCfg = await confirmAction({
        title: t('smProxyConflictTitle'),
        body: `${error.message}\n\n${t('smProxyConflictBody')}`,
        confirmLabel: t('smConfigButton'),
        cancelLabel: t('cancel'),
      });
      if (openCfg) {
        await openSmConfigModal({
          game,
          mode: modes[game.id] || {},
          enabled: false,
          onChanged: () => refreshAll(root),
        });
      }
    } else {
      throw error;
    }
  } finally {
    hideProgress();
  }
}

function bind(root) {
  root.onchange = null;
  root.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    const game = state.games.find((item) => item.id === target.dataset.id);
    try {
      if (action === 'set-sm-engine') {
        await setEngine(root, target.dataset.engine);
      } else if (action === 'removed') {
        await showRemoved(async () => {
          state.games = (await call('library.list')).games || [];
          await refreshAll(root);
        });
      } else if (action === 'batch-restore') {
        await openBatchRestoreModal(async () => { await refreshAll(root); });
      } else if (action === 'open-hags') {
        await call('openHags');
      } else if (action === 'check-engine-update') {
        showProgress(t('smCheckingEngineUpdate'));
        try {
          const found = await checkPackUpdatesNow({ onApplied: () => refreshAll(root) });
          if (!found) toast(t('smEngineUpToDate'));
        } catch (error) {
          if (error.code === 'OperationCancelled') toast(t('errOperationCancelled'));
          else throw error;
        } finally {
          hideProgress();
        }
      } else if (action === 'sync-games') {
        await syncGames(root);
      } else if (action === 'sync-one' && game) {
        await syncGames(root, game.targetDirectory);
      } else if (action === 'config' && game) {
        const mode = modes[game.id] || {};
        const fluxActive = mode.smoothMotionEngine === 'fluxmotion'
          && (mode.smoothMotionComponent || 'notDeployed') !== 'notDeployed';
        await openSmConfigModal({
          game,
          mode,
          enabled: fluxActive || statusFor(game).enabled === true,
          onChanged: () => refreshAll(root),
        });
      } else if (action === 'enable' && game) {
        await enableGame(root, game, currentEngine());
      } else if (action === 'switch-engine' && game) {
        const nextEngine = currentEngine();
        showProgress(t('smSwitchingEngine'));
        try {
          await call('sm.disable', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
        } finally {
          hideProgress();
        }
        try {
          await enableGame(root, game, nextEngine);
        } catch (err) {
          await refreshAll(root);
          throw err;
        }
      } else if (action === 'cleanup' && game) {
        const ok = await confirmAction({
          title: t('restore'),
          body: t('smCleanupConfirm', { game: game.name }),
          confirmLabel: t('restore'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        showProgress(t('restore'));
        try {
          await call('sm.restore', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
          await refreshAll(root);
          toast(t('smRestoreDone'));
        } finally {
          hideProgress();
        }
      } else if (action === 'disable' && game) {
        showProgress(t('smDisable'));
        try {
          await call('sm.disable', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
          await refreshAll(root);
          toast(t('smDisabledDone'));
        } finally {
          hideProgress();
        }
      } else if (action === 'launch' && game) {
        await call('launch', { gameId: game.id });
        toast(`${t('launchGame')}: ${game.name}`);
      } else if (action === 'folder' && game) {
        await call('openPath', { path: game.targetDirectory });
      } else if (action === 'remove' && game) {
        const ok = await confirmAction({
          title: t('removeGame'),
          body: t('removeGameConfirm', { game: game.name }),
          confirmLabel: t('removeGame'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        await call('library.remove', { gameId: game.id });
        state.games = state.games.filter((item) => item.id !== game.id);
        await refreshAll(root);
        syncRemovedCount(root);
      } else if (action === 'scan') {
        await call('library.scan');
        const reply = await call('library.list');
        state.games = reply.games || [];
        await refreshAll(root);
      } else if (action === 'add') {
        const picked = await call('pickExecutable', { title: t('pickExeTitle') });
        if (!picked.cancelled) {
          await call('library.addManual', { exePath: picked.path });
          const reply = await call('library.list');
          state.games = reply.games || [];
          await refreshAll(root);
        }
      } else if (action === 'github') {
        event.preventDefault();
        window.fgm.openUrl(currentEngine() === 'fluxmotion' ? FLUXMOTION_REPO_URL : LEGACY_SM_REPO_URL);
      } else if (action === 'issues') {
        event.preventDefault();
        window.fgm.openUrl(FLUXMOTION_ISSUES_URL);
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}
