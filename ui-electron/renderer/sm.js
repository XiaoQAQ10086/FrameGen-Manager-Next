import {
  $, call, confirmAction, esc, folderIcon, githubIcon, hagsClass, hagsLabel, hideProgress,
  prettyPath, showProgress, state, syncRemovedCount, toast, trashIcon,
} from './core.js';
import { t } from './l10n.js';
import { loadCovers } from './covers.js';
import { openBatchRestoreModal } from './batch-restore.js';
import { checkPackUpdatesNow } from './pack-updates.js';
import { showRemoved } from './removed.js';
import { openSmConfigModal } from './sm-config.js';

const FLUXMOTION_REPO_URL = 'https://github.com/XiaoQAQ10086/FluxMotion';
const FLUXMOTION_ISSUES_URL = 'https://github.com/XiaoQAQ10086/FluxMotion/issues';
const RECOMMENDED_DRIVER = '621.47';

let statuses = new Map();
let modes = {};
let packInfo = null;
let serial = 0;
let cachedKey = '';
let cachedAt = 0;

export async function renderSm(root) {
  const current = ++serial;
  root.innerHTML = `
    <section class="page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${t('navSmoothMotion')}</h1>
          <div class="sub" data-role="status">${t('libraryStatusLoading')}</div>
        </div>
        <div class="lh-actions">
          <button class="btn restore-all" data-action="batch-restore" type="button">${t('batchRestoreButton')}</button>
          <button class="btn" data-action="add" type="button">${t('addGame')}</button>
          <button class="btn hidden" data-action="removed" type="button">${t('removedTitle')}</button>
          <button class="btn scan" data-action="scan" type="button">${t('scanGames')}</button>
        </div>
      </header>
      <main class="layout">
        <aside class="side">
          <section class="panel" data-role="compat"></section>
          <section class="panel" data-role="engine"></section>
          <section class="panel">
            <div class="ctitle">${t('modeSourceTitle')}</div>
            <div class="chips"><span class="chip gpu-chip">${t('modeGpusSmDlss5')}</span></div>
            <a class="source-link" data-action="github" href="#">${githubIcon}<span>${t('modeSourceLink')}</span></a>
            <a class="source-link" data-action="issues" href="#">${githubIcon}<span>${t('smSubmitIssue')}</span></a>
            <p class="hint">${t('smFeedbackNote')}</p>
          </section>
          <section class="panel">
            <div class="ctitle">${t('smNotesTitle')}</div>
            <p class="hint">${t('smNotesBody')}</p>
          </section>
        </aside>
        <section class="content">
          <div class="game-list" data-role="games">
            <div class="gcard skeleton-card"><div class="sk-cover"></div><div class="sk-body"><i></i><i></i><i></i></div></div>
          </div>
        </section>
      </main>
    </section>`;

  renderCompat($('[data-role="compat"]', root));
  renderEnginePanel(root);
  const key = state.games.map((game) => game.renderExe || game.id).join('|');
  const cacheHit = statuses.size > 0 && cachedKey === key && current === serial && state.section === 'smooth-motion';
  if (cacheHit) {
    renderGames(root);
    renderEnginePanel(root);
    bind(root);
    syncRemovedCount(root);
    root.dataset.ready = '1';
    if (Date.now() - cachedAt < 10000) return;
    load().then(() => {
      if (current === serial && state.section === 'smooth-motion') {
        renderGames(root);
        renderEnginePanel(root);
      }
    });
    return;
  }
  await load();
  cachedKey = key;
  if (current !== serial || state.section !== 'smooth-motion') return;
  renderGames(root);
  renderEnginePanel(root);
  bind(root);
  syncRemovedCount(root);
  root.dataset.ready = '1';
}

function renderCompat(panel) {
  if (!panel) return;
  const gpu = state.gpu;
  const route = String(gpu?.route || '').toLowerCase();
  const isRtx30 = route === 'sm86';
  const isRtx20 = route === 'sm75';
  const seriesOk = Boolean(gpu) && (isRtx30 || isRtx20);
  const chipClass = !gpu ? 'warn' : (isRtx30 ? 'ok' : 'warn');
  const chipText = !gpu
    ? t('smUnknownGpuBadge')
    : (isRtx30
      ? t('smGpuSupported30')
      : (isRtx20 ? t('smGpuSupported20') : t('smGpuUnsupportedSeries')));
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
    <div class="kv2"><span>${t('smRecommendedDriver')}</span><b class="badge">${RECOMMENDED_DRIVER}</b></div>
    ${gpu ? `<div class="kv2"><span>${t('gpuHagsLabel')}</span><b class="badge ${hagsClass(gpu.hags)}">${esc(hagsLabel(gpu.hags))}</b></div>` : ''}
    ${gpu ? `<div class="kv2"><span>NvPresent64</span><b class="badge ${nvPresent ? 'ok' : 'dim'}">${esc(nvPresent ? t('smNvPresentReady') : t('smNvPresentFallback'))}</b></div>` : ''}
    ${gpu && gpu.hags !== 'on' ? `<button class="btn wide" data-action="open-hags" type="button">${t('gpuOpenHags')}</button>` : ''}
    ${seriesNote}
    <p class="hint">${t('smExperimentalNotice')}</p>
    ${state.rtss ? `<p class="hint danger">${esc(t('rtssConflict'))}</p>` : ''}`;
}

function outdatedGameCount() {
  return state.games.filter((game) => modes[game.id]?.smoothMotionComponent === 'outdated').length;
}

function renderEnginePanel(root) {
  const panel = $('[data-role="engine"]', root);
  if (!panel) return;
  const version = packInfo?.releaseTitle || packInfo?.version || '—';
  const outdated = outdatedGameCount();
  panel.innerHTML = `
    <div class="ctitle">${t('smEnginePanelTitle')}</div>
    <div class="kv2"><span>${t('smEngineVersionLabel')}</span><b class="badge">${esc(version)}</b></div>
    <div style="display:grid;gap:8px;margin-top:8px;">
      <button class="btn wide" data-action="check-engine-update" type="button">${esc(t('smCheckEngineUpdate'))}</button>
      ${outdated > 0
        ? `<button class="btn success wide" data-action="sync-games" type="button">${esc(t('smSyncAllGames', { count: outdated }))}</button>`
        : ''}
    </div>`;
}

async function load() {
  try {
    const [modeReply, infoReply] = await Promise.all([
      call('gameModes', {}),
      call('sm.packInfo').catch(() => null),
    ]);
    if (infoReply?.ok) packInfo = infoReply;
    modes = Object.fromEntries((modeReply.modes || []).map((mode) => [mode.gameId, mode]));
    const next = new Map();
    for (const game of state.games) {
      if (typeof game.renderExe !== 'string' || game.renderExe.length === 0) continue;
      const mode = modes[game.id] || {};
      next.set(game.id, {
        enabled: mode.smoothMotion === 'on' ? true : (mode.smoothMotion === 'off' ? false : null),
        profiles: mode.smoothMotionProfiles || [],
        ours: Boolean(mode.smoothMotionOurs),
        detail: mode.smoothMotionDetail || null,
      });
    }
    statuses = next;
    cachedAt = Date.now();
  } catch (error) {
    toast(`${t('smOperationFailed')}: ${error.message}`, 'error');
  }
}

function statusFor(game) {
  return statuses.get(game.id) || {};
}

function renderGames(root) {
  if (state.section !== 'smooth-motion') return;
  const list = $('[data-role="games"]', root);
  if (!state.games.length) {
    list.innerHTML = '';
    $('[data-role="status"]', root).textContent = t('gameLibraryEmpty');
    return;
  }
  list.innerHTML = state.games.map((game, index) => cardMarkup(game, index)).join('');
  $('[data-role="status"]', root).textContent = t('smChecked', { count: state.games.length });
  loadCovers();
}

function cardMarkup(game) {
  const status = statusFor(game);
  const mode = modes[game.id] || {};
  const rawComponent = mode.smoothMotionComponent || 'notDeployed';
  const missing = mode.smoothMotionFilesOk === false && rawComponent !== 'notDeployed';
  const component = missing ? 'partial' : rawComponent;
  const enabled = status.enabled === true;
  const framegenOn = (mode.framegen || 'notDeployed') !== 'notDeployed';
  const anrOn = (mode.anr || 'notDeployed') !== 'notDeployed';
  const outdated = component === 'outdated';
  const conflict = framegenOn || anrOn;
  const blocked = !missing && conflict && !enabled;
  const blockedTitle = framegenOn ? t('smFrameGenConflict') : t('anrConflict');
  const proxySlot = mode.smoothMotionOptions?.proxySlot || '';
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
            ${proxySlot ? `<span class="badge dim">${esc(proxySlot)}</span>` : ''}
            ${missing ? '' : (enabled ? `<span class="badge ok">${t('smDriverOn')}</span>` : `<span class="badge dim">${t('smDriverOff')}</span>`)}
            ${framegenOn ? `<span class="badge danger">${t('smFrameGenConflict')}</span>` : ''}
            ${anrOn ? `<span class="badge danger">${t('anrConflict')}</span>` : ''}
          </div>
        </div>
      </div>
      <div class="gpath" title="${esc(prettyPath(game.targetDirectory))}">${esc(prettyPath(game.targetDirectory))}</div>
      ${status.detail ? `<div class="hint">${esc(status.detail)}</div>` : ''}
      ${(status.profiles || []).length ? `<div class="hint">${t('smProfileLabel')}: ${esc(status.profiles.join(' / '))}</div>` : ''}
      <div class="gactions">
        <button class="btn small ${missing ? 'danger' : (enabled ? 'danger' : 'success')}" data-action="${missing ? 'cleanup' : (enabled ? 'disable' : 'enable')}" data-id="${esc(game.id)}" type="button" ${blocked ? 'disabled' : ''} ${blocked ? `title="${esc(blockedTitle)}"` : ''}>${missing ? t('restore') : (enabled ? t('smDisable') : t('smEnable'))}</button>
        ${outdated ? `<button class="btn small success" data-action="sync-one" data-id="${esc(game.id)}" type="button">${t('smUpdate')}</button>` : ''}
        <button class="btn small" data-action="config" data-id="${esc(game.id)}" type="button">${t('smConfigButton')}</button>
        <button class="btn small launch" data-action="launch" data-id="${esc(game.id)}" type="button">${t('launchGame')}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="folder" data-id="${esc(game.id)}" type="button" title="${esc(t('openFolder'))}">${folderIcon}</button>
        <button class="btn small danger icon-only" data-action="remove" data-id="${esc(game.id)}" type="button" title="${esc(t('removeGame'))}">${trashIcon}</button>
      </div>
    </article>`;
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

async function refreshAll(root) {
  cachedAt = 0;
  await load();
  renderGames(root);
  renderEnginePanel(root);
}

async function syncGames(root, targetDir = null) {
  showProgress(t('smSyncingGames'));
  try {
    const reply = await call('sm.syncGames', targetDir ? { targetDir } : {});
    const items = reply.items || [];
    const updated = items.filter((item) => item.status === 'updated').length;
    const skipped = items.filter((item) => item.status === 'skipped').length;
    const failed = items.filter((item) => item.status === 'failed').length;
    await refreshAll(root);
    if (failed > 0 || skipped > 0) {
      toast(t('smSyncPartialSummary', { updated, skipped, failed }), failed > 0 ? 'error' : 'info');
    } else if (updated > 0) {
      toast(t('smSyncDone', { updated, version: reply.packVersion || '' }));
    } else {
      toast(t('smSyncUpToDate'));
    }
  } finally {
    hideProgress();
  }
}

function bind(root) {
  root.onchange = null;
  root.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    const game = state.games.find((item) => item.id === target.dataset.id);
    try {
      if (action === 'removed') {
        await showRemoved(async () => {
          state.games = (await call('library.list')).games || [];
          await refreshAll(root);
        });
      } else if (action === 'batch-restore') {
        await openBatchRestoreModal(async () => { await refreshAll(root); });
      } else if (action === 'open-hags') {
        await call('openHags');
      } else if (action === 'check-engine-update') {
        showProgress(t('smCheckingEngineUpdate'));
        try {
          const found = await checkPackUpdatesNow({ onApplied: () => refreshAll(root) });
          if (!found) toast(t('smEngineUpToDate'));
        } catch (error) {
          if (error.code === 'OperationCancelled') {
            toast(t('errOperationCancelled'));
          } else {
            throw error;
          }
        } finally {
          hideProgress();
        }
      } else if (action === 'sync-games') {
        await syncGames(root);
      } else if (action === 'sync-one' && game) {
        await syncGames(root, game.targetDirectory);
      } else if (action === 'config' && game) {
        await openSmConfigModal({
          game,
          mode: modes[game.id] || {},
          enabled: statusFor(game).enabled === true,
          onChanged: () => refreshAll(root),
        });
      } else if (action === 'enable' && game) {
        showProgress(t('smEnable'));
        try {
          await call('sm.enable', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
          await refreshAll(root);
          toast(t('smEnabledDone'));
        } catch (error) {
          if (error.code === 'Conflict') {
            const openCfg = await confirmAction({
              title: t('smProxyConflictTitle'),
              body: `${error.message}\n\n${t('smProxyConflictBody')}`,
              confirmLabel: t('smConfigButton'),
              cancelLabel: t('cancel'),
            });
            if (openCfg) {
              await openSmConfigModal({
                game,
                mode: modes[game.id] || {},
                enabled: false,
                onChanged: () => refreshAll(root),
              });
            }
          } else {
            throw error;
          }
        } finally {
          hideProgress();
        }
      } else if (action === 'cleanup' && game) {
        const ok = await confirmAction({
          title: t('restore'),
          body: t('smCleanupConfirm', { game: game.name }),
          confirmLabel: t('restore'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        showProgress(t('restore'));
        try {
          await call('sm.restore', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
          await refreshAll(root);
          toast(t('smRestoreDone'));
        } finally {
          hideProgress();
        }
      } else if (action === 'disable' && game) {
        showProgress(t('smDisable'));
        try {
          await call('sm.disable', {
            game: game.name,
            exePath: game.renderExe,
            targetDir: game.targetDirectory,
          });
          await refreshAll(root);
          toast(t('smDisabledDone'));
        } finally {
          hideProgress();
        }
      } else if (action === 'launch' && game) {
        await call('launch', { gameId: game.id });
        toast(`${t('launchGame')}: ${game.name}`);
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
        state.games = state.games.filter((item) => item.id !== game.id);
        await refreshAll(root);
        syncRemovedCount(root);
      } else if (action === 'scan') {
        await call('library.scan');
        const reply = await call('library.list');
        state.games = reply.games || [];
        await refreshAll(root);
      } else if (action === 'add') {
        const picked = await call('pickExecutable', { title: t('pickExeTitle') });
        if (!picked.cancelled) {
          await call('library.addManual', { exePath: picked.path });
          const reply = await call('library.list');
          state.games = reply.games || [];
          await refreshAll(root);
        }
      } else if (action === 'github') {
        event.preventDefault();
        window.fgm.openUrl(FLUXMOTION_REPO_URL);
      } else if (action === 'issues') {
        event.preventDefault();
        window.fgm.openUrl(FLUXMOTION_ISSUES_URL);
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}
