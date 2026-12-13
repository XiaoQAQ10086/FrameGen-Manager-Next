import { t } from './l10n.js';
import { openModal } from './modal.js';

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
  settings: {},
  covers: {},
  section: 'framegen',
  busy: false,
};

export const $ = (selector, root = document) => root.querySelector(selector);
export const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

const stroke = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"';
export const folderIcon = `<svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" focusable="false" ${stroke}><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>`;
export const trashIcon = `<svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" focusable="false" ${stroke}><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><path d="M10 11v6"/><path d="M14 11v6"/></svg>`;
export const githubIcon = `<svg class="github-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" focusable="false" fill="currentColor"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>`;

export const esc = (value) =>
  String(value ?? '').replace(/[&<>"']/g, (ch) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[ch]));

/** Shrinks text (never wraps) until it fits its pill, down to `min` px. */
export function fitText(root, selector, min = 9) {
  for (const element of $$(selector, root)) {
    element.style.fontSize = '';
    const client = element.clientWidth;
    const scroll = element.scrollWidth;
    if (!client || scroll <= client + 0.5) continue;
    let size = parseFloat(getComputedStyle(element).fontSize) || 13;
    size = Math.max(min, Math.floor((size * (client / scroll)) * 2) / 2);
    element.style.fontSize = `${size}px`;
    if (size > min && element.scrollWidth > client + 0.5) {
      element.style.fontSize = `${Math.max(min, size - 0.5)}px`;
    }
  }
}

export const prettyPath = (value) => {
  let text = String(value ?? '').replace(/\//g, '\\');
  if (text.startsWith('\\\\')) {
    text = `\\\\${text.slice(2).replace(/\\{2,}/g, '\\')}`;
  } else {
    text = text.replace(/\\{2,}/g, '\\');
  }
  if (text.length > 3 && text.endsWith('\\')) {
    text = text.replace(/\\+$/, '');
  }
  return text.length > 1 && text[1] === ':' ? text[0].toUpperCase() + text.slice(1) : text;
};

export const apiLabel = (value) => {
  const text = String(value ?? 'unknown');
  return text.toLowerCase() === 'unknown' ? t('smUnknown') : text.toUpperCase();
};

export const sourceLabel = (source) => {
  const key = String(source || '').toLowerCase();
  return ({
    steam: t('sourceSteam'),
    epic: t('sourceEpic'),
    xbox: t('sourceXbox'),
    manual: t('sourceManual'),
    loose: t('sourceLoose'),
    wegame: t('sourceWeGame'),
  }[key] || source || t('smUnknown'));
};

export const stateLabel = (state) => ({
  installed: t('frameGenStateInstalled'),
  outdated: t('frameGenStateOutdated'),
  partial: t('frameGenStatePartial'),
  conflict: t('frameGenStateConflict'),
  installedWithoutManifest: t('frameGenStateNoManifest'),
  notDeployed: t('frameGenStateNotDeployed'),
}[state] || t('frameGenStateNotDeployed'));

export const hagsLabel = (hags) => ({
  on: t('gpuHagsOn'), off: t('gpuHagsOff'), pending: t('gpuHagsPending'),
  unsupported: t('gpuHagsUnsupported'), unknown: t('gpuHagsUnknown'),
}[hags] || t('gpuHagsUnknown'));

export const hagsClass = (hags) =>
  (hags === 'on' ? 'ok' : (hags === 'off' || hags === 'pending' ? 'warn' : 'dim'));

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

export const proxyOwnerLabel = (owner) => ({
  framegen: t('proxyOwnerFramegen'),
  dlss5: t('proxyOwnerDlss5'),
  anr: t('proxyOwnerAnr'),
  smoothMotion: t('proxyOwnerSmoothMotion'),
  reframework: t('proxyOwnerReframework'),
  other: t('proxyOwnerOther'),
}[owner] || owner || t('smUnknown'));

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
const MODE_MUTATIONS = /^(deploy|restore|sm\.(enable|disable|restore)|dlss5\.(install|uninstall|restore)|anr\.(deploy|restore)|library\.(scan|addManual|remove|restoreRemoved|forget|setGraphicsApi)|gpuSpoof\.(apply|restore)|assets\.upgrade)$/;
let modesCache = { at: 0, data: null };

export function invalidateModes() {
  modesCache = { at: 0, data: null };
  state.modesDirty = true;
  try {
    localStorage.removeItem('fgm-modes-cache');
  } catch {}
}

export async function syncRemovedCount(root) {
  try {
    const reply = await call('library.removed');
    const button = root?.querySelector?.('[data-action="removed"]');
    if (button) {
      const count = (reply.games || []).length;
      button.textContent = t('removedCount', { count });
      button.classList.toggle('hidden', count === 0);
    }
  } catch {
    // The library may still be loading; keep the plain label.
  }
}

export function errorDetail(error) {
  return error?.command ? `${error.command} · ${error.message}` : (error?.message || '');
}

export async function call(name, payload) {
  if (name === 'gameModes' && modesCache.data && Date.now() - modesCache.at < MODE_TTL_MS) {
    return modesCache.data;
  }
  const reply = await window.fgm.call(name, payload);
  if (!reply.ok) {
    const error = new Error(reply.error?.message || reply.error?.code || '调用失败');
    error.code = reply.error?.code;
    error.context = reply.error?.context || null;
    error.command = name;
    const contextValue = (key) => {
      if (!Array.isArray(error.context)) return '';
      const entry = error.context.find((item) => (Array.isArray(item) ? item[0] === key : item?.key === key));
      return String(Array.isArray(entry) ? (entry[1] || '') : (entry?.value || ''));
    };
    const isSpoof = name.startsWith('gpuSpoof.');
    if (error.code === 'ElevationCancelled') {
      error.message = t(isSpoof ? 'spoofElevationCancelled' : 'elevationCancelled');
    } else if (error.code === 'ElevationFailed') {
      error.message = t(isSpoof ? 'spoofElevationFailed' : 'elevationFailed');
    } else if (error.code === 'GameRunning') {
      error.message = t('errGameRunning');
    } else if (error.code === 'FileLocked') {
      const lockedPath = contextValue('path');
      error.message = lockedPath ? `${t('errFileLocked')} (${prettyPath(lockedPath)})` : t('errFileLocked');
    } else if (error.code === 'ManifestMissing') {
      error.message = t('errManifestMissing');
    } else if (error.code === 'InvalidArgument') {
      const invalidProxy = contextValue('proxy');
      const invalidApi = contextValue('api');
      error.message = invalidProxy && invalidApi
        ? t('errInvalidProxyForApi', { proxy: invalidProxy, api: invalidApi.toUpperCase() })
        : t('errInvalidArgument');
    } else if (error.code === 'Conflict') {
      const legacyFiles = contextValue('files');
      const conflictModule = contextValue('module');
      if (legacyFiles) {
        error.message = t('dlss5LegacyHint', { files: legacyFiles });
      } else if (conflictModule) {
        error.message = t('errProxyConflict', { target: conflictModule });
      }
    } else if (error.code === 'AccessDenied') {
      const errorPath = contextValue('path');
      const targetPath = String(errorPath || payload?.targetDir || '');
      if (isSpoof) {
        error.message = t('gpuSpoofAccessDeniedHint');
      } else if (/[\\/](XboxGames|WindowsApps)([\\/]|$)/i.test(targetPath)) {
        error.message = t('xboxAccessDeniedHint');
      } else if (targetPath) {
        error.message = t('errAccessDeniedPath', { path: prettyPath(targetPath) });
      }
    }
    throw error;
  }
  if (name === 'gameModes') modesCache = { at: Date.now(), data: reply.data };
  if (
    MODE_MUTATIONS.test(name)
    || (name === 'assets.reconcile'
      && (reply.data?.cleared?.length || reply.data?.upgraded?.length || reply.data?.failed?.length))
  ) {
    invalidateModes();
  }
  return reply.data;
}

let toastTimer = null;
export function toast(message, kind = '') {
  const node = $('#toast');
  node.textContent = message;
  node.className = `toast ${kind}`.trim();
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => node.classList.add('hidden'), 2600);
}

let progressTimer = null;
let progressBusy = false;

async function progressTick() {
  if (progressBusy || document.hidden) return;
  progressBusy = true;
  const node = $('#global-progress');
  try {
    const reply = await call('operation.progress');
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
    $('.gp-track > i', node).style.width = total > 0
      ? `${Math.max(2, fraction * 100)}%`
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

export function showProgress(title, cancellable = true) {
  const node = $('#global-progress');
  node.classList.remove('hidden');
  node.classList.add('indeterminate');
  $('.gp-phase', node).textContent = title;
  $('.gp-subject', node).textContent = '';
  $('.gp-percent', node).textContent = '…';
  $('.gp-track > i', node).style.width = '';
  const cancelBtn = $('.gp-cancel', node);
  if (cancelBtn) {
    cancelBtn.textContent = t('cancel');
    cancelBtn.disabled = false;
    cancelBtn.classList.toggle('hidden', !cancellable);
  }
  clearInterval(progressTimer);
  progressTimer = setInterval(progressTick, 500);
}

export function hideProgress() {
  clearInterval(progressTimer);
  progressTimer = null;
  const node = $('#global-progress');
  node.classList.remove('indeterminate');
  node.classList.add('hidden');
}
