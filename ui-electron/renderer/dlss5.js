import {
  $, apiLabel, call, confirmAction, esc, githubIcon, hideProgress, isLibraryScanning,
  markModesDirty, prettyPath, proxyOwnerLabel, runLibraryScan, showProgress, state,
  syncRemovedCount, toast, trashIcon,
} from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';
import { loadCovers } from './covers.js';
import { openBatchRestoreModal } from './batch-restore.js';
import { showRemoved } from './removed.js';
import { hotkeyLabel, startHotkeyRecording } from './dlss5-hotkey.js';
import { modelPanelMarkup } from './dlss5-model.js';
import {
  autoProxy,
  buildProxySelectState,
  dlss5ActionMeta,
  formatConflictSummary,
  isDlss5Deployed,
  tileStateTag,
} from './dlss5-state.js';

let inspections = {};
let modelStatus = null;
let selected = null;
let detail = null;
let detailClose = null;
let detailApi = 'auto';
let detailProxy = 'auto';
let recording = false;
let activeHotkeyCleanup = null;
let serial = 0;
let cachedKey = '';
let cachedAt = 0;
const CACHE_MS = 60000;

export async function renderDlss5(root) {
  const current = ++serial;
  modelStatus = await call('dlss5.modelStatus').catch(() => null);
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
          <button class="btn scan${isLibraryScanning() ? ' loading' : ''}" data-action="scan" type="button">${t('scanGames')}</button>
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

  const key = state.games.map((game) => game.targetDirectory).join('|');
  if (Object.keys(inspections).length && key === cachedKey) {
    renderWall(root);
    bind(root);
    syncRemovedCount(root);
    root.dataset.ready = '1';
    if (Date.now() - cachedAt < CACHE_MS) return;
    load(root).then(() => {
      if (current === serial && state.section === 'dlss5') renderWall(root);
    });
    return;
  }
  await load(root);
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

function renderWall(root) {
  if (state.section !== 'dlss5') return;
  const wall = $('[data-role="games"]', root);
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
    await call('dlss5.selectModel', { id: select.value });
    cachedAt = 0;
    await renderDlss5(root);
  };
  root.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    const game = state.games.find((item) => item.id === target.dataset.id);
    try {
      if (action === 'removed') {
        await showRemoved(async () => {
          state.games = (await call('library.list')).games || [];
          await load(root);
          cachedAt = Date.now();
          renderWall(root);
        });
      } else if (action === 'batch-restore') {
        await openBatchRestoreModal(async () => {
          cachedAt = 0;
          await load(root);
          cachedAt = Date.now();
          renderWall(root);
        });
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
        cachedKey = '';
        cachedAt = 0;
        renderWall(root);
        syncRemovedCount(root);
      } else if (action === 'open' && game) {
        openDetail(root, game);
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
      } else if (action === 'scan') {
        await runLibraryScan({
          onRefresh: async () => {
            await load(root);
            cachedAt = Date.now();
            renderWall(root);
          },
        });
      } else if (action === 'add') {
        const picked = await call('pickExecutable', { title: t('pickExeTitle') });
        if (!picked.cancelled) {
          await call('library.addManual', { exePath: picked.path });
          state.games = (await call('library.list')).games || [];
          markModesDirty();
          await load(root);
          cachedAt = Date.now();
          renderWall(root);
          toast(t('gameAddedToast'));
        }
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}

function openDetail(root, game) {
  selected = game;
  const knownApi = String(game.graphicsApi || '').toLowerCase();
  const isUnknownApi = !knownApi || knownApi === 'unknown';
  detailApi = isUnknownApi ? '' : 'auto';
  detailProxy = 'auto';
  const occupiedProxies = new Map();
  const reshadeProxies = new Set();
  const reply = inspections[game.id] || {};
  const actionMeta = dlss5ActionMeta(reply, t);
  detailClose?.();
  const modal = openModal({
    html: `
    <section class="modal dlss-modal" role="dialog" aria-modal="true">
      <header class="modal-head">
        <div><h2 title="${esc(game.name)}">${esc(game.name)}</h2><p class="muted">${esc(prettyPath(game.targetDirectory))}</p></div>
        <button class="icon-btn" data-action="close-detail" type="button">✕</button>
      </header>
      <div class="dlss-detail">
        <div class="options">
          <label><span>${t('deployGraphicsApi')}</span><div class="select-wrap"><select data-detail="api">
            ${isUnknownApi
              ? `<option value="" selected>${esc(t('dlss5ApiRequired'))}</option>`
              : `<option value="auto">${esc(t('dlss5ApiAuto', { api: knownApi.toUpperCase() }))}</option>`}
            <option value="dx12">DX12</option><option value="dx11">DX11</option><option value="dx10">DX10</option>
            <option value="dx9">DX9</option><option value="vulkan">Vulkan</option><option value="opengl">OpenGL</option>
          </select></div></label>
          <label><span>${t('optionProxySlot')}</span><div class="select-wrap"><select data-detail="proxy"></select></div></label>
        </div>
        <div class="kv2 hotkey-row"><span>${t('dlss5OverlayKey')}</span>
          <div class="hotkey-controls">
            <b class="badge">${esc(hotkeyLabel(reply.hotkeyVk))}</b>
            <button class="btn small" data-action="record-hotkey" type="button">${t('dlss5RecordHotkey')}</button>
          </div>
        </div>
        <p class="hint hidden" data-role="vulkan-hint">${t('dlss5VulkanHint')}</p>
        <p class="model-warning hidden" data-role="proxy-busy"></p>
        <p class="hint">${t('dlss5DetailSubtitle')}</p>
        ${reply.modelPresent === false ? `<p class="model-warning">${t('dlss5ModelWarning')}</p>` : ''}
      </div>
      <footer class="modal-foot">
        <span class="muted small">${t('deployCloseGameHint')}</span>
        <div class="foot-actions">
          <button class="btn" data-action="open-folder" type="button">${t('openFolder')}</button>
          <button class="btn danger" data-action="uninstall" type="button" ${actionMeta.canUninstall ? '' : 'disabled'}>${t('dlss5Uninstall')}</button>
          <button class="btn success" data-action="install" type="button" ${actionMeta.disabled ? 'disabled' : ''} ${actionMeta.title ? `title="${esc(actionMeta.title)}"` : ''}>${actionMeta.label}</button>
        </div>
      </footer>
    </section>`,
    onClose: () => {
      activeHotkeyCleanup?.();
      detail = null;
      detailClose = null;
    },
  });
  detail = modal.overlay;
  detailClose = modal.close;
  const syncProxyOptions = () => {
    const effectiveApi = resolveEffectiveApi(game);
    const proxyState = buildProxySelectState(
      effectiveApi,
      occupiedProxies,
      detailProxy,
      t,
      proxyOwnerLabel,
      reshadeProxies,
    );
    detailProxy = proxyState.selectedValue;
    const proxySelect = detail?.querySelector('[data-detail="proxy"]');
    if (proxySelect) {
      proxySelect.innerHTML = proxyState.options
        .map((opt) => `<option value="${esc(opt.value)}"${opt.disabled ? ' disabled' : ''}>${esc(opt.label)}</option>`)
        .join('');
      proxySelect.disabled = proxyState.disabled;
      proxySelect.value = proxyState.selectedValue;
    }
    const vulkanHint = detail?.querySelector('[data-role="vulkan-hint"]');
    if (vulkanHint) vulkanHint.classList.toggle('hidden', effectiveApi !== 'vulkan');
    const busyHint = detail?.querySelector('[data-role="proxy-busy"]');
    if (busyHint) {
      busyHint.textContent = proxyState.allOccupied
        ? t('dlss5ProxyAllBusyHint', { slots: proxyState.occupiedSummary })
        : '';
      busyHint.classList.toggle('hidden', !proxyState.allOccupied);
    }
    const installBtn = detail?.querySelector('[data-action="install"]');
    if (installBtn) {
      installBtn.disabled = actionMeta.disabled || proxyState.allOccupied;
      installBtn.title = actionMeta.title || (proxyState.allOccupied ? t('dlss5ProxyAllBusy') : '');
    }
  };
  syncProxyOptions();
  call('proxyStatus', { targetDir: game.targetDirectory })
    .then((status) => {
      for (const entry of status.proxies || []) {
        const moduleName = String(entry.module || '').toLowerCase();
        if (!moduleName) continue;
        const reusableReShade = Boolean(entry.isReShade)
          && (!entry.owner || entry.owner === 'dlss5' || entry.owner === 'other');
        if (reusableReShade) {
          reshadeProxies.add(moduleName);
        } else if (entry.owner && entry.owner !== 'dlss5') {
          occupiedProxies.set(moduleName, entry.owner);
        }
      }
      syncProxyOptions();
    })
    .catch(() => {});
  const close = () => detailClose?.();
  $('[data-action="close-detail"]', detail).onclick = close;
  $('[data-action="open-folder"]', detail).onclick = () => call('openPath', { path: game.targetDirectory });
  $('[data-action="record-hotkey"]', detail).onclick = () => recordHotkey(game);
  $('[data-action="install"]', detail).onclick = () => install(root, game, occupiedProxies, reshadeProxies);
  $('[data-action="uninstall"]', detail).onclick = () => uninstall(root, game);
  detail.onchange = (event) => {
    if (event.target.dataset.detail === 'api') {
      detailApi = event.target.value;
      syncProxyOptions();
    }
    if (event.target.dataset.detail === 'proxy') detailProxy = event.target.value;
  };
}

function resolveEffectiveApi(game) {
  if (detailApi && detailApi !== 'auto') return detailApi;
  if (detailApi === '') return '';
  const known = String(game.graphicsApi || '').toLowerCase();
  return known === 'unknown' ? '' : known;
}

async function install(root, game, occupiedProxies = new Map(), reshadeProxies = new Set()) {
  const api = resolveEffectiveApi(game);
  if (!api) {
    toast(t('dlss5ApiRequired'), 'warn');
    return;
  }
  const proxy = api === 'vulkan'
    ? undefined
    : (detailProxy === 'auto' ? autoProxy(api, occupiedProxies, t, reshadeProxies) : detailProxy);
  if (api !== 'vulkan' && !proxy) {
    toast(t('dlss5ProxyAllBusy'), 'warn');
    return;
  }
  if (!(await confirmAction({
    title: t('dlss5Install'),
    body: t('dlss5ConfirmBody', { game: game.name }),
    confirmLabel: t('dlss5Install'),
    cancelLabel: t('cancel'),
  }))) return;
  showProgress(t('dlss5Install'));
  try {
    if (api !== String(game.graphicsApi || '').toLowerCase()) {
      await call('library.setGraphicsApi', { gameId: game.id, api }).catch(() => {});
      game.graphicsApi = api;
    }
    const reply = await call('dlss5.install', {
      exePath: game.renderExe,
      targetDir: game.targetDirectory,
      api,
      proxy,
    });
    detailClose?.();
    cachedAt = 0;
    await load(root);
    renderWall(root);
    toast(t('dlss5Complete', { proxy: reply.proxyModule || '—' }));
  } catch (error) {
    toast(`${t('dlss5Install')}: ${error.message}`, 'error');
  } finally {
    hideProgress();
  }
}

async function uninstall(root, game) {
  if (!(await confirmAction({
    title: t('dlss5Uninstall'),
    body: t('dlss5UninstallConfirm', { game: game.name }),
    confirmLabel: t('dlss5Uninstall'),
    cancelLabel: t('cancel'),
  }))) return;
  showProgress(t('dlss5Uninstall'));
  try {
    const reply = await call('dlss5.uninstall', { targetDir: game.targetDirectory });
    detailClose?.();
    cachedAt = 0;
    await load(root);
    renderWall(root);
    toast(formatConflictSummary(reply.conflicts, t), reply.conflicts?.length ? 'warn' : 'info');
  } catch (error) {
    toast(`${t('dlss5Uninstall')}: ${error.message}`, 'error');
  } finally {
    hideProgress();
  }
}


async function recordHotkey(game) {
  if (recording) return;
  recording = true;
  const finish = startHotkeyRecording({
    detail,
    game,
    onApplied: async (virtualKey) => {
      const page = document.querySelector('.page-host');
      if (page) await load(page);
      const badge = detail?.querySelector('.hotkey-row .badge');
      if (badge) badge.textContent = hotkeyLabel(virtualKey);
      renderWall(document.querySelector('.page-host') || document.querySelector('#view'));
    },
  });
  activeHotkeyCleanup = () => {
    recording = false;
    activeHotkeyCleanup = null;
    finish();
  };
}
