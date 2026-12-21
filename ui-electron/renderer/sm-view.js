import { esc, folderIcon, githubIcon, hagsClass, hagsLabel, prettyPath, state, trashIcon } from './core.js';
import { t } from './l10n.js';

export const FLUXMOTION_REPO_URL = 'https://github.com/XiaoQAQ10086/FluxMotion';
export const FLUXMOTION_ISSUES_URL = 'https://github.com/XiaoQAQ10086/FluxMotion/issues';
export const LEGACY_SM_REPO_URL = 'https://github.com/pipotoufikxyz-lgtm/dlssg_for_sm86-MFG-version';

const RECOMMENDED_FLUX_DRIVER = '621.47';

export function normalizeSmEngine(raw) {
  return String(raw || '').trim().toLowerCase() === 'fluxmotion' ? 'fluxmotion' : 'legacy';
}

export function renderSmCompatPanel(panel, engine) {
  if (!panel) return;
  const gpu = state.gpu;
  if (engine === 'legacy') {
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
    return;
  }

  const route = String(gpu?.route || '').toLowerCase();
  const isRtx30 = route === 'sm86';
  const isRtx20 = route === 'sm75';
  const seriesOk = Boolean(gpu) && (isRtx30 || isRtx20);
  const chipClass = !gpu ? 'warn' : (isRtx30 ? 'ok' : 'warn');
  const chipText = !gpu
    ? t('smUnknownGpuBadge')
    : (isRtx30 ? t('smGpuSupported30') : (isRtx20 ? t('smGpuSupported20') : t('smGpuUnsupportedSeries')));
  const nvPresent = gpu?.nvPresent === true;
  const seriesNote = !gpu
    ? `<p class="hint danger">${t('gpuMissing')}</p>`
    : (isRtx20
      ? `<p class="hint warn">${t('smRtx20UntestedNotice')}</p>`
      : (!seriesOk ? `<p class="hint danger">${t('smUnsupportedSeriesNotice')}</p>` : ''));

  panel.innerHTML = `
    <div class="ctitle">${t('smCompatibilityTitle')}</div>
    <div class="chips"><span class="chip ${chipClass}">${chipText}</span></div>
    <div class="kv2"><span>${t('smGpuLabel')}</span><b class="badge">${esc(gpu?.name || '—')}</b></div>
    <div class="kv2"><span>${t('gpuDriverVersionLabel')}</span><b class="badge">${esc(gpu?.driverVersion || '—')}</b></div>
    <div class="kv2"><span>${t('smRecommendedDriver')}</span><b class="badge">${RECOMMENDED_FLUX_DRIVER}</b></div>
    ${gpu ? `<div class="kv2"><span>${t('gpuHagsLabel')}</span><b class="badge ${hagsClass(gpu.hags)}">${esc(hagsLabel(gpu.hags))}</b></div>` : ''}
    ${gpu ? `<div class="kv2"><span>NvPresent64</span><b class="badge ${nvPresent ? 'ok' : 'dim'}">${esc(nvPresent ? t('smNvPresentReady') : t('smNvPresentFallback'))}</b></div>` : ''}
    ${gpu && gpu.hags !== 'on' ? `<button class="btn wide" data-action="open-hags" type="button">${t('gpuOpenHags')}</button>` : ''}
    ${seriesNote}
    <p class="hint">${t('smExperimentalNotice')}</p>
    ${state.rtss ? `<p class="hint danger">${esc(t('rtssConflict'))}</p>` : ''}`;
}

export function renderSmEnginePanel(panel, { engine, packInfo, outdatedFluxCount }) {
  if (!panel) return;
  const isFlux = engine === 'fluxmotion';
  const fluxVer = packInfo?.releaseTitle || packInfo?.version || '—';
  const rtx30Ver = packInfo?.legacy?.rtx30?.version || '3.0.0-fix40';
  const rtx20Ver = packInfo?.legacy?.rtx20?.version || '3.0.0-fix40';
  const route = String(state.gpu?.route || '').toLowerCase();
  const legacyVer = route === 'sm75' ? `RTX 20 · ${rtx20Ver}` : `RTX 30 · ${rtx30Ver}`;

  panel.innerHTML = `
    <div class="ctitle">${t('smEngineSelectTitle')}</div>
    <div class="asset-channel-switch" role="group">
      <button class="asset-channel-btn ${!isFlux ? 'active' : ''}" data-action="set-sm-engine" data-engine="legacy" type="button">${esc(t('smEngineLegacy'))}</button>
      <button class="asset-channel-btn ${isFlux ? 'active' : ''}" data-action="set-sm-engine" data-engine="fluxmotion" type="button">${esc(t('smEngineFluxmotion'))}</button>
    </div>
    ${isFlux
      ? `<div class="kv2" style="margin-top:8px;"><span>${t('smEngineVersionLabel')}</span><b class="badge">${esc(fluxVer)}</b></div>
         <div style="display:grid;gap:8px;margin-top:8px;">
           <button class="btn wide" data-action="check-engine-update" type="button">${esc(t('smCheckEngineUpdate'))}</button>
           ${outdatedFluxCount > 0
             ? `<button class="btn success wide" data-action="sync-games" type="button">${esc(t('smSyncAllGames', { count: outdatedFluxCount }))}</button>`
             : ''}
         </div>`
      : `<div class="kv2" style="margin-top:8px;"><span>${t('smEngineVersionLabel')}</span><b class="badge">${esc(legacyVer)}</b></div>
         <div class="kv2"><span>${t('smEngineUpdatePolicyLabel')}</span><b class="badge dim">${esc(t('assetsBadgeBundledOnly'))}</b></div>
         <p class="hint" style="margin-top:6px;">${esc(t('smEngineLegacyHint'))}</p>`}`;
}

export function renderSmSourcePanel(panel, engine) {
  if (!panel) return;
  const isFlux = engine === 'fluxmotion';
  panel.innerHTML = `
    <div class="ctitle">${t('modeSourceTitle')}</div>
    <div class="chips"><span class="chip gpu-chip">${t('modeGpusSmDlss5')}</span></div>
    <a class="source-link" data-action="github" href="#">${githubIcon}<span>${t('modeSourceLink')}</span></a>
    ${isFlux
      ? `<a class="source-link" data-action="issues" href="#">${githubIcon}<span>${t('smSubmitIssue')}</span></a>
         <p class="hint">${t('smFeedbackNote')}</p>`
      : ''}`;
}

export function renderSmNotesPanel(panel, engine) {
  if (!panel) return;
  panel.innerHTML = `
    <div class="ctitle">${t('smNotesTitle')}</div>
    <p class="hint">${t(engine === 'fluxmotion' ? 'smNotesBody' : 'smLegacyNotesBody')}</p>`;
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

export function renderSmGameCard(game, { status, mode, selectedEngine }) {
  const rawComponent = mode.smoothMotionComponent || 'notDeployed';
  const missing = mode.smoothMotionFilesOk === false && rawComponent !== 'notDeployed';
  const component = missing ? 'partial' : rawComponent;
  const drsEnabled = status.enabled === true;
  const framegenOn = (mode.framegen || 'notDeployed') !== 'notDeployed';
  const anrOn = (mode.anr || 'notDeployed') !== 'notDeployed';
  const deployedEngine = mode.smoothMotionEngine
    ? normalizeSmEngine(mode.smoothMotionEngine)
    : null;
  const isDeployed = rawComponent !== 'notDeployed';
  const enabled = isDeployed || drsEnabled;
  const showDriverBadge = !missing && drsEnabled;
  const outdatedFlux = deployedEngine === 'fluxmotion' && component === 'outdated';
  const canSwitch = !missing && isDeployed && deployedEngine && deployedEngine !== selectedEngine;
  const showConfig = deployedEngine === 'fluxmotion' || (!isDeployed && selectedEngine === 'fluxmotion');
  const conflict = framegenOn || anrOn;
  const blocked = !missing && conflict && !enabled;
  const blockedTitle = framegenOn ? t('smFrameGenConflict') : t('anrConflict');
  const proxySlot = deployedEngine === 'fluxmotion'
    ? (mode.smoothMotionOptions?.proxySlot || 'version.dll')
    : (deployedEngine === 'legacy' ? 'version.dll' : '');
  const installedVersion = mode.smoothMotionVersion || '';
  const engineBadge = deployedEngine === 'fluxmotion'
    ? t('smEngineBadgeFluxmotion')
    : (deployedEngine === 'legacy' ? t('smEngineBadgeLegacy') : '');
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
            ${engineBadge ? `<span class="badge mode">${esc(engineBadge)}</span>` : ''}
            ${installedVersion ? `<span class="badge dim">${esc(installedVersion)}</span>` : ''}
            ${proxySlot ? `<span class="badge dim">${esc(proxySlot)}</span>` : ''}
            ${showDriverBadge ? (drsEnabled ? `<span class="badge ok">${t('smDriverOn')}</span>` : `<span class="badge dim">${t('smDriverOff')}</span>`) : ''}
            ${framegenOn ? `<span class="badge danger">${t('smFrameGenConflict')}</span>` : ''}
            ${anrOn ? `<span class="badge danger">${t('anrConflict')}</span>` : ''}
          </div>
        </div>
      </div>
      <div class="gpath" title="${esc(prettyPath(game.targetDirectory))}">${esc(prettyPath(game.targetDirectory))}</div>
      ${!isDeployed && status.detail ? `<div class="hint">${esc(status.detail)}</div>` : ''}
      ${(status.profiles || []).length ? `<div class="hint">${t('smProfileLabel')}: ${esc(status.profiles.join(' / '))}</div>` : ''}
      <div class="gactions">
        <button class="btn small ${missing ? 'danger' : (enabled ? 'danger' : 'success')}" data-action="${missing ? 'cleanup' : (enabled ? 'disable' : 'enable')}" data-id="${esc(game.id)}" type="button" ${blocked ? 'disabled' : ''} ${blocked ? `title="${esc(blockedTitle)}"` : ''}>${missing ? t('restore') : (enabled ? t('smDisable') : t('smEnable'))}</button>
        ${canSwitch ? `<button class="btn small primary" data-action="switch-engine" data-id="${esc(game.id)}" type="button">${esc(selectedEngine === 'fluxmotion' ? t('smSwitchToFluxmotion') : t('smSwitchToLegacy'))}</button>` : ''}
        ${outdatedFlux ? `<button class="btn small success" data-action="sync-one" data-id="${esc(game.id)}" type="button">${t('smUpdate')}</button>` : ''}
        ${showConfig ? `<button class="btn small" data-action="config" data-id="${esc(game.id)}" type="button">${t('smConfigButton')}</button>` : ''}
        <button class="btn small launch" data-action="launch" data-id="${esc(game.id)}" type="button">${t('launchGame')}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="folder" data-id="${esc(game.id)}" type="button" title="${esc(t('openFolder'))}">${folderIcon}</button>
        <button class="btn small danger icon-only" data-action="remove" data-id="${esc(game.id)}" type="button" title="${esc(t('removeGame'))}">${trashIcon}</button>
      </div>
    </article>`;
}
