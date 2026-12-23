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
