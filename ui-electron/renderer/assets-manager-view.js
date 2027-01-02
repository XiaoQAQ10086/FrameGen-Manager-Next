import { esc, folderIcon } from './core.js';
import { t } from './l10n.js';
import {
  formatAssetSize,
  isAnrUpdateAvailable,
  mergePackUpdateInfo,
  summarizeAssetOverview,
} from './assets-manager-state.js';

const PACK_TITLE_KEYS = {
  'framegen.sm86': 'assetFamilyFramegen',
  'smooth-motion.rtx30': 'assetFamilySmoothMotionRtx30',
  'smooth-motion.rtx20': 'assetFamilySmoothMotionRtx20',
  'frayxel.optiscaler': 'assetFamilyFrayxel',
  reframework: 'assetFamilyReframework',
  'dlss5.reshade-gitc': 'assetFamilyDlss5',
  'dlss5.reshade': 'assetFamilyDlss5Reshade',
  'dlss5.gitc': 'assetFamilyDlss5Gitc',
};

const DLSS5_PACK_IDS = new Set(['dlss5.reshade', 'dlss5.gitc', 'dlss5.reshade-gitc']);

export function packTitle(pack) {
  const key = PACK_TITLE_KEYS[String(pack?.id || '').toLowerCase()];
  return key ? t(key) : (pack?.displayName || pack?.id || '');
}

function sourceBadge(pack) {
  if (pack.source === 'downloaded') return ['mode', t('assetsSourceDownloaded')];
  if (pack.source === 'bundled') return ['ok', t('assetsSourceBundled')];
  return ['danger', t('assetsSourceMissing')];
}

function packStatusBadge(pack, checked) {
  if (pack.update) return ['warn', t('assetsBadgeUpdate', { version: pack.update.newVersion })];
  if (pack.requiresAppUpdate) {
    return ['danger', t('assetsBadgeAppReq', { version: pack.requiresAppUpdate.minAppVersion })];
  }
  if (!pack.supportsOnlineUpdate) return ['dim', t('assetsBadgeBundledOnly')];
  if (checked) return ['ok', t('assetsBadgeLatest')];
  return null;
}

export function renderFilesDrawer(cardKey, files, expanded) {
  if (!expanded.has(cardKey)) return '';
  if (!files?.length) {
    return `<div class="asset-files-drawer"><div class="asset-files-empty">${esc(t('assetsNoFiles'))}</div></div>`;
  }
  return `
    <div class="asset-files-drawer">
      <div class="asset-files-list">
        ${files.map((file) => `
          <div class="asset-file-row">
            <span class="asset-file-name" title="${esc(file.relativePath)}">${esc(file.relativePath)}</span>
            <span class="asset-file-role">${esc(file.role || 'file')}</span>
            <span class="asset-file-size">${esc(formatAssetSize(file.size))}</span>
            <span class="asset-file-state ${file.exists ? 'ok' : 'danger'}">${esc(file.exists ? t('assetsFilePresent') : t('assetsFileMissing'))}</span>
          </div>`).join('')}
      </div>
    </div>`;
}

export function filesForCardKey(inventory, cardKey) {
  if (!inventory) return [];
  if (cardKey === 'pack:reframework-stable') {
    return inventory.reframeworkStable?.files || [];
  }
  if (cardKey.startsWith('pack:')) {
    const id = cardKey.slice(5);
    const pack = (inventory.packs || []).find((item) => item.id === id);
    return pack?.files || [];
  }
  if (cardKey === 'extra:anr') {
    return inventory.anr?.files || [];
  }
  if (cardKey === 'extra:dlss5-models') {
    return (inventory.dlss5Models?.models || []).map((item) => ({
      relativePath: item.name,
      role: item.active ? t('assetsModelActiveTag') : 'DLL',
      size: item.size,
      exists: item.exists,
    }));
  }
  return [];
}

function renderReframeworkChannelControls(ctx) {
  const isStable = ctx.reframeworkChannel === 'stable';
  const hint = isStable
    ? `<p class="hint assets-ref-hint">${esc(t('assetsRefStableHint'))}</p>`
    : '';
  return `
    <div class="asset-channel-switch" role="group">
      <span class="seg-indicator" aria-hidden="true"></span>
      <button class="asset-channel-btn ${!isStable ? 'active' : ''}" data-action="set-ref-channel" data-channel="nightly" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('assetsRefChannelNightly'))}</button>
      <button class="asset-channel-btn ${isStable ? 'active' : ''}" data-action="set-ref-channel" data-channel="stable" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('assetsRefChannelStable'))}</button>
    </div>
    ${hint}`;
}

function packCardMarkup(pack, ctx) {
  const isRef = String(pack.id || '').toLowerCase() === 'reframework';
  const refStableMode = isRef && ctx.reframeworkChannel === 'stable';
  const stable = ctx.reframeworkStable || {};
  const cardKey = refStableMode ? 'pack:reframework-stable' : `pack:${pack.id}`;
  const isOpen = ctx.expanded.has(cardKey);
  const [srcTone, srcLabel] = refStableMode
    ? (stable.fileCount ? ['mode', t('assetsSourceOnline')] : ['dim', t('assetsBadgeNotDownloaded')])
    : sourceBadge(pack);
  const status = packStatusBadge(pack, ctx.checked);
  const showBaseline = !refStableMode && pack.source === 'downloaded' && pack.bundledVersion;
  const shownVersion = refStableMode ? (stable.tag || '—') : (pack.activeVersion || '—');
  const shownCount = refStableMode ? (stable.fileCount || 0) : pack.fileCount;
  const shownBytes = refStableMode ? (stable.totalBytes || 0) : pack.totalBytes;
  const shownFiles = refStableMode ? (stable.files || []) : pack.files;
  const shownDir = refStableMode ? (stable.directory || '') : (pack.directory || '');
  const updateBanner = pack.update
    ? `<div class="asset-update-strip">
         <b>${esc(t('assetsDeltaInfo', {
           version: pack.update.newVersion,
           download: formatAssetSize(pack.update.downloadBytes),
           reused: formatAssetSize(pack.update.reusedBytes),
         }))}</b>
         ${pack.update.notes ? `<span class="muted small">${esc(pack.update.notes)}</span>` : ''}
       </div>`
    : (pack.requiresAppUpdate
      ? `<div class="asset-update-strip warn">
           <b>${esc(t('packUpdateBannerAppReq', {
             name: packTitle(pack),
             newVersion: pack.requiresAppUpdate.newVersion,
             minAppVersion: pack.requiresAppUpdate.minAppVersion,
           }))}</b>
         </div>`
      : '');
  return `
    <article class="panel asset-card">
      <div class="asset-card-head">
        <div class="asset-card-title">
          <span class="asset-name">${esc(packTitle(pack))}</span>
          <code class="asset-id">${esc(pack.id)}</code>
        </div>
        <div class="asset-badges">
          <span class="badge ${srcTone}">${esc(srcLabel)}</span>
          ${status ? `<span class="badge ${status[0]}">${esc(status[1])}</span>` : ''}
        </div>
      </div>
      ${isRef ? renderReframeworkChannelControls(ctx) : ''}
      <div class="asset-meta">
        <span>${esc(t('assetsVersionLabel'))}：<b>${esc(shownVersion)}</b></span>
        ${showBaseline ? `<span class="muted">${esc(t('assetsBundledBaseline', { version: pack.bundledVersion }))}</span>` : ''}
        <span class="muted">${esc(t('assetsFileSummary', { count: shownCount, size: formatAssetSize(shownBytes) }))}</span>
      </div>
      ${updateBanner}
      <div class="asset-actions">
        ${pack.update ? `<button class="btn small success" data-action="install-pack" data-pack="${esc(pack.id)}" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('assetsUpdateNow'))}</button>` : ''}
        ${refStableMode && !pack.update ? `<button class="btn small primary" data-action="install-pack" data-pack="${esc(pack.id)}" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('assetsRefStableDownload'))}</button>` : ''}
        ${pack.requiresAppUpdate ? `<button class="btn small" data-action="upgrade-app" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('packUpdateActionUpgradeApp'))}</button>` : ''}
        <button class="btn small" data-action="toggle-files" data-key="${esc(cardKey)}" type="button">${esc(isOpen ? t('assetsHideFiles', { count: shownCount }) : t('assetsViewFiles', { count: shownCount }))}</button>
        ${!refStableMode && pack.canRevert ? `<button class="btn small danger" data-action="revert-pack" data-pack="${esc(pack.id)}" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('assetsRevertBundled'))}</button>` : ''}
        <span class="spacer"></span>
        ${shownDir ? `<button class="btn small icon-only" data-action="open-dir" data-path="${esc(shownDir)}" type="button" title="${esc(t('assetsOpenDir'))}" aria-label="${esc(t('assetsOpenDir'))}" ${refStableMode && !shownCount ? 'disabled' : ''}>${folderIcon}</button>` : ''}
      </div>
      <div class="asset-files-slot" data-files-slot="${esc(cardKey)}">${renderFilesDrawer(cardKey, shownFiles, ctx.expanded)}</div>
    </article>`;
}

function anrCardMarkup(anr, ctx) {
  const cardKey = 'extra:anr';
  const isOpen = ctx.expanded.has(cardKey);
  const needsUpdate = Boolean(ctx.anrOnline?.version && isAnrUpdateAvailable(anr.version, ctx.anrOnline.version));
  const kindSuffix = anr.kind === 'addon' ? t('anrPackageAddon') : (anr.kind === 'full' ? t('anrPackageFull') : '');
  const statusBadge = anr.installed
    ? (needsUpdate
      ? ['warn', t('assetsBadgeUpdate', { version: ctx.anrOnline.version })]
      : (ctx.anrOnline?.version ? ['ok', t('assetsAnrUpToDate')] : ['ok', t('assetsSourceOnline')]))
    : ['dim', t('assetsBadgeNotDownloaded')];
  const onlineBanner = ctx.anrOnline?.version && needsUpdate
    ? `<div class="asset-update-strip">
         <b>${esc(ctx.anrOnline.size
           ? t('assetsAnrOnlineReady', { version: ctx.anrOnline.version, size: formatAssetSize(ctx.anrOnline.size) })
           : t('assetsAnrOnlineTag', { version: ctx.anrOnline.version }))}</b>
       </div>`
    : '';
  return `
    <article class="panel asset-card">
      <div class="asset-card-head">
        <div class="asset-card-title">
          <span class="asset-name">${esc(t('assetFamilyAnr'))}</span>
          <code class="asset-id">anr-fg</code>
        </div>
        <div class="asset-badges">
          <span class="badge ${statusBadge[0]}">${esc(statusBadge[1])}</span>
        </div>
      </div>
      <div class="asset-meta">
        <span>${esc(t('assetsVersionLabel'))}：<b>${esc(anr.installed ? `${anr.version || '—'}${kindSuffix}` : '—')}</b></span>
        <span class="muted">${esc(t('assetsFileSummary', { count: anr.fileCount, size: formatAssetSize(anr.totalBytes) }))}</span>
      </div>
      ${onlineBanner}
      <div class="asset-actions">
        <button class="btn small ${needsUpdate || !anr.installed ? 'primary' : ''}" data-action="anr-download" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('assetsAnrDownloadNow'))}</button>
        <button class="btn small" data-action="anr-import" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('anrImportZip'))}</button>
        <button class="btn small" data-action="toggle-files" data-key="${esc(cardKey)}" type="button">${esc(isOpen ? t('assetsHideFiles', { count: anr.fileCount }) : t('assetsViewFiles', { count: anr.fileCount }))}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="open-dir" data-path="${esc(anr.directory)}" type="button" title="${esc(t('assetsOpenDir'))}" aria-label="${esc(t('assetsOpenDir'))}" ${anr.installed ? '' : 'disabled'}>${folderIcon}</button>
      </div>
      <div class="asset-files-slot" data-files-slot="${esc(cardKey)}">${renderFilesDrawer(cardKey, anr.files, ctx.expanded)}</div>
    </article>`;
}

function dlss5ModelsCardMarkup(models, ctx) {
  const cardKey = 'extra:dlss5-models';
  const isOpen = ctx.expanded.has(cardKey);
  const items = models.models || [];
  const active = items.find((item) => item.active) || items[0] || null;
  const files = items.map((item) => ({
    relativePath: item.name,
    role: item.active ? t('assetsModelActiveTag') : 'DLL',
    size: item.size,
    exists: item.exists,
  }));
  return `
    <article class="panel asset-card">
      <div class="asset-card-head">
        <div class="asset-card-title">
          <span class="asset-name">${esc(t('dlss5ModelTitle'))}</span>
          <code class="asset-id">models/dlss5</code>
        </div>
        <div class="asset-badges">
          <span class="badge ${items.length ? 'ok' : 'dim'}">${esc(items.length ? t('assetsSourceImported') : t('assetsBadgeNotImported'))}</span>
        </div>
      </div>
      <div class="asset-meta">
        <span>${esc(t('assetsVersionLabel'))}：<b>${esc(active ? active.name : '—')}</b></span>
        <span class="muted">${esc(t('assetsFileSummary', { count: models.fileCount, size: formatAssetSize(models.totalBytes) }))}</span>
      </div>
      ${items.length
        ? `<div class="asset-model-select-row">
             <div class="select-wrap">
               <select data-role="asset-model-select">
                 ${items.map((item) => `<option value="${esc(item.id)}"${item.active ? ' selected' : ''}>${esc(item.name)} (${esc(formatAssetSize(item.size))})</option>`).join('')}
               </select>
             </div>
           </div>`
        : `<p class="hint">${esc(t('assetsModelEmpty'))}</p>`}
      <div class="asset-actions">
        <button class="btn small primary" data-action="model-import" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('dlss5ModelImport'))}</button>
        ${items.length ? `<button class="btn small danger" data-action="model-delete" type="button" ${ctx.busy ? 'disabled' : ''}>${esc(t('dlss5ModelDelete'))}</button>` : ''}
        <button class="btn small" data-action="toggle-files" data-key="${esc(cardKey)}" type="button">${esc(isOpen ? t('assetsHideFiles', { count: models.fileCount }) : t('assetsViewFiles', { count: models.fileCount }))}</button>
        <span class="spacer"></span>
        <button class="btn small icon-only" data-action="open-dir" data-path="${esc(models.directory)}" type="button" title="${esc(t('assetsOpenDir'))}" aria-label="${esc(t('assetsOpenDir'))}" ${items.length ? '' : 'disabled'}>${folderIcon}</button>
      </div>
      <div class="asset-files-slot" data-files-slot="${esc(cardKey)}">${renderFilesDrawer(cardKey, files, ctx.expanded)}</div>
    </article>`;
}

export function renderAssetsPageMarkup({ inventory, packReport, anrOnline, hasChecked, busy, checking, expanded }) {
  const packs = mergePackUpdateInfo(inventory.packs, packReport);
  const summary = summarizeAssetOverview(inventory, packReport, anrOnline);
  const baseSub = t('assetsPageSubtitle', {
    groups: summary.groupCount,
    files: summary.totalFiles,
    size: formatAssetSize(summary.totalBytes),
  });
  const extraSub = summary.updatesReady > 0
    ? ` · ${t('assetsSummaryUpdatesReady', { count: summary.updatesReady })}`
    : (hasChecked ? ` · ${t('assetsSummaryAllLatest')}` : '');
  const ctx = {
    checked: Boolean(hasChecked || packReport),
    anrOnline,
    busy,
    expanded,
    reframeworkChannel: inventory.reframeworkChannel || 'nightly',
    reframeworkStable: inventory.reframeworkStable || null,
  };
  const corePacks = packs.filter((pack) => !DLSS5_PACK_IDS.has(String(pack.id || '').toLowerCase()));
  const dlss5Packs = packs.filter((pack) => DLSS5_PACK_IDS.has(String(pack.id || '').toLowerCase()));
  return `
    <section class="page assets-page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${esc(t('navAssets'))}</h1>
          <div class="sub">${esc(`${baseSub}${extraSub}`)}</div>
        </div>
        <div class="lh-actions">
          ${summary.updatesReady > 0
            ? `<button class="btn success" data-action="update-all" type="button" ${busy ? 'disabled' : ''}>${esc(t('assetsUpdateAll', { count: summary.updatesReady }))}</button>`
            : ''}
          <button class="btn primary ${checking ? 'btn-loading' : ''}" data-action="check-all" type="button" ${busy ? 'disabled' : ''}>
            ${checking ? `<span class="btn-spinner" aria-hidden="true"></span><span>${esc(t('assetsCheckingAll'))}</span>` : esc(t('assetsCheckAll'))}
          </button>
        </div>
      </header>
      <div class="assets-scroll">
        <section class="assets-section">
          <div class="ctitle">${esc(t('assetsSectionBuiltin'))}</div>
          <div class="assets-grid">${corePacks.map((pack) => packCardMarkup(pack, ctx)).join('')}</div>
        </section>
        <section class="assets-section">
          <div class="ctitle">${esc(t('assetsSectionDlss5'))}</div>
          <div class="assets-grid">
            ${dlss5Packs.map((pack) => packCardMarkup(pack, ctx)).join('')}
            ${dlss5ModelsCardMarkup(inventory.dlss5Models, ctx)}
          </div>
        </section>
        <section class="assets-section">
          <div class="ctitle">${esc(t('assetsSectionExtra'))}</div>
          <div class="assets-grid">
            ${anrCardMarkup(inventory.anr, ctx)}
          </div>
        </section>
      </div>
    </section>`;
}
