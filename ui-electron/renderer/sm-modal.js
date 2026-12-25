import { $, call, esc, hideProgress, prettyPath, showProgress, state, toast } from './core.js';
import { hotkeyLabel, keyToVirtualKey } from './dlss5-hotkey.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';

const PROXY_SLOTS = ['version.dll', 'winmm.dll', 'dinput8.dll', 'd3d11.dll', 'dsound.dll'];
const FPS_PRESETS = ['auto', '0', '60', '72', '90', '120'];

const VK_TO_NAMED = {
  0x70: 'F1', 0x71: 'F2', 0x72: 'F3', 0x73: 'F4', 0x74: 'F5', 0x75: 'F6',
  0x76: 'F7', 0x77: 'F8', 0x78: 'F9', 0x79: 'F10', 0x7A: 'F11', 0x7B: 'F12',
  0x2D: 'INSERT', 0x24: 'HOME', 0x23: 'END', 0x21: 'PGUP', 0x22: 'PGDN',
};

function slotOwnerLabel(owner) {
  return {
    dlss5: 'DLSS5',
    framegen: t('navFrameGeneration'),
    frayxel: t('navFrayxel'),
    anr: 'ANR',
    reframework: 'REFramework',
    other: t('deploySlotOccupiedOther'),
  }[owner] || owner;
}

export function formatSmToggleKey(raw) {
  const str = String(raw ?? 'F11').trim();
  if (!str) return 'F11';
  if (str === '0' || str === '-1') return t('frayxelShortcutDisabled');
  if (str.toLowerCase().startsWith('0x')) {
    const vk = Number.parseInt(str.slice(2), 16);
    if (Number.isFinite(vk) && vk > 0) return VK_TO_NAMED[vk] || hotkeyLabel(vk);
  }
  return str.toUpperCase();
}

export function formatSmFpsCap(raw) {
  const str = String(raw ?? 'auto').trim().toLowerCase();
  if (!str || str === 'auto') return t('smFpsCapAutoShort');
  if (str === '0') return t('smFpsCapOffShort');
  return `${str} FPS`;
}

export async function openSmModal({ game, mode, isEdit = false, onChanged }) {
  if (!isEdit && (!game?.renderExe || !String(game.renderExe).trim())) {
    toast(t('errFileNotFound'), 'error');
    return;
  }
  const saved = mode?.smoothMotionOptions || {};
  let proxyInfo = { proxies: [], recommendedSmProxy: 'version.dll' };
  if (!isEdit) {
    try {
      proxyInfo = await call('proxyStatus', {
        targetDir: game.targetDirectory,
        gameExe: game.renderExe || undefined,
        avoidDinput8: mode?.engine === 'reEngine',
      });
    } catch {
      // Fall back to default slot order if inspection fails.
    }
  }

  const occupied = new Map();
  for (const entry of proxyInfo.proxies || []) {
    if (entry.owner && entry.owner !== 'smoothMotion') {
      occupied.set(String(entry.module || '').toLowerCase(), entry.owner);
    }
  }
  const recommended = proxyInfo.recommendedSmProxy || 'version.dll';
  const initialSlot = isEdit
    ? (saved.proxySlot || 'version.dll')
    : (PROXY_SLOTS.includes(recommended) ? recommended : 'version.dll');

  const rawCap = String(saved.sourceFpsCap || 'auto').trim();
  const normalizedCap = rawCap.toLowerCase() === 'auto' ? 'auto' : rawCap;
  const isPresetCap = FPS_PRESETS.includes(normalizedCap);
  const initialFpsSelect = isPresetCap ? normalizedCap : 'custom';
  const initialCustomFps = isPresetCap ? '60' : (normalizedCap || '60');
  let currentToggleKey = String(saved.toggleKey || 'F11').trim() || 'F11';
  const initialLogging = saved.logging === '1' || saved.logging === true ? '1' : '0';

  const autoPrefix = t('deployAutoTag');
  const proxyOptionsHtml = PROXY_SLOTS.map((slot) => {
    const owner = occupied.get(slot.toLowerCase());
    const isRec = !isEdit && slot.toLowerCase() === recommended.toLowerCase();
    const suffix = slot === 'version.dll' ? t('smProxyDirectTag') : t('smProxyUalTag');
    const label = owner
      ? `${slot} (${slotOwnerLabel(owner)})`
      : `${isRec ? autoPrefix : ''}${slot}${suffix}`;
    const selected = slot.toLowerCase() === initialSlot.toLowerCase() ? ' selected' : '';
    const disabled = owner ? ' disabled' : '';
    return `<option value="${esc(slot)}"${selected}${disabled}>${esc(label)}</option>`;
  }).join('');

  let stopRecording = null;
  const cover = state.covers[game.id];
  const { overlay, close } = openModal({
    html: `
      <section class="modal deploy-modal" role="dialog" aria-modal="true">
        <header class="modal-head">
          <div class="modal-game-head">
            <div class="modal-cover">${cover ? `<img src="${esc(cover)}" alt="">` : esc(game.name.slice(0, 1))}</div>
            <div>
              <h2 title="${esc(game.name)}">${esc(isEdit ? t('smConfigTitle') : t('smDeployTitle'))}</h2>
              <p class="muted">${esc(game.name)} · ${esc(prettyPath(game.targetDirectory))}</p>
            </div>
          </div>
          <button class="icon-btn" data-close type="button" aria-label="${esc(t('close'))}">✕</button>
        </header>
        <p class="hint">${esc(t('smModalHint'))}</p>
        <div class="options">
          ${isEdit
            ? `<label><span>${esc(t('proxyDllLabel'))}</span><div><b class="badge mode">${esc(initialSlot)}</b></div></label>`
            : `<label><span>${esc(t('proxyDllLabel'))}</span>
                 <div class="select-wrap">
                   <select data-field="proxy">${proxyOptionsHtml}</select>
                 </div>
               </label>`}
          <label><span>${esc(t('smFpsCapLabel'))}</span>
            <div style="display:flex;align-items:center;gap:8px;flex:1;">
              <div class="select-wrap" style="flex:1;">
                <select data-field="fps-preset">
                  <option value="auto"${initialFpsSelect === 'auto' ? ' selected' : ''}>${esc(t('smFpsCapAuto'))}</option>
                  <option value="0"${initialFpsSelect === '0' ? ' selected' : ''}>${esc(t('smFpsCapOff'))}</option>
                  <option value="60"${initialFpsSelect === '60' ? ' selected' : ''}>60 FPS</option>
                  <option value="72"${initialFpsSelect === '72' ? ' selected' : ''}>72 FPS</option>
                  <option value="90"${initialFpsSelect === '90' ? ' selected' : ''}>90 FPS</option>
                  <option value="120"${initialFpsSelect === '120' ? ' selected' : ''}>120 FPS</option>
                  <option value="custom"${initialFpsSelect === 'custom' ? ' selected' : ''}>${esc(t('smFpsCapCustom'))}</option>
                </select>
              </div>
              <input class="input${initialFpsSelect === 'custom' ? '' : ' hidden'}" data-field="fps-custom" type="number" min="15" max="1000" step="1" value="${esc(initialCustomFps)}" style="width:92px;" aria-label="${esc(t('smFpsCapCustom'))}">
            </div>
          </label>
          <label><span>${esc(t('smToggleKeyLabel'))}</span>
            <div style="display:flex;align-items:center;gap:8px;justify-content:flex-start;">
              <b class="badge" data-role="hotkey-badge">${esc(formatSmToggleKey(currentToggleKey))}</b>
              <button class="btn small" data-action="record-key" type="button">${esc(t('frayxelRecordShortcut'))}</button>
            </div>
          </label>
          <label><span>${esc(t('smLoggingLabel'))}</span>
            <div class="select-wrap">
              <select data-field="logging">
                <option value="0"${initialLogging === '0' ? ' selected' : ''}>${esc(t('smLoggingOff'))}</option>
                <option value="1"${initialLogging === '1' ? ' selected' : ''}>${esc(t('smLoggingOn'))}</option>
              </select>
            </div>
          </label>
        </div>
        <footer class="modal-foot">
          <span class="muted small">${esc(t('deployCloseGameHint'))}</span>
          <div class="foot-actions">
            <button class="btn" data-close type="button">${esc(t('cancel'))}</button>
            <button class="btn success" data-submit type="button">${esc(isEdit ? t('frayxelSaveConfig') : t('deploy'))}</button>
          </div>
        </footer>
      </section>`,
    onClose: () => {
      if (stopRecording) stopRecording();
    },
  });

  const fpsSelect = $('[data-field="fps-preset"]', overlay);
  const fpsCustom = $('[data-field="fps-custom"]', overlay);
  const badge = $('[data-role="hotkey-badge"]', overlay);
  const recordBtn = $('[data-action="record-key"]', overlay);

  fpsSelect.onchange = () => {
    const custom = fpsSelect.value === 'custom';
    fpsCustom.classList.toggle('hidden', !custom);
    if (custom) fpsCustom.focus();
  };

  const syncHotkey = () => {
    badge.textContent = formatSmToggleKey(currentToggleKey);
  };

  recordBtn.onclick = () => {
    if (stopRecording) {
      stopRecording();
      return;
    }
    recordBtn.textContent = t('dlss5Recording');
    recordBtn.disabled = true;
    const onKeyDown = (event) => {
      event.preventDefault();
      event.stopPropagation();
      event.stopImmediatePropagation();
      if (event.key === 'Escape') {
        stopRecording?.();
        return;
      }
      const vk = keyToVirtualKey(event);
      stopRecording?.();
      if (!vk) {
        toast(t('smUnknown'), 'warn');
        return;
      }
      currentToggleKey = VK_TO_NAMED[vk] || `0x${vk.toString(16).toUpperCase().padStart(2, '0')}`;
      syncHotkey();
    };
    stopRecording = () => {
      window.removeEventListener('keydown', onKeyDown, true);
      stopRecording = null;
      recordBtn.textContent = t('frayxelRecordShortcut');
      recordBtn.disabled = false;
    };
    window.addEventListener('keydown', onKeyDown, true);
  };

  overlay.querySelectorAll('[data-close]').forEach((btn) => {
    btn.onclick = close;
  });

  let submitting = false;
  $('[data-submit]', overlay).onclick = async () => {
    if (submitting) return;
    stopRecording?.();
    let sourceFpsCap = fpsSelect.value;
    if (sourceFpsCap === 'custom') {
      const parsed = Number.parseInt(String(fpsCustom.value || '').trim(), 10);
      if (!Number.isFinite(parsed) || parsed < 15 || parsed > 1000) {
        toast(t('smFpsCapInvalid'), 'error');
        fpsCustom.focus();
        return;
      }
      sourceFpsCap = String(parsed);
    }
    submitting = true;
    const logging = $('[data-field="logging"]', overlay).value === '1';
    const chosenProxy = isEdit ? initialSlot : $('[data-field="proxy"]', overlay).value;
    close();
    showProgress(isEdit ? t('smSavingConfig') : t('deploying'));
    try {
      if (isEdit) {
        await call('sm.updateConfig', {
          game: game.name,
          exePath: game.renderExe || undefined,
          targetDir: game.targetDirectory,
          sourceFpsCap,
          toggleKey: currentToggleKey,
          logging,
        });
        await onChanged?.();
        toast(t('smConfigSaved'));
      } else {
        await call('sm.enable', {
          game: game.name,
          exePath: game.renderExe,
          targetDir: game.targetDirectory,
          proxySlot: chosenProxy,
          sourceFpsCap,
          toggleKey: currentToggleKey,
          logging,
        });
        await onChanged?.();
        toast(t('smEnabledDone'));
      }
    } catch (error) {
      toast(error.message, 'error');
    } finally {
      hideProgress();
    }
  };
}
