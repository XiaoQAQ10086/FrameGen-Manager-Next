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

const API_PROXIES = {
  dx12: ['dxgi.dll', 'd3d12.dll'],
  dx11: ['dxgi.dll', 'd3d11.dll'],
  dx10: ['dxgi.dll', 'd3d10.dll'],
  dx9: ['d3d9.dll'],
  opengl: ['opengl32.dll'],
};

function toOccupiedMap(occupiedProxies) {
  if (occupiedProxies instanceof Map) return occupiedProxies;
  const map = new Map();
  if (occupiedProxies && typeof occupiedProxies[Symbol.iterator] === 'function') {
    for (const item of occupiedProxies) {
      map.set(String(item).toLowerCase(), 'other');
    }
  }
  return map;
}

function toModuleSet(modules) {
  const set = new Set();
  if (modules && typeof modules[Symbol.iterator] === 'function') {
    for (const item of modules) {
      const name = String(item || '').toLowerCase();
      if (name) set.add(name);
    }
  }
  return set;
}

export function allowedProxiesForApi(api) {
  const key = String(api || '').toLowerCase();
  return API_PROXIES[key] ? [...API_PROXIES[key]] : [];
}

export function autoProxy(api, occupiedProxies, t, preferredProxies = null) {
  const key = String(api || '').toLowerCase();
  if (!key) return '—';
  if (key === 'vulkan') return t('optionOff');
  const candidates = API_PROXIES[key];
  if (!candidates?.length) return '—';
  const occupied = toOccupiedMap(occupiedProxies);
  const preferred = toModuleSet(preferredProxies);
  return candidates.find((name) => !occupied.has(name) && preferred.has(name))
    || candidates.find((name) => !occupied.has(name))
    || '';
}

export function buildProxySelectState(
  api,
  occupiedProxies,
  currentValue,
  t,
  ownerLabel = (owner) => owner,
  preferredProxies = null,
) {
  const key = String(api || '').toLowerCase();
  if (!key) {
    return {
      disabled: true,
      allOccupied: false,
      selectedValue: 'auto',
      occupiedSummary: '',
      options: [{ value: 'auto', label: '—', disabled: false }],
    };
  }
  if (key === 'vulkan') {
    return {
      disabled: true,
      allOccupied: false,
      selectedValue: 'auto',
      occupiedSummary: '',
      options: [{ value: 'auto', label: t('dlss5ProxyVulkan'), disabled: false }],
    };
  }
  const candidates = API_PROXIES[key] || [];
  const occupied = toOccupiedMap(occupiedProxies);
  const preferred = toModuleSet(preferredProxies);
  const autoName = candidates.find((name) => !occupied.has(name) && preferred.has(name))
    || candidates.find((name) => !occupied.has(name))
    || '';
  const allOccupied = candidates.length > 0 && !autoName;
  const options = [
    {
      value: 'auto',
      label: allOccupied ? t('dlss5ProxyAllBusy') : t('dlss5ProxyAuto', { proxy: autoName }),
      disabled: allOccupied,
    },
    ...candidates.map((name) => {
      const owner = occupied.get(name);
      return {
        value: name,
        label: owner ? `${name} · ${ownerLabel(owner)}` : name,
        disabled: Boolean(owner),
      };
    }),
  ];
  const validCurrent = options.some((opt) => opt.value === currentValue && !opt.disabled);
  const occupiedSummary = candidates
    .filter((name) => occupied.has(name))
    .map((name) => `${name} · ${ownerLabel(occupied.get(name))}`)
    .join(', ');
  return {
    disabled: false,
    allOccupied,
    selectedValue: validCurrent ? currentValue : 'auto',
    occupiedSummary,
    options,
  };
}

export function formatConflictSummary(conflicts, t) {
  const list = Array.isArray(conflicts) ? conflicts.filter(Boolean) : [];
  if (!list.length) return t('dlss5Uninstalled');
  const preview = list.slice(0, 3).join(', ');
  const suffix = list.length > 3 ? ` (+${list.length - 3})` : '';
  return `${t('dlss5UninstallConflicts', { count: list.length })} (${preview}${suffix})`;
}
