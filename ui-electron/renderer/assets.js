import { $, call, esc, markModesDirty, prettyPath, state } from './core.js';
import { formatErrorMessage } from './error-format.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';

const FAMILY_KEYS = {
  'framegen.sm86': 'assetFamilyFramegen',
  framegen: 'assetFamilyFramegen',
  'smooth-motion': 'assetFamilySmoothMotion',
  dlss5: 'assetFamilyDlss5',
  anr: 'assetFamilyAnr',
  frayxel: 'assetFamilyFrayxel',
  reframework: 'assetFamilyReframework',
};

function familyLabel(family) {
  const key = FAMILY_KEYS[String(family || '').toLowerCase()];
  return key ? t(key) : String(family || '');
}

function normalizePath(path) {
  return String(path || '')
    .replace(/\//g, '\\')
    .replace(/\\+$/, '')
    .toLowerCase();
}

function gameForTarget(target) {
  const key = normalizePath(target);
  return state.games.find((game) => normalizePath(game.targetDirectory) === key);
}

function gameForItem(item) {
  const game = gameForTarget(item.targetDirectory);
  return {
    id: game?.id,
    name: game?.name || String(item.targetDirectory || '').split(/[\\/]/).filter(Boolean).pop() || '',
    cover: game ? state.covers[game.id] : '',
  };
}

async function loadReportCovers(report) {
  if (state.settings?.showCovers === false) return;
  const ids = new Set();
  for (const item of [...(report.cleared || []), ...(report.upgraded || []), ...(report.failed || [])]) {
    const game = gameForItem(item);
    if (game.id && !state.covers[game.id]) ids.add(game.id);
  }
  await Promise.all(
    [...ids].map(async (id) => {
      try {
        const cover = await call('cover', { gameId: id });
        if (cover.url) state.covers[id] = cover.url;
      } catch {
        // The generated initial remains a usable fallback.
      }
    }),
  );
}

function coverNode(game) {
  if (game.cover) {
    return `<img class="asset-game-cover" src="${esc(game.cover)}" alt="" loading="lazy" />`;
  }
  return `<span class="asset-game-cover asset-game-cover-ph" aria-hidden="true">${esc(game.name.slice(0, 1))}</span>`;
}

function groupRows(items) {
  return items
    .map((item) => {
      const game = gameForItem(item);
      return `
        <div class="asset-update-group">
          ${coverNode(game)}
          <span class="asset-update-copy">
            <b>${esc(game.name)}</b>
            <span class="muted small">${esc(familyLabel(item.family))}</span>
          </span>
        </div>`;
    })
    .join('');
}

function failedRows(items) {
  return items
    .map((item) => {
      const game = gameForItem(item);
      const message = formatErrorMessage({
        command: 'assets.reconcile',
        payload: { targetDir: item.targetDirectory || '' },
        error: {
          code: item.code || 'Internal',
          context: [
            ['path', item.targetDirectory || ''],
            ['reason', item.reason || ''],
          ],
        },
        t,
        prettyPath,
      });
      return `
        <div class="asset-update-group">
          ${coverNode(game)}
          <span class="asset-update-copy">
            <b>${esc(game.name)}</b>
            <span class="muted small">${esc(familyLabel(item.family))} · ${esc(message)}</span>
          </span>
        </div>`;
    })
    .join('');
}

export function showAssetReport(report) {
  const cleared = report.cleared || [];
  const upgraded = report.upgraded || [];
  const failed = report.failed || [];
  if (!cleared.length && !upgraded.length && !failed.length) return false;
  const { overlay, close } = openModal({
    html: `
    <section class="modal confirm-modal asset-update-modal" role="dialog" aria-modal="true">
      <header class="modal-head"><h2>${t('assetUpdateTitle')}</h2></header>
      ${upgraded.length ? `<p class="hint">${t('assetUpdateUpgradedHint')}</p>
        <div class="asset-update-groups">${groupRows(upgraded)}</div>` : ''}
      ${cleared.length ? `<p class="hint">${t('assetUpdateCleared', { count: cleared.length })}</p>
        <div class="asset-update-groups">${groupRows(cleared)}</div>` : ''}
      ${failed.length ? `<p class="hint danger">${t('assetUpdateFailed', { count: failed.length })}</p>
        <div class="asset-update-groups">${failedRows(failed)}</div>` : ''}
      <footer class="modal-foot">
        <span></span>
        <div class="foot-actions"><button class="btn success" data-asset-close type="button">${t('assetUpdateClose')}</button></div>
      </footer>
    </section>`,
  });
  overlay.querySelector('[data-asset-close]').onclick = close;
  return true;
}

export async function checkAssetUpdates() {
  try {
    const report = await call('assets.reconcile');
    const mutated = Boolean(report.cleared?.length || report.upgraded?.length);
    if (mutated) markModesDirty();
    if (!mutated && !report.failed?.length) {
      return false;
    }
    await loadReportCovers(report);
    const present = (attempt = 0) => {
      if (document.querySelector('.overlay')) {
        if (attempt < 120) setTimeout(() => present(attempt + 1), 1000);
        return;
      }
      showAssetReport(report);
    };
    present();
    return mutated;
  } catch {
    return false;
  }
}
