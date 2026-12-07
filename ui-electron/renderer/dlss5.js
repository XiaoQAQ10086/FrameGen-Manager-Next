import { $, apiLabel, call, confirmAction, esc, githubIcon, hideProgress, prettyPath, showProgress, state, syncRemovedCount, toast, trashIcon } from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { showRemoved } from './removed.js';
import { hotkeyLabel, startHotkeyRecording } from './dlss5-hotkey.js';

let inspections = {};
let modelStatus = null;
let selected = null;
let detail = null;
let detailApi = 'auto';
let detailProxy = 'auto';
let recording = false;
let activeHotkeyCleanup = null;
let serial = 0;
let cachedKey = '';
let cachedAt = 0;
const CACHE_MS = 60000;
const INSPECT_WORKERS = 4;

function modelPanelMarkup() {
  const models = modelStatus?.models || [];
  const activeId = modelStatus?.activeId;
  const present = Boolean(modelStatus?.present);
  const active = models.find((model) => model.id === activeId) || null;
  const bytes = active?.size || 0;
  const size = present
    ? (bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${Math.round(bytes / 1024 / 1024)} MB`)
    : '';
  return `
    <section class="panel model-panel">
      <div class="ctitle">${t('dlss5ModelTitle')}</div>
      ${present ? '' : `<p class="model-warning">${t('dlss5ModelWarning')}</p>`}
      ${present ? '' : `<div class="model-downloads">
        <button class="btn wide" data-action="download-quark" type="button">${t('dlss5ModelQuark')}</button>
        <button class="btn wide" data-action="download-baidu" type="button">${t('dlss5ModelBaidu')}</button>
      </div>`}
      <div class="select-wrap"><select class="model-select" data-role="model-select" aria-label="${esc(t('dlss5ModelTitle'))}" ${models.length ? '' : 'disabled'}>
        ${models.length
          ? models.map((model) => `<option value="${esc(model.id)}" ${model.id === activeId ? 'selected' : ''}>${esc(model.name)}</option>`).join('')
          : `<option>${t('dlss5ModelNone')}</option>`}
      </select></div>
      ${present ? `<span class="muted small">${esc(size)}</span>` : ''}
      <div class="model-actions">
        <button class="btn wide" data-action="import-model" type="button">${present ? t('dlss5ModelReplace') : t('dlss5ModelImport')}</button>
        <button class="btn wide" data-action="open-model" type="button">${t('openFolder')}</button>
        ${present ? `<button class="btn wide danger" data-action="delete-model" type="button">${t('dlss5ModelDelete')}</button>` : ''}
      </div>
      <p class="hint">${t('dlss5ModelHint')}</p>
    </section>`;
}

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
          <button class="btn" data-action="add" type="button">${t('addGame')}</button>
          <button class="btn hidden" data-action="removed" type="button">${t('removedTitle')}</button>
          <button class="btn scan" data-action="scan" type="button">${t('scanGames')}</button>
        </div>
      </header>
      <main class="layout">
        <aside class="side">
          <section class="panel">
            <div class="ctitle">${t('modeSourceTitle')}</div>
            <div class="chips"><span class="chip gpu-chip">${t('dlss5Gpus')}</span></div>
            <a class="source-link" data-action="github" href="#">${githubIcon}<span>${t('modeSourceLink')}</span></a>
          </section>
          ${modelPanelMarkup()}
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

async function load(root) {
  const games = state.games.slice();
  let next = 0;
  const worker = async () => {
    while (next < games.length) {
      const game = games[next++];
      try {
        inspections[game.id] = await call('dlss5.inspect', { targetDir: game.targetDirectory });
      } catch {
        inspections[game.id] = null;
      }
    }
  };
  await Promise.all(
    Array.from({ length: Math.min(INSPECT_WORKERS, games.length) }, worker),
  );
}

function deployed(reply) {
  return reply && ['installed', 'outdated', 'partial', 'conflict', 'installedWithoutManifest'].includes(reply.state);
}

function tileStateTag(reply) {
  const map = {
    installed: ['ok', t('dlss5Deployed')],
    outdated: ['warn', t('dlss5StateOutdated')],
    partial: ['warn', t('dlss5StatePartial')],
    conflict: ['warn', t('dlss5StateConflict')],
    installedWithoutManifest: ['warn', t('dlss5StateNoManifest')],
  };
  return map[reply?.state] || ['', t('dlss5NotDeployed')];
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
            <span class="tag ${tileStateTag(reply)[0]}">${esc(tileStateTag(reply)[1])}</span>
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
        await call('library.scan');
        state.games = (await call('library.list')).games || [];
        await load(root);
        renderWall(root);
      } else if (action === 'add') {
        const picked = await call('pickExecutable', { title: t('pickExeTitle') });
        if (!picked.cancelled) {
          await call('library.addManual', { exePath: picked.path });
          state.games = (await call('library.list')).games || [];
          await load(root);
          cachedAt = Date.now();
          renderWall(root);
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
  const occupiedProxies = new Set();
  const reply = inspections[game.id] || {};
  const locked = reply.state === 'installed';
  const update = reply.state === 'outdated';
  const redeploy = ['partial', 'conflict', 'installedWithoutManifest'].includes(reply.state);
  detail?.remove();
  detail = document.createElement('div');
  detail.className = 'overlay';
  detail.innerHTML = `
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
          <label><span>${t('optionProxySlot')}</span><div class="select-wrap"><select data-detail="proxy">
            <option value="auto">${esc(t('dlss5ProxyAuto', { proxy: autoProxy(resolveEffectiveApi(game), occupiedProxies) }))}</option>
            <option value="dxgi.dll">dxgi.dll</option><option value="d3d12.dll">d3d12.dll</option>
            <option value="d3d11.dll">d3d11.dll</option><option value="d3d10.dll">d3d10.dll</option>
            <option value="d3d9.dll">d3d9.dll</option><option value="opengl32.dll">opengl32.dll</option>
          </select></div></label>
        </div>
        <div class="kv2 hotkey-row"><span>${t('dlss5OverlayKey')}</span>
          <div class="hotkey-controls">
            <b class="badge">${esc(hotkeyLabel(reply.hotkeyVk))}</b>
            <button class="btn small" data-action="record-hotkey" type="button">${t('dlss5RecordHotkey')}</button>
          </div>
        </div>
        <p class="hint">${t('dlss5DetailSubtitle')}</p>
        ${reply.modelPresent === false ? `<p class="model-warning">${t('dlss5ModelWarning')}</p>` : ''}
      </div>
      <footer class="modal-foot">
        <span class="muted small">${t('deployCloseGameHint')}</span>
        <div class="foot-actions">
          <button class="btn" data-action="open-folder" type="button">${t('openFolder')}</button>
          <button class="btn danger" data-action="uninstall" type="button" ${deployed(reply) ? '' : 'disabled'}>${t('dlss5Uninstall')}</button>
          <button class="btn success" data-action="install" type="button" ${locked || reply.modelPresent === false ? 'disabled' : ''} ${locked ? `title="${esc(t('dlss5Deployed'))}"` : (reply.modelPresent === false ? `title="${esc(t('dlss5ModelWarning'))}"` : '')}>${update ? t('dlss5Update') : (redeploy ? t('dlss5DeployAgain') : t('dlss5Install'))}</button>
        </div>
      </footer>
    </section>`;
  $('#modal-root').appendChild(detail);
  const refreshProxyLabel = () => {
    const autoOption = detail?.querySelector('[data-detail="proxy"] option[value="auto"]');
    if (autoOption) {
      autoOption.textContent = t('dlss5ProxyAuto', { proxy: autoProxy(resolveEffectiveApi(game), occupiedProxies) });
    }
  };
  call('proxyStatus', { targetDir: game.targetDirectory })
    .then((status) => {
      for (const entry of status.proxies || []) {
        if (entry.owner && entry.owner !== 'dlss5') {
          occupiedProxies.add(String(entry.module).toLowerCase());
        }
      }
      const proxySelect = detail?.querySelector('[data-detail="proxy"]');
      if (proxySelect) {
        [...proxySelect.options].forEach((opt) => {
          if (opt.value !== 'auto') opt.disabled = occupiedProxies.has(opt.value.toLowerCase());
        });
      }
      refreshProxyLabel();
    })
    .catch(() => {});
  const close = () => {
    activeHotkeyCleanup?.();
    detail?.remove();
    detail = null;
  };
  $('[data-action="close-detail"]', detail).onclick = close;
  $('[data-action="open-folder"]', detail).onclick = () => call('openPath', { path: game.targetDirectory });
  $('[data-action="record-hotkey"]', detail).onclick = () => recordHotkey(game);
  $('[data-action="install"]', detail).onclick = () => install(root, game, occupiedProxies);
  $('[data-action="uninstall"]', detail).onclick = () => uninstall(root, game);
  detail.onchange = (event) => {
    if (event.target.dataset.detail === 'api') {
      detailApi = event.target.value;
      refreshProxyLabel();
    }
    if (event.target.dataset.detail === 'proxy') detailProxy = event.target.value;
  };
  detail.onclick = (event) => {
    if (event.target === detail) {
      close();
    }
  };
}

function resolveEffectiveApi(game) {
  if (detailApi && detailApi !== 'auto') return detailApi;
  if (detailApi === '') return '';
  const known = String(game.graphicsApi || '').toLowerCase();
  return known === 'unknown' ? '' : known;
}

function autoProxy(api, occupiedProxies) {
  if (!api) return '—';
  if (api === 'vulkan') return t('optionOff');
  const candidates = {
    dx12: ['dxgi.dll', 'd3d12.dll'],
    dx11: ['dxgi.dll', 'd3d11.dll'],
    dx10: ['dxgi.dll', 'd3d10.dll'],
    dx9: ['d3d9.dll'],
    opengl: ['opengl32.dll'],
  }[api] || ['dxgi.dll'];
  return candidates.find((name) => !occupiedProxies.has(name)) || candidates[0];
}

async function install(root, game, occupiedProxies = new Set()) {
  const api = resolveEffectiveApi(game);
  if (!api) {
    toast(t('dlss5ApiRequired'), 'warn');
    return;
  }
  if (!(await confirmAction({
    title: t('dlss5Install'),
    body: t('dlss5ConfirmBody', { game: game.name }),
    confirmLabel: t('dlss5Install'),
    cancelLabel: t('cancel'),
  }))) return;
  const proxy = api === 'vulkan'
    ? undefined
    : (detailProxy === 'auto' ? autoProxy(api, occupiedProxies) : detailProxy);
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
    detail?.remove();
    detail = null;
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
    detail?.remove();
    detail = null;
    cachedAt = 0;
    await load(root);
    renderWall(root);
    toast(
      reply.conflicts?.length
        ? t('dlss5UninstallConflicts', { count: reply.conflicts.length })
        : t('dlss5Uninstalled'),
    );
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
