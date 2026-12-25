import { esc, prettyPath, state } from './core.js';
import { t } from './l10n.js';
import { categoryLabel } from './batch-restore-report.js';
import {
  getCategoryStats,
  getGameState,
  getSummaryCounts,
  isGameItemChecked,
  isSystemItemChecked,
} from './batch-restore-state.js';

function originLabel(origin) {
  if (origin === 'removed') return t('batchRestoreOriginRemoved');
  if (origin === 'orphaned') return t('batchRestoreOriginOrphaned');
  return '';
}

export function batchRestoreShellHtml() {
  return `
    <section class="modal batch-restore-modal" role="dialog" aria-modal="true" aria-labelledby="br-title">
      <header class="modal-head">
        <div>
          <h2 id="br-title">${t('batchRestoreTitle')}</h2>
          <p class="muted" data-br-subtitle>${t('batchRestoreScanning')}</p>
        </div>
        <button class="icon-btn" data-br-close type="button" aria-label="${esc(t('close'))}">×</button>
      </header>
      <div data-br-content style="display:contents">
        <div class="br-body"><div class="br-empty">${t('batchRestoreScanning')}</div></div>
      </div>
    </section>`;
}

export function batchRestoreEmptyHtml() {
  return `
    <div class="br-empty">${t('batchRestoreEmpty')}</div>
    <footer class="modal-foot">
      <span></span>
      <div class="foot-actions">
        <button class="btn primary" data-br-close type="button">${t('close')}</button>
      </div>
    </footer>`;
}

export function batchRestoreErrorHtml(error) {
  return `
    <p class="asset-warning">${esc(error?.message || t('errUnknown'))}</p>
    <footer class="modal-foot">
      <span></span>
      <div class="foot-actions">
        <button class="btn" data-br-close type="button">${t('close')}</button>
      </div>
    </footer>`;
}

export function batchRestoreRunningHtml(total) {
  return `
    <header class="modal-head">
      <div>
        <h2 id="br-title">${t('batchRestoreRunningTitle')}</h2>
        <p class="muted" data-br-progress-text>${esc(t('batchRestoreProgress', { done: 0, total }))}</p>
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
}

export function batchRestoreSelectionHtml(model) {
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

  return {
    subtitle: t('batchRestoreSubtitle', {
      games: model.games.length,
      items: summary.totalSelectable,
    }),
    html: `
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
      </footer>`,
  };
}
