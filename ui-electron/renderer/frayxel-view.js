import { esc, folderIcon, githubIcon, prettyPath, state, trashIcon } from './core.js';
import { hotkeyLabel } from './dlss5-hotkey.js';
import { t } from './l10n.js';

export const FRAYXEL_REPO_URL = 'https://github.com/shiquc/Frayxel-Frame-Generation';

export function formatShortcutLabel(raw) {
  const str = String(raw || '0x2D').trim();
  if (str === '-1') return t('frayxelShortcutDisabled');
  const vk = str.toLowerCase().startsWith('0x') ? Number.parseInt(str.slice(2), 16) : Number(str);
  if (!Number.isFinite(vk) || vk <= 0) return 'Insert';
  return hotkeyLabel(vk);
}

export function renderFrayxelCompatPanel(panel) {
  if (!panel) return;
  const gpu = state.gpu;
  panel.innerHTML = `
    <div class="ctitle">${t('frayxelCompatTitle')}</div>
    <div class="chips"><span class="chip ok">${t('frayxelAllGpuBadge')}</span></div>
    <div class="kv2"><span>${t('smGpuLabel')}</span><b class="badge">${esc(gpu?.name || '—')}</b></div>`;
}

export function renderFrayxelComponentPanel(panel, packInfo) {
  if (!panel) return;
  const version = packInfo?.version || '0.8.3';
  panel.innerHTML = `
    <div class="ctitle">${t('frayxelComponentTitle')}</div>
    <div class="kv2"><span>${t('smEngineVersionLabel')}</span><b class="badge">${esc(`Frayxel ${version}`)}</b></div>
    <div class="kv2"><span>${t('smEngineUpdatePolicyLabel')}</span><b class="badge dim">${esc(t('assetsBadgeBundledOnly'))}</b></div>
    <p class="hint" style="margin-top:6px;">${esc(t('frayxelComponentHint'))}</p>`;
}

export function renderFrayxelSourcePanel(panel) {
  if (!panel) return;
  panel.innerHTML = `
    <div class="ctitle">${t('modeSourceTitle')}</div>
    <div class="chips"><span class="chip gpu-chip">${t('frayxelGpusChip')}</span></div>
    <a class="source-link" data-action="github" href="#">${githubIcon}<span>${t('modeSourceLink')}</span></a>`;
}

export function renderFrayxelNotesPanel(panel) {
  if (!panel) return;
  panel.innerHTML = `
    <div class="ctitle">${t('frayxelNotesTitle')}</div>
    <p class="hint">${t('frayxelNotesBody')}</p>`;
}

function stateLabel(value) {
  return {
    installed: t('stateInstalled'),
    outdated: t('stateOutdated'),
    partial: t('statePartial'),
    conflict: t('stateConflict'),
    installedWithoutManifest: t('statePresent'),
  }[value] || t('stateNotDeployed');
}

export function renderFrayxelGameCard(game, mode) {
  const status = mode?.frayxel || 'notDeployed';
  const deployed = status !== 'notDeployed';
  const framegenOn = (mode?.framegen || 'notDeployed') !== 'notDeployed';
  const smOn = mode?.smoothMotion === 'on'
    || Boolean(mode?.smoothMotionComponent && mode.smoothMotionComponent !== 'notDeployed');
  const anrOn = (mode?.anr || 'notDeployed') !== 'notDeployed';
  const conflict = framegenOn || smOn || anrOn;
  const blocked = conflict && !deployed;
  const blockedTitle = framegenOn
    ? t('smFrameGenConflict')
    : (smOn ? t('smConflict') : t('anrConflict'));

  const opts = mode?.frayxelOptions || {};
  const proxySlot = deployed ? (opts.proxySlot || 'dxgi.dll') : '';
  const multiplier = deployed ? (opts.multiplier || '2') : '';
  const rawQuality = String(opts.mode || 'standard').toLowerCase();
  const qualityMode = deployed
    ? (rawQuality === 'performance'
      ? t('frayxelModePerformance')
      : (rawQuality === 'balanced' ? t('frayxelModeBalanced') : t('frayxelModeStandard')))
    : '';
  const shortcut = deployed ? formatShortcutLabel(opts.shortcutKey || '0x2D') : '';
  const cover = state.covers[game.id];
  const initial = game.name ? game.name.slice(0, 1) : '?';

  return `
    <article class="gcard">
      <div class="gtop">
        ${cover
          ? `<img class="thumb" data-cover="${esc(game.id)}" src="${esc(cover)}" alt="" loading="lazy" decoding="async">`
          : `<div class="thumb ph2" data-cover="${esc(game.id)}">${esc(initial)}</div>`}
        <div class="ginfo">
          <div class="gname" title="${esc(game.name)}">${esc(game.name)}</div>
          <div class="badges">
            <span class="badge ${status === 'installed' ? 'ok' : (status === 'notDeployed' ? 'dim' : 'warn')}">${esc(stateLabel(status))}</span>
            ${proxySlot ? `<span class="badge mode">${esc(proxySlot)}</span>` : ''}
            ${multiplier ? `<span class="badge ok">${esc(`${multiplier}×`)}</span>` : ''}
            ${qualityMode ? `<span class="badge dim">${esc(qualityMode)}</span>` : ''}
            ${shortcut ? `<span class="badge dim">${esc(shortcut)}</span>` : ''}
            ${framegenOn ? `<span class="badge danger">${t('smFrameGenConflict')}</span>` : ''}
            ${smOn ? `<span class="badge danger">${t('smConflict')}</span>` : ''}
            ${anrOn ? `<span class="badge danger">${t('anrConflict')}</span>` : ''}
          </div>
        </div>
      </div>
      <div class="gpath" title="${esc(prettyPath(game.targetDirectory))}">${esc(prettyPath(game.targetDirectory))}</div>
      <div class="gactions">
        <button class="btn small ${deployed ? 'danger' : 'success'}" data-action="${deployed ? 'restore' : 'deploy'}" data-id="${esc(game.id)}" type="button" ${blocked ? 'disabled' : ''} ${blocked ? `title="${esc(blockedTitle)}"` : ''}>${deployed ? t('restore') : t('deploy')}</button>
        ${deployed ? `<button class="btn small" data-action="config" data-id="${esc(game.id)}" type="button">${t('frayxelConfigButton')}</button>` : ''}
        <button class="btn small launch" data-action="launch" data-id="${esc(game.id)}" type="button">${t('launchGame')}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="folder" data-id="${esc(game.id)}" type="button" title="${esc(t('openFolder'))}">${folderIcon}</button>
        <button class="btn small danger icon-only" data-action="remove" data-id="${esc(game.id)}" type="button" title="${esc(t('removeGame'))}">${trashIcon}</button>
      </div>
    </article>`;
}
