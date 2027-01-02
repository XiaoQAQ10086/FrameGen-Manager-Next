import { t } from './l10n.js';
import { openModal } from './modal.js';
import { formatErrorMessage } from './error-format.js';
import { $, $$, esc, prettyPath } from './dom-utils.js';

export {
  $, $$, apiLabel, esc, fitText, folderIcon, githubIcon, hagsClass, hagsLabel,
  moveSpringIndicator, prettyPath, proxyOwnerLabel, sourceLabel, stateLabel,
  syncSegmentedIndicator, trashIcon,
} from './dom-utils.js';

export const state = {
  games: [],
  modes: {},
  modesReady: false,
  modesDirty: false,
  gpu: null,
  gpuLoaded: false,
  rtss: false,
  spoof: null,
  paths: null,
  version: '',
  settings: {},
  covers: {},
  section: 'framegen',
  busy: false,
};

export function applyChrome() {
  document.querySelectorAll('[data-nav]').forEach((node) => {
    node.textContent = t(node.dataset.nav);
  });
  const themeToggle = $('#theme-toggle');
  if (themeToggle) {
    themeToggle.title = t('themeToggle');
    themeToggle.setAttribute('aria-label', t('themeToggle'));
  }
  const language = $('#lang-select');
  if (language) {
    language.options[0].textContent = t('languageSystem');
    language.options[1].textContent = t('languageChinese');
    language.options[2].textContent = t('languageEnglish');
  }
}

export function markModesDirty() {
  invalidateModes();
}

export function confirmAction({ title, body, confirmLabel, cancelLabel, danger = false }) {
  return new Promise((resolve) => {
    let resolved = false;
    const finish = (value) => {
      if (resolved) return;
      resolved = true;
      resolve(value);
    };
    const { overlay, close } = openModal({
      html: `
      <section class="modal confirm-modal" role="dialog" aria-modal="true" aria-labelledby="confirm-modal-title">
        <header class="modal-head"><h2 id="confirm-modal-title">${esc(title)}</h2></header>
        <p class="${danger ? 'confirm-warning' : 'hint'}">${esc(body)}</p>
        <footer class="modal-foot">
          <span></span>
          <div class="foot-actions">
            <button class="btn" data-confirm-cancel type="button">${esc(cancelLabel)}</button>
            <button class="btn ${danger ? 'danger' : 'success'}" data-confirm-ok type="button">${esc(confirmLabel)}</button>
          </div>
        </footer>
      </section>`,
      onClose: () => finish(false),
    });
    overlay.querySelector('[data-confirm-cancel]').onclick = () => {
      finish(false);
      close();
    };
    overlay.querySelector('[data-confirm-ok]').onclick = () => {
      finish(true);
      close();
    };
    overlay.querySelector(danger ? '[data-confirm-cancel]' : '[data-confirm-ok]')?.focus?.();
  });
}

const MODE_TTL_MS = 5000;
const MODE_MUTATIONS = /^(deploy|restore|batchRestore\.execute|sm\.(enable|disable|restore|updateConfig)|packs\.install|dlss5\.(install|uninstall)|anr\.(deploy|restore|download|import)|frayxel\.(deploy|updateConfig|restore)|library\.(scan|addManual|remove|restoreRemoved|forget|setGraphicsApi|setTargetOverride)|gpuSpoof\.(apply|restore)|assets\.revertPack)$/;
const DLSS5_MODEL_MUTATIONS = /^dlss5\.(importModel|deleteModel|selectModel)$/;
const REMOVED_COUNT_MUTATIONS = /^library\.(remove|restoreRemoved|forget|scan)$/;
let modesCache = { at: 0, data: null };
let modesInFlight = null;
let modesEpoch = 0;
let removedCountCache = null;

export function invalidateModes() {
  modesEpoch += 1;
  modesCache = { at: 0, data: null };
  modesInFlight = null;
  state.modesDirty = true;
  state.modesVersion = (state.modesVersion || 0) + 1;
  try {
    localStorage.removeItem('fgm-modes-cache');
  } catch {}
}

function applyRemovedButton(root, count) {
  const button = root?.querySelector?.('[data-action="removed"]');
  if (button) {
    button.textContent = t('removedCount', { count });
    button.classList.toggle('hidden', count === 0);
  }
}

export async function syncRemovedCount(root, { force = false } = {}) {
  if (!force && removedCountCache !== null) {
    applyRemovedButton(root, removedCountCache);
    return;
  }
  try {
    const reply = await call('library.removed');
    removedCountCache = (reply.games || []).length;
    applyRemovedButton(root, removedCountCache);
  } catch {
    // The library may still be loading; keep the plain label.
  }
}

export function errorDetail(error) {
  return error?.message || t('errUnknown');
}

export async function call(name, payload) {
  if (name === 'gameModes') {
    if (modesCache.data && Date.now() - modesCache.at < MODE_TTL_MS) {
      return modesCache.data;
    }
    if (modesInFlight && modesInFlight.epoch === modesEpoch) {
      return modesInFlight.promise;
    }
  }
  const requestEpoch = modesEpoch;
  const run = async () => {
    const reply = await window.fgm.call(name, payload);
    if (!reply.ok) {
      const error = new Error(formatErrorMessage({
        command: name,
        payload,
        error: reply.error,
        t,
        prettyPath,
      }));
      error.code = reply.error?.code;
      error.context = reply.error?.context || null;
      error.command = name;
      throw error;
    }
    if (name === 'gameModes' && requestEpoch === modesEpoch) {
      modesCache = { at: Date.now(), data: reply.data };
    }
    if (
      MODE_MUTATIONS.test(name)
      || (name === 'assets.reconcile'
        && (reply.data?.cleared?.length || reply.data?.upgraded?.length || reply.data?.failed?.length))
    ) {
      invalidateModes();
    }
    if (DLSS5_MODEL_MUTATIONS.test(name)) {
      state.dlss5Version = (state.dlss5Version || 0) + 1;
    }
    if (REMOVED_COUNT_MUTATIONS.test(name)) {
      removedCountCache = null;
    }
    return reply.data;
  };
  if (name === 'gameModes') {
    const promise = run().finally(() => {
      if (modesInFlight?.epoch === requestEpoch) modesInFlight = null;
    });
    modesInFlight = { epoch: requestEpoch, promise };
    return promise;
  }
  return run();
}

let toastTimer = null;
let toastHideTimer = null;
export function toast(message, kind = '') {
  const node = $('#toast');
  clearTimeout(toastTimer);
  clearTimeout(toastHideTimer);
  const alreadyOpen = node.classList.contains('open')
    && !node.classList.contains('closing')
    && !node.classList.contains('hidden');
  node.textContent = message;
  if (alreadyOpen) {
    node.className = `toast open ${kind}`.trim();
    const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
    if (!reduced) {
      node.animate?.(
        [{ transform: 'translateY(0) scale(0.972)' }, { transform: 'translateY(0) scale(1)' }],
        { duration: 240, easing: 'cubic-bezier(0.23, 1, 0.32, 1)' },
      );
    }
  } else {
    node.className = `toast ${kind}`.trim();
    requestAnimationFrame(() => {
      node.classList.add('open');
    });
  }
  toastTimer = setTimeout(() => {
    node.classList.remove('open');
    node.classList.add('closing');
    toastHideTimer = setTimeout(() => {
      node.classList.remove('closing');
      node.classList.add('hidden');
    }, 160);
  }, 2600);
}

let progressTimer = null;
let progressBusy = false;

async function progressTick() {
  if (progressBusy || document.hidden || !progressTimer) return;
  progressBusy = true;
  const node = $('#global-progress');
  try {
    const reply = await call('operation.progress');
    if (!progressTimer) return;
    const progress = reply.progress || reply;
    if (progress.active === false) return;
    const total = Number(progress.total || 0);
    const done = Number(progress.done || 0);
    const fraction = total > 0 ? Math.min(1, done / total) : 0;
    $('.gp-percent', node).textContent = total > 0
      ? `${Math.round(fraction * 100)}%`
      : '…';
    $('.gp-subject', node).textContent = total > 0 ? `${done} / ${total}` : '';
    node.classList.toggle('indeterminate', total <= 0);
    $('.gp-track > i', node).style.transform = total > 0
      ? `scaleX(${Math.max(0.02, fraction)})`
      : '';
    if (progress.kind === 'libraryScan') {
      $('.gp-phase', node).textContent = t(`scanPhase_${progress.phase || 'loose'}`);
      $('.gp-subject', node).textContent = t('scanProgressDetail', {
        done,
        total,
        found: Number(progress.found || 0),
        remaining: Math.max(0, total - done),
      });
    }
  } catch {
    // Progress polling is best effort; failures are reported by the operation.
  } finally {
    progressBusy = false;
  }
}

document.addEventListener('visibilitychange', () => {
  if (!document.hidden && progressTimer) progressTick();
});

let progressDepth = 0;
let progressHideTimer = null;

export function showProgress(title, cancellable = true) {
  progressDepth += 1;
  clearTimeout(progressHideTimer);
  progressHideTimer = null;
  const node = $('#global-progress');
  node.classList.remove('hidden', 'closing');
  node.classList.add('indeterminate');
  $('.gp-phase', node).textContent = title;
  $('.gp-subject', node).textContent = '';
  $('.gp-percent', node).textContent = '…';
  $('.gp-track > i', node).style.transform = '';
  const cancelBtn = $('.gp-cancel', node);
  if (cancelBtn) {
    cancelBtn.textContent = t('cancel');
    cancelBtn.disabled = false;
    cancelBtn.classList.toggle('hidden', !cancellable);
  }
  requestAnimationFrame(() => {
    if (progressDepth > 0) node.classList.add('open');
  });
  if (!progressTimer) {
    progressTimer = setInterval(progressTick, 500);
  }
}

export function hideProgress() {
  progressDepth = Math.max(0, progressDepth - 1);
  if (progressDepth > 0) return;
  clearInterval(progressTimer);
  progressTimer = null;
  const node = $('#global-progress');
  node.classList.remove('open');
  const reduced = window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;
  if (reduced) {
    node.classList.remove('closing', 'indeterminate');
    node.classList.add('hidden');
    return;
  }
  node.classList.add('closing');
  clearTimeout(progressHideTimer);
  progressHideTimer = setTimeout(() => {
    progressHideTimer = null;
    if (progressDepth > 0) return;
    node.classList.remove('closing', 'indeterminate');
    node.classList.add('hidden');
  }, 160);
}

let libraryScanBusy = false;

export function isLibraryScanning() {
  return libraryScanBusy;
}

export function scanButtonContent(scanning = libraryScanBusy) {
  return scanning
    ? `<span class="btn-spinner" aria-hidden="true"></span><span>${esc(t('scanningGames'))}</span>`
    : esc(t('scanGames'));
}

function setScanButtonsLoading(loading) {
  for (const button of $$('[data-action="scan"]')) {
    button.classList.toggle('loading', loading);
    button.classList.toggle('btn-loading', loading);
    button.disabled = loading;
    button.setAttribute('aria-busy', String(loading));
    button.innerHTML = scanButtonContent(loading);
  }
}

export async function runLibraryScan({ silent = false, onRefresh } = {}) {
  if (libraryScanBusy) return false;
  libraryScanBusy = true;
  setScanButtonsLoading(true);
  showProgress(t('scanPhase_steam'), false);
  $('.gp-subject').textContent = t('scanProgressDetail', {
    done: 0,
    total: 7,
    found: 0,
    remaining: 7,
  });
  $('.gp-percent').textContent = '0%';
  $('.gp-track > i').style.transform = 'scaleX(0.02)';
  try {
    let reply;
    try {
      reply = await call('library.scan');
    } catch (error) {
      toast(t('scanFailed', { reason: errorDetail(error) }), 'error');
      return false;
    }
    const games = Array.isArray(reply?.games)
      ? reply.games
      : ((await call('library.list')).games || []);
    state.games = games;
    markModesDirty();
    $('.gp-phase').textContent = t('scanPhase_finalizing');
    $('.gp-subject').textContent = t('scanProgressDetail', {
      done: 7,
      total: 7,
      found: games.length,
      remaining: 0,
    });
    $('.gp-percent').textContent = '100%';
    $('.gp-track > i').style.transform = 'scaleX(1)';
    try {
      await onRefresh?.(reply);
    } catch (error) {
      toast(t('scanRefreshFailed', { reason: errorDetail(error) }), 'error');
      return false;
    }
    if (!silent) toast(t('scanComplete'));
    return true;
  } finally {
    libraryScanBusy = false;
    setScanButtonsLoading(false);
    hideProgress();
  }
}
