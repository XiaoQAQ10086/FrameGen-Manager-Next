import { $, call, esc, hideProgress, prettyPath, proxyOwnerLabel, showProgress, toast } from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';

const PROXY_SLOTS = [
  'version.dll',
  'winmm.dll',
  'dxgi.dll',
  'dbghelp.dll',
  'dinput8.dll',
  'FluxMotion.asi',
  'plugins/FluxMotion.asi',
];

const TOGGLE_KEYS = [
  'F10', 'F8', 'F9', 'F11', 'F12', 'F1', 'F2', 'F3', 'F4', 'F5', 'F6', 'F7',
  'Home', 'End', 'Insert', 'Pause', 'ScrollLock', 'None',
];

const STATS_INTERVALS = [0, 5, 10, 30, 60, 300];

function ownerForSlot(proxies, slot) {
  const lower = String(slot || '').toLowerCase();
  const entry = (proxies || []).find((item) => String(item.module || '').toLowerCase() === lower);
  return entry ? entry.owner : null;
}

function chainName(slot) {
  if (!slot || slot.includes('/') || !slot.toLowerCase().endsWith('.dll')) return '';
  return `${slot.slice(0, -4)}-original.dll`;
}

function toIniPairs(cfg) {
  return [
    { section: 'General', key: 'Enabled', value: cfg.enabled ? '1' : '0' },
    { section: 'Overlay', key: 'Enabled', value: cfg.overlayEnabled ? '1' : '0' },
    { section: 'Overlay', key: 'ToggleKey', value: cfg.toggleKey },
    { section: 'Overlay', key: 'PosX', value: String(cfg.posX) },
    { section: 'Overlay', key: 'PosY', value: String(cfg.posY) },
    { section: 'Overlay', key: 'Opacity', value: String(cfg.opacity) },
    { section: 'Logging', key: 'Level', value: String(cfg.logLevel) },
    { section: 'Logging', key: 'Directory', value: cfg.logDirectory },
    { section: 'Logging', key: 'PeriodicStatsSeconds', value: String(cfg.periodicStatsSeconds) },
  ];
}

function formatIntervalLabel(seconds) {
  if (seconds === 0) return t('smStatsOff');
  if (seconds === 10) return t('smStatsRecommended', { seconds });
  return t('smStatsSeconds', { seconds });
}

function readFormConfig(overlay, baseCfg) {
  const num = (sel, fallback, min, max) => {
    const parsed = Number.parseInt($(sel, overlay)?.value, 10);
    return Number.isFinite(parsed) ? Math.min(max, Math.max(min, parsed)) : fallback;
  };
  return {
    enabled: baseCfg.enabled !== false,
    overlayEnabled: Boolean($('[data-sm-field="overlayEnabled"]', overlay)?.checked),
    toggleKey: $('[data-sm-field="toggleKey"]', overlay)?.value || 'F10',
    posX: Number.isFinite(Number(baseCfg.posX)) ? Number(baseCfg.posX) : 16,
    posY: Number.isFinite(Number(baseCfg.posY)) ? Number(baseCfg.posY) : 16,
    opacity: Number.isFinite(Number(baseCfg.opacity)) ? Number(baseCfg.opacity) : 215,
    logLevel: num('[data-sm-field="logLevel"]', 2, 0, 3),
    logDirectory: String(baseCfg.logDirectory || 'fluxmotion\\logs'),
    periodicStatsSeconds: num('[data-sm-field="periodicStatsSeconds"]', 10, 0, 3600),
  };
}

export async function openSmConfigModal({ game, mode, enabled, onChanged }) {
  const info = await call('sm.configGet', { targetDir: game.targetDirectory });
  const cfg = info.config || {};
  const proxies = mode?.proxies || [];
  const currentSlot = info.proxySlot || 'version.dll';
  const keys = TOGGLE_KEYS.includes(cfg.toggleKey) ? TOGGLE_KEYS : [cfg.toggleKey || 'F10', ...TOGGLE_KEYS];
  const currentInterval = Number.isFinite(Number(cfg.periodicStatsSeconds)) ? Number(cfg.periodicStatsSeconds) : 10;
  const intervals = STATS_INTERVALS.includes(currentInterval)
    ? STATS_INTERVALS
    : [...STATS_INTERVALS, currentInterval].sort((a, b) => a - b);

  const proxyOptionsHtml = PROXY_SLOTS.map((slot) => {
    const owner = ownerForSlot(proxies, slot);
    const suffix = owner && owner !== 'smoothMotion'
      ? ` (${t('smProxyOccupiedBy', { owner: proxyOwnerLabel(owner) })})`
      : (slot === 'version.dll' ? ` (${t('smProxyDefaultTag')})` : '');
    return `<option value="${esc(slot)}" ${slot === currentSlot ? 'selected' : ''}>${esc(slot)}${esc(suffix)}</option>`;
  }).join('');

  const { overlay, close } = openModal({
    html: `
      <section class="modal dlss-modal" role="dialog" aria-modal="true">
        <header class="modal-head">
          <h2>${esc(t('smConfigTitle', { game: game.name }))}</h2>
          <button class="icon-btn" data-sm-close type="button" aria-label="${esc(t('close'))}">✕</button>
        </header>
        <div class="dlss-detail">
          <div class="deploy-picker">
            <label>
              <span>${esc(t('smProxySlotLabel'))}</span>
              <select data-sm-field="proxySlot">${proxyOptionsHtml}</select>
            </label>
            <div class="sm-row hidden" data-sm-chain-row>
              <span data-sm-chain-label></span>
              <label class="switch">
                <input type="checkbox" data-sm-field="chainExisting" />
                <span></span>
              </label>
            </div>
          </div>
          ${info.chainedOriginal ? `<p class="hint">${esc(t('smChainedActiveHint', { name: info.chainedOriginal }))}</p>` : ''}
          <p class="hint">${esc(t('smProxySlotHint'))}</p>

          <div class="deploy-picker">
            <div class="sm-row">
              <span>${esc(t('smIniOverlayEnabled'))}</span>
              <label class="switch">
                <input type="checkbox" data-sm-field="overlayEnabled" ${cfg.overlayEnabled !== false ? 'checked' : ''} />
                <span></span>
              </label>
            </div>
            <label>
              <span>${esc(t('smIniToggleKey'))}</span>
              <select data-sm-field="toggleKey">
                ${keys.map((key) => `<option value="${esc(key)}" ${key === (cfg.toggleKey || 'F10') ? 'selected' : ''}>${esc(key)}</option>`).join('')}
              </select>
            </label>
            <label>
              <span>${esc(t('smIniLogLevel'))}</span>
              <select data-sm-field="logLevel">
                <option value="0" ${cfg.logLevel === 0 ? 'selected' : ''}>0 - ${esc(t('smIniLogLevel0'))}</option>
                <option value="1" ${cfg.logLevel === 1 ? 'selected' : ''}>1 - ${esc(t('smIniLogLevel1'))}</option>
                <option value="2" ${(cfg.logLevel ?? 2) === 2 ? 'selected' : ''}>2 - ${esc(t('smIniLogLevel2'))}</option>
                <option value="3" ${cfg.logLevel === 3 ? 'selected' : ''}>3 - ${esc(t('smIniLogLevel3'))}</option>
              </select>
            </label>
            <label>
              <span>${esc(t('smIniStatsInterval'))}</span>
              <select data-sm-field="periodicStatsSeconds">
                ${intervals.map((sec) => `<option value="${sec}" ${sec === currentInterval ? 'selected' : ''}>${esc(formatIntervalLabel(sec))}</option>`).join('')}
              </select>
            </label>
            <div class="sm-row">
              <span>${esc(t('smLogSectionTitle'))}</span>
              <div class="sm-row-actions">
                <button class="btn small" data-sm-open-logs type="button" ${info.logDirExists ? '' : 'disabled'}>${esc(t('smOpenLogDir'))}</button>
                ${info.latestLog ? `<button class="btn small" data-sm-open-latest type="button">${esc(t('smOpenLatestLog'))}</button>` : ''}
              </div>
            </div>
          </div>
          <p class="hint">${esc(t('smOverlayF10Hint', { path: prettyPath(info.logDir || '') }))}</p>
        </div>
        <footer class="modal-foot">
          <span></span>
          <div class="foot-actions">
            <button class="btn" data-sm-cancel type="button">${esc(t('cancel'))}</button>
            <button class="btn" data-sm-save type="button">${esc(t('smSaveIniOnly'))}</button>
            <button class="btn success" data-sm-apply type="button">${esc(enabled ? t('smReapplyWithConfig') : t('smEnableWithConfig'))}</button>
          </div>
        </footer>
      </section>`,
  });

  const slotSelect = $('[data-sm-field="proxySlot"]', overlay);
  const chainRow = $('[data-sm-chain-row]', overlay);
  const chainBox = $('[data-sm-field="chainExisting"]', overlay);
  const chainLabel = $('[data-sm-chain-label]', overlay);

  const syncChainVisibility = () => {
    const slot = slotSelect?.value || 'version.dll';
    const owner = ownerForSlot(proxies, slot);
    const orig = chainName(slot);
    if (owner === 'other' && orig) {
      chainRow?.classList.remove('hidden');
      if (chainLabel) chainLabel.textContent = t('smChainExistingLabel', { original: orig, slot });
    } else {
      chainRow?.classList.add('hidden');
      if (chainBox) chainBox.checked = false;
    }
  };
  slotSelect?.addEventListener('change', syncChainVisibility);
  syncChainVisibility();

  $('[data-sm-close]', overlay).onclick = close;
  $('[data-sm-cancel]', overlay).onclick = close;
  $('[data-sm-open-logs]', overlay)?.addEventListener('click', () => {
    if (info.logDir) call('openPath', { path: info.logDir }).catch((e) => toast(e.message, 'error'));
  });
  $('[data-sm-open-latest]', overlay)?.addEventListener('click', () => {
    if (info.latestLog) call('openPath', { path: info.latestLog }).catch((e) => toast(e.message, 'error'));
  });

  $('[data-sm-save]', overlay).onclick = async () => {
    try {
      const config = readFormConfig(overlay, cfg);
      await call('sm.configSet', { targetDir: game.targetDirectory, config });
      toast(t('smConfigSaved'));
      close();
      if (onChanged) await onChanged();
    } catch (error) {
      toast(error.message, 'error');
    }
  };

  $('[data-sm-apply]', overlay).onclick = async () => {
    const config = readFormConfig(overlay, cfg);
    const proxySlot = slotSelect?.value || 'version.dll';
    const chainExisting = Boolean(chainBox?.checked);
    close();
    showProgress(enabled ? t('smReapplyWithConfig') : t('smEnable'));
    try {
      if (enabled) {
        await call('sm.disable', {
          game: game.name,
          exePath: game.renderExe,
          targetDir: game.targetDirectory,
        });
      }
      await call('sm.enable', {
        game: game.name,
        exePath: game.renderExe,
        targetDir: game.targetDirectory,
        engine: 'fluxmotion',
        proxySlot,
        chainExisting,
        ini: toIniPairs(config),
      });
      toast(t('smEnabledDone'));
      if (onChanged) await onChanged();
    } catch (error) {
      toast(error.message, 'error');
    } finally {
      hideProgress();
    }
  };
}
