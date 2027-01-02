import {
  $, call, confirmAction, esc, hideProgress, prettyPath, proxyOwnerLabel, showProgress, toast,
} from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';
import { hotkeyLabel, startHotkeyRecording } from './dlss5-hotkey.js';
import {
  autoProxy,
  buildProxySelectState,
  dlss5ActionMeta,
  formatConflictSummary,
} from './dlss5-state.js';

let detail = null;
let detailClose = null;
let detailApi = 'auto';
let detailProxy = 'auto';
let recording = false;
let activeHotkeyCleanup = null;
let openToken = 0;

export function openDlss5Detail({ game, reply = {}, onReload }) {
  const token = ++openToken;
  const knownApi = String(game.graphicsApi || '').toLowerCase();
  const isUnknownApi = !knownApi || knownApi === 'unknown';
  detailApi = isUnknownApi ? '' : 'auto';
  detailProxy = 'auto';
  const occupiedProxies = new Map();
  const reshadeProxies = new Set();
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
          <div class="option-row hotkey-row"><span>${t('dlss5OverlayKey')}</span>
            <div class="hotkey-controls">
              <b class="badge">${esc(hotkeyLabel(reply.hotkeyVk))}</b>
              <button class="btn small" data-action="record-hotkey" type="button">${t('dlss5RecordHotkey')}</button>
            </div>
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
      if (token !== openToken || !modal.overlay.isConnected) return;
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

  $('[data-action="close-detail"]', detail).onclick = () => detailClose?.();
  $('[data-action="open-folder"]', detail).onclick = () => call('openPath', { path: game.targetDirectory });
  $('[data-action="record-hotkey"]', detail).onclick = () => recordHotkey(game, onReload);
  $('[data-action="install"]', detail).onclick = () => install(game, occupiedProxies, reshadeProxies, onReload);
  $('[data-action="uninstall"]', detail).onclick = () => uninstall(game, onReload);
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

async function install(game, occupiedProxies, reshadeProxies, onReload) {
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
    await onReload?.();
    toast(t('dlss5Complete', { proxy: reply.proxyModule || '—' }));
  } catch (error) {
    toast(`${t('dlss5Install')}: ${error.message}`, 'error');
  } finally {
    hideProgress();
  }
}

async function uninstall(game, onReload) {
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
    await onReload?.();
    toast(formatConflictSummary(reply.conflicts, t), reply.conflicts?.length ? 'warn' : 'info');
  } catch (error) {
    toast(`${t('dlss5Uninstall')}: ${error.message}`, 'error');
  } finally {
    hideProgress();
  }
}

async function recordHotkey(game, onReload) {
  if (recording) return;
  recording = true;
  const reset = () => {
    recording = false;
    activeHotkeyCleanup = null;
  };
  const finish = startHotkeyRecording({
    detail,
    game,
    onFinish: reset,
    onApplied: async (virtualKey) => {
      const badge = detail?.querySelector('.hotkey-controls .badge');
      if (badge) badge.textContent = hotkeyLabel(virtualKey);
      await onReload?.();
    },
  });
  activeHotkeyCleanup = () => {
    reset();
    finish();
  };
}
