import {
  $, apiLabel, call, confirmAction, esc, githubIcon, isLibraryScanning,
  markModesDirty, scanButtonContent, state, syncRemovedCount, toast, trashIcon,
} from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { handleSharedGameAction } from './game-actions.js';
import { modelPanelMarkup } from './dlss5-model.js';
import { isDlss5Deployed, tileStateTag } from './dlss5-state.js';

let inspections = {};
let modelStatus = null;
let modelStatusVersion = -1;
let serial = 0;
let cachedKey = '';
let cachedAt = 0;
const CACHE_MS = 60000;

export async function renderDlss5(root) {
  const current = ++serial;
  const currentDlss5Version = state.dlss5Version || 0;
  if (!modelStatus || modelStatusVersion !== currentDlss5Version) {
    modelStatus = await call('dlss5.modelStatus').catch(() => null);
    modelStatusVersion = currentDlss5Version;
  }
  root.innerHTML = `
    <section class="page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${t('navDlss5')}</h1>
          <div class="sub" data-role="status">${t('dlss5Checked', { count: state.games.length })}</div>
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
          <section class="panel">
            <div class="ctitle">${t('modeSourceTitle')}</div>
            <div class="chips"><span class="chip gpu-chip">${t('dlss5Gpus')}</span></div>
            <a class="source-link" data-action="github" href="#">${githubIcon}<span>${t('modeSourceLink')}</span></a>
          </section>
          ${modelPanelMarkup(modelStatus)}
        </aside>
        <section class="content">
          <div class="dlss-wall-scroll">
            <div class="wall" data-role="games">
              <div class="tile skeleton-tile"></div>
              <div class="tile skeleton-tile"></div>
            </div>
          </div>
        </section>
      </main>
    </section>`;

  const key = `${state.modesVersion || 0}|${state.dlss5Version || 0}|${state.games.map((game) => game.targetDirectory).join('|')}`;
  if (Object.keys(inspections).length && key === cachedKey) {
    renderWall(root);
    bind(root);
    syncRemovedCount(root);
    root.dataset.ready = '1';
    if (Date.now() - cachedAt < CACHE_MS) return;
    load().then(() => {
      if (current === serial && state.section === 'dlss5') renderWall(root);
    });
    return;
  }
  await load();
  cachedKey = key;
  cachedAt = Date.now();
  if (current !== serial || state.section !== 'dlss5') return;
  renderWall(root);
  bind(root);
  syncRemovedCount(root);
  root.dataset.ready = '1';
}

async function load() {
  const games = state.games.slice();
  if (!games.length) return;
  try {
    const reply = await call('dlss5.inspectMany', {
      items: games.map((game) => ({ id: game.id, targetDir: game.targetDirectory })),
    });
    const results = reply?.results || {};
    for (const game of games) {
      inspections[game.id] = results[game.id] ?? null;
    }
  } catch {
    for (const game of games) {
      inspections[game.id] = null;
    }
  }
}

async function reloadWall(root) {
  markModesDirty();
  cachedAt = 0;
  cachedKey = `${state.modesVersion || 0}|${state.dlss5Version || 0}|${state.games.map((game) => game.targetDirectory).join('|')}`;
  await load();
  cachedAt = Date.now();
  renderWall(root);
}

function renderWall(root) {
  if (state.section !== 'dlss5') return;
  const wall = $('[data-role="games"]', root);
  const status = $('[data-role="status"]', root);
  if (status) {
    status.textContent = state.games.length
      ? t('dlss5Checked', { count: state.games.length })
      : t('gameLibraryEmpty');
  }
  if (!state.games.length) {
    wall.innerHTML = '';
    return;
  }
  wall.innerHTML = state.games
    .map((game, index) => {
      const reply = inspections[game.id];
      const cover = state.covers[game.id];
      const legacy = reply?.legacyFiles?.length > 0;
      return `
        <div class="tile" role="button" tabindex="0" data-action="open" data-id="${esc(game.id)}" style="--i:${index}">
          ${cover
            ? `<img data-cover="${esc(game.id)}" src="${esc(cover)}" alt="" loading="lazy" decoding="async">`
            : `<div class="ph" data-cover="${esc(game.id)}">${esc(game.name.slice(0, 1))}</div>`}
          ${legacy ? `<span class="ribbon warn">${t('dlss5LegacyRibbon')}</span>` : ''}
          <button class="tile-remove" data-action="remove" data-id="${esc(game.id)}" type="button" title="${esc(t('removeGame'))}" aria-label="${esc(t('removeGame'))}">${trashIcon}</button>
          <span class="meta">
            <span class="name" title="${esc(game.name)}">${esc(game.name)}</span>
            <span class="tag">${esc(t('dlss5ApiLabel', { api: apiLabel(game.graphicsApi) }))}</span>
            <span class="tag ${tileStateTag(reply, t)[0]}">${esc(tileStateTag(reply, t)[1])}</span>
            ${isDlss5Deployed(reply) && reply?.proxyModule ? `<span class="tag">${esc(reply.proxyModule)}</span>` : ''}
          </span>
        </div>`;
    })
    .join('');
  loadCovers();
}

async function openDetail(root, game) {
  const { openDlss5Detail } = await import('./dlss5-modal.js');
  openDlss5Detail({
    game,
    reply: inspections[game.id] || {},
    onReload: () => reloadWall(root),
  });
}

function bind(root) {
  root.onkeydown = (event) => {
    if (event.key !== 'Enter' && event.key !== ' ') return;
    if (event.target.closest('.tile-remove')) return;
    const tile = event.target.closest('.tile[data-action="open"]');
    if (!tile) return;
    event.preventDefault();
    const game = state.games.find((item) => item.id === tile.dataset.id);
    if (game) openDetail(root, game);
  };
  root.onchange = async (event) => {
    const select = event.target.closest('[data-role="model-select"]');
    if (!select) return;
    try {
      await call('dlss5.selectModel', { id: select.value });
      modelStatus = await call('dlss5.modelStatus').catch(() => modelStatus);
      modelStatusVersion = state.dlss5Version || 0;
      const panel = root.querySelector('.model-panel');
      if (panel) {
        panel.outerHTML = modelPanelMarkup(modelStatus);
      } else {
        cachedAt = 0;
        await renderDlss5(root);
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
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
        onRefresh: () => reloadWall(root),
        onRemove: () => {
          cachedKey = '';
          cachedAt = 0;
          renderWall(root);
        },
      })) return;
      if (action === 'open' && game) {
        await openDetail(root, game);
      } else if (action === 'github') {
        event.preventDefault();
        window.fgm.openUrl('https://github.com/ghostinthecamera/GITC-Uplift');
      } else if (action === 'import-model') {
        const reply = await call('dlss5.importModel');
        if (!reply?.cancelled) {
          toast(t('dlss5ModelImported'));
          cachedAt = 0;
          await renderDlss5(root);
        }
      } else if (action === 'delete-model') {
        const ok = await confirmAction({
          title: t('dlss5ModelDelete'),
          body: t('dlss5ModelDeleteConfirm'),
          confirmLabel: t('dlss5ModelDelete'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        await call('dlss5.deleteModel');
        toast(t('dlss5ModelDeleted'));
        cachedAt = 0;
        await renderDlss5(root);
      } else if (action === 'open-model') {
        await call('openPath', { path: modelStatus?.directory || '' });
      } else if (action === 'download-quark') {
        window.fgm.openUrl('https://pan.quark.cn/s/996eb5313530');
      } else if (action === 'download-baidu') {
        window.fgm.openUrl('https://pan.baidu.com/s/1oruBizj3uVHpq_luF9KJew?pwd=1234');
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}
