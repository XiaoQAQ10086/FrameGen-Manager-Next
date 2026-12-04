import { $, apiLabel, call, confirmAction, esc, githubIcon, hideProgress, prettyPath, showProgress, state, syncRemovedCount, toast, trashIcon } from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { showRemoved } from './removed.js';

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
            <span class="tag ${deployed(reply) ? 'ok' : ''}">${esc(deployed(reply) ? t('dlss5Deployed') : t('dlss5NotDeployed'))}</span>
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
  detailApi = 'auto';
  detailProxy = 'auto';
  const reply = inspections[game.id] || {};
  const locked = reply.state === 'installed' || reply.state === 'installedWithoutManifest';
  const update = reply.state === 'outdated';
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
            <option value="auto">${esc(t('dlss5ApiAuto', { api: String(game.graphicsApi || 'dx12').toUpperCase() }))}</option>
            <option value="dx12">DX12</option><option value="dx11">DX11</option><option value="dx10">DX10</option>
            <option value="dx9">DX9</option><option value="vulkan">Vulkan</option><option value="opengl">OpenGL</option>
          </select></div></label>
          <label><span>${t('optionProxySlot')}</span><div class="select-wrap"><select data-detail="proxy">
            <option value="auto">${esc(t('dlss5ProxyAuto', { proxy: autoProxy(game) }))}</option>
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
          <button class="btn success" data-action="install" type="button" ${locked || reply.modelPresent === false ? 'disabled' : ''} ${locked ? `title="${esc(t('dlss5Deployed'))}"` : (reply.modelPresent === false ? `title="${esc(t('dlss5ModelWarning'))}"` : '')}>${update ? t('dlss5Update') : t('dlss5Install')}</button>
        </div>
      </footer>
    </section>`;
  $('#modal-root').appendChild(detail);
  const close = () => {
    activeHotkeyCleanup?.();
    detail?.remove();
    detail = null;
  };
  $('[data-action="close-detail"]', detail).onclick = close;
  $('[data-action="open-folder"]', detail).onclick = () => call('openPath', { path: game.targetDirectory });
  $('[data-action="record-hotkey"]', detail).onclick = () => recordHotkey(game);
  $('[data-action="install"]', detail).onclick = () => install(root, game);
  $('[data-action="uninstall"]', detail).onclick = () => uninstall(root, game);
  detail.onchange = (event) => {
    if (event.target.dataset.detail === 'api') detailApi = event.target.value;
    if (event.target.dataset.detail === 'proxy') detailProxy = event.target.value;
  };
  detail.onclick = (event) => {
    if (event.target === detail) {
      close();
    }
  };
}

function autoProxy(game) {
  const api = String(game.graphicsApi || '').toLowerCase();
  if (api === 'vulkan') return t('optionOff');
  if (api === 'dx9') return 'd3d9.dll';
  if (api === 'opengl') return 'opengl32.dll';
  return 'dxgi.dll';
}

function resolveApi(game) {
  return detailApi === 'auto'
    ? (String(game.graphicsApi || 'dx12').toLowerCase() === 'unknown'
        ? 'dx12'
        : String(game.graphicsApi).toLowerCase())
    : detailApi;
}

async function install(root, game) {
  if (!(await confirmAction({
    title: t('dlss5Install'),
    body: t('dlss5ConfirmBody', { game: game.name }),
    confirmLabel: t('dlss5Install'),
    cancelLabel: t('cancel'),
  }))) return;
  const api = resolveApi(game);
  const proxy = detailProxy === 'auto' ? undefined : detailProxy;
  showProgress(t('dlss5Install'));
  try {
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
  const button = detail?.querySelector('[data-action="record-hotkey"]');
  const buttonText = button?.textContent || t('dlss5RecordHotkey');
  if (button) {
    button.textContent = t('dlss5Recording');
    button.disabled = true;
  }
  const finish = () => {
    recording = false;
    activeHotkeyCleanup = null;
    if (button) {
      button.textContent = buttonText;
      button.disabled = false;
    }
  };
  const handler = async (event) => {
    event.preventDefault();
    window.removeEventListener('keydown', handler, true);
    const virtualKey = keyToVirtualKey(event);
    if (!virtualKey) {
      finish();
      toast(t('smUnknown'), 'warn');
      return;
    }
    try {
      const reply = await call('dlss5.setHotkey', {
        targetDir: game.targetDirectory,
        virtualKey,
        exePath: game.renderExe,
      });
      const page = document.querySelector('.page-host');
      if (page) await load(page);
      const badge = detail?.querySelector('.hotkey-row .badge');
      if (badge) badge.textContent = hotkeyLabel(virtualKey);
      renderWall(document.querySelector('.page-host') || document.querySelector('#view'));
      if (reply.queued) {
        toast(t('dlss5HotkeyQueued'), 'warn');
      } else if (reply.deferred) {
        toast(t('dlss5HotkeyDeferred'), 'warn');
      } else {
        toast(t('dlss5HotkeySaved', { key: hotkeyLabel(virtualKey) }));
      }
    } catch (error) {
      toast(error.message, 'error');
    } finally {
      finish();
    }
  };
  activeHotkeyCleanup = () => {
    window.removeEventListener('keydown', handler, true);
    finish();
  };
  window.addEventListener('keydown', handler, true);
}

function hotkeyLabel(vk) {
  const value = Number(vk);
  if (!Number.isFinite(value) || value <= 0) return 'Home';
  const names = {
    0x08: 'Backspace', 0x09: 'Tab', 0x0d: 'Enter', 0x1b: 'Esc', 0x20: 'Space',
    0x21: 'PageUp', 0x22: 'PageDown', 0x23: 'End', 0x24: 'Home', 0x25: 'Left',
    0x26: 'Up', 0x27: 'Right', 0x28: 'Down', 0x2d: 'Insert', 0x2e: 'Delete',
  };
  if (names[value]) return names[value];
  if (value >= 0x70 && value <= 0x7b) return `F${value - 0x6f}`;
  if ((value >= 65 && value <= 90) || (value >= 48 && value <= 57)) return String.fromCharCode(value);
  return `VK ${value}`;
}

function keyToVirtualKey(event) {
  const key = event.key;
  if (/^[a-zA-Z]$/.test(key)) return key.toUpperCase().charCodeAt(0);
  if (/^[0-9]$/.test(key)) return key.charCodeAt(0);
  if (/^F([1-9]|1[0-2])$/.test(key)) return 0x70 + Number(key.slice(1)) - 1;
  return {
    Backspace: 0x08,
    Tab: 0x09,
    Enter: 0x0d,
    Escape: 0x1b,
    ' ': 0x20,
    PageUp: 0x21,
    PageDown: 0x22,
    End: 0x23,
    Home: 0x24,
    ArrowLeft: 0x25,
    ArrowUp: 0x26,
    ArrowRight: 0x27,
    ArrowDown: 0x28,
    Insert: 0x2d,
    Delete: 0x2e,
  }[key] || null;
}
