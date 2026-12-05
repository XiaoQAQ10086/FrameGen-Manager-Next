import {
  $, $$, apiLabel, applyChrome, call, confirmAction, errorDetail, esc, fitText, folderIcon, githubIcon,
  hagsClass, hagsLabel, hideProgress, prettyPath, proxyOwnerLabel, showProgress, sourceLabel, state,
  stateLabel, syncRemovedCount, toast, trashIcon,
} from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { openDeployDialog, restoreGame } from './deploy.js';
import { showRemoved } from './removed.js';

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
          <button class="btn" data-action="add" type="button">${t('addGame')}</button>
          <button class="btn hidden" data-action="removed" type="button">${t('removedTitle')}</button>
          <button class="btn scan${scanBusy ? ' loading' : ''}" data-action="scan" type="button">${t('scanGames')}</button>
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
    }
  }
  return true;
}

function renderGpuPanel() {
  const gpu = state.gpu;
  const panel = $('[data-role="gpu"]');
  if (!gpu) {
    panel.innerHTML = `<div class="ctitle">${t('gpuPanelTitle')}</div><div class="hint">${t('libraryStatusLoading')}</div>`;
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
  const adapter = (spoof.adapters || [])[0] || {};
  const applied = spoof.applied || null;
  const current = applied?.appliedName || spoof.liveName || adapter.displayName || '—';
  // Applying a spoof rewrites the display-class DriverDesc. The manifest keeps
  // the real driver record, so show that instead of the spoofed registry value.
  const driver = applied?.driverName || applied?.originalDeviceDesc || adapter.driverName || '—';
  const presets = spoof.presets || [];
  panel.innerHTML = `
    <div class="ctitle">${t('gpuSpoofTitle')}</div>
    <div class="kv2 spoof-name"><span>${t('gpuSpoofCurrent')}</span><b class="badge" title="${esc(current)}">${esc(current)}</b></div>
    <div class="kv2 spoof-name"><span>${t('gpuSpoofDriverRecord')}</span><b class="badge" title="${esc(driver)}">${esc(driver)}</b></div>
    <p class="hint">${t('gpuSpoofAdminWarning')}</p>
    <div class="spoof-picker">
      <select data-role="spoof-preset">${presets.map((preset) => `<option>${esc(preset)}</option>`).join('')}</select>
      <button class="btn primary wide" data-action="spoof-apply" type="button">${t('gpuSpoofApply')}</button>
    </div>
    <button class="btn wide" data-action="spoof-restore" type="button" ${applied ? '' : 'disabled'}>${t('gpuSpoofRestoreDriver')}</button>`;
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
  const framegen = mode.framegen || 'notDeployed';
  const deployed = framegen !== 'notDeployed';
  const smOn = mode.smoothMotion === 'on'
    || (mode.smoothMotionComponent && mode.smoothMotionComponent !== 'notDeployed');
  const smBlocked = smOn && !deployed;
  const anrOn = mode.anr && mode.anr !== 'notDeployed';
  const modesPending = !state.modesReady;
  const blocked = smBlocked || (anrOn && !deployed) || (modesPending && !deployed);
  return {
    framegen,
    deployed,
    smOn,
    anrOn,
    modesPending,
    blocked,
    action: deployed && framegen !== 'outdated' ? 'restore' : 'deploy',
    label: framegen === 'outdated' ? t('update') : (deployed ? t('restore') : t('deploy')),
    blockedTitle: smBlocked ? t('smConflict') : (anrOn ? t('anrConflict') : t('libraryStatusLoading')),
  };
}

function cardBadgesMarkup(game, mode) {
  const meta = primaryActionMeta(mode);
  const stateText = stateLabel(meta.framegen);
  const stateClass = meta.framegen === 'installed' ? 'ok' : (meta.framegen === 'notDeployed' ? 'dim' : 'warn');
  const assetVersion = mode.framegenVersion || mode.framegenPackVersion;
  const stateBadge = meta.deployed && assetVersion
    ? `${stateText} ${t('assetVersionLabel')}：${assetVersion}`
    : stateText;
  const occupied = (mode.proxies || []).filter((entry) => !entry.ownedByFramegen);
  return `
    <span class="badge">${esc(sourceLabel(game.source))}</span>
    <span class="badge">${esc(apiLabel(game.graphicsApi))}</span>
    ${meta.deployed
      ? `<span class="badge state ${stateClass}">${esc(stateBadge)}</span>`
      : (meta.modesPending ? `<span class="badge dim">${esc(t('libraryStatusLoading'))}</span>` : '')}
    ${meta.smOn ? `<span class="badge danger">${esc(t('smConflict'))}</span>` : ''}
    ${occupied.map((entry) => `<span class="badge warn">${esc(entry.module)} · ${esc(proxyOwnerLabel(entry.owner))}</span>`).join('')}
    ${meta.anrOn ? `<span class="badge danger">${esc(t('anrConflict'))}</span>` : ''}`;
}

function cardMarkup(game, index) {
  const mode = state.modes[game.id] || {};
  const meta = primaryActionMeta(mode);
  const cover = state.covers[game.id];
  const initial = game.name ? game.name.slice(0, 1).toUpperCase() : '?';
  return `
    <article class="gcard" data-game-id="${esc(game.id)}" style="animation-delay:${Math.min(index * 35, 350)}ms">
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
        <button class="btn small launch" data-action="launch" data-id="${esc(game.id)}" type="button">${t('launchGame')}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="folder" data-id="${esc(game.id)}" type="button" title="${t('openFolder')}" aria-label="打开文件夹">${folderIcon}</button>
        <button class="btn small danger icon-only" data-action="remove" data-id="${esc(game.id)}" type="button" title="${t('removeGame')}" aria-label="移除">${trashIcon}</button>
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
  view.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    const game = gameById(target.dataset.id);
    try {
      if (action === 'removed') {
        await showRemoved(refresh);
      } else if (action === 'scan') {
        await scan();
      } else if (action === 'add') {
        await addGame();
      } else if (action === 'launch' && game) {
        await call('launch', { gameId: game.id });
        toast(`已启动 ${game.name}`);
      } else if (action === 'folder' && game) {
        await call('openPath', { path: game.targetDirectory });
      } else if (action === 'remove' && game) {
        const ok = await confirmAction({
          title: t('removeGame'),
          body: t('removeGameConfirm', { game: game.name }),
          confirmLabel: t('removeGame'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        await call('library.remove', { gameId: game.id });
        await refresh();
      } else if (action === 'deploy' && game) {
        openDeployDialog(game, refresh);
      } else if (action === 'restore' && game) {
        await restoreGame(game, refresh);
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
        spoofBusy = true;
        try {
          await call('gpuSpoof.restore', { adapterIndex: 0, mode: 'backup' });
          toast('已还原驱动名称，重启后生效。');
          await refresh();
        } finally {
          spoofBusy = false;
        }
      }
    } catch (error) {
      if (action === 'launch' && error.code === 'AccessDenied') {
        toast(t('launchNeedsAdmin'), 'error');
      } else {
        toast(error.message, 'error');
      }
    }
  };
}

let scanBusy = false;

export async function scan({ silent = false } = {}) {
  if (scanBusy) return;
  scanBusy = true;
  $('[data-action="scan"]')?.classList.add('loading');
  showProgress(t('scanPhase_steam'), false);
  $('.gp-subject').textContent = t('scanProgressDetail', {
    done: 0,
    total: 4,
    found: 0,
    remaining: 4,
  });
  $('.gp-percent').textContent = '0%';
  $('.gp-track > i').style.width = '2%';
  try {
    let reply;
    try {
      reply = await call('library.scan');
    } catch (error) {
      toast(t('scanFailed', { reason: errorDetail(error) }), 'error');
      return;
    }
    const count = Array.isArray(reply.games) ? reply.games.length : state.games.length;
    $('.gp-phase').textContent = t('scanPhase_finalizing');
    $('.gp-subject').textContent = t('scanProgressDetail', {
      done: 4,
      total: 4,
      found: count,
      remaining: 0,
    });
    $('.gp-percent').textContent = '100%';
    $('.gp-track > i').style.width = '100%';
    try {
      await refresh();
    } catch (error) {
      toast(t('scanRefreshFailed', { reason: errorDetail(error) }), 'error');
      return;
    }
    if (!silent) toast(t('scanComplete'));
  } finally {
    scanBusy = false;
    $('[data-action="scan"]')?.classList.remove('loading');
    hideProgress();
  }
}

async function addGame() {
  const picked = await call('pickExecutable', { title: t('pickExeTitle') });
  if (picked.cancelled) return;
  await call('library.addManual', { exePath: picked.path });
  await refresh();
  toast('已添加游戏');
}

let spoofBusy = false;

async function applySpoof() {
  if (spoofBusy) return;
  const preset = $('[data-role="spoof-preset"]')?.value;
  if (!preset) return;
  if (!(await confirmAction({
    title: t('gpuSpoofApply'),
    body: `${t('gpuSpoofConfirm', { name: preset })} ${t('gpuSpoofAdminWarning')}`,
    confirmLabel: t('gpuSpoofApply'),
    cancelLabel: t('cancel'),
    danger: true,
  }))) return;
  spoofBusy = true;
  try {
    await call('gpuSpoof.apply', { adapterIndex: 0, preset });
    toast('已写入，重启后生效。');
    await refresh();
  } finally {
    spoofBusy = false;
  }
}

export async function refresh() {
  if (state.section !== 'framegen') return;
  const [gpu, modes, games, spoof] = await Promise.all([
    call('gpu'),
    call('gameModes', {}),
    call('library.list'),
    call('gpuSpoof.inspect'),
  ]);
  state.gpu = gpu.gpu;
  state.rtss = Boolean(gpu.rtss);
  state.modes = Object.fromEntries((modes.modes || []).map((mode) => [mode.gameId, mode]));
  state.modesReady = true;
  state.modesDirty = false;
  state.games = games.games || [];
  state.spoof = spoof;
  applyChrome();
  const languageSelect = $('#lang-select');
  if (languageSelect) languageSelect.value = state.settings.language || 'system';
  const view = $('.page-host') || $('#view');
  const list = $('[data-role="games"]');
  const side = $('.side');
  const scroll = {
    view: view?.scrollTop || 0,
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
