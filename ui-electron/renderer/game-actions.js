import {
  call, confirmAction, markModesDirty, runLibraryScan, state, syncRemovedCount, toast,
} from './core.js';
import { t } from './l10n.js';

export const SHARED_GAME_ACTIONS = new Set([
  'removed',
  'batch-restore',
  'scan',
  'add',
  'launch',
  'folder',
  'remove',
]);

/**
 * Handles toolbar and per-game card actions shared by every game-list page
 * (framegen, frayxel, sm, dlss5, anr). Returns true if the action was handled.
 */
export async function handleSharedGameAction({
  action,
  game,
  root,
  onRefresh,
  onRemove,
  reloadLibraryOnRemoved = true,
}) {
  if (action === 'removed') {
    const { showRemoved } = await import('./removed.js');
    await showRemoved(async () => {
      if (reloadLibraryOnRemoved) {
        state.games = (await call('library.list')).games || [];
      }
      await onRefresh();
      await syncRemovedCount(root, { force: true });
    });
    return true;
  }
  if (action === 'batch-restore') {
    const { openBatchRestoreModal } = await import('./batch-restore.js');
    await openBatchRestoreModal(async () => {
      await onRefresh();
    });
    return true;
  }
  if (action === 'scan') {
    await runLibraryScan({ onRefresh });
    return true;
  }
  if (action === 'add') {
    const picked = await call('pickExecutable', { title: t('pickExeTitle') });
    if (!picked.cancelled) {
      await call('library.addManual', { exePath: picked.path });
      state.games = (await call('library.list')).games || [];
      markModesDirty();
      await onRefresh();
      toast(t('gameAddedToast'));
    }
    return true;
  }
  if (action === 'launch' && game) {
    try {
      await call('launch', { gameId: game.id });
      toast(t('gameLaunched', { game: game.name }));
    } catch (error) {
      if (error.code === 'AccessDenied') {
        toast(t('launchNeedsAdmin'), 'error');
      } else {
        throw error;
      }
    }
    return true;
  }
  if (action === 'folder' && game) {
    await call('openPath', { path: game.targetDirectory });
    return true;
  }
  if (action === 'remove' && game) {
    const ok = await confirmAction({
      title: t('removeGame'),
      body: t('removeGameConfirm', { game: game.name }),
      confirmLabel: t('removeGame'),
      cancelLabel: t('cancel'),
      danger: true,
    });
    if (!ok) return true;
    await call('library.remove', { gameId: game.id });
    state.games = state.games.filter((item) => item.id !== game.id);
    if (onRemove) {
      await onRemove();
    } else {
      await onRefresh();
    }
    syncRemovedCount(root);
    return true;
  }
  return false;
}
