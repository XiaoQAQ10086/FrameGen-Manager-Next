import {
  $, call, confirmAction, hideProgress, isLibraryScanning, markModesDirty,
  scanButtonContent, showProgress, state, syncRemovedCount, toast,
} from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { handleSharedGameAction } from './game-actions.js';
import { openSmModal } from './sm-modal.js';
import {
  LEGACY_SM_REPO_URL,
  renderSmCompatPanel, renderSmEnginePanel, renderSmGameCard, renderSmNotesPanel, renderSmSourcePanel,
} from './sm-view.js';

let statuses = new Map();
let modes = {};
let packInfo = null;
let serial = 0;
let cachedKey = '';
let cachedAt = 0;

function renderSidebar(root) {
  renderSmCompatPanel($('[data-role="compat"]', root));
  renderSmEnginePanel($('[data-role="engine"]', root), { packInfo });
  renderSmSourcePanel($('[data-role="source"]', root));
  renderSmNotesPanel($('[data-role="notes"]', root));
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
          <button class="btn scan${isLibraryScanning() ? ' loading btn-loading' : ''}" data-action="scan" type="button"${isLibraryScanning() ? ' disabled aria-busy="true"' : ''}>${scanButtonContent()}</button>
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
  const key = `${state.modesVersion || 0}|${state.games.map((game) => game.renderExe || game.id).join('|')}`;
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
      packInfo ? Promise.resolve(null) : call('sm.packInfo').catch(() => null),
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
  list.innerHTML = state.games
    .map((game) => renderSmGameCard(game, { status: statusFor(game), mode: modes[game.id] || {} }))
    .join('');
  $('[data-role="status"]', root).textContent = t('smChecked', { count: state.games.length });
  loadCovers();
}

async function refreshAll(root) {
  markModesDirty();
  cachedAt = 0;
  cachedKey = `${state.modesVersion || 0}|${state.games.map((game) => game.renderExe || game.id).join('|')}`;
  await load();
  renderGames(root);
  renderSidebar(root);
}

function bind(root) {
  root.onchange = null;
  root.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    const game = state.games.find((item) => item.id === target.dataset.id);
    try {
      if (await handleSharedGameAction({
        action,
        game,
        root,
        onRefresh: () => refreshAll(root),
      })) return;
      if (action === 'open-hags') {
        await call('openHags');
      } else if (action === 'enable' && game) {
        await openSmModal({
          game,
          mode: modes[game.id] || {},
          isEdit: false,
          onChanged: () => refreshAll(root),
        });
      } else if (action === 'config' && game) {
        await openSmModal({
          game,
          mode: modes[game.id] || {},
          isEdit: true,
          onChanged: () => refreshAll(root),
        });
      } else if (action === 'cleanup' && game) {
        if (!game.renderExe) {
          toast(t('errFileNotFound'), 'error');
          return;
        }
        const ok = await confirmAction({
          title: t('restore'),
          body: t('smCleanupConfirm', { game: game.name }),
          confirmLabel: t('restore'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        showProgress(t('restoring'));
        try {
          const reply = await call('sm.restore', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
          await refreshAll(root);
          if (reply.conflicts?.length) {
            toast(t('frayxelRestoreConflict', { files: reply.conflicts.join(', ') }), 'warn');
          } else {
            toast(t('smRestoreDone'));
          }
        } finally {
          hideProgress();
        }
      } else if (action === 'disable' && game) {
        if (!game.renderExe) {
          toast(t('errFileNotFound'), 'error');
          return;
        }
        const ok = await confirmAction({
          title: t('restore'),
          body: t('smRestoreConfirm', { game: game.name }),
          confirmLabel: t('restore'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        showProgress(t('restoring'));
        try {
          const reply = await call('sm.disable', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
          await refreshAll(root);
          if (reply.conflicts?.length) {
            toast(t('frayxelRestoreConflict', { files: reply.conflicts.join(', ') }), 'warn');
          } else {
            toast(t('smDisabledDone'));
          }
        } finally {
          hideProgress();
        }
      } else if (action === 'github') {
        event.preventDefault();
        window.fgm.openUrl(LEGACY_SM_REPO_URL);
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}
