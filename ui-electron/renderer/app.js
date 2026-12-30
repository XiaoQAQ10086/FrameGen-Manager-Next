import { $, $$, applyChrome, call, errorDetail, state, toast } from './core.js';
import { setLanguage, t } from './l10n.js';
import { renderFramegen, refresh, refreshFramegenModes, refreshGpuPanels, scan as scanLibrary } from './framegen.js';
import { loadCovers } from './covers.js';
import { enhanceSelects, observeSelects } from './select.js';
import { perfMark } from './perf.js';
import { applyTheme, initTheme } from './theme.js';

initTheme();
perfMark('renderer-start');
window.addEventListener('error', (event) => {
  perfMark('renderer-error', { message: String(event.message || '') });
});
window.addEventListener('unhandledrejection', (event) => {
  const reason = event.reason;
  perfMark('renderer-rejection', { message: String(reason?.message || reason || '') });
});
enhanceSelects();
observeSelects();

const hosts = new Map();
const scrollMemory = new Map();
const PAGE_TTL_MS = 30000;
let currentHost = null;

function hostFor(section) {
  let host = hosts.get(section);
  if (!host) {
    host = document.createElement('section');
    host.className = 'page-host';
    host.dataset.section = section;
    hosts.set(section, host);
  }
  return host;
}

async function renderSection(section, host) {
  try {
    if (section === 'framegen') {
      await renderFramegen({ root: host });
    } else if (section === 'smooth-motion') {
      const { renderSm } = await import('./sm.js');
      await renderSm(host);
    } else if (section === 'dlss5') {
      const { renderDlss5 } = await import('./dlss5.js');
      await renderDlss5(host);
    } else if (section === 'anr') {
      const { renderAnr } = await import('./anr.js');
      await renderAnr(host);
    } else if (section === 'frayxel') {
      const { renderFrayxel } = await import('./frayxel.js');
      await renderFrayxel(host);
    } else if (section === 'assets') {
      const { renderAssetsManager } = await import('./assets-manager.js');
      await renderAssetsManager(host);
    } else if (section === 'logs') {
      const { renderLogs } = await import('./logs.js');
      await renderLogs(host);
    } else if (section === 'about') {
      const { renderAbout } = await import('./about.js');
      await renderAbout(host);
    } else if (section === 'donate') {
      const { renderDonate } = await import('./donate.js');
      await renderDonate(host);
    }
    perfMark('page-ready', { section });
  } catch (error) {
    perfMark('page-error', { section, message: String(error?.message || error || '') });
  }
}

function selectSection(section) {
  const switchStart = performance.now();
  perfMark('page-switch-start', { section });
  const view = $('#view');
  if (currentHost && currentHost.dataset.section !== section) {
    scrollMemory.set(currentHost.dataset.section, {
      view: view.scrollTop,
      list: currentHost.querySelector('.game-list')?.scrollTop || 0,
      side: currentHost.querySelector('.side')?.scrollTop || 0,
    });
    if (currentHost.dataset.section !== 'framegen') {
      currentHost.dataset.ready = '';
      currentHost.dataset.rendered = '';
      currentHost.replaceChildren();
    }
    currentHost.remove();
  } else if (currentHost) {
    scrollMemory.set(section, {
      view: view.scrollTop,
      list: currentHost.querySelector('.game-list')?.scrollTop || 0,
      side: currentHost.querySelector('.side')?.scrollTop || 0,
    });
  }
  state.section = section;
  const host = hostFor(section);
  if (!host.isConnected) view.appendChild(host);
  currentHost = host;
  $$('.nav-item').forEach((item) => item.classList.toggle('active', item.dataset.page === section));
  if (section === 'logs') {
    document.querySelector('.nav-item[data-page="logs"]')?.classList.remove('has-feedback');
  }
  const renderedAt = Number(host.dataset.renderedAt || 0);
  const currentModesVersion = String(state.modesVersion || 0);
  const modeSection = section === 'frayxel' || section === 'smooth-motion' || section === 'dlss5' || section === 'anr';
  const modeVersionStale = modeSection && host.dataset.modesVersion !== currentModesVersion;
  const modeDirty = section === 'framegen' && state.modesDirty;
  if (modeDirty) {
    state.modesDirty = false;
    refresh().catch((error) => toast(t('refreshFailed', { reason: errorDetail(error) }), 'error'));
  } else if (!host.dataset.rendered || host.dataset.ready !== '1' || modeVersionStale || Date.now() - renderedAt > PAGE_TTL_MS) {
    host.dataset.rendered = '1';
    host.dataset.ready = '';
    host.dataset.renderedAt = String(Date.now());
    host.dataset.modesVersion = currentModesVersion;
    renderSection(section, host);
  }
  perfMark('page-switch-sync', { section, ms: performance.now() - switchStart });
  requestAnimationFrame(() => {
    moveIndicator();
    const scroll = scrollMemory.get(section);
    view.scrollTop = scroll?.view || 0;
    const list = host.querySelector('.game-list');
    const side = host.querySelector('.side');
    if (list) list.scrollTop = scroll?.list || 0;
    if (side) side.scrollTop = scroll?.side || 0;
    perfMark('page-switch-end', { section, ms: performance.now() - switchStart });
  });
}

function moveIndicator() {
  const nav = $('#nav');
  const active = $('.nav-item.active', nav);
  const indicator = $('.nav-indicator', nav);
  if (!active || !indicator) return;
  const firstPlacement = indicator.dataset.placed !== '1';
  if (firstPlacement) indicator.style.transition = 'none';
  indicator.style.transform = `translate3d(${active.offsetLeft}px, ${active.offsetTop}px, 0)`;
  indicator.style.width = `${active.offsetWidth}px`;
  indicator.style.height = `${active.offsetHeight}px`;
  if (firstPlacement) {
    indicator.dataset.placed = '1';
    requestAnimationFrame(() => {
      indicator.style.transition = '';
    });
  }
  if (nav.scrollWidth > nav.clientWidth + 2) {
    const centered = active.offsetLeft - (nav.clientWidth - active.offsetWidth) / 2;
    nav.scrollTo({ left: Math.max(0, centered), behavior: 'smooth' });
  } else if (nav.scrollLeft > 0) {
    nav.scrollLeft = 0;
  }
}

function renderBootShell() {
  const host = hostFor('framegen');
  const view = $('#view');
  view.replaceChildren(host);
  currentHost = host;
  host.innerHTML = `
    <section class="page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${t('navFrameGeneration')}</h1>
          <div class="sub">${t('libraryStatusLoading')}</div>
        </div>
      </header>
      <main class="layout">
        <aside class="side">
          <section class="panel"><div class="hint">${t('libraryStatusLoading')}</div></section>
        </aside>
        <section class="content">
          <div class="game-list">
            <div class="gcard skeleton-card"><div class="sk-cover"></div><div class="sk-body"><i></i><i></i><i></i></div></div>
            <div class="gcard skeleton-card"><div class="sk-cover"></div><div class="sk-body"><i></i><i></i><i></i></div></div>
            <div class="gcard skeleton-card"><div class="sk-cover"></div><div class="sk-body"><i></i><i></i><i></i></div></div>
          </div>
        </section>
      </main>
    </section>`;
  perfMark('shell-rendered');
}

const MODES_CACHE = 'fgm-modes-cache';
const modesKey = () =>
  state.games.map((game) => `${game.id}:${game.targetDirectory}`).join('|');

async function boot() {
  renderBootShell();
  try {
    // Load only the fast cached data needed for the first usable screen in one
    // parallel batch. Hardware probes and NVAPI/manifest mode inspection run
    // right after first paint so scrolling and clicking stay immediately smooth.
    const [version, paths, games, settingsReply] = await Promise.all([
      call('version').catch(() => ''),
      call('paths'),
      call('library.list'),
      call('settings.get'),
    ]);
    state.version = version || '';
    if (version) $('#app-version').textContent = `v${version}`;
    state.settings = settingsReply.settings || {};
    document.documentElement.dataset.swRender = state.settings.softwareRendering ? '1' : '0';
    applyTheme(state.settings.theme);
    const language = state.settings.language || 'system';
    setLanguage(language);
    state.paths = paths;
    state.games = games.games || [];
    try {
      const cached = JSON.parse(localStorage.getItem(MODES_CACHE) || 'null');
      if (cached && cached.key === modesKey()) {
        state.modes = cached.modes || {};
        state.modesReady = true;
      }
    } catch {}
    perfMark('data-ready', { games: state.games.length });
  } catch (error) {
    console.error('boot failed', error);
    toast(t('refreshFailed', { reason: errorDetail(error) }), 'error');
  }
  applyChrome();
  const languageSelect = $('#lang-select');
  if (languageSelect) languageSelect.value = state.settings.language || 'system';
  const host = hostFor('framegen');
  host.dataset.rendered = '1';
  host.dataset.renderedAt = String(Date.now());
  renderFramegen({ root: host });
  perfMark('first-page-rendered');
  moveIndicator();
  const view = $('#view');
  if (view) view.scrollTop = 0;
  window.addEventListener('resize', moveIndicator);

  // Stagger background probes after first paint so the user can scroll and
  // click immediately without main-thread reflows or threadpool contention.
  requestAnimationFrame(() => {
    loadCovers();
    Promise.allSettled([call('gpu'), call('gpuSpoof.inspect')]).then(([gpuRes, spoofRes]) => {
      if (gpuRes.status === 'fulfilled' && gpuRes.value) {
        state.gpu = gpuRes.value.gpu;
        state.rtss = Boolean(gpuRes.value.rtss);
      }
      state.gpuLoaded = true;
      if (spoofRes.status === 'fulfilled' && spoofRes.value) {
        state.spoof = spoofRes.value;
      }
      refreshGpuPanels();
    });
    setTimeout(() => {
      import('./announcement.js').then(({ initAnnouncementBar }) => initAnnouncementBar()).catch(() => {});
      if (isNewYear2027Active()) {
        import('./newyear-2027.js')
          .then(({ initNewYear2027Badge }) => initNewYear2027Badge({ preview: isNewYearPreview() }))
          .catch(() => {});
      }
    }, 400);
    setTimeout(() => {
      call('gameModes', {})
        .then((modes) => {
          const next = Object.fromEntries((modes.modes || []).map((mode) => [mode.gameId, mode]));
          const key = modesKey();
          const same = JSON.stringify(next) === JSON.stringify(state.modes);
          state.modes = next;
          state.modesReady = true;
          if (key) {
            try {
              localStorage.setItem(MODES_CACHE, JSON.stringify({ key, modes: next }));
            } catch {}
          }
          perfMark('modes-ready', { games: Object.keys(state.modes).length });
          if (!state.games.length || same) return;
          if (state.section === 'framegen') {
            if (!refreshFramegenModes(hostFor('framegen'))) {
              renderFramegen({ preserveScroll: true, root: hostFor('framegen') });
            }
          } else {
            const framegenHost = hosts.get('framegen');
            if (framegenHost) framegenHost.dataset.renderedAt = '0';
          }
        })
        .catch((error) => toast(t('refreshFailed', { reason: errorDetail(error) }), 'error'));
    }, 120);
  });

  if (state.settings.autoScanOnStartup) {
    setTimeout(() => {
      scanLibrary({ silent: true }).catch(() => {});
    }, 1200);
  }
}


$$('.nav-item').forEach((item) => item.addEventListener('click', () => selectSection(item.dataset.page)));
$('#theme-toggle')?.addEventListener('click', async () => {
  const next = document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark';
  state.settings = { ...state.settings, theme: next };
  applyTheme(next, { animate: true });
  try {
    await call('settings.set', state.settings);
  } catch (error) {
    toast(error.message, 'error');
  }
});
window.addEventListener('fgm-theme-change', (event) => {
  const preference = event.detail?.preference || 'system';
  document.querySelectorAll('[data-theme-choice]').forEach((node) => {
    node.classList.toggle('active', node.dataset.themeChoice === preference);
  });
});
$('.window-controls')?.addEventListener('click', (event) => {
  const button = event.target.closest('[data-window]');
  if (!button) return;
  window.fgm.windowControl(button.dataset.window);
});
$('.topbar')?.addEventListener('dblclick', (event) => {
  if (event.target.closest('button, select, .lang-box, .window-controls')) return;
  window.fgm.windowControl('maximize');
});
$('#lang-select').addEventListener('change', (event) => {
  const value = event.target.value;
  setLanguage(value);
  document.documentElement.lang = value === 'en' ? 'en' : 'zh-CN';
  state.settings = { ...state.settings, language: value };
  call('settings.set', state.settings).catch(() => {});
  for (const host of hosts.values()) {
    delete host.dataset.renderedAt;
    host.dataset.ready = '';
  }
  applyChrome();
  import('./announcement.js').then(({ initAnnouncementBar }) => initAnnouncementBar()).catch(() => {});
  if (isNewYear2027Active()) {
    import('./newyear-2027.js')
      .then(({ initNewYear2027Badge }) => initNewYear2027Badge({ preview: isNewYearPreview() }))
      .catch(() => {});
  }
  selectSection(state.section);
});
document.addEventListener('click', async (event) => {
  const cancelBtn = event.target.closest('[data-action="cancel-op"]');
  if (!cancelBtn) return;
  try {
    cancelBtn.disabled = true;
    await call('operation.cancel');
    cancelBtn.textContent = t('cancelling');
  } catch (error) {
    if (error.code === 'NoActiveOperation') return;
    cancelBtn.disabled = false;
    toast(error.message, 'error');
  }
});

setTimeout(() => {
  import('./feedback.js').then(({ refreshFeedbackBadge }) => refreshFeedbackBadge()).catch(() => {});
}, 5000);
async function processHotkeyQueue() {
  if (document.hidden) return;
  try {
    await call('dlss5.processHotkeyQueue');
  } catch {}
}
setTimeout(processHotkeyQueue, 4500);
document.addEventListener('visibilitychange', () => {
  if (!document.hidden && state.section === 'dlss5') processHotkeyQueue();
});
setTimeout(async () => {
  const { checkAssetUpdates } = await import('./assets.js');
  if (await checkAssetUpdates()) {
    if (state.section === 'framegen') {
      state.modesDirty = false;
      refresh({ modesOnly: true }).catch(() => {});
    } else if (['frayxel', 'smooth-motion', 'dlss5', 'anr'].includes(state.section)) {
      selectSection(state.section);
    }
  }
  setTimeout(async () => {
    const [{ autoCheckUpdate }, { autoCheckPackUpdates }, { syncAnnouncements, showAnnouncementOnce }] = await Promise.all([
      import('./update.js'),
      import('./pack-updates.js'),
      import('./announcement.js'),
    ]);
    const [update] = await Promise.all([
      autoCheckUpdate(),
      syncAnnouncements().catch(() => null),
    ]);
    await autoCheckPackUpdates({ onApplied: () => refresh() });
    if (!update?.available) {
      const showWhenClear = (attempt = 0) => {
        if (document.querySelector('.overlay')) {
          if (attempt < 120) setTimeout(() => showWhenClear(attempt + 1), 1000);
          return;
        }
        const openedAnnouncement = showAnnouncementOnce();
        if (!openedAnnouncement && isNewYear2027Active()) {
          import('./newyear-2027.js')
            .then(({ showNewYear2027Once }) => showNewYear2027Once({ preview: isNewYearPreview() }))
            .catch(() => {});
        } else if (openedAnnouncement && isNewYear2027Active()) {
          setTimeout(() => showWhenClear(attempt + 1), 1000);
        }
      };
      showWhenClear();
    }
  }, 3000);
}, 2500);

function isNewYearPreview() {
  return new URLSearchParams(location.search).get('newyear') === '2027';
}

function isNewYear2027Active() {
  if (isNewYearPreview()) return true;
  const now = new Date();
  return now.getFullYear() === 2027 && now.getMonth() === 0 && now.getDate() >= 1 && now.getDate() <= 7;
}

boot().then(async () => {
  const params = new URLSearchParams(location.search);
  const page = params.get('page');
  const lang = params.get('lang');
  if (lang) {
    setLanguage(lang);
    applyChrome();
  }
  if (page) selectSection(page);
  if (params.get('newyear') === '2027') {
    setTimeout(() => {
      import('./newyear-2027.js')
        .then(async ({ initNewYear2027Badge, openNewYear2027Modal }) => {
          await initNewYear2027Badge({ preview: true });
          await openNewYear2027Modal({ preview: true });
        })
        .catch(() => {});
    }, 650);
  }
  if (params.get('demo') === 'deploy' && state.games.length) {
    const { openDeployDialog } = await import('./deploy.js');
    openDeployDialog(state.games[0], refresh);
  }
  if (params.get('perf') === '1' && params.get('perfnav') === '1') {
    const pages = ['frayxel', 'smooth-motion', 'dlss5', 'anr', 'assets', 'logs', 'about', 'donate', 'framegen'];
    setTimeout(async () => {
      for (const section of pages) {
        selectSection(section);
        await new Promise((resolve) => setTimeout(resolve, 900));
      }
      perfMark('perf-nav-done');
    }, 1200);
  }
});
