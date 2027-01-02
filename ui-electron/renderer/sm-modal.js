import { $, call, esc, hideProgress, prettyPath, showProgress, state, toast } from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';

const PROXY_SLOTS = ['version.dll', 'winmm.dll', 'dinput8.dll', 'd3d11.dll', 'dsound.dll'];
const FPS_PRESETS = ['auto', '0', '60', '72', '90', '120'];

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
  const avoidDinput8 = Boolean(state.settings?.autoInstallReframework) && mode?.engine === 'reEngine';
  let proxyInfo = { proxies: [], recommendedSmProxy: 'version.dll' };
  if (!isEdit) {
    try {
      proxyInfo = await call('proxyStatus', {
        targetDir: game.targetDirectory,
        gameExe: game.renderExe || undefined,
        avoidDinput8,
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
  const freeSlots = PROXY_SLOTS.filter((slot) => {
    const lower = slot.toLowerCase();
    return !occupied.has(lower) && !(avoidDinput8 && lower === 'dinput8.dll');
  });
  const rawRec = String(proxyInfo.recommendedSmProxy || '').toLowerCase();
  const recommended = freeSlots.find((slot) => slot.toLowerCase() === rawRec) || freeSlots[0] || '';
  const hasFreeSlot = isEdit || freeSlots.length > 0;
  const initialSlot = isEdit
    ? (saved.proxySlot || 'version.dll')
    : (recommended || PROXY_SLOTS[0]);

  const rawCap = String(saved.sourceFpsCap || 'auto').trim();
  const normalizedCap = rawCap.toLowerCase() === 'auto' ? 'auto' : rawCap;
  const isPresetCap = FPS_PRESETS.includes(normalizedCap);
  const initialFpsSelect = isPresetCap ? normalizedCap : 'custom';
  const initialCustomFps = isPresetCap ? '60' : (normalizedCap || '60');
  const preservedToggleKey = isEdit && saved.toggleKey ? String(saved.toggleKey).trim() : undefined;
  const initialLogging = saved.logging === '1' || saved.logging === true ? '1' : '0';

  const autoPrefix = t('deployAutoTag');
  const proxyOptionsHtml = PROXY_SLOTS.map((slot) => {
    const lower = slot.toLowerCase();
    const owner = occupied.get(lower);
    const refBlocked = !isEdit && avoidDinput8 && lower === 'dinput8.dll';
    const isRec = !isEdit && Boolean(recommended) && lower === recommended.toLowerCase();
    const suffix = slot === 'version.dll' ? t('smProxyDirectTag') : t('smProxyUalTag');
    const label = owner
      ? `${slot} (${slotOwnerLabel(owner)})`
      : (refBlocked
        ? `${slot} (REFramework)`
        : `${isRec ? autoPrefix : ''}${slot}${suffix}`);
    const selected = lower === initialSlot.toLowerCase() ? ' selected' : '';
    const disabled = owner || refBlocked ? ' disabled' : '';
    return `<option value="${esc(slot)}"${selected}${disabled}>${esc(label)}</option>`;
  }).join('');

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
            <div class="option-inline-group">
              <div class="select-wrap">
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
              <input class="input${initialFpsSelect === 'custom' ? '' : ' hidden'}" data-field="fps-custom" type="number" min="15" max="1000" step="1" value="${esc(initialCustomFps)}" aria-label="${esc(t('smFpsCapCustom'))}">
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
            <button class="btn success" data-submit type="button"${hasFreeSlot ? '' : ' disabled'}>${esc(isEdit ? t('frayxelSaveConfig') : t('deploy'))}</button>
          </div>
        </footer>
      </section>`,
  });

  const fpsSelect = $('[data-field="fps-preset"]', overlay);
  const fpsCustom = $('[data-field="fps-custom"]', overlay);

  fpsSelect.onchange = () => {
    const custom = fpsSelect.value === 'custom';
    fpsCustom.classList.toggle('hidden', !custom);
    if (custom) fpsCustom.focus();
  };

  overlay.querySelectorAll('[data-close]').forEach((btn) => {
    btn.onclick = close;
  });

  let submitting = false;
  $('[data-submit]', overlay).onclick = async () => {
    if (submitting) return;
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
          toggleKey: preservedToggleKey,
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
