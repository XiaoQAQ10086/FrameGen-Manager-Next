export function formatAssetSize(bytes) {
  const n = Number(bytes) || 0;
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  if (n < 1024 * 1024 * 1024) return `${(n / (1024 * 1024)).toFixed(1)} MB`;
  return `${(n / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function normalizeAnrVersion(version) {
  return String(version || '')
    .trim()
    .replace(/^fg[-_]/i, '')
    .replace(/^v/i, '')
    .toLowerCase();
}

export function isAnrUpdateAvailable(installedVersion, onlineVersion) {
  const latest = normalizeAnrVersion(onlineVersion);
  if (!latest) return false;
  const current = normalizeAnrVersion(installedVersion);
  if (!current) return true;
  return current !== latest;
}

export function mergePackUpdateInfo(packs, packReport) {
  const list = Array.isArray(packs) ? packs : [];
  const updates = new Map();
  const appReq = new Map();
  for (const item of packReport?.updates || []) {
    if (item?.id) updates.set(String(item.id).toLowerCase(), item);
  }
  for (const item of packReport?.requiresAppUpdate || []) {
    if (item?.id) appReq.set(String(item.id).toLowerCase(), item);
  }
  return list.map((pack) => {
    const key = String(pack.id || '').toLowerCase();
    return {
      ...pack,
      update: updates.get(key) || null,
      requiresAppUpdate: appReq.get(key) || null,
    };
  });
}

export function summarizeAssetOverview(inventory, packReport, anrOnline) {
  const packs = mergePackUpdateInfo(inventory?.packs || [], packReport);
  const anr = inventory?.anr || { installed: false, fileCount: 0, totalBytes: 0, version: null };
  const models = inventory?.dlss5Models || { fileCount: 0, totalBytes: 0, models: [] };

  const isStable = inventory?.reframeworkChannel === 'stable';
  const stable = inventory?.reframeworkStable || { fileCount: 0, totalBytes: 0 };
  const packFiles = packs.reduce((sum, item) => {
    const count = isStable && String(item.id || '').toLowerCase() === 'reframework'
      ? (Number(stable.fileCount) || 0)
      : (Number(item.fileCount) || 0);
    return sum + count;
  }, 0);
  const packBytes = packs.reduce((sum, item) => {
    const bytes = isStable && String(item.id || '').toLowerCase() === 'reframework'
      ? (Number(stable.totalBytes) || 0)
      : (Number(item.totalBytes) || 0);
    return sum + bytes;
  }, 0);
  const totalFiles = packFiles + (Number(anr.fileCount) || 0) + (Number(models.fileCount) || 0);
  const totalBytes = packBytes + (Number(anr.totalBytes) || 0) + (Number(models.totalBytes) || 0);

  const packUpdatesReady = packs.filter((item) => Boolean(item.update)).length;
  const anrNeedsUpdate = Boolean(
    anrOnline?.version && anr.installed && isAnrUpdateAvailable(anr.version, anrOnline.version),
  );
  const appUpgradeCount = packs.filter((item) => Boolean(item.requiresAppUpdate)).length;

  return {
    groupCount: packs.length + 2,
    totalFiles,
    totalBytes,
    packUpdatesReady,
    anrNeedsUpdate,
    updatesReady: packUpdatesReady + (anrNeedsUpdate ? 1 : 0),
    appUpgradeCount,
  };
}
