/**
 * Maps structured Rust/IPC errors into localized, actionable user messages so
 * raw English ErrorCode names never surface in the UI.
 */

export function readErrorContext(context, key) {
  if (!context) return '';
  if (Array.isArray(context)) {
    const entry = context.find((item) => (Array.isArray(item) ? item[0] === key : item?.key === key));
    return String(Array.isArray(entry) ? (entry[1] ?? '') : (entry?.value ?? ''));
  }
  if (typeof context === 'object') {
    return String(context[key] ?? '');
  }
  return '';
}

function formatConflict({ context, t }) {
  const legacyFiles = readErrorContext(context, 'files');
  if (legacyFiles) return t('dlss5LegacyHint', { files: legacyFiles });

  const owner = readErrorContext(context, 'owner');
  if (owner) {
    const labels = {
      smoothMotion: t('proxyOwnerSmoothMotion'),
      'smooth-motion': t('proxyOwnerSmoothMotion'),
      framegen: t('navFrameGeneration'),
      'framegen.sm86': t('navFrameGeneration'),
      anr: t('proxyOwnerAnr'),
      frayxel: t('navFrayxel'),
      dlss5: t('proxyOwnerDlss5'),
      reframework: t('proxyOwnerReframework'),
      other: t('proxyOwnerOther'),
    };
    return t('errConflictMode', { owner: labels[owner] || owner });
  }

  const existingModule = readErrorContext(context, 'existingModule');
  const conflictModule = readErrorContext(context, 'module');
  if (existingModule && conflictModule) {
    return t('errDuplicateReShadeProxy', { existing: existingModule, target: conflictModule });
  }
  if (conflictModule) return t('errProxyConflict', { target: conflictModule });

  return t('errConflictGeneric');
}

function formatFileNotFound({ path, targetPath, reason, t, prettyPath }) {
  const displayPath = targetPath ? prettyPath(targetPath) : '';
  if (reason === 'target directory does not exist') {
    return displayPath ? t('errTargetDirMissingPath', { path: displayPath }) : t('errTargetDirMissing');
  }
  if (reason === 'no render executable is known') {
    return t('errRenderExeMissing');
  }
  if (reason === 'backup file is missing') {
    return path ? t('errBackupFileMissingPath', { path: prettyPath(path) }) : t('errBackupFileMissing');
  }
  if (reason === 'pack source file is missing') {
    return path ? t('errPackSourceMissingPath', { path: prettyPath(path) }) : t('errPackSourceMissing');
  }
  if (displayPath) return t('errFileNotFoundPath', { path: displayPath });
  return t('errFileNotFound');
}

export function formatErrorMessage({ command = '', payload = {}, error = {}, t, prettyPath = (v) => String(v ?? '') }) {
  const code = String(error?.code || '');
  const context = error?.context || null;
  const path = readErrorContext(context, 'path');
  const targetPath = String(path || payload?.targetDir || payload?.path || '');
  const reason = readErrorContext(context, 'reason');
  const isSpoof = command.startsWith('gpuSpoof.');

  switch (code) {
    case 'ElevationCancelled':
      return t(isSpoof ? 'spoofElevationCancelled' : 'elevationCancelled');
    case 'ElevationFailed':
      return t(isSpoof ? 'spoofElevationFailed' : 'elevationFailed');
    case 'GameRunning':
      return t('errGameRunning');
    case 'FileLocked':
      return path ? `${t('errFileLocked')} (${prettyPath(path)})` : t('errFileLocked');
    case 'ManifestMissing':
      return t('errManifestMissing');
    case 'FileNotFound':
      return formatFileNotFound({ path, targetPath, reason, t, prettyPath });
    case 'TargetUnreachable':
      return targetPath
        ? t('errTargetDirMissingPath', { path: prettyPath(targetPath) })
        : t('errTargetDirMissing');
    case 'InvalidPath':
      return path ? t('errInvalidPathDetail', { path: prettyPath(path) }) : t('errInvalidPath');
    case 'UnsafePath':
      return path ? t('errUnsafePathDetail', { path: prettyPath(path) }) : t('errUnsafePath');
    case 'InvalidArgument': {
      const proxy = readErrorContext(context, 'proxy');
      const api = readErrorContext(context, 'api');
      if (readErrorContext(context, 'arch') === 'x86') {
        return t('errArchX86Unsupported');
      }
      if (proxy && api) {
        return t('errInvalidProxyForApi', { proxy, api: api.toUpperCase() });
      }
      if (reason === 'Xbox games must be started from the Xbox app') {
        return t('errXboxMustLaunchFromApp');
      }
      if (reason === 'the Epic app name is missing') {
        return t('errEpicAppMissing');
      }
      return path ? t('errInvalidArgumentPath', { path: prettyPath(path) }) : t('errInvalidArgument');
    }
    case 'Conflict':
      return formatConflict({ context, t });
    case 'AccessDenied':
      if (command === 'launch') return t('launchNeedsAdmin');
      if (isSpoof) return t('gpuSpoofAccessDeniedHint');
      if (/[\\/](XboxGames|WindowsApps)([\\/]|$)/i.test(targetPath)) return t('xboxAccessDeniedHint');
      return targetPath ? t('errAccessDeniedPath', { path: prettyPath(targetPath) }) : t('errAccessDenied');
    case 'GpuUnsupported':
      return t('errGpuUnsupported');
    case 'NetworkError': {
      const status = readErrorContext(context, 'status');
      return status ? t('errNetworkStatus', { status }) : t('errNetworkError');
    }
    case 'PackNotFound': {
      const packId = readErrorContext(context, 'packId');
      return packId ? t('errPackNotFoundId', { id: packId }) : t('errPackNotFound');
    }
    case 'PackInvalid': {
      const packId = readErrorContext(context, 'packId');
      const minAppVersion = readErrorContext(context, 'minAppVersion');
      const layoutChanged = readErrorContext(context, 'layoutChanged');
      if (minAppVersion) {
        return t('errPackMinAppRequired', { version: minAppVersion });
      }
      if (layoutChanged) {
        return t('errPackLayoutChanged', { id: packId || 'pack' });
      }
      return packId ? t('errPackInvalidId', { id: packId }) : t('errPackInvalid');
    }
    case 'PackHashMismatch': {
      const packId = readErrorContext(context, 'packId');
      const target = path ? prettyPath(path) : packId;
      return target ? t('errPackHashMismatchDetail', { target }) : t('errPackHashMismatch');
    }
    case 'InvalidPe':
      return path ? t('errInvalidPePath', { path: prettyPath(path) }) : t('errInvalidPe');
    case 'NvApiUnavailable':
      return t('errNvApiUnavailable');
    case 'NvApiCallFailed':
      return t('errNvApiCallFailed');
    case 'OperationCancelled':
      return t('errOperationCancelled');
    case 'OperationTimedOut':
      return t('errOperationTimedOut');
    case 'UpdateNotFound':
      return t('errUpdateNotFound');
    case 'Internal':
      return path ? t('errInternalPath', { path: prettyPath(path) }) : t('errInternal');
    case 'BridgeError':
      return t('errBridgeFailed');
    case 'Unknown':
    default:
      return t('errUnknown');
  }
}
