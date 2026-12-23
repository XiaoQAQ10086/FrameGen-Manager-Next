import {
  $, call, confirmAction, hideProgress, isLibraryScanning, markModesDirty, runLibraryScan,
  showProgress, state, syncRemovedCount, toast,
} from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { openBatchRestoreModal } from './batch-restore.js';
import { openFrayxelModal } from './frayxel-modal.js';
import {
  FRAYXEL_REPO_URL,
  renderFrayxelCompatPanel,
  renderFrayxelComponentPanel,
  renderFrayxelGameCard,
  renderFrayxelNotesPanel,
  renderFrayxelSourcePanel,
} from './frayxel-view.js';
import { showRemoved } from './removed.js';

let modes = {};
let packInfo = null;
let serial = 0;
let cachedKey = '';
let cachedAt = 0;

function renderSidebar(root) {
  renderFrayxelCompatPanel($('[data-role="compat"]', root));
  renderFrayxelComponentPanel($('[data-role="component"]', root), packInfo);
  renderFrayxelSourcePanel($('[data-role="source"]', root));
  renderFrayxelNotesPanel($('[data-role="notes"]', root));
}

export async function renderFrayxel(root) {
  const current = ++serial;
  root.innerHTML = `
    <section class="page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${t('navFrayxel')}</h1>
          <div class="sub" data-role="status">${t('libraryStatusLoading')}</div>
        </div>
        <div class="lh-actions">
          <button class="btn restore-all" data-action="batch-restore" type="button">${t('batchRestoreButton')}</button>
          <button class="btn" data-action="add" type="button">${t('addGame')}</button>
          <button class="btn hidden" data-action="removed" type="button">${t('removedTitle')}</button>
          <button class="btn scan${isLibraryScanning() ? ' loading' : ''}" data-action="scan" type="button">${t('scanGames')}</button>
        </div>
      </header>
      <main class="layout">
        <aside class="side">
          <section class="panel" data-role="component"></section>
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
  const cacheHit = Object.keys(modes).length > 0 && cachedKey === key && current === serial && state.section === 'frayxel';
  if (cacheHit) {
    renderGames(root);
    renderSidebar(root);
    bind(root);
    syncRemovedCount(root);
    root.dataset.ready = '1';
    if (Date.now() - cachedAt < 10000) return;
    load().then(() => {
      if (current === serial && state.section === 'frayxel') {
        renderGames(root);
        renderSidebar(root);
      }
    });
    return;
  }
  await load();
  cachedKey = key;
  if (current !== serial || state.section !== 'frayxel') return;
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
      call('frayxel.packInfo').catch(() => null),
    ]);
    if (infoReply?.ok) packInfo = infoReply;
    modes = Object.fromEntries((modeReply.modes || []).map((mode) => [mode.gameId, mode]));
    cachedAt = Date.now();
  } catch (error) {
    toast(error.message, 'error');
  }
}

function renderGames(root) {
  if (state.section !== 'frayxel') return;
  const list = $('[data-role="games"]', root);
  if (!state.games.length) {
    list.innerHTML = '';
    $('[data-role="status"]', root).textContent = t('gameLibraryEmpty');
    return;
  }
  list.innerHTML = state.games
    .map((game) => renderFrayxelGameCard(game, modes[game.id] || {}))
    .join('');
  $('[data-role="status"]', root).textContent = t('frayxelChecked', { count: state.games.length });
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
      if (action === 'removed') {
        await showRemoved(async () => {
          state.games = (await call('library.list')).games || [];
          await refreshAll(root);
        });
      } else if (action === 'batch-restore') {
        await openBatchRestoreModal(async () => { await refreshAll(root); });
      } else if (action === 'deploy' && game) {
        await openFrayxelModal({
          game,
          mode: modes[game.id] || {},
          isEdit: false,
          onChanged: () => refreshAll(root),
        });
      } else if (action === 'config' && game) {
        await openFrayxelModal({
          game,
          mode: modes[game.id] || {},
          isEdit: true,
          onChanged: () => refreshAll(root),
        });
      } else if (action === 'restore' && game) {
        const ok = await confirmAction({
          title: t('restore'),
          body: t('frayxelRestoreConfirm', { game: game.name }),
          confirmLabel: t('restore'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        showProgress(t('restoring'));
        try {
          const reply = await call('frayxel.restore', {
            targetDir: game.targetDirectory,
            gameExe: game.renderExe || undefined,
          });
          await refreshAll(root);
          if (reply.conflicts?.length) {
            toast(t('frayxelRestoreConflict', { files: reply.conflicts.join(', ') }), 'warn');
          } else {
            toast(t('frayxelRestoreDone'));
          }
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
        await runLibraryScan({
          onRefresh: () => refreshAll(root),
        });
      } else if (action === 'add') {
        const picked = await call('pickExecutable', { title: t('pickExeTitle') });
        if (!picked.cancelled) {
          await call('library.addManual', { exePath: picked.path });
          const reply = await call('library.list');
          state.games = reply.games || [];
          markModesDirty();
          await refreshAll(root);
          toast(t('gameAddedToast'));
        }
      } else if (action === 'github') {
        event.preventDefault();
        window.fgm.openUrl(FRAYXEL_REPO_URL);
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}
