import { call, confirmAction, hideProgress, showProgress, state, syncSegmentedIndicator, toast } from './core.js';
import { t } from './l10n.js';
import { checkAssetUpdates } from './assets.js';
import { getLastPackCheckReport, setLastPackCheckReport } from './pack-updates.js';
import { showUpdateDialog } from './update.js';
import {
  formatAssetSize,
  isAnrUpdateAvailable,
  mergePackUpdateInfo,
  summarizeAssetOverview,
} from './assets-manager-state.js';
import { filesForCardKey, packTitle, renderAssetsPageMarkup, renderFilesDrawer } from './assets-manager-view.js';

let inventory = null;
let anrOnline = null;
let hasChecked = false;
let busy = false;
let checking = false;
const expanded = new Set();

function paint(root) {
  if (!inventory || state.section !== 'assets') return;
  const scrollTop = root.querySelector('.assets-scroll')?.scrollTop || 0;
  root.innerHTML = renderAssetsPageMarkup({
    inventory,
    packReport: getLastPackCheckReport(),
    anrOnline,
    hasChecked,
    busy,
    checking,
    expanded,
  });
  const scrollBox = root.querySelector('.assets-scroll');
  if (scrollBox && scrollTop > 0) scrollBox.scrollTop = scrollTop;
  bind(root);
  requestAnimationFrame(() => syncSegmentedIndicator(root.querySelector('.asset-channel-switch'), { instant: true }));
}

function toggleFilesInPlace(root, button, cardKey) {
  if (!cardKey) return;
  const opening = !expanded.has(cardKey);
  if (opening) expanded.add(cardKey);
  else expanded.delete(cardKey);
  const files = filesForCardKey(inventory, cardKey);
  const card = button.closest('.asset-card');
  const slot = card?.querySelector('[data-files-slot]');
  if (slot) {
    slot.innerHTML = renderFilesDrawer(cardKey, files, expanded);
    button.textContent = opening
      ? t('assetsHideFiles', { count: files.length })
      : t('assetsViewFiles', { count: files.length });
    return;
  }
  paint(root);
}

async function reloadInventory(root) {
  inventory = await call('assets.inventory', {});
  if (state.section === 'assets') paint(root);
}

async function checkAllUpdates(root) {
  if (busy) return;
  busy = true;
  checking = true;
  paint(root);
  showProgress(t('assetsCheckingAll'));
  try {
    const [packResult, anrResult] = await Promise.allSettled([
      call('packs.check', { force: true }),
      call('anr.checkOnline', {}),
    ]);
    const cancelled = [packResult, anrResult].some(
      (res) => res.status === 'rejected' && res.reason?.code === 'OperationCancelled',
    );
    if (cancelled) {
      toast(t('assetsCheckCancelled'), 'info');
      return;
    }
    if (packResult.status === 'fulfilled') {
      setLastPackCheckReport(packResult.value, () => reloadInventory(root));
    }
    if (anrResult.status === 'fulfilled' && anrResult.value?.release) {
      anrOnline = anrResult.value.release;
    }
    if (packResult.status === 'rejected' && anrResult.status === 'rejected') {
      toast(
        t('assetsCheckFailed', { reason: packResult.reason?.message || anrResult.reason?.message || '' }),
        'error',
      );
      return;
    }
    hasChecked = true;
    await reloadInventory(root);
    const summary = summarizeAssetOverview(inventory, getLastPackCheckReport(), anrOnline);
    if (summary.updatesReady > 0) {
      toast(t('assetsCheckFinishedFound', { count: summary.updatesReady }));
    } else if (summary.appUpgradeCount > 0) {
      toast(t('assetsCheckFinishedAppReq'), 'warn');
    } else {
      toast(t('assetsCheckFinishedLatest'));
    }
  } finally {
    busy = false;
    checking = false;
    hideProgress();
    if (state.section === 'assets') paint(root);
  }
}

async function installSinglePack(root, packId) {
  if (busy) return;
  const pack = (inventory?.packs || []).find((item) => item.id === packId);
  busy = true;
  paint(root);
  showProgress(t('packUpdateDownloading', { name: packTitle(pack || { id: packId }) }));
  try {
    const result = await call('packs.install', { packId });
    toast(t('packUpdateInstalled', {
      name: packTitle(pack || { id: packId }),
      version: result.version,
      download: formatAssetSize(result.downloadedBytes),
      reused: formatAssetSize(result.reusedBytes),
    }));
    const prev = getLastPackCheckReport();
    if (prev) {
      setLastPackCheckReport({
        ...prev,
        updates: (prev.updates || []).filter((item) => item.id !== packId),
      }, () => reloadInventory(root));
    }
    state.modesDirty = true;
    await reloadInventory(root);
    await checkAssetUpdates();
  } catch (error) {
    toast(error?.code === 'OperationCancelled' ? t('errOperationCancelled') : error.message, error?.code === 'OperationCancelled' ? 'info' : 'error');
  } finally {
    busy = false;
    hideProgress();
    if (state.section === 'assets') paint(root);
  }
}

async function updateAllReady(root) {
  if (busy) return;
  const report = getLastPackCheckReport();
  const packs = mergePackUpdateInfo(inventory?.packs || [], report).filter((item) => item.update);
  const anrReady = Boolean(
    anrOnline?.version && inventory?.anr?.installed && isAnrUpdateAvailable(inventory.anr.version, anrOnline.version),
  );
  if (!packs.length && !anrReady) return;
  busy = true;
  paint(root);
  let completed = 0;
  try {
    for (const pack of packs) {
      showProgress(t('packUpdateDownloading', { name: packTitle(pack) }));
      await call('packs.install', { packId: pack.id });
      completed += 1;
      const prev = getLastPackCheckReport();
      if (prev) {
        setLastPackCheckReport({
          ...prev,
          updates: (prev.updates || []).filter((item) => item.id !== pack.id),
        }, () => reloadInventory(root));
      }
    }
    if (anrReady) {
      showProgress(t('anrDownloadOnline'));
      await call('anr.download', {});
      completed += 1;
    }
    state.modesDirty = true;
    await reloadInventory(root);
    if (completed > 0) toast(t('assetsUpdateAllDone', { count: completed }));
    await checkAssetUpdates();
  } catch (error) {
    toast(error?.code === 'OperationCancelled' ? t('errOperationCancelled') : error.message, error?.code === 'OperationCancelled' ? 'info' : 'error');
    await reloadInventory(root).catch(() => {});
  } finally {
    busy = false;
    hideProgress();
    if (state.section === 'assets') paint(root);
  }
}

async function revertPack(root, packId) {
  if (busy) return;
  const pack = (inventory?.packs || []).find((item) => item.id === packId);
  if (!pack?.canRevert) return;
  const ok = await confirmAction({
    title: t('assetsRevertTitle'),
    body: t('assetsRevertConfirm', { name: packTitle(pack), version: pack.bundledVersion || '—' }),
    confirmLabel: t('assetsRevertBundled'),
    cancelLabel: t('cancel'),
    danger: true,
  });
  if (!ok) return;
  busy = true;
  paint(root);
  try {
    const reply = await call('assets.revertPack', { packId });
    setLastPackCheckReport(null);
    hasChecked = false;
    state.modesDirty = true;
    toast(t('assetsReverted', { name: packTitle(pack), version: reply.version }));
    await reloadInventory(root);
    await checkAssetUpdates();
  } catch (error) {
    toast(error.message, 'error');
  } finally {
    busy = false;
    if (state.section === 'assets') paint(root);
  }
}

async function setReframeworkChannel(root, channel) {
  if (busy) return;
  const next = channel === 'stable' ? 'stable' : 'nightly';
  if ((inventory?.reframeworkChannel || 'nightly') === next) return;
  busy = true;
  const switchEl = root.querySelector('.asset-channel-switch');
  if (switchEl) {
    switchEl.querySelectorAll('.asset-channel-btn').forEach((btn) => {
      btn.classList.toggle('active', btn.dataset.channel === next);
      btn.disabled = true;
    });
    syncSegmentedIndicator(switchEl);
  }
  try {
    const current = (await call('settings.get'))?.settings || state.settings || {};
    const updated = { ...current, reframeworkChannel: next };
    await call('settings.set', updated);
    state.settings = updated;
    setLastPackCheckReport(null);
    hasChecked = false;
    await reloadInventory(root);
    toast(t('assetsRefChannelSwitched', {
      channel: next === 'stable' ? t('assetsRefChannelStable') : t('assetsRefChannelNightly'),
    }));
  } catch (error) {
    toast(error.message, 'error');
  } finally {
    busy = false;
    if (state.section === 'assets') paint(root);
  }
}

function bind(root) {
  root.onchange = async (event) => {
    const select = event.target.closest('[data-role="asset-model-select"]');
    if (!select) return;
    try {
      await call('dlss5.selectModel', { id: select.value });
      await reloadInventory(root);
    } catch (error) {
      toast(error.message, 'error');
    }
  };
  root.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    try {
      if (action === 'toggle-files') {
        toggleFilesInPlace(root, target, target.dataset.key);
      } else if (action === 'open-dir') {
        await call('openPath', { path: target.dataset.path || '' });
      } else if (action === 'check-all') {
        await checkAllUpdates(root);
      } else if (action === 'update-all') {
        await updateAllReady(root);
      } else if (action === 'install-pack') {
        await installSinglePack(root, target.dataset.pack);
      } else if (action === 'set-ref-channel') {
        await setReframeworkChannel(root, target.dataset.channel);
      } else if (action === 'revert-pack') {
        await revertPack(root, target.dataset.pack);
      } else if (action === 'upgrade-app') {
        const info = await call('update.check', { force: true });
        if (info.available) showUpdateDialog(info);
        else toast(t('updateUpToDate'));
      } else if (action === 'anr-download') {
        if (busy) return;
        busy = true;
        paint(root);
        showProgress(t('anrDownloadOnline'));
        try {
          const reply = await call('anr.download', {});
          if (reply.package) toast(t('anrImported', { version: reply.package.version }));
          state.modesDirty = true;
          await reloadInventory(root);
        } finally {
          busy = false;
          hideProgress();
          if (state.section === 'assets') paint(root);
        }
      } else if (action === 'anr-import') {
        const reply = await call('anr.import', {});
        if (!reply?.cancelled && reply?.package) {
          toast(t('anrImported', { version: reply.package.version }));
          state.modesDirty = true;
          await reloadInventory(root);
        }
      } else if (action === 'model-import') {
        const reply = await call('dlss5.importModel');
        if (!reply?.cancelled) {
          toast(t('dlss5ModelImported'));
          await reloadInventory(root);
        }
      } else if (action === 'model-delete') {
        const ok = await confirmAction({
          title: t('dlss5ModelDelete'),
          body: t('dlss5ModelDeleteConfirm'),
          confirmLabel: t('dlss5ModelDelete'),
          cancelLabel: t('cancel'),
          danger: true,
        });
        if (!ok) return;
        await call('dlss5.deleteModel');
        toast(t('dlss5ModelDeleted'));
        await reloadInventory(root);
      }
    } catch (error) {
      toast(error?.code === 'OperationCancelled' ? t('errOperationCancelled') : error.message, error?.code === 'OperationCancelled' ? 'info' : 'error');
    }
  };
}

export async function renderAssetsManager(root) {
  try {
    await reloadInventory(root);
    root.dataset.ready = '1';
  } catch (error) {
    toast(error.message, 'error');
  }
}
