import { esc } from './core.js';
import { t } from './l10n.js';

export function modelPanelMarkup(modelStatus) {
  const models = modelStatus?.models || [];
  const activeId = modelStatus?.activeId;
  const present = Boolean(modelStatus?.present);
  const active = models.find((model) => model.id === activeId) || null;
  const bytes = active?.size || 0;
  const size = present
    ? (bytes < 1024 * 1024 ? `${Math.max(1, Math.round(bytes / 1024))} KB` : `${Math.round(bytes / 1024 / 1024)} MB`)
    : '';
  return `
    <section class="panel model-panel">
      <div class="ctitle">${t('dlss5ModelTitle')}</div>
      ${present ? '' : `<p class="model-warning">${t('dlss5ModelWarning')}</p>`}
      ${present ? '' : `<div class="model-downloads">
        <button class="btn wide" data-action="download-quark" type="button">${t('dlss5ModelQuark')}</button>
        <button class="btn wide" data-action="download-baidu" type="button">${t('dlss5ModelBaidu')}</button>
      </div>`}
      <div class="select-wrap"><select class="model-select" data-role="model-select" aria-label="${esc(t('dlss5ModelTitle'))}" ${models.length ? '' : 'disabled'}>
        ${models.length
          ? models.map((model) => `<option value="${esc(model.id)}" ${model.id === activeId ? 'selected' : ''}>${esc(model.name)}</option>`).join('')
          : `<option>${t('dlss5ModelNone')}</option>`}
      </select></div>
      ${present ? `<span class="muted small">${esc(size)}</span>` : ''}
      <div class="model-actions">
        <button class="btn wide" data-action="import-model" type="button">${present ? t('dlss5ModelReplace') : t('dlss5ModelImport')}</button>
        <button class="btn wide" data-action="open-model" type="button">${t('openFolder')}</button>
        ${present ? `<button class="btn wide danger" data-action="delete-model" type="button">${t('dlss5ModelDelete')}</button>` : ''}
      </div>
      <p class="hint">${t('dlss5ModelHint')}</p>
    </section>`;
}
