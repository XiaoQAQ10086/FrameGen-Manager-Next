import {
  $, $$, apiLabel, applyChrome, call, confirmAction, esc, fitText, folderIcon, githubIcon,
  hagsClass, hagsLabel, hideProgress, isLibraryScanning, prettyPath, proxyOwnerLabel,
  runLibraryScan, showProgress, sourceLabel, state, stateLabel, syncRemovedCount, toast, trashIcon,
} from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import {
  formatSpoofAdapterLabel, framegenPrimaryActionMeta, resolveSpoofPanelState,
} from './framegen-state.js';

export function renderFramegen({ preserveScroll = false, root = null } = {}) {
  if (state.section !== 'framegen') return;
  const view = root || $('.page-host') || $('#view');
  view.innerHTML = `
    <section class="page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${t('navFrameGeneration')}</h1>
          <div class="sub" data-role="status">${t('libraryStatusLoaded', { count: state.games.length })}</div>
        </div>
        <div class="lh-actions">
          <button class="btn restore-all" data-action="batch-restore" type="button">${t('batchRestoreButton')}</button>
          <button class="btn" data-action="add" type="button">${t('addGame')}</button>
          <button class="btn hidden" data-action="removed" type="button">${t('removedTitle')}</button>
          <button class="btn scan${isLibraryScanning() ? ' loading' : ''}" data-action="scan" type="button">${t('scanGames')}</button>
        </div>
      </header>

      <main class="layout">
        <aside class="side">
          <section class="panel" data-role="gpu"></section>
          <section class="panel" data-role="spoof"></section>
          <section class="panel" data-role="assets"></section>
          <section class="panel">
            <div class="ctitle">${t('modeSourceTitle')}</div>
            <div class="chips"><span class="chip gpu-chip">${t('modeGpusFramegen')}</span></div>
            <a class="source-link" data-action="github" href="#">${githubIcon}<span>${t('modeSourceLink')}</span></a>
          </section>
        </aside>
        <section class="content">
          <div class="game-list" data-role="games"></div>
        </section>
      </main>
    </section>`;

  renderGpuPanel();
  renderSpoofPanel();
  renderAssetsPanel();
  renderGames();
  bindFramegenActions(view);
  syncRemovedCount(view);
  view.dataset.ready = '1';
  requestAnimationFrame(() => fitText(view, '.chip.gpu-chip, .spoof-name .badge'));
  if (!preserveScroll) {
    requestAnimationFrame(() => {
      const side = $('.side');
      if (side) side.scrollTop = 0;
    });
  }
}

export function refreshGpuPanels() {
  if (state.section !== 'framegen' || !$('[data-role="gpu"]')) return;
  renderGpuPanel();
  renderSpoofPanel();
  requestAnimationFrame(() => fitText(document, '.chip.gpu-chip, .spoof-name .badge'));
}

export function refreshFramegenModes(root = null) {
  if (state.section !== 'framegen') return false;
  const view = root || $('.page-host') || $('#view');
  const cards = $$('.gcard[data-game-id]', view);
  if (cards.length !== state.games.length) return false;
  const byId = new Map(state.games.map((game) => [game.id, game]));
  for (const card of cards) {
    const game = byId.get(card.dataset.gameId);
    if (!game) return false;
    const mode = state.modes[game.id] || {};
    const badges = $('.badges', card);
    if (badges) badges.innerHTML = cardBadgesMarkup(game, mode);
    const button = $('[data-action="deploy"], [data-action="restore"]', card);
    if (button) {
      const meta = primaryActionMeta(mode);
      button.className = `btn small ${meta.deployed ? 'danger' : 'success'}`;
      button.dataset.action = meta.action;
      button.textContent = meta.label;
      button.disabled = meta.blocked;
      if (meta.blocked) button.title = meta.blockedTitle;
      else button.removeAttribute('title');
      const wantConfig = meta.deployed && meta.framegen !== 'outdated';
      const existingConfig = $('[data-action="config"]', card);
      if (wantConfig && !existingConfig) {
        const cfgBtn = document.createElement('button');
        cfgBtn.className = 'btn small';
        cfgBtn.dataset.action = 'config';
        cfgBtn.dataset.id = game.id;
        cfgBtn.type = 'button';
        cfgBtn.textContent = t('framegenConfigButton');
        button.after(cfgBtn);
      } else if (!wantConfig && existingConfig) {
        existingConfig.remove();
      }
    }
  }
  return true;
}

function renderGpuPanel() {
  const gpu = state.gpu;
  const panel = $('[data-role="gpu"]');
  if (!gpu) {
    panel.innerHTML = `<div class="ctitle">${t('gpuPanelTitle')}</div><div class="hint">${state.gpuLoaded ? t('gpuMissing') : t('libraryStatusLoading')}</div>`;
    return;
  }
  panel.innerHTML = `
    <div class="ctitle">${t('gpuPanelTitle')}</div>
    <div class="chips"><span class="chip gpu-chip" title="${esc(gpu.name)}">${esc(gpu.name)}</span></div>
    <div class="kv2 equal-values"><span>${t('gpuDriverVersionLabel')}</span><b class="badge">${esc(gpu.driverVersion || '—')}</b></div>
    <div class="kv2 equal-values"><span>${t('gpuHagsLabel')}</span><b class="badge ${hagsClass(gpu.hags)}">${esc(hagsLabel(gpu.hags))}</b></div>
    <button class="btn wide" data-action="open-hags" type="button">${t('gpuOpenHags')}</button>`;
}

function renderSpoofPanel() {
  const spoof = state.spoof;
  const panel = $('[data-role="spoof"]');
  if (!spoof) {
    panel.innerHTML = `<div class="ctitle">${t('gpuSpoofTitle')}</div><div class="hint">${t('libraryStatusLoading')}</div>`;
    return;
  }
  const viewState = resolveSpoofPanelState(spoof, selectedSpoofInstance);
  selectedSpoofInstance = viewState.selectedInstancePath;
  const presets = spoof.presets || [];
  const chosenPreset = presets.includes(selectedSpoofPreset) ? selectedSpoofPreset : (presets[0] || '');
  const adapterPicker = viewState.isMultiGpu
    ? `<div class="spoof-adapter-picker">
      <span class="hint">${t('gpuSpoofTargetAdapter')}</span>
      <select data-role="spoof-adapter">${viewState.adapters.map((item) => {
        const selected = item.instancePath === viewState.selectedInstancePath ? ' selected' : '';
        return `<option value="${esc(item.instancePath)}"${selected}>${esc(formatSpoofAdapterLabel(item, viewState.adapters))}</option>`;
      }).join('')}</select>
    </div>`
    : '';
  const otherWarning = viewState.otherAdapterSpoofed
    ? `<p class="hint spoof-other-hint">${esc(t('gpuSpoofOtherAdapterApplied', { name: viewState.appliedLabel }))}</p>`
    : '';
  const restoreLabel = viewState.otherAdapterSpoofed && viewState.appliedLabel
    ? t('gpuSpoofRestoreNamed', { name: viewState.appliedLabel })
    : t('gpuSpoofRestoreDriver');
  const applyDisabledTitle = !viewState.hasAdapter
    ? t('gpuSpoofNoAdapter')
    : (viewState.otherAdapterSpoofed ? t('gpuSpoofOtherAdapterApplied', { name: viewState.appliedLabel }) : '');
  panel.innerHTML = `
    <div class="ctitle">${t('gpuSpoofTitle')}</div>
    ${adapterPicker}
    <div class="kv2 spoof-name"><span>${t('gpuSpoofCurrent')}</span><b class="badge" title="${esc(viewState.current)}">${esc(viewState.current)}</b></div>
    <div class="kv2 spoof-name"><span>${t('gpuSpoofDriverRecord')}</span><b class="badge" title="${esc(viewState.driver)}">${esc(viewState.driver)}</b></div>
    ${otherWarning}
    <p class="hint">${viewState.hasAdapter ? t('gpuSpoofAdminWarning') : t('gpuSpoofNoAdapter')}</p>
    <div class="spoof-picker">
      <select data-role="spoof-preset" ${viewState.canApply ? '' : 'disabled'}>${presets.map((preset) => `<option value="${esc(preset)}"${preset === chosenPreset ? ' selected' : ''}>${esc(preset)}</option>`).join('')}</select>
      <button class="btn primary wide" data-action="spoof-apply" type="button" ${viewState.canApply ? '' : `disabled title="${esc(applyDisabledTitle)}"`}>${t('gpuSpoofApply')}</button>
    </div>
    <button class="btn wide" data-action="spoof-restore" type="button" ${viewState.applied ? '' : 'disabled'}>${esc(restoreLabel)}</button>`;
}

function renderAssetsPanel() {
  const paths = state.paths || {};
  $('[data-role="assets"]').innerHTML = `
    <div class="ctitle">${t('assetsFolderTitle')}</div>
    <div class="hint">${t('assetsBundled')}</div>
    <div class="path">${esc(prettyPath(paths.bundledPacksDirectory))}</div>
    <button class="btn wide" data-action="open-bundled" type="button">${t('openFolder')}</button>
    <div class="hint">${t('assetsDownloaded')}</div>
    <div class="path">${esc(prettyPath(paths.packsDirectory))}</div>
    <button class="btn wide" data-action="open-data" type="button">${t('openFolder')}</button>`;
}

function primaryActionMeta(mode) {
  return framegenPrimaryActionMeta(mode, state.modesReady, t);
}

function cardBadgesMarkup(game, mode) {
  const meta = primaryActionMeta(mode);
  const stateText = stateLabel(meta.framegen);
  const stateClass = meta.framegen === 'installed' ? 'ok' : (meta.framegen === 'notDeployed' ? 'dim' : 'warn');
  const assetVersion = mode.framegenVersion || mode.framegenPackVersion;
  const stateBadge = meta.deployed && assetVersion
    ? `${stateText} ${t('assetVersionLabel')}：${assetVersion}`
    : stateText;
  const deployedProxy = meta.deployed
    ? (mode.framegenOptions?.proxySlot || (mode.proxies || []).find((entry) => entry.ownedByFramegen)?.module || '')
    : '';
  const occupied = (mode.proxies || []).filter((entry) => !entry.ownedByFramegen);
  return `
    <span class="badge">${esc(sourceLabel(game.source))}</span>
    <span class="badge">${esc(apiLabel(game.graphicsApi))}</span>
    ${meta.deployed
      ? `<span class="badge state ${stateClass}">${esc(stateBadge)}</span>`
      : (meta.modesPending ? `<span class="badge dim">${esc(t('libraryStatusLoading'))}</span>` : '')}
    ${deployedProxy ? `<span class="badge dim">${esc(deployedProxy)}</span>` : ''}
    ${meta.smOn ? `<span class="badge danger">${esc(t('smConflict'))}</span>` : ''}
    ${occupied.map((entry) => `<span class="badge warn">${esc(entry.module)} · ${esc(proxyOwnerLabel(entry.owner))}</span>`).join('')}
    ${meta.anrOn ? `<span class="badge danger">${esc(t('anrConflict'))}</span>` : ''}
    ${meta.frayxelOn ? `<span class="badge danger">${esc(t('frayxelConflict'))}</span>` : ''}`;
}

function cardMarkup(game, index) {
  const mode = state.modes[game.id] || {};
  const meta = primaryActionMeta(mode);
  const cover = state.covers[game.id];
  const initial = game.name ? game.name.slice(0, 1).toUpperCase() : '?';
  return `
    <article class="gcard" data-game-id="${esc(game.id)}">
      <div class="gtop">
        ${cover
          ? `<img class="thumb" data-cover="${esc(game.id)}" src="${esc(cover)}" alt="">`
          : `<div class="thumb ph2" data-cover="${esc(game.id)}">${esc(initial)}</div>`}
        <div class="ginfo">
          <div class="gname" title="${esc(game.name)}">${esc(game.name)}</div>
          <div class="badges">${cardBadgesMarkup(game, mode)}</div>
        </div>
      </div>
      <div class="gpath" title="${esc(prettyPath(game.targetDirectory))}">${esc(prettyPath(game.targetDirectory))}</div>
      <div class="gactions">
        <button class="btn small ${meta.deployed ? 'danger' : 'success'}" data-action="${meta.action}" data-id="${esc(game.id)}" type="button" ${meta.blocked ? 'disabled' : ''} ${meta.blocked ? `title="${esc(meta.blockedTitle)}"` : ''}>${esc(meta.label)}</button>
        ${meta.deployed && meta.framegen !== 'outdated' ? `<button class="btn small" data-action="config" data-id="${esc(game.id)}" type="button">${esc(t('framegenConfigButton'))}</button>` : ''}
        <button class="btn small launch" data-action="launch" data-id="${esc(game.id)}" type="button">${t('launchGame')}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="folder" data-id="${esc(game.id)}" type="button" title="${esc(t('openFolder'))}" aria-label="${esc(t('openFolder'))}">${folderIcon}</button>
        <button class="btn small danger icon-only" data-action="remove" data-id="${esc(game.id)}" type="button" title="${esc(t('removeGame'))}" aria-label="${esc(t('removeGame'))}">${trashIcon}</button>
      </div>
    </article>`;
}

function renderGames() {
  const list = $('[data-role="games"]');
  if (!state.games.length) {
    list.innerHTML = '';
    $('[data-role="status"]').textContent = t('gameLibraryEmpty');
    return;
  }
  list.innerHTML = state.games.map(cardMarkup).join('');
  $('[data-role="status"]').textContent = `${t('libraryStatusLoaded', { count: state.games.length })}`;
}

function gameById(id) {
  return state.games.find((game) => game.id === id);
}

function bindFramegenActions(view = $('.page-host') || $('#view')) {
  view.onchange = (event) => {
    const role = event.target?.dataset?.role;
    if (role === 'spoof-adapter') {
      selectedSpoofInstance = event.target.value || '';
      renderSpoofPanel();
      requestAnimationFrame(() => fitText(view, '.spoof-name .badge'));
    } else if (role === 'spoof-preset') {
      selectedSpoofPreset = event.target.value || '';
    }
  };
  view.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    const game = gameById(target.dataset.id);
    try {
      if (
        action === 'removed'
        || action === 'batch-restore'
        || action === 'scan'
        || action === 'add'
        || action === 'launch'
        || action === 'folder'
        || action === 'remove'
      ) {
        const { handleSharedGameAction } = await import('./game-actions.js');
        if (await handleSharedGameAction({
          action,
          game,
          root: view,
          onRefresh: refresh,
          reloadLibraryOnRemoved: false,
        })) return;
      }
      if ((action === 'deploy' || action === 'config') && game) {
        const { openDeployDialog } = await import('./deploy.js');
        openDeployDialog(game, refresh);
      } else if (action === 'restore' && game) {
        const { restoreGame } = await import('./deploy.js');
        await restoreGame(game, () => refresh({ modesOnly: true }));
      } else if (action === 'open-hags') {
        await call('openHags');
      } else if (action === 'open-bundled') {
        await call('openFolder', { which: 'bundledPacks' });
      } else if (action === 'open-data') {
        await call('openFolder', { which: 'packs' });
      } else if (action === 'github') {
        event.preventDefault();
        window.fgm.openUrl('https://github.com/sdli1995/dlssg_for_sm86');
      } else if (action === 'spoof-apply') {
        await applySpoof();
      } else if (action === 'spoof-restore') {
        if (spoofBusy) return;
        const { restoreTarget } = resolveSpoofPanelState(state.spoof, selectedSpoofInstance);
        if (!restoreTarget) return;
        spoofBusy = true;
        try {
          const payload = { adapterIndex: restoreTarget.index, mode: 'backup' };
          if (restoreTarget.instancePath) payload.instancePath = restoreTarget.instancePath;
          await call('gpuSpoof.restore', payload);
          toast(t('spoofRestoredToast'));
          await refresh();
        } finally {
          spoofBusy = false;
        }
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}

export async function scan({ silent = false } = {}) {
  await runLibraryScan({
    silent,
    onRefresh: () => refresh(),
  });
}

let spoofBusy = false;
let selectedSpoofInstance = '';
let selectedSpoofPreset = '';

async function applySpoof() {
  if (spoofBusy) return;
  const preset = $('[data-role="spoof-preset"]')?.value;
  if (!preset) return;
  const viewState = resolveSpoofPanelState(state.spoof, selectedSpoofInstance);
  if (!viewState.canApply || !viewState.selectedAdapter) return;
  const confirmMessage = viewState.isMultiGpu
    ? t('gpuSpoofConfirmAdapter', { adapter: viewState.selectedLabel, name: preset })
    : t('gpuSpoofConfirm', { name: preset });
  if (!(await confirmAction({
    title: t('gpuSpoofApply'),
    body: `${confirmMessage} ${t('gpuSpoofAdminWarning')}`,
    confirmLabel: t('gpuSpoofApply'),
    cancelLabel: t('cancel'),
    danger: true,
  }))) return;
  spoofBusy = true;
  try {
    await call('gpuSpoof.apply', {
      adapterIndex: viewState.selectedAdapter.index,
      instancePath: viewState.selectedAdapter.instancePath,
      preset,
    });
    toast(t('spoofAppliedToast'));
    await refresh();
  } finally {
    spoofBusy = false;
  }
}

export async function refresh({ modesOnly = false } = {}) {
  if (state.section !== 'framegen') return;
  if (modesOnly) {
    const modes = await call('gameModes', {});
    state.modes = Object.fromEntries((modes.modes || []).map((mode) => [mode.gameId, mode]));
    state.modesReady = true;
    state.modesDirty = false;
    state.modesVersion = (state.modesVersion || 0) + 1;
    const view = $('.page-host') || $('#view');
    if (refreshFramegenModes(view)) return;
  }
  const [gpu, modes, games, spoof] = await Promise.all([
    call('gpu'),
    call('gameModes', {}),
    call('library.list'),
    call('gpuSpoof.inspect'),
  ]);
  state.gpu = gpu.gpu;
  state.rtss = Boolean(gpu.rtss);
  state.gpuLoaded = true;
  state.modes = Object.fromEntries((modes.modes || []).map((mode) => [mode.gameId, mode]));
  state.modesReady = true;
  state.modesDirty = false;
  state.modesVersion = (state.modesVersion || 0) + 1;
  state.games = games.games || [];
  state.spoof = spoof;
  applyChrome();
  const languageSelect = $('#lang-select');
  if (languageSelect) languageSelect.value = state.settings.language || 'system';
  const view = $('.page-host') || $('#view');
  const scrollView = $('#view');
  const list = $('[data-role="games"]');
  const side = $('.side');
  const scroll = {
    view: scrollView?.scrollTop || 0,
    list: list?.scrollTop || 0,
    side: side?.scrollTop || 0,
  };
  renderFramegen({ preserveScroll: true, root: view });
  requestAnimationFrame(() => {
    const nextView = $('#view');
    const nextList = $('[data-role="games"]');
    const nextSide = $('.side');
    if (nextView) nextView.scrollTop = scroll.view;
    if (nextList) nextList.scrollTop = scroll.list;
    if (nextSide) nextSide.scrollTop = scroll.side;
  });
  loadCovers();
}
