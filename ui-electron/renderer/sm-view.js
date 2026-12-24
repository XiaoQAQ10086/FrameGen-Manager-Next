import { esc, folderIcon, githubIcon, hagsClass, hagsLabel, prettyPath, state, trashIcon } from './core.js';
import { formatSmFpsCap, formatSmToggleKey } from './sm-modal.js';
import { t } from './l10n.js';

export const LEGACY_SM_REPO_URL = 'https://github.com/pipotoufikxyz-lgtm/dlssg_for_sm86-MFG-version';

export function renderSmCompatPanel(panel) {
  if (!panel) return;
  const gpu = state.gpu;
  const route = String(gpu?.route || '').toLowerCase();
  const isRtx30 = route === 'sm86';
  const isRtx20 = route === 'sm75';
  const seriesOk = Boolean(gpu) && (isRtx30 || isRtx20);
  const chipClass = !gpu ? 'warn' : (seriesOk ? 'ok' : 'warn');
  const chipText = !gpu
    ? t('smUnknownGpuBadge')
    : (isRtx30 ? t('smGpuSupported30') : (isRtx20 ? t('smGpuSupported20') : t('smGpuUnsupportedSeries')));
  const nvPresent = gpu?.nvPresent === true;
  panel.innerHTML = `
    <div class="ctitle">${t('smCompatibilityTitle')}</div>
    <div class="chips"><span class="chip ${chipClass}">${chipText}</span></div>
    <div class="kv2"><span>${t('smGpuLabel')}</span><b class="badge">${esc(gpu?.name || '—')}</b></div>
    <div class="kv2"><span>${t('gpuDriverVersionLabel')}</span><b class="badge">${esc(gpu?.driverVersion || '—')}</b></div>
    <div class="kv2"><span>${t('smRecommendedDriver')}</span><b class="badge">616.xx / 617.42 / 621.xx+</b></div>
    ${gpu ? `<div class="kv2"><span>${t('gpuHagsLabel')}</span><b class="badge ${hagsClass(gpu.hags)}">${esc(hagsLabel(gpu.hags))}</b></div>` : ''}
    ${gpu ? `<div class="kv2"><span>NvPresent64</span><b class="badge ${nvPresent ? 'ok' : 'dim'}">${esc(nvPresent ? t('smNvPresentReady') : t('smNvPresentFallback'))}</b></div>` : ''}
    ${gpu && gpu.hags !== 'on' ? `<button class="btn wide" data-action="open-hags" type="button">${t('gpuOpenHags')}</button>` : ''}
    ${!gpu ? `<p class="hint danger">${t('gpuMissing')}</p>` : (!seriesOk ? `<p class="hint danger">${t('smUnsupportedSeriesNotice')}</p>` : '')}
    ${state.rtss ? `<p class="hint danger">${esc(t('rtssConflict'))}</p>` : ''}`;
}

export function renderSmEnginePanel(panel, { packInfo }) {
  if (!panel) return;
  const rtx30Ver = packInfo?.legacy?.rtx30?.version || '3.0.0-fix40';
  const rtx20Ver = packInfo?.legacy?.rtx20?.version || '3.0.0-fix40';
  const route = String(state.gpu?.route || '').toLowerCase();
  const legacyVer = route === 'sm75' ? `RTX 20 · ${rtx20Ver}` : `RTX 30 · ${rtx30Ver}`;

  panel.innerHTML = `
    <div class="ctitle">${t('smEngineVersionLabel')}</div>
    <div class="kv2"><span>${t('smEngineVersionLabel')}</span><b class="badge">${esc(legacyVer)}</b></div>
    <div class="kv2"><span>${t('smEngineUpdatePolicyLabel')}</span><b class="badge dim">${esc(t('assetsBadgeBundledOnly'))}</b></div>
    <p class="hint" style="margin-top:6px;">${esc(t('smEngineLegacyHint'))}</p>`;
}

export function renderSmSourcePanel(panel) {
  if (!panel) return;
  panel.innerHTML = `
    <div class="ctitle">${t('modeSourceTitle')}</div>
    <div class="chips"><span class="chip gpu-chip">${t('modeGpusSmDlss5')}</span></div>
    <a class="source-link" data-action="github" href="#">${githubIcon}<span>${t('modeSourceLink')}</span></a>`;
}

export function renderSmNotesPanel(panel) {
  if (!panel) return;
  panel.innerHTML = `
    <div class="ctitle">${t('smNotesTitle')}</div>
    <p class="hint">${t('smLegacyNotesBody')}</p>`;
}

function componentLabel(component) {
  return {
    installed: t('smComponentDeployed'),
    outdated: t('smComponentOutdated'),
    partial: t('smComponentPartial'),
    conflict: t('smComponentConflict'),
    installedWithoutManifest: t('smComponentPresent'),
  }[component] || t('smComponentNotDeployed');
}

export function renderSmGameCard(game, { status, mode }) {
  const rawComponent = mode.smoothMotionComponent || 'notDeployed';
  const missing = mode.smoothMotionFilesOk === false && rawComponent !== 'notDeployed';
  const component = missing ? 'partial' : rawComponent;
  const drsEnabled = status.enabled === true;
  const framegenOn = (mode.framegen || 'notDeployed') !== 'notDeployed';
  const anrOn = (mode.anr || 'notDeployed') !== 'notDeployed';
  const frayxelOn = (mode.frayxel || 'notDeployed') !== 'notDeployed';
  const isDeployed = rawComponent !== 'notDeployed';
  const enabled = isDeployed || drsEnabled;
  const showDriverBadge = !missing && drsEnabled;
  const conflict = framegenOn || anrOn || frayxelOn;
  const blocked = !missing && conflict && !enabled;
  const blockedTitle = framegenOn ? t('smFrameGenConflict') : (anrOn ? t('anrConflict') : t('frayxelConflict'));
  const opts = mode.smoothMotionOptions || {};
  const proxySlot = isDeployed ? (opts.proxySlot || 'version.dll') : '';
  const fpsBadge = isDeployed ? formatSmFpsCap(opts.sourceFpsCap || 'auto') : '';
  const keyBadge = isDeployed ? formatSmToggleKey(opts.toggleKey || 'F11') : '';
  const installedVersion = mode.smoothMotionVersion || '';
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
            <span class="badge ${component === 'installed' ? 'ok' : (component === 'notDeployed' ? 'dim' : 'warn')}">${esc(componentLabel(component))}</span>
            ${installedVersion ? `<span class="badge dim">${esc(installedVersion)}</span>` : ''}
            ${proxySlot ? `<span class="badge mode">${esc(proxySlot)}</span>` : ''}
            ${fpsBadge ? `<span class="badge dim">${esc(fpsBadge)}</span>` : ''}
            ${keyBadge ? `<span class="badge dim">${esc(keyBadge)}</span>` : ''}
            ${showDriverBadge ? (drsEnabled ? `<span class="badge ok">${t('smDriverOn')}</span>` : `<span class="badge dim">${t('smDriverOff')}</span>`) : ''}
            ${framegenOn ? `<span class="badge danger">${t('smFrameGenConflict')}</span>` : ''}
            ${anrOn ? `<span class="badge danger">${t('anrConflict')}</span>` : ''}
            ${frayxelOn ? `<span class="badge danger">${t('frayxelConflict')}</span>` : ''}
          </div>
        </div>
      </div>
      <div class="gpath" title="${esc(prettyPath(game.targetDirectory))}">${esc(prettyPath(game.targetDirectory))}</div>
      ${!isDeployed && status.detail ? `<div class="hint">${esc(status.detail)}</div>` : ''}
      ${(status.profiles || []).length ? `<div class="hint">${t('smProfileLabel')}: ${esc(status.profiles.join(' / '))}</div>` : ''}
      <div class="gactions">
        <button class="btn small ${missing ? 'danger' : (enabled ? 'danger' : 'success')}" data-action="${missing ? 'cleanup' : (enabled ? 'disable' : 'enable')}" data-id="${esc(game.id)}" type="button" ${blocked ? 'disabled' : ''} ${blocked ? `title="${esc(blockedTitle)}"` : ''}>${missing || enabled ? t('restore') : t('deploy')}</button>
        ${isDeployed && !missing ? `<button class="btn small" data-action="config" data-id="${esc(game.id)}" type="button">${t('frayxelConfigButton')}</button>` : ''}
        <button class="btn small launch" data-action="launch" data-id="${esc(game.id)}" type="button">${t('launchGame')}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="folder" data-id="${esc(game.id)}" type="button" title="${esc(t('openFolder'))}">${folderIcon}</button>
        <button class="btn small danger icon-only" data-action="remove" data-id="${esc(game.id)}" type="button" title="${esc(t('removeGame'))}">${trashIcon}</button>
      </div>
    </article>`;
}
