import { $, call, esc, hideProgress, prettyPath, showProgress, state, toast } from './core.js';
import { keyToVirtualKey } from './dlss5-hotkey.js';
import { formatShortcutLabel } from './frayxel-view.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';

const PROXY_SLOTS = ['dxgi.dll', 'version.dll', 'winmm.dll', 'dbghelp.dll', 'd3d12.dll'];
const MULTIPLIERS = [2, 3, 4, 5, 6];

function slotOwnerLabel(owner) {
  return {
    dlss5: 'DLSS5',
    framegen: t('navFrameGeneration'),
    smoothMotion: 'Smooth Motion',
    anr: 'ANR',
    reframework: 'REFramework',
    other: t('deploySlotOccupiedOther'),
  }[owner] || owner;
}

export async function openFrayxelModal({ game, mode, isEdit = false, onChanged }) {
  const saved = mode?.frayxelOptions || {};
  let proxyInfo = { proxies: [], recommendedFrayxelProxy: 'dxgi.dll' };
  if (!isEdit) {
    try {
      proxyInfo = await call('proxyStatus', {
        targetDir: game.targetDirectory,
        gameExe: game.renderExe || undefined,
      });
    } catch {
      // Fall back to default proxy slot ordering when inspection fails.
    }
  }

  const occupied = new Map();
  for (const entry of proxyInfo.proxies || []) {
    if (entry.owner && entry.owner !== 'frayxel') {
      occupied.set(String(entry.module || '').toLowerCase(), entry.owner);
    }
  }
  const rawRec = String(proxyInfo.recommendedFrayxelProxy || '').toLowerCase();
  const freeSlots = PROXY_SLOTS.filter((slot) => !occupied.has(slot.toLowerCase()));
  const recommended = freeSlots.find((slot) => slot.toLowerCase() === rawRec) || freeSlots[0] || '';
  const hasFreeSlot = isEdit || freeSlots.length > 0;
  const initialSlot = isEdit
    ? (saved.proxySlot || 'dxgi.dll')
    : (recommended || PROXY_SLOTS[0]);
  const savedMode = String(saved.mode || 'standard').toLowerCase();
  const initialMode = savedMode === 'performance' || savedMode === 'balanced'
    ? savedMode
    : 'standard';
  const initialMult = MULTIPLIERS.includes(Number(saved.multiplier)) ? Number(saved.multiplier) : 2;
  let currentShortcut = String(saved.shortcutKey || '0x2D').trim() || '0x2D';

  const autoPrefix = t('deployAutoTag');
  const proxyOptionsHtml = PROXY_SLOTS.map((slot) => {
    const owner = occupied.get(slot.toLowerCase());
    const isRec = !isEdit && Boolean(recommended) && slot.toLowerCase() === recommended.toLowerCase();
    const label = owner
      ? `${slot} (${slotOwnerLabel(owner)})`
      : `${isRec ? autoPrefix : ''}${slot}`;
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
              <h2 title="${esc(game.name)}">${esc(isEdit ? t('frayxelConfigTitle') : t('frayxelDeployTitle'))}</h2>
              <p class="muted">${esc(game.name)} · ${esc(prettyPath(game.targetDirectory))}</p>
            </div>
          </div>
          <button class="icon-btn" data-close type="button" aria-label="${esc(t('close'))}">✕</button>
        </header>
        <p class="hint">${esc(t('frayxelModalHint'))}</p>
        <div class="options">
          ${isEdit
            ? `<label><span>${esc(t('proxyDllLabel'))}</span><div><b class="badge mode">${esc(initialSlot)}</b></div></label>`
            : `<label><span>${esc(t('proxyDllLabel'))}</span>
                 <div class="select-wrap">
                   <select data-field="proxy">${proxyOptionsHtml}</select>
                 </div>
               </label>`}
          <label><span>${esc(t('frayxelModeLabel'))}</span>
            <div class="select-wrap">
              <select data-field="mode">
                <option value="standard"${initialMode === 'standard' ? ' selected' : ''}>${esc(t('frayxelModeStandardDesc'))}</option>
                <option value="balanced"${initialMode === 'balanced' ? ' selected' : ''}>${esc(t('frayxelModeBalancedDesc'))}</option>
                <option value="performance"${initialMode === 'performance' ? ' selected' : ''}>${esc(t('frayxelModePerformanceDesc'))}</option>
              </select>
            </div>
          </label>
          <label><span>${esc(t('frayxelMultiplierLabel'))}</span>
            <div class="select-wrap">
              <select data-field="multiplier">
                ${MULTIPLIERS.map((n) => `<option value="${n}"${n === initialMult ? ' selected' : ''}>${esc(`${n}×`)}</option>`).join('')}
              </select>
            </div>
          </label>
          <label><span>${esc(t('frayxelShortcutLabel'))}</span>
            <div class="option-inline-group">
              <b class="badge" data-role="shortcut-badge">${esc(formatShortcutLabel(currentShortcut))}</b>
              <button class="btn small" data-action="record-key" type="button">${esc(t('frayxelRecordShortcut'))}</button>
              <button class="btn small" data-action="reset-key" type="button">${esc(t('frayxelResetShortcut'))}</button>
            </div>
          </label>
        </div>
        <footer class="modal-foot">
          <span class="muted small">${esc(t('deployCloseGameHint'))}</span>
          <div class="foot-actions">
            <button class="btn" data-close type="button">${esc(t('cancel'))}</button>
            <button class="btn success" data-submit type="button"${hasFreeSlot ? '' : ' disabled'}>${esc(isEdit ? t('frayxelSaveConfig') : t('deploy'))}</button>
          </div>
        </footer>
      </section>`,
    onClose: () => {
      if (stopRecording) stopRecording();
    },
  });

  const badge = $('[data-role="shortcut-badge"]', overlay);
  const recordBtn = $('[data-action="record-key"]', overlay);
  const resetBtn = $('[data-action="reset-key"]', overlay);

  const syncShortcut = () => {
    badge.textContent = formatShortcutLabel(currentShortcut);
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
      currentShortcut = `0x${vk.toString(16).toUpperCase().padStart(2, '0')}`;
      syncShortcut();
    };
    stopRecording = () => {
      window.removeEventListener('keydown', onKeyDown, true);
      stopRecording = null;
      recordBtn.textContent = t('frayxelRecordShortcut');
      recordBtn.disabled = false;
    };
    window.addEventListener('keydown', onKeyDown, true);
  };

  resetBtn.onclick = () => {
    stopRecording?.();
    currentShortcut = '0x2D';
    syncShortcut();
  };

  overlay.querySelectorAll('[data-close]').forEach((btn) => {
    btn.onclick = close;
  });

  let submitting = false;
  $('[data-submit]', overlay).onclick = async () => {
    if (submitting) return;
    submitting = true;
    stopRecording?.();
    const chosenMode = $('[data-field="mode"]', overlay).value;
    const chosenMult = Number($('[data-field="multiplier"]', overlay).value) || 2;
    const chosenProxy = isEdit ? initialSlot : $('[data-field="proxy"]', overlay).value;
    close();
    showProgress(isEdit ? t('frayxelSavingConfig') : t('deploying'));
    try {
      if (isEdit) {
        await call('frayxel.updateConfig', {
          targetDir: game.targetDirectory,
          gameExe: game.renderExe || undefined,
          mode: chosenMode,
          multiplier: chosenMult,
          shortcutKey: currentShortcut,
        });
        await onChanged?.();
        toast(t('frayxelConfigSaved'));
      } else {
        await call('frayxel.deploy', {
          targetDir: game.targetDirectory,
          gameExe: game.renderExe || undefined,
          proxySlot: chosenProxy,
          mode: chosenMode,
          multiplier: chosenMult,
          shortcutKey: currentShortcut,
        });
        await onChanged?.();
        toast(t('frayxelDeployDone'));
      }
    } catch (error) {
      toast(error.message, 'error');
    } finally {
      hideProgress();
    }
  };
}
