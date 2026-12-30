/**
 * Pure date-window and local stats helpers for the Hello 2027 New Year card.
 * Kept DOM-free so Node tests can verify every date boundary directly.
 */
export function isNewYear2027Window(now = new Date(), preview = false) {
  if (preview) return true;
  if (!(now instanceof Date) || Number.isNaN(now.getTime())) return false;
  return now.getFullYear() === 2027
    && now.getMonth() === 0
    && now.getDate() >= 1
    && now.getDate() <= 7;
}

export function shortGpuLabel(rawName) {
  const full = String(rawName || '').trim();
  if (!full) return '';
  return full
    .replace(/^NVIDIA\s+GeForce\s+/i, '')
    .replace(/^NVIDIA\s+/i, '')
    .replace(/^AMD\s+Radeon(?:\(TM\))?\s+/i, 'Radeon ')
    .replace(/^Intel\(R\)\s+/i, 'Intel ')
    .trim() || full;
}

export function summarizeNewYearStats({ gpu = null, games = [], modes = {} } = {}) {
  const gameList = Array.isArray(games) ? games : [];
  const modeMap = modes && typeof modes === 'object' ? modes : {};
  let activeCount = 0;
  for (const game of gameList) {
    const mode = modeMap[game?.id];
    if (!mode) continue;
    const deployed = (mode.framegen && mode.framegen !== 'notDeployed')
      || (mode.frayxel && mode.frayxel !== 'notDeployed')
      || mode.smoothMotion === 'on'
      || (mode.smoothMotionComponent && mode.smoothMotionComponent !== 'notDeployed')
      || (mode.dlss5 && mode.dlss5 !== 'notDeployed')
      || (mode.anr && mode.anr !== 'notDeployed');
    if (deployed) activeCount += 1;
  }
  const fullGpuName = String(gpu?.name || '').trim();
  return {
    fullGpuName,
    shortGpuName: shortGpuLabel(fullGpuName),
    gameCount: gameList.length,
    activeCount,
  };
}
