export function isDlss5Deployed(reply) {
  return Boolean(
    reply && ['installed', 'outdated', 'partial', 'conflict', 'installedWithoutManifest'].includes(reply.state),
  );
}

export function tileStateTag(reply, t) {
  const map = {
    installed: ['ok', t('dlss5Deployed')],
    outdated: ['warn', t('dlss5StateOutdated')],
    partial: ['warn', t('dlss5StatePartial')],
    conflict: ['warn', t('dlss5StateConflict')],
    installedWithoutManifest: ['warn', t('dlss5StateNoManifest')],
  };
  return map[reply?.state] || ['', t('dlss5NotDeployed')];
}

export function dlss5ActionMeta(reply, t) {
  const state = reply?.state || 'notDeployed';
  const locked = state === 'installed';
  const update = state === 'outdated';
  const redeploy = ['partial', 'conflict', 'installedWithoutManifest'].includes(state);
  const missingModel = reply?.modelPresent === false;
  return {
    locked,
    disabled: locked || missingModel,
    canUninstall: isDlss5Deployed(reply),
    label: update ? t('dlss5Update') : (redeploy ? t('dlss5DeployAgain') : t('dlss5Install')),
    title: locked ? t('dlss5Deployed') : (missingModel ? t('dlss5ModelWarning') : ''),
  };
}

export function autoProxy(api, occupiedProxies, t) {
  if (!api) return '—';
  if (api === 'vulkan') return t('optionOff');
  const candidates = {
    dx12: ['dxgi.dll', 'd3d12.dll'],
    dx11: ['dxgi.dll', 'd3d11.dll'],
    dx10: ['dxgi.dll', 'd3d10.dll'],
    dx9: ['d3d9.dll'],
    opengl: ['opengl32.dll'],
  }[api] || ['dxgi.dll'];
  return candidates.find((name) => !occupiedProxies.has(name)) || candidates[0];
}

export function formatConflictSummary(conflicts, t) {
  const list = Array.isArray(conflicts) ? conflicts.filter(Boolean) : [];
  if (!list.length) return t('dlss5Uninstalled');
  const preview = list.slice(0, 3).join(', ');
  const suffix = list.length > 3 ? ` (+${list.length - 3})` : '';
  return `${t('dlss5UninstallConflicts', { count: list.length })} (${preview}${suffix})`;
}
