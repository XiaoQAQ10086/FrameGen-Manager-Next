import {
  $, call, esc, hideProgress, prettyPath, proxyOwnerLabel, showProgress, state, toast,
} from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';

const API_BASE_LABELS = {
  dx12: 'DX12',
  dx11: 'DX11',
  dx10: 'DX10',
  dx9: 'DX9',
  vulkan: 'Vulkan',
  opengl: 'OpenGL',
};

function autoLabel(value) {
  return t('deployAutoPrefix', { value });
}

function applyApiLabels(modal, detectedApi, allowAutoSelect) {
  const select = $('[data-option="graphicsApi"]', modal);
  if (!select) return;
  const detected = String(detectedApi || '').toLowerCase();
  const hasDetected = Boolean(detected && detected !== 'unknown' && API_BASE_LABELS[detected]);
  for (const option of select.options) {
    const key = option.value.toLowerCase();
    const base = API_BASE_LABELS[key] || t('smUnknown');
    option.textContent = hasDetected && key === detected ? autoLabel(base) : base;
  }
  if (hasDetected && allowAutoSelect) {
    select.value = detected;
  } else {
    select.value = select.value;
  }
}

export async function restoreGame(game, refresh) {
  showProgress(t('restore'));
  try {
    const reply = await call('restore', {
      family: 'framegen.sm86',
      targetDir: game.targetDirectory,
      gameExe: game.renderExe,
    });
    await refresh();
    const conflicts = reply.conflicts || [];
    const warnings = reply.warnings || [];
    if (conflicts.length || warnings.length) {
      showRestoreIssues(game, conflicts, warnings);
      return;
    }
    toast(`${t('restore')}: ${game.name}`);
  } catch (error) {
    toast(`${t('restore')}: ${error.message}`, 'error');
  } finally {
    hideProgress();
  }
}

export function showRestoreIssues(game, conflicts, warnings) {
  const issues = [
    ...conflicts.map((path) => `${t('restoreConflictFile')}: ${path}`),
    ...warnings.map((text) => `${t('restoreWarningFile')}: ${text}`),
  ];
  const { overlay, close } = openModal({
    html: `
    <section class="modal confirm-modal" role="dialog" aria-modal="true">
      <header class="modal-head"><h2>${t('restoreIssuesTitle')}</h2></header>
      <p class="confirm-warning">${t('restoreIssuesHint')}</p>
      <pre class="update-notes">${esc(issues.join('\n'))}</pre>
      <footer class="modal-foot">
        <span></span>
        <div class="foot-actions">
          <button class="btn" data-open type="button">${t('openFolder')}</button>
          <button class="btn success" data-close type="button">${t('ok')}</button>
        </div>
      </footer>
    </section>`,
  });
  overlay.querySelector('[data-close]').onclick = close;
  overlay.querySelector('[data-open]').onclick = () => {
    call('openPath', { path: game.targetDirectory }).catch((error) => toast(error.message, 'error'));
  };
}

export function openDeployDialog(game, refresh) {
  const mode = state.modes[game.id] || {};
  const deployed = (mode.framegen || 'notDeployed') !== 'notDeployed';
  const { overlay: modal, close } = openModal({
    html: `
    <section class="modal deploy-modal" role="dialog" aria-modal="true">
      <header class="modal-head">
        <div class="modal-game-head">
          <div class="modal-cover">${state.covers[game.id] ? `<img src="${esc(state.covers[game.id])}" alt="">` : esc(game.name.slice(0, 1))}</div>
          <div><h2 title="${esc(game.name)}">${esc(game.name)}</h2><p class="muted">${esc(prettyPath(game.targetDirectory))}</p>
            <button class="btn small" data-pick-target type="button">${t('changeTargetExe')}</button></div>
        </div>
        <button class="icon-btn" data-close type="button">✕</button>
      </header>
      <p class="hint">${t('deployConfirmBody', { game: esc(game.name) })}</p>
      <div class="options">
        <label><span>${t('deployGraphicsApi')}</span><div class="select-wrap"><select data-option="graphicsApi">
          <option value="unknown">${esc(t('smUnknown'))}</option>
          <option value="dx12">DX12</option><option value="dx11">DX11</option><option value="dx10">DX10</option>
          <option value="dx9">DX9</option><option value="vulkan">Vulkan</option><option value="opengl">OpenGL</option>
        </select></div></label>
        <label><span>${t('optionProxySlot')}</span><div class="select-wrap"><select data-option="proxy">
          <option value="version.dll">version.dll</option><option value="winmm.dll">winmm.dll</option><option value="dbghelp.dll">dbghelp.dll</option>
          <option value="dinput8.dll">dinput8.dll</option><option value="dxgi.dll">dxgi.dll</option><option value="d3d12.dll">d3d12.dll</option>
        </select></div></label>
        <label><span>${t('optionEngine')}</span><div class="select-wrap"><select data-option="engine"><option value="DLSS">DLSS</option><option value="XeSS">XeSS</option></select></div></label>
        <label><span>${t('optionFrames')}</span><div class="select-wrap"><select data-option="frames"><option value="5">6X</option><option value="4">5X</option><option value="3" selected>4X</option><option value="2">3X</option><option value="1">2X</option></select></div></label>
        <label data-dlss-only><span>${t('optionFgMode')}</span><div class="select-wrap"><select data-option="dlssgMode"><option value="Quality" selected>${t('optionFgModeQuality')}</option><option value="Performance">${t('optionFgModePerformance')}</option></select></div></label>
        <label><span>${t('optionOptimized')}</span><div class="select-wrap"><select data-option="optimized"><option value="0">${t('optionOptimized0')}</option><option value="1" selected>${t('optionOptimized1')}</option><option value="2">${t('optionOptimized2')}</option><option value="3">${t('optionOptimized3')}</option></select></div></label>
        <label><span>${t('optionPreset')}</span><div class="select-wrap"><select data-option="preset"><option value="A">${t('optionPresetA')}</option><option value="B">${t('optionPresetB')}</option><option value="C">${t('optionPresetC')}</option></select></div></label>
        <label><span>${t('optionSuperResolution')}</span><div class="select-wrap"><select data-option="superResolution"><option value="Off">${t('optionOff')}</option><option value="Auto-PERF">${t('optionSrAutoPerf')}</option><option value="Auto-INT8">${t('optionSrAutoInt8')}</option><option value="M-PERF">M-PERF</option><option value="L-PERF">L-PERF</option><option value="M-INT8">M-INT8</option><option value="L-INT8">L-INT8</option><option value="M-FP16">M-FP16</option><option value="L-FP16">L-FP16</option></select></div></label>
        <label><span>${t('optionRayReconstruction')}</span><div class="select-wrap"><select data-option="rayReconstruction"><option value="Off">${t('optionOff')}</option><option value="Performance">${t('optionRrPerformance')}</option><option value="Mixed">${t('optionRrMixed')}</option></select></div></label>
        <label data-xess class="hidden"><span>${t('optionFgMode')}</span><div class="select-wrap"><select data-option="xessMode"><option value="Quality" selected>${t('optionFgModeQuality')}</option><option value="Performance">${t('optionFgModePerformance')}</option></select></div></label>
        <label data-xess class="hidden"><span>${t('optionFlowResolution')}</span><div class="select-wrap"><select data-option="xessFlow"><option value="Coarse">Coarse</option><option value="Middle" selected>Middle</option><option value="Fine">Fine</option><option value="CoarseAt4K">CoarseAt4K</option></select></div></label>
        <label data-xess class="hidden"><span>${t('optionUseHudless')}</span><div class="select-wrap"><select data-option="xessHudless"><option value="Auto">Auto</option><option value="1">1</option><option value="0">0</option></select></div></label>
      </div>
      <p class="option-note hidden" data-xess-note>${t('deployXeSSNote')}</p>
      <footer class="modal-foot">
        <span class="muted small">${t('deployCloseGameHint')}</span>
        <div class="foot-actions">
          <button class="btn" data-restore type="button" ${deployed ? '' : 'disabled'}>${t('restore')}</button>
          <button class="btn success" data-deploy type="button">${deployed ? t('deployApplyAgain') : t('deploy')}</button>
        </div>
      </footer>
    </section>`,
  });
  $('[data-pick-target]', modal).onclick = async () => {
    try {
      const picked = await call('pickExecutable', { title: t('pickExeTitle') });
      if (!picked || picked.cancelled || !picked.path) return;
      await call('library.setTargetOverride', {
        gameId: game.id,
        executable: picked.path,
      });
      close();
      toast(t('targetExeUpdated'));
      await refresh();
    } catch (error) {
      toast(error.code === 'Conflict' ? t('targetExeBusy') : error.message, 'error');
    }
  };
  const syncXess = () => {
    const engine = $('[data-option="engine"]', modal)?.value || 'DLSS';
    const xess = engine === 'XeSS';
    modal.querySelectorAll('[data-xess]').forEach((node) => node.classList.toggle('hidden', !xess));
    modal.querySelectorAll('[data-dlss-only]').forEach((node) => node.classList.toggle('hidden', xess));
    const note = $('[data-xess-note]', modal);
    if (note) note.classList.toggle('hidden', !xess);
    const dlssgMode = $('[data-option="dlssgMode"]', modal);
    const optimized = $('[data-option="optimized"]', modal);
    const preset = $('[data-option="preset"]', modal);
    if (dlssgMode) dlssgMode.disabled = xess;
    if (optimized) optimized.disabled = xess;
    if (preset) preset.disabled = xess;
    const frames = $('[data-option="frames"]', modal);
    if (frames) {
      for (const option of frames.options) {
        if (option.value === '4' || option.value === '5') option.disabled = xess;
      }
      if (xess && (frames.value === '4' || frames.value === '5')) frames.value = '3';
    }
  };
  const saved = mode.framegenOptions || {};
  const restoreOption = (name, value) => {
    if (!value) return;
    const select = $(`[data-option="${name}"]`, modal);
    const match = select ? [...select.options].find((option) => option.value === String(value)) : null;
    if (match) select.value = match.value;
  };
  const initialApi = String(game.graphicsApi || 'unknown').toLowerCase();
  restoreOption('graphicsApi', initialApi);
  if (initialApi && initialApi !== 'unknown') {
    applyApiLabels(modal, initialApi, false);
  }
  restoreOption('proxy', saved.proxySlot);
  restoreOption('engine', saved['ini.FrameGeneration.Engine']);
  restoreOption('frames', saved['ini.FrameGeneration.MaxGeneratedFrames']);
  restoreOption('dlssgMode', saved['ini.DLSSG.Mode']);
  restoreOption('optimized', saved['ini.DLSSG.Optimized']);
  restoreOption('preset', saved['ini.DLSSG.Preset']);
  restoreOption('superResolution', saved['ini.SuperResolution.Mode']);
  restoreOption('rayReconstruction', saved['ini.RayReconstruction.Mode']);
  restoreOption('xessMode', saved['ini.XeSSFG.Mode']);
  restoreOption('xessFlow', saved['ini.XeSSFG.FlowResolution']);
  restoreOption('xessHudless', saved['ini.XeSSFG.UseHudless']);
  const engineSelect = $('[data-option="engine"]', modal);
  if (engineSelect) engineSelect.onchange = syncXess;
  let userChangedApi = false;
  const apiSelect = $('[data-option="graphicsApi"]', modal);
  if (apiSelect) {
    apiSelect.onchange = async () => {
      userChangedApi = true;
      try {
        await call('library.setGraphicsApi', { gameId: game.id, api: apiSelect.value });
        game.graphicsApi = apiSelect.value;
        toast(t('deployApiUpdated'));
        await refresh({ modesOnly: true });
      } catch (error) {
        toast(error.message, 'error');
      }
    };
  }
  syncXess();
  const reframeworkAuto = Boolean(state.settings?.autoInstallReframework)
    && mode.engine === 'reEngine';
  call('proxyStatus', {
    targetDir: game.targetDirectory,
    gameExe: game.renderExe || '',
    avoidDinput8: reframeworkAuto,
  })
    .then((reply) => {
      if (!modal.isConnected) return;
      const detectedApi = String(reply.detectedApi || '').toLowerCase();
      if (detectedApi && detectedApi !== 'unknown') {
        applyApiLabels(modal, detectedApi, !userChangedApi && initialApi === 'unknown');
      }
      const occupiedOwners = new Map();
      for (const entry of reply.proxies || []) {
        if (!entry.ownedByFramegen) {
          occupiedOwners.set(String(entry.module).toLowerCase(), entry.owner);
        }
      }
      const select = $('[data-option="proxy"]', modal);
      if (!select) return;
      const recommended = String(reply.recommendedProxy || '').toLowerCase();
      let autoSlot = recommended;
      if (!autoSlot) {
        const firstFree = [...select.options].find((opt) => {
          const name = opt.value.toLowerCase();
          return !occupiedOwners.has(name) && !(reframeworkAuto && name === 'dinput8.dll');
        });
        autoSlot = firstFree ? firstFree.value.toLowerCase() : '';
      }
      for (const option of select.options) {
        const name = option.value.toLowerCase();
        const owner = occupiedOwners.get(name);
        const refBlocked = reframeworkAuto && name === 'dinput8.dll';
        option.disabled = Boolean(owner) || refBlocked;
        if (owner) {
          option.textContent = `${option.value} · ${proxyOwnerLabel(owner)}`;
        } else if (refBlocked) {
          option.textContent = `${option.value} · REFramework`;
        } else if (autoSlot && name === autoSlot) {
          option.textContent = autoLabel(option.value);
        } else {
          option.textContent = option.value;
        }
      }
      if (!deployed && !saved.proxySlot && autoSlot) {
        const autoOpt = [...select.options].find((opt) => opt.value.toLowerCase() === autoSlot && !opt.disabled);
        if (autoOpt) select.value = autoOpt.value;
      } else if (select.selectedOptions[0]?.disabled) {
        const free = [...select.options].find((option) => !option.disabled);
        if (free) select.value = free.value;
      } else {
        select.value = select.value;
      }
    })
    .catch(() => {});
  $('[data-close]', modal).onclick = close;
  $('[data-restore]', modal).onclick = async () => {
    close();
    await restoreGame(game, () => refresh({ modesOnly: true }));
  };
  $('[data-deploy]', modal).onclick = async () => {
    close();
    await deployGame(game, modal, () => refresh({ modesOnly: true }));
  };
}

async function deployGame(game, modal, refresh) {
  const proxySlot = $('[data-option="proxy"]', modal)?.value || 'version.dll';
  const engine = $('[data-option="engine"]', modal)?.value || 'DLSS';
  const frames = Number($('[data-option="frames"]', modal)?.value || 3);
  const dlssgMode = $('[data-option="dlssgMode"]', modal)?.value || 'Quality';
  const optimized = Number($('[data-option="optimized"]', modal)?.value || 1);
  const preset = $('[data-option="preset"]', modal)?.value || 'A';
  const superResolution = $('[data-option="superResolution"]', modal)?.value || 'Off';
  const rayReconstruction = $('[data-option="rayReconstruction"]', modal)?.value || 'Off';
  const xessMode = $('[data-option="xessMode"]', modal)?.value || 'Quality';
  const xessFlow = $('[data-option="xessFlow"]', modal)?.value || 'Middle';
  const xessHudless = $('[data-option="xessHudless"]', modal)?.value || 'Auto';
  const ini = [
    { section: 'FrameGeneration', key: 'Engine', value: engine },
    { section: 'FrameGeneration', key: 'MaxGeneratedFrames', value: String(frames) },
    { section: 'SuperResolution', key: 'Mode', value: superResolution },
    { section: 'RayReconstruction', key: 'Mode', value: rayReconstruction },
  ];
  if (engine === 'XeSS') {
    ini.push(
      { section: 'XeSSFG', key: 'Mode', value: xessMode },
      { section: 'XeSSFG', key: 'FlowResolution', value: xessFlow },
      { section: 'XeSSFG', key: 'UseHudless', value: xessHudless },
    );
  } else {
    ini.push(
      { section: 'DLSSG', key: 'Mode', value: dlssgMode },
      { section: 'DLSSG', key: 'Optimized', value: String(optimized) },
      { section: 'DLSSG', key: 'Preset', value: preset },
    );
  }
  showProgress(t('deploy'));
  try {
    await call('deploy', {
      packId: 'framegen.sm86',
      targetDir: game.targetDirectory,
      family: 'framegen.sm86',
      proxySlot,
      gameExe: game.renderExe,
      gameId: game.id,
      ini,
    });
    await refresh();
    toast(`${t('deploy')}: ${game.name}`);
  } catch (error) {
    toast(`${t('deploy')}: ${error.message}`, 'error');
  } finally {
    hideProgress();
  }
}
