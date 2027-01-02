import { call, esc, prettyPath, proxyOwnerLabel, state, toast } from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';

const PROXY_SLOTS = ['dxgi.dll', 'winmm.dll', 'version.dll'];
const MAX_GENERATED_OPTIONS = [
  { value: 5, labelKey: 'anrMaxGen6x' },
  { value: 3, labelKey: 'anrMaxGen4x' },
  { value: 2, labelKey: 'anrMaxGen3x' },
  { value: 1, labelKey: 'anrMaxGen2x' },
];

export async function openAnrDeployModal({ game, packageInfo, mode }) {
  const isAddon = packageInfo?.kind === 'addon';
  const saved = mode?.anrOptions || {};
  let choices = [];
  let free = null;

  if (!isAddon) {
    let proxyInfo = { proxies: [], recommendedAnrProxy: null };
    try {
      proxyInfo = await call('proxyStatus', {
        targetDir: game.targetDirectory,
        gameExe: game.renderExe || undefined,
      });
    } catch {}
    const owners = new Map();
    for (const entry of proxyInfo.proxies || []) {
      if (entry.owner && entry.owner !== 'anr') {
        owners.set(String(entry.module || '').toLowerCase(), entry.owner);
      }
    }
    choices = PROXY_SLOTS.map((name) => {
      const owner = owners.get(name);
      return {
        name,
        owner,
        disabled: Boolean(owner),
        label: owner ? `${name} · ${proxyOwnerLabel(owner)}` : name,
      };
    });
    const rec = String(proxyInfo.recommendedAnrProxy || '').toLowerCase();
    free = choices.find((choice) => !choice.disabled && choice.name.toLowerCase() === rec)
      || choices.find((choice) => !choice.disabled)
      || null;
    if (!free) {
      toast(t('anrProxyHint'), 'error');
      return null;
    }
    free.label = t('deployAutoPrefix', { value: free.name });
  }

  const initialUpscaler = String(saved.upscalerMode || 'anr').toLowerCase() === 'auto' ? 'auto' : 'anr';
  const savedMax = Number(saved.maxGenerated);
  const initialMax = MAX_GENERATED_OPTIONS.some((item) => item.value === savedMax) ? savedMax : 5;
  const initialHud = String(saved.hudInput || 'auto').toLowerCase() === 'backbuffer' ? 'backbuffer' : 'auto';
  const cover = state.covers[game.id];

  return new Promise((resolve) => {
    let settled = false;
    const finish = (value) => {
      if (settled) return;
      settled = true;
      resolve(value);
    };
    const { overlay, close } = openModal({
      html: `
        <section class="modal deploy-modal" role="dialog" aria-modal="true">
          <header class="modal-head">
            <div class="modal-game-head">
              <div class="modal-cover">${cover ? `<img src="${esc(cover)}" alt="">` : esc(game.name.slice(0, 1))}</div>
              <div>
                <h2 title="${esc(game.name)}">${esc(t('anrDeployModalTitle'))}</h2>
                <p class="muted">${esc(game.name)} · ${esc(prettyPath(game.targetDirectory))}</p>
              </div>
            </div>
            <button class="icon-btn" data-anr-cancel type="button" aria-label="${esc(t('close'))}">✕</button>
          </header>
          <p class="hint">${esc(isAddon ? t('anrAddonModalHint') : t('anrProxyHint'))}</p>
          <div class="options">
            ${isAddon ? '' : `
              <label><span>${esc(t('optionProxySlot'))}</span>
                <div class="select-wrap">
                  <select data-anr-proxy>
                    ${choices.map((choice) => `<option value="${esc(choice.name)}"${choice.disabled ? ' disabled' : ''}${choice.name === free.name ? ' selected' : ''}>${esc(choice.label)}</option>`).join('')}
                  </select>
                </div>
              </label>`}
            <label><span>${esc(t('anrUpscalerLabel'))}</span>
              <div class="select-wrap">
                <select data-anr-upscaler>
                  <option value="anr"${initialUpscaler === 'anr' ? ' selected' : ''}>${esc(t('anrUpscalerAnr'))}</option>
                  <option value="auto"${initialUpscaler === 'auto' ? ' selected' : ''}>${esc(t('anrUpscalerAuto'))}</option>
                </select>
              </div>
            </label>
            <label><span>${esc(t('anrMaxGenLabel'))}</span>
              <div class="select-wrap">
                <select data-anr-maxgen>
                  ${MAX_GENERATED_OPTIONS.map((item) => `<option value="${item.value}"${item.value === initialMax ? ' selected' : ''}>${esc(t(item.labelKey))}</option>`).join('')}
                </select>
              </div>
            </label>
            <label><span>${esc(t('anrHudInputLabel'))}</span>
              <div class="select-wrap">
                <select data-anr-hud>
                  <option value="auto"${initialHud === 'auto' ? ' selected' : ''}>${esc(t('anrHudInputAuto'))}</option>
                  <option value="backbuffer"${initialHud === 'backbuffer' ? ' selected' : ''}>${esc(t('anrHudInputBackbuffer'))}</option>
                </select>
              </div>
            </label>
          </div>
          <footer class="modal-foot">
            <span class="muted small">${esc(t('deployCloseGameHint'))}</span>
            <div class="foot-actions">
              <button class="btn" data-anr-cancel type="button">${esc(t('cancel'))}</button>
              <button class="btn success" data-anr-go type="button">${esc(t('deploy'))}</button>
            </div>
          </footer>
        </section>`,
      onClose: () => finish(null),
    });
    overlay.querySelectorAll('[data-anr-cancel]').forEach((button) => {
      button.onclick = () => { finish(null); close(); };
    });
    overlay.querySelector('[data-anr-go]').onclick = () => {
      const proxySelect = overlay.querySelector('[data-anr-proxy]');
      finish({
        proxy: proxySelect ? proxySelect.value : null,
        upscalerMode: overlay.querySelector('[data-anr-upscaler]').value,
        maxGenerated: Number(overlay.querySelector('[data-anr-maxgen]').value) || 5,
        hudInput: overlay.querySelector('[data-anr-hud]').value,
      });
      close();
    };
  });
}
