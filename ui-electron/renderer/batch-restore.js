import { call, esc } from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';
import { renderBatchRestoreReport } from './batch-restore-report.js';
import {
  batchRestoreEmptyHtml,
  batchRestoreErrorHtml,
  batchRestoreRunningHtml,
  batchRestoreSelectionHtml,
  batchRestoreShellHtml,
} from './batch-restore-view.js';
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
    html: batchRestoreShellHtml(),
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
      renderEmpty(modal);
      return;
    }
    renderSelection(modal, model, {
      onStart: () => runRestore(modal, model, {
        setRunning: (value) => { running = value; },
        setTimer: (timer) => { stopPolling(); progressTimer = timer; },
        stopPolling,
        onDone,
      }),
    });
  } catch (error) {
    renderInspectError(modal, error);
  }
}

function setContent(modal, subtitle, html) {
  const sub = modal.querySelector('[data-br-subtitle]');
  const slot = modal.querySelector('[data-br-content]');
  if (sub && slot) {
    sub.textContent = subtitle;
    slot.innerHTML = html;
    return;
  }
  modal.innerHTML = `
    <header class="modal-head">
      <div>
        <h2 id="br-title">${t('batchRestoreTitle')}</h2>
        <p class="muted" data-br-subtitle>${esc(subtitle)}</p>
      </div>
      <button class="icon-btn" data-br-close type="button" aria-label="${esc(t('close'))}">×</button>
    </header>
    <div data-br-content style="display:contents">${html}</div>`;
}

function renderEmpty(modal) {
  setContent(modal, t('batchRestoreSubtitleEmpty'), batchRestoreEmptyHtml());
  modal.querySelector('[data-br-close]')?.focus?.();
}

function renderInspectError(modal, error) {
  setContent(modal, '', batchRestoreErrorHtml(error));
  modal.querySelector('[data-br-close]')?.focus?.();
}

function renderSelection(modal, model, { onStart }) {
  const { subtitle, html } = batchRestoreSelectionHtml(model);
  setContent(modal, subtitle, html);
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

async function runRestore(modal, model, { setRunning, setTimer, stopPolling, onDone }) {
  const targets = buildExecuteTargets(model);
  if (!targets.length) return;

  setRunning(true);
  modal.onchange = null;
  modal.innerHTML = batchRestoreRunningHtml(targets.length);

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
    renderInspectError(modal, error);
    return;
  }

  stopPolling();
  setRunning(false);
  renderBatchRestoreReport(modal, report);
  try {
    await onDone?.();
  } catch {}
}
