import { $, call, esc, hideProgress, showProgress, toast } from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';
import { checkAssetUpdates } from './assets.js';
import { showUpdateDialog } from './update.js';
import {
  formatPackBytes,
  packUpdateSignature,
  summarizePackCheck,
} from './pack-updates-state.js';

let currentReport = null;
let shownSignature = '';
let installing = false;

export function getLastPackCheckReport() {
  return currentReport;
}

export function setLastPackCheckReport(report, onApplied) {
  currentReport = report || null;
  if (report) {
    renderBanner(report, onApplied);
  } else {
    hideBanner();
  }
}

const FAMILY_LABELS = {
  'framegen.sm86': 'assetFamilyFramegen',
  'smooth-motion.fluxmotion': 'assetFamilySmoothMotion',
  'smooth-motion.rtx30': 'assetFamilySmoothMotion',
  'smooth-motion.rtx20': 'assetFamilySmoothMotion',
  'dlss5.reshade-gitc': 'assetFamilyDlss5',
  reframework: 'assetFamilyReframework',
};

function packLabel(entry) {
  const key = FAMILY_LABELS[String(entry?.id || '').toLowerCase()];
  return key ? t(key) : (entry?.displayName || entry?.id || '');
}

function hideBanner() {
  const bar = $('#pack-update-bar');
  if (!bar) return;
  bar.classList.add('hidden');
  bar.classList.remove('warn');
  bar.innerHTML = '';
}

async function triggerAppUpgradeCheck() {
  try {
    const info = await call('update.check', { force: true });
    if (info.available) {
      showUpdateDialog(info);
    } else {
      toast(t('updateUpToDate'));
    }
  } catch (error) {
    toast(error.message, 'error');
  }
}

async function installPack(pack, onApplied) {
  if (installing) return;
  installing = true;
  showProgress(t('packUpdateDownloading', { name: packLabel(pack) }));
  try {
    const result = await call('packs.install', { packId: pack.id });
    toast(
      t('packUpdateInstalled', {
        name: packLabel(pack),
        version: result.version,
        download: formatPackBytes(result.downloadedBytes),
        reused: formatPackBytes(result.reusedBytes),
      }),
    );
    if (currentReport) {
      currentReport = {
        ...currentReport,
        updates: (currentReport.updates || []).filter((item) => item.id !== pack.id),
      };
      renderBanner(currentReport, onApplied);
    }
    await checkAssetUpdates();
    if (onApplied) await onApplied();
  } catch (error) {
    toast(error.message, 'error');
  } finally {
    installing = false;
    hideProgress();
  }
}

export function renderBanner(report, onApplied) {
  const bar = $('#pack-update-bar');
  if (!bar) return;
  const summary = summarizePackCheck(report);
  if (summary.mode === 'none') {
    hideBanner();
    return;
  }
  bar.classList.remove('hidden');
  bar.classList.toggle('warn', summary.mode === 'appUpgradeRequired');
  const primary = summary.primary;
  const copy = summary.mode === 'compatible'
    ? t('packUpdateBannerCompat', {
        name: packLabel(primary),
        oldVersion: primary.currentVersion || '—',
        newVersion: primary.newVersion,
        size: formatPackBytes(primary.downloadBytes),
      })
    : t('packUpdateBannerAppReq', {
        name: packLabel(primary),
        newVersion: primary.newVersion,
        minAppVersion: primary.minAppVersion,
      });
  const primaryBtn = summary.mode === 'compatible'
    ? `<button class="btn small success" data-pack-bar="install" type="button">${esc(t('packUpdateActionNow'))}</button>`
    : `<button class="btn small" data-pack-bar="upgrade-app" type="button">${esc(t('packUpdateActionUpgradeApp'))}</button>`;
  bar.innerHTML = `
    <span class="pack-update-bar-copy" title="${esc(copy)}">${esc(copy)}</span>
    <span class="pack-update-bar-actions">
      ${primaryBtn}
      <button class="btn small" data-pack-bar="details" type="button">${esc(t('packUpdateActionDetails'))}</button>
      <button class="icon-btn" data-pack-bar="close" type="button" aria-label="${esc(t('close'))}">✕</button>
    </span>`;
  $('[data-pack-bar="install"]', bar)?.addEventListener('click', () => installPack(primary, onApplied));
  $('[data-pack-bar="upgrade-app"]', bar)?.addEventListener('click', () => triggerAppUpgradeCheck());
  $('[data-pack-bar="details"]', bar)?.addEventListener('click', () => showPackUpdateModal(report, onApplied));
  $('[data-pack-bar="close"]', bar)?.addEventListener('click', hideBanner);
}

export function showPackUpdateModal(report, onApplied) {
  const summary = summarizePackCheck(report);
  if (summary.mode === 'none') return false;
  const compatHtml = summary.updates.length
    ? `<p class="hint">${esc(t('packUpdateCompatHint'))}</p>
       <div class="asset-update-groups">
         ${summary.updates.map((u) => `
           <div class="asset-update-group">
             <span class="asset-update-copy">
               <b>${esc(packLabel(u))} · ${esc(u.currentVersion || '—')} → ${esc(u.newVersion)}</b>
               <span class="muted small">${esc(t('packUpdateDeltaSummary', { download: formatPackBytes(u.downloadBytes), reused: formatPackBytes(u.reusedBytes) }))}</span>
               ${u.notes ? `<span class="muted small">${esc(u.notes)}</span>` : ''}
             </span>
             <button class="btn small success" data-pack-install="${esc(u.id)}" type="button">${esc(t('packUpdateActionNow'))}</button>
           </div>`).join('')}
       </div>`
    : '';
  const blockedHtml = summary.requiresAppUpdate.length
    ? `<p class="hint danger">${esc(t('packUpdateAppReqTitle'))}：${esc(t('packUpdateAppReqHint'))}</p>
       <div class="asset-update-groups">
         ${summary.requiresAppUpdate.map((u) => `
           <div class="asset-update-group">
             <span class="asset-update-copy">
               <b>${esc(packLabel(u))} · ${esc(u.currentVersion || '—')} → ${esc(u.newVersion)}</b>
               <span class="badge warn">${esc(t('packUpdateMinAppBadge', { version: u.minAppVersion }))}</span>
               ${u.notes ? `<span class="muted small">${esc(u.notes)}</span>` : ''}
             </span>
           </div>`).join('')}
       </div>`
    : '';
  const { overlay, close } = openModal({
    html: `
      <section class="modal confirm-modal asset-update-modal" role="dialog" aria-modal="true">
        <header class="modal-head"><h2>${esc(t('packUpdateTitle'))}</h2></header>
        ${compatHtml}
        ${blockedHtml}
        <footer class="modal-foot">
          <span></span>
          <div class="foot-actions">
            ${summary.requiresAppUpdate.length ? `<button class="btn" data-pack-upgrade-app type="button">${esc(t('packUpdateActionUpgradeApp'))}</button>` : ''}
            <button class="btn" data-pack-close type="button">${esc(t('packUpdateLater'))}</button>
          </div>
        </footer>
      </section>`,
  });
  overlay.querySelector('[data-pack-close]').onclick = close;
  overlay.querySelector('[data-pack-upgrade-app]')?.addEventListener('click', () => {
    close();
    triggerAppUpgradeCheck();
  });
  overlay.querySelectorAll('[data-pack-install]').forEach((btn) => {
    btn.addEventListener('click', async () => {
      const target = summary.updates.find((item) => item.id === btn.dataset.packInstall);
      if (!target) return;
      close();
      await installPack(target, onApplied);
    });
  });
  return true;
}

export async function checkPackUpdatesNow({ onApplied } = {}) {
  const report = await call('packs.check', { force: true });
  const summary = summarizePackCheck(report);
  if (summary.mode === 'none') {
    hideBanner();
    return false;
  }
  currentReport = report;
  renderBanner(report, onApplied);
  showPackUpdateModal(report, onApplied);
  return true;
}

export async function autoCheckPackUpdates({ onApplied } = {}) {
  try {
    const report = await call('packs.check', { force: false });
    const summary = summarizePackCheck(report);
    if (summary.mode === 'none') return false;
    currentReport = report;
    renderBanner(report, onApplied);
    const sig = packUpdateSignature(report);
    if (sig && sig !== shownSignature) {
      const showWhenClear = (attempt = 0) => {
        if (document.querySelector('.overlay')) {
          if (attempt < 120) setTimeout(() => showWhenClear(attempt + 1), 1000);
          return;
        }
        shownSignature = sig;
        showPackUpdateModal(currentReport, onApplied);
      };
      showWhenClear();
    }
    return true;
  } catch {
    return false;
  }
}
