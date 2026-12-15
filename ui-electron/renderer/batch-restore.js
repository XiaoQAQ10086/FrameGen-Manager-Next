import { call, esc, prettyPath, state } from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';
import { categoryLabel, renderBatchRestoreReport } from './batch-restore-report.js';
import {
  buildExecuteTargets,
  createBatchRestoreState,
  getCategoryStats,
  getGameState,
  getSummaryCounts,
  isGameItemChecked,
  isSystemItemChecked,
  toggleAll,
  toggleCategory,
  toggleGame,
  toggleGameItem,
  toggleSystemItem,
} from './batch-restore-state.js';

let modalOpen = false;

function originLabel(origin) {
  if (origin === 'removed') return t('batchRestoreOriginRemoved');
  if (origin === 'orphaned') return t('batchRestoreOriginOrphaned');
  return '';
}

export async function openBatchRestoreModal(onDone) {
  if (modalOpen) return;
  modalOpen = true;

  let running = false;
  let progressTimer = null;
  let model = null;

  const stopPolling = () => {
    clearInterval(progressTimer);
    progressTimer = null;
  };

  const { overlay, close } = openModal({
    html: `
      <section class="modal batch-restore-modal" role="dialog" aria-modal="true" aria-labelledby="br-title">
        <header class="modal-head">
          <div>
            <h2 id="br-title">${t('batchRestoreTitle')}</h2>
            <p class="muted">${t('batchRestoreScanning')}</p>
          </div>
          <button class="icon-btn" data-br-close type="button" aria-label="${esc(t('close'))}">×</button>
        </header>
        <div class="br-body"><div class="br-empty">${t('batchRestoreScanning')}</div></div>
      </section>`,
    canClose: () => !running,
    onClose: () => {
      stopPolling();
      modalOpen = false;
    },
  });

  const modal = overlay.querySelector('.batch-restore-modal');
  modal.addEventListener('click', (event) => {
    if (event.target.closest('[data-br-close]') && !running) close();
  });

  try {
    const inventory = await call('batchRestore.inspect', {});
    model = createBatchRestoreState(inventory);
    if (!model.games.length && !model.systemItems.length) {
      renderEmpty(modal, close);
      return;
    }
    renderSelection(modal, model, {
      onClose: close,
      onStart: () => runRestore(modal, model, {
        setRunning: (value) => { running = value; },
        setTimer: (timer) => { stopPolling(); progressTimer = timer; },
        stopPolling,
        onClose: close,
        onDone,
      }),
    });
  } catch (error) {
    renderInspectError(modal, error, close);
  }
}

function renderEmpty(modal, close) {
  modal.innerHTML = `
    <header class="modal-head">
      <div>
        <h2 id="br-title">${t('batchRestoreTitle')}</h2>
        <p class="muted">${t('batchRestoreSubtitleEmpty')}</p>
      </div>
      <button class="icon-btn" data-br-close type="button" aria-label="${esc(t('close'))}">×</button>
    </header>
    <div class="br-empty">${t('batchRestoreEmpty')}</div>
    <footer class="modal-foot">
      <span></span>
      <div class="foot-actions">
        <button class="btn primary" data-br-close type="button">${t('close')}</button>
      </div>
    </footer>`;
  modal.querySelector('[data-br-close]')?.focus?.();
}

function renderInspectError(modal, error, close) {
  modal.innerHTML = `
    <header class="modal-head">
      <div>
        <h2 id="br-title">${t('batchRestoreTitle')}</h2>
      </div>
      <button class="icon-btn" data-br-close type="button" aria-label="${esc(t('close'))}">×</button>
    </header>
    <p class="asset-warning">${esc(error?.message || t('errUnknown'))}</p>
    <footer class="modal-foot">
      <span></span>
      <div class="foot-actions">
        <button class="btn" data-br-close type="button">${t('close')}</button>
      </div>
    </footer>`;
  modal.querySelector('[data-br-close]')?.focus?.();
}

function renderSelection(modal, model, { onClose, onStart }) {
  const summary = getSummaryCounts(model);
  const categories = getCategoryStats(model);

  const categoryPills = categories.map((stat) => `
    <label class="br-cat-pill ${stat.selectable === 0 ? 'disabled' : ''} ${stat.selected > 0 ? 'active' : ''}">
      <input type="checkbox" data-br-cat="${esc(stat.category)}"
        ${stat.allChecked ? 'checked' : ''} ${stat.selectable === 0 ? 'disabled' : ''}>
      <span>${esc(categoryLabel(stat.category))}</span>
      <small>${stat.selected}/${stat.total}</small>
    </label>`).join('');

  const systemSection = model.systemItems.length ? `
    <section class="br-section">
      <div class="br-section-title">${t('batchRestoreSystemSection')}</div>
      <div class="br-list">
        ${model.systemItems.map((sys) => {
          const adapterIndex = sys.adapterIndex ?? 0;
          const checked = isSystemItemChecked(model, sys.category, adapterIndex);
          return `
            <label class="br-sys-card ${checked ? 'checked' : ''}">
              <input type="checkbox" data-br-sys="${esc(sys.category)}" data-adapter="${adapterIndex}" ${checked ? 'checked' : ''}>
              <div class="br-sys-info">
                <div class="br-sys-head">
                  <b>${esc(categoryLabel(sys.category))}</b>
                  <span class="badge warn">${t('batchRestoreRebootBadge')}</span>
                </div>
                <div class="br-sys-detail">${esc(t('batchRestoreSpoofDetail', {
                  current: sys.appliedName || '—',
                  driver: sys.driverName || '—',
                }))}</div>
              </div>
            </label>`;
        }).join('')}
      </div>
    </section>` : '';

  const gameCards = model.games.map((game) => {
    const gState = getGameState(model, game);
    const cover = state.covers[game.id];
    const initial = game.name ? game.name.slice(0, 1).toUpperCase() : '?';
    const origin = originLabel(game.origin);
    return `
      <div class="br-game-card ${game.reachable ? '' : 'unreachable'} ${gState.selected > 0 ? 'checked' : ''}" data-game-card="${esc(game.id)}">
        <div class="br-game-head">
          <label class="br-game-check">
            <input type="checkbox" data-br-game="${esc(game.id)}"
              ${gState.allChecked ? 'checked' : ''} ${game.reachable ? '' : 'disabled'}>
            ${cover
              ? `<img class="br-cover" src="${esc(cover)}" alt="">`
              : `<span class="br-cover br-initial">${esc(initial)}</span>`}
            <span class="br-game-meta">
              <span class="br-game-title">
                <b title="${esc(game.name)}">${esc(game.name)}</b>
                ${origin ? `<span class="badge dim">${esc(origin)}</span>` : ''}
                ${game.reachable ? '' : `<span class="badge warn">${t('batchRestoreUnreachable')}</span>`}
              </span>
              <span class="br-game-path" title="${esc(prettyPath(game.targetDirectory))}">${esc(prettyPath(game.targetDirectory))}</span>
            </span>
          </label>
        </div>
        <div class="br-item-chips">
          ${(game.items || []).map((item) => {
            const checked = game.reachable && isGameItemChecked(model, game.id, item.category);
            return `
              <label class="br-item-chip ${checked ? 'checked' : ''} ${game.reachable ? '' : 'disabled'}">
                <input type="checkbox" data-br-game-item="${esc(game.id)}" data-cat="${esc(item.category)}"
                  ${checked ? 'checked' : ''} ${game.reachable ? '' : 'disabled'}>
                <span>${esc(categoryLabel(item.category))}</span>
                ${item.version ? `<small>${esc(item.version)}</small>` : ''}
                ${item.legacy ? `<small>2.x</small>` : ''}
              </label>`;
          }).join('')}
        </div>
      </div>`;
  }).join('');

  modal.innerHTML = `
    <header class="modal-head">
      <div>
        <h2 id="br-title">${t('batchRestoreTitle')}</h2>
        <p class="muted">${esc(t('batchRestoreSubtitle', {
          games: model.games.length,
          items: summary.totalSelectable,
        }))}</p>
      </div>
      <button class="icon-btn" data-br-close type="button" aria-label="${esc(t('close'))}">×</button>
    </header>

    <div class="br-toolbar">
      <label class="br-cat-pill br-all-pill ${summary.selectedCount > 0 ? 'active' : ''}">
        <input type="checkbox" data-br-all ${summary.allChecked ? 'checked' : ''} ${summary.totalSelectable === 0 ? 'disabled' : ''}>
        <span>${t('batchRestoreSelectAll')}</span>
      </label>
      <div class="br-cats">${categoryPills}</div>
    </div>

    ${summary.unreachableGamesCount > 0
      ? `<p class="br-offline-note">${esc(t('batchRestoreOfflineNote', { count: summary.unreachableGamesCount }))}</p>`
      : ''}

    <div class="br-scroll">
      ${systemSection}
      ${model.games.length ? `
        <section class="br-section">
          <div class="br-section-title">${t('batchRestoreGamesSection')}</div>
          <div class="br-list">${gameCards}</div>
        </section>` : ''}
    </div>

    <footer class="modal-foot">
      <span class="muted br-count" data-br-summary>${esc(t('batchRestoreSelectedSummary', {
        items: summary.selectedCount,
        games: summary.selectedGamesCount,
      }))}</span>
      <div class="foot-actions">
        <button class="btn" data-br-close type="button">${t('cancel')}</button>
        <button class="btn danger" data-br-start type="button" ${summary.selectedCount === 0 ? 'disabled' : ''}>${esc(t('batchRestoreStart', { count: summary.selectedCount }))}</button>
      </div>
    </footer>`;

  syncIndeterminate(modal, model);

  modal.onchange = (event) => {
    const input = event.target;
    if (!(input instanceof HTMLInputElement) || input.type !== 'checkbox') return;
    if ('brAll' in input.dataset) {
      toggleAll(model, input.checked);
    } else if (input.dataset.brCat) {
      toggleCategory(model, input.dataset.brCat, input.checked);
    } else if (input.dataset.brGame) {
      toggleGame(model, input.dataset.brGame, input.checked);
    } else if (input.dataset.brGameItem) {
      toggleGameItem(model, input.dataset.brGameItem, input.dataset.cat, input.checked);
    } else if (input.dataset.brSys) {
      toggleSystemItem(model, input.dataset.brSys, Number(input.dataset.adapter || 0), input.checked);
    } else {
      return;
    }
    syncSelectionDom(modal, model);
  };

  modal.querySelector('[data-br-start]').onclick = () => onStart();
  modal.querySelector('[data-br-close]')?.addEventListener('click', () => onClose());
}

function syncIndeterminate(modal, model) {
  const summary = getSummaryCounts(model);
  const allBox = modal.querySelector('[data-br-all]');
  if (allBox) {
    allBox.checked = summary.allChecked;
    allBox.indeterminate = summary.indeterminate;
  }
  for (const stat of getCategoryStats(model)) {
    const box = modal.querySelector(`[data-br-cat="${CSS.escape(stat.category)}"]`);
    if (box) {
      box.checked = stat.allChecked;
      box.indeterminate = stat.indeterminate;
    }
  }
  for (const game of model.games) {
    const gState = getGameState(model, game);
    const box = modal.querySelector(`[data-br-game="${CSS.escape(game.id)}"]`);
    if (box) {
      box.checked = gState.allChecked;
      box.indeterminate = gState.indeterminate;
    }
  }
}

function syncSelectionDom(modal, model) {
  const summary = getSummaryCounts(model);
  const allPill = modal.querySelector('.br-all-pill');
  if (allPill) allPill.classList.toggle('active', summary.selectedCount > 0);

  for (const stat of getCategoryStats(model)) {
    const box = modal.querySelector(`[data-br-cat="${CSS.escape(stat.category)}"]`);
    if (!box) continue;
    const pill = box.closest('.br-cat-pill');
    if (pill) {
      pill.classList.toggle('active', stat.selected > 0);
      const countNode = pill.querySelector('small');
      if (countNode) countNode.textContent = `${stat.selected}/${stat.total}`;
    }
  }

  for (const sys of model.systemItems) {
    const adapterIndex = sys.adapterIndex ?? 0;
    const box = modal.querySelector(`[data-br-sys="${CSS.escape(sys.category)}"][data-adapter="${adapterIndex}"]`);
    if (!box) continue;
    const checked = isSystemItemChecked(model, sys.category, adapterIndex);
    box.checked = checked;
    box.closest('.br-sys-card')?.classList.toggle('checked', checked);
  }

  for (const game of model.games) {
    const gState = getGameState(model, game);
    const card = modal.querySelector(`[data-game-card="${CSS.escape(game.id)}"]`);
    if (card) card.classList.toggle('checked', gState.selected > 0);
    for (const item of game.items || []) {
      const box = modal.querySelector(
        `[data-br-game-item="${CSS.escape(game.id)}"][data-cat="${CSS.escape(item.category)}"]`,
      );
      if (!box) continue;
      const checked = game.reachable && isGameItemChecked(model, game.id, item.category);
      box.checked = checked;
      box.closest('.br-item-chip')?.classList.toggle('checked', checked);
    }
  }

  syncIndeterminate(modal, model);

  const summaryNode = modal.querySelector('[data-br-summary]');
  if (summaryNode) {
    summaryNode.textContent = t('batchRestoreSelectedSummary', {
      items: summary.selectedCount,
      games: summary.selectedGamesCount,
    });
  }
  const startBtn = modal.querySelector('[data-br-start]');
  if (startBtn) {
    startBtn.disabled = summary.selectedCount === 0;
    startBtn.textContent = t('batchRestoreStart', { count: summary.selectedCount });
  }
}

async function runRestore(modal, model, { setRunning, setTimer, stopPolling, onClose, onDone }) {
  const targets = buildExecuteTargets(model);
  if (!targets.length) return;

  setRunning(true);
  modal.onchange = null;
  modal.innerHTML = `
    <header class="modal-head">
      <div>
        <h2 id="br-title">${t('batchRestoreRunningTitle')}</h2>
        <p class="muted" data-br-progress-text>${esc(t('batchRestoreProgress', { done: 0, total: targets.length }))}</p>
      </div>
    </header>
    <div class="asset-progress"><i data-br-bar style="width:4%"></i></div>
    <p class="hint">${t('batchRestoreRunningHint')}</p>
    <footer class="modal-foot">
      <span></span>
      <div class="foot-actions">
        <button class="btn" data-br-cancel type="button">${t('cancel')}</button>
      </div>
    </footer>`;

  const cancelBtn = modal.querySelector('[data-br-cancel]');
  cancelBtn.onclick = async () => {
    cancelBtn.disabled = true;
    cancelBtn.textContent = t('cancelling');
    try {
      await call('operation.cancel');
    } catch {}
  };

  let polling = false;
  const poll = async () => {
    if (polling) return;
    polling = true;
    try {
      const reply = await call('operation.progress');
      const progress = reply.progress || reply;
      if (progress.active && progress.kind === 'batchRestore') {
        const done = Number(progress.done || 0);
        const total = Number(progress.total || targets.length);
        const pct = total > 0 ? Math.max(4, Math.min(100, Math.round((done / total) * 100))) : 4;
        const textNode = modal.querySelector('[data-br-progress-text]');
        const barNode = modal.querySelector('[data-br-bar]');
        if (textNode) textNode.textContent = t('batchRestoreProgress', { done, total });
        if (barNode) barNode.style.width = `${pct}%`;
      }
    } catch {
      // Best-effort progress polling.
    } finally {
      polling = false;
    }
  };
  setTimer(setInterval(poll, 350));

  let report;
  try {
    report = await call('batchRestore.execute', { items: targets });
  } catch (error) {
    stopPolling();
    setRunning(false);
    renderInspectError(modal, error, onClose);
    return;
  }

  stopPolling();
  setRunning(false);
  renderBatchRestoreReport(modal, report);
  try {
    await onDone?.();
  } catch {}
}
