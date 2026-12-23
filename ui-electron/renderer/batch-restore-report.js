import { call, confirmAction, esc, prettyPath, toast } from './core.js';
import { formatErrorMessage } from './error-format.js';
import { t } from './l10n.js';
import { summarizeExecution } from './batch-restore-state.js';

export function categoryLabel(category) {
  return ({
    framegen: t('navFrameGeneration'),
    'smooth-motion': t('navSmoothMotion'),
    dlss5: t('navDlss5'),
    anr: t('navAnr'),
    frayxel: t('navFrayxel'),
    reframework: t('batchRestoreCatReframework'),
    'gpu-spoof': t('gpuSpoofTitle'),
  }[category] || category);
}

function statusBadge(status) {
  const map = {
    restored: { cls: 'ok', label: t('batchRestoreStatusRestored') },
    conflict: { cls: 'warn', label: t('batchRestoreStatusConflict') },
    failed: { cls: 'danger', label: t('batchRestoreStatusFailed') },
    skipped: { cls: 'dim', label: t('batchRestoreStatusSkipped') },
    cancelled: { cls: 'dim', label: t('batchRestoreStatusCancelled') },
  };
  const info = map[status] || { cls: 'dim', label: status };
  return `<span class="badge ${info.cls}">${esc(info.label)}</span>`;
}

export function renderBatchRestoreReport(modal, report) {
  const counts = summarizeExecution(report);
  const results = Array.isArray(report.results) ? report.results : [];

  const summaryChips = [
    `<span class="badge ok">${esc(t('batchRestoreSummaryRestored', { count: counts.restored }))}</span>`,
    counts.conflict > 0
      ? `<span class="badge warn">${esc(t('batchRestoreSummaryConflict', { count: counts.conflict }))}</span>`
      : '',
    counts.failed > 0
      ? `<span class="badge danger">${esc(t('batchRestoreSummaryFailed', { count: counts.failed }))}</span>`
      : '',
    counts.skipped > 0
      ? `<span class="badge dim">${esc(t('batchRestoreSummarySkipped', { count: counts.skipped }))}</span>`
      : '',
    counts.cancelled > 0
      ? `<span class="badge dim">${esc(t('batchRestoreSummaryCancelled', { count: counts.cancelled }))}</span>`
      : '',
  ].filter(Boolean).join('');

  const rows = results.map((entry) => {
    const label = categoryLabel(entry.category);
    const title = entry.category === 'gpu-spoof' ? label : `${entry.gameName} · ${label}`;
    let detail = '';
    if (entry.status === 'restored') {
      detail = entry.category === 'gpu-spoof'
        ? t('batchRestoreSpoofDone')
        : (entry.restoredFiles || entry.removedFiles
          ? t('batchRestoreFilesDone', { restored: entry.restoredFiles, removed: entry.removedFiles })
          : t('batchRestoreCleanDone'));
    } else if (entry.status === 'conflict') {
      detail = t('batchRestoreConflictDetail', { files: (entry.conflicts || []).join(', ') });
    } else if (entry.errorCode) {
      detail = formatErrorMessage({
        command: entry.category === 'gpu-spoof' ? 'gpuSpoof.restore' : 'batchRestore.execute',
        payload: { targetDir: entry.targetDir || '' },
        error: { code: entry.errorCode, context: entry.errorContext || [] },
        t,
        prettyPath,
      });
    }
    const showOpen = Boolean(entry.targetDir && (entry.status === 'conflict' || entry.status === 'failed'));
    return `
      <div class="br-result-row">
        <div class="br-result-main">
          <div class="br-result-head">
            <b>${esc(title)}</b>
            ${statusBadge(entry.status)}
          </div>
          ${detail ? `<p class="br-result-detail ${entry.status === 'failed' || entry.status === 'conflict' ? 'warn' : ''}">${esc(detail)}</p>` : ''}
          ${entry.targetDir ? `<code>${esc(prettyPath(entry.targetDir))}</code>` : ''}
        </div>
        ${showOpen
          ? `<button class="btn small" data-br-open="${esc(entry.targetDir)}" type="button">${t('openFolder')}</button>`
          : ''}
      </div>`;
  }).join('');

  modal.innerHTML = `
    <header class="modal-head">
      <div>
        <h2 id="br-title">${t('batchRestoreDoneTitle')}</h2>
        <div class="br-summary-chips">${summaryChips}</div>
      </div>
      <button class="icon-btn" data-br-close type="button" aria-label="${esc(t('close'))}">×</button>
    </header>
    ${counts.rebootRequired ? `
      <div class="br-reboot-banner">
        <span>${t('batchRestoreRebootNotice')}</span>
        <button class="btn small warn" data-br-reboot type="button">${t('batchRestoreRebootNow')}</button>
      </div>` : ''}
    <div class="br-results">${rows}</div>
    <footer class="modal-foot">
      <span></span>
      <div class="foot-actions">
        <button class="btn primary" data-br-close type="button">${t('batchRestoreDoneBtn')}</button>
      </div>
    </footer>`;

  modal.querySelectorAll('[data-br-open]').forEach((button) => {
    button.onclick = () => call('openPath', { path: button.dataset.brOpen }).catch((e) => toast(e.message, 'error'));
  });
  const rebootBtn = modal.querySelector('[data-br-reboot]');
  if (rebootBtn) {
    rebootBtn.onclick = async () => {
      const ok = await confirmAction({
        title: t('batchRestoreRebootNow'),
        body: t('batchRestoreRebootConfirm'),
        confirmLabel: t('batchRestoreRebootNow'),
        cancelLabel: t('cancel'),
        danger: true,
      });
      if (!ok) return;
      await call('restartComputer').catch((e) => toast(e.message, 'error'));
    };
  }
  modal.querySelector('[data-br-close]')?.focus?.();
}
