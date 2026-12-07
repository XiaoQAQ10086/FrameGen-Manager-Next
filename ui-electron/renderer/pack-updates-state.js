export function formatPackBytes(bytes) {
  const value = Number(bytes) || 0;
  if (value <= 0) return '0 B';
  if (value < 1024) return `${value} B`;
  if (value < 1024 * 1024) return `${Math.max(1, Math.round(value / 1024))} KB`;
  return `${(value / 1024 / 1024).toFixed(1)} MB`;
}

export function packUpdateSignature(report) {
  const compat = (report?.updates || [])
    .map((u) => `c:${u.id}@${u.newVersion}`)
    .sort();
  const blocked = (report?.requiresAppUpdate || [])
    .map((u) => `b:${u.id}@${u.newVersion}>=${u.minAppVersion}`)
    .sort();
  return [...compat, ...blocked].join('|');
}

export function summarizePackCheck(report) {
  const updates = Array.isArray(report?.updates) ? report.updates : [];
  const requiresAppUpdate = Array.isArray(report?.requiresAppUpdate) ? report.requiresAppUpdate : [];
  if (!updates.length && !requiresAppUpdate.length) {
    return { mode: 'none', primary: null, updates, requiresAppUpdate };
  }
  if (updates.length > 0) {
    return { mode: 'compatible', primary: updates[0], updates, requiresAppUpdate };
  }
  return { mode: 'appUpgradeRequired', primary: requiresAppUpdate[0], updates, requiresAppUpdate };
}
