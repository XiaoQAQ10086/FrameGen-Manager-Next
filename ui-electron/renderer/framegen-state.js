export function framegenPrimaryActionMeta(mode, modesReady, t) {
  const framegen = mode?.framegen || 'notDeployed';
  const deployed = framegen !== 'notDeployed';
  const smOn = mode?.smoothMotion === 'on'
    || Boolean(mode?.smoothMotionComponent && mode.smoothMotionComponent !== 'notDeployed');
  const smBlocked = smOn && !deployed;
  const anrOn = Boolean(mode?.anr && mode.anr !== 'notDeployed');
  const frayxelOn = Boolean(mode?.frayxel && mode.frayxel !== 'notDeployed');
  const modesPending = !modesReady;
  const blocked = smBlocked || (anrOn && !deployed) || (frayxelOn && !deployed) || (modesPending && !deployed);
  return {
    framegen,
    deployed,
    smOn,
    anrOn,
    frayxelOn,
    modesPending,
    blocked,
    action: deployed && framegen !== 'outdated' ? 'restore' : 'deploy',
    label: framegen === 'outdated' ? t('update') : (deployed ? t('restore') : t('deploy')),
    blockedTitle: smBlocked
      ? t('smConflict')
      : (anrOn ? t('anrConflict') : (frayxelOn ? t('frayxelConflict') : t('libraryStatusLoading'))),
  };
}

function sameInstancePath(left, right) {
  return Boolean(left && right && String(left).toLowerCase() === String(right).toLowerCase());
}

function formatVramLabel(dedicatedVramMb) {
  const mb = Number(dedicatedVramMb || 0);
  if (!Number.isFinite(mb) || mb <= 0) return '';
  if (mb >= 1024) {
    const gb = mb / 1024;
    const rounded = Math.abs(gb - Math.round(gb)) < 0.05 ? String(Math.round(gb)) : gb.toFixed(1);
    return `${rounded} GB`;
  }
  return `${Math.round(mb)} MB`;
}

export function formatSpoofAdapterLabel(adapter, adapters = []) {
  const base = adapter?.driverName || adapter?.displayName || 'NVIDIA GPU';
  const vram = formatVramLabel(adapter?.dedicatedVramMb);
  const label = vram ? `${base} (${vram})` : base;
  const duplicates = (adapters || []).filter((item) => {
    const itemBase = item?.driverName || item?.displayName || 'NVIDIA GPU';
    const itemVram = formatVramLabel(item?.dedicatedVramMb);
    return itemBase === base && itemVram === vram;
  });
  if (duplicates.length > 1 && adapter?.driverIndex) {
    return `${label} #${adapter.driverIndex}`;
  }
  return label;
}

export function resolveSpoofPanelState(spoof, selectedInstancePath = '') {
  const adapters = Array.isArray(spoof?.adapters) ? spoof.adapters : [];
  const applied = spoof?.applied || null;
  const isMultiGpu = adapters.length > 1;

  let appliedAdapter = null;
  if (applied) {
    appliedAdapter = adapters.find((item) => sameInstancePath(item.instancePath, applied.instancePath))
      || (Number.isInteger(applied.adapterIndex) ? adapters[applied.adapterIndex] : null)
      || (!applied.instancePath ? adapters[0] || null : null);
  }

  let selectedAdapter = null;
  if (selectedInstancePath) {
    selectedAdapter = adapters.find((item) => sameInstancePath(item.instancePath, selectedInstancePath)) || null;
  }
  if (!selectedAdapter) {
    selectedAdapter = appliedAdapter || adapters[0] || null;
  }

  const isSelectedSpoofed = Boolean(
    applied && selectedAdapter && (
      (applied.instancePath && sameInstancePath(selectedAdapter.instancePath, applied.instancePath))
      || (!applied.instancePath && selectedAdapter === adapters[0])
    ),
  );
  const otherAdapterSpoofed = Boolean(applied && !isSelectedSpoofed);
  const current = isSelectedSpoofed
    ? (applied.appliedName || selectedAdapter?.displayName || '—')
    : (selectedAdapter?.displayName || (!isMultiGpu ? spoof?.liveName : '') || '—');
  const driver = isSelectedSpoofed
    ? (applied.driverName || applied.originalDeviceDesc || selectedAdapter?.driverName || '—')
    : (selectedAdapter?.driverName || selectedAdapter?.displayName || '—');

  const appliedLabel = appliedAdapter
    ? formatSpoofAdapterLabel(appliedAdapter, adapters)
    : (applied?.driverName || applied?.appliedName || '');
  const restoreTarget = applied
    ? {
      index: appliedAdapter?.index ?? (Number.isInteger(applied.adapterIndex) ? applied.adapterIndex : 0),
      instancePath: appliedAdapter?.instancePath || applied.instancePath || '',
      label: appliedLabel,
    }
    : null;

  return {
    adapters,
    applied,
    isMultiGpu,
    hasAdapter: adapters.length > 0,
    selectedAdapter,
    selectedInstancePath: selectedAdapter?.instancePath || '',
    selectedLabel: selectedAdapter ? formatSpoofAdapterLabel(selectedAdapter, adapters) : '',
    isSelectedSpoofed,
    otherAdapterSpoofed,
    canApply: Boolean(selectedAdapter && !otherAdapterSpoofed),
    current,
    driver,
    appliedLabel,
    restoreTarget,
  };
}
