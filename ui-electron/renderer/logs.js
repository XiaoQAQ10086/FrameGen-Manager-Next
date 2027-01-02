import { $, call, esc, state, syncSegmentedIndicator, toast } from './core.js';
import { t } from './l10n.js';
import { renderFeedback } from './feedback.js';

let serial = 0;
let allEntries = [];
let levelFilter = 'all';
let query = '';

export async function renderLogs(root) {
  const current = ++serial;
  levelFilter = 'all';
  query = '';
  root.innerHTML = `
    <section class="page">
      <header class="listhead">
        <div class="lh-text">
          <h1>${t('navLogs')}</h1>
          <div class="sub">${t('logsSubtitle')}</div>
        </div>
        <div class="lh-actions">
          <button class="btn" data-action="open" type="button">${t('logsOpenFolder')}</button>
          <button class="btn" data-action="clear" type="button">${t('logsClear')}</button>
          <button class="btn scan" data-action="export" type="button">${t('diagnosticsExport')}</button>
        </div>
      </header>
      <section class="panel feedback-panel" data-role="feedback"></section>
      <div class="log-toolbar">
        <div class="log-filters" role="group" aria-label="Log level filter">
          <span class="seg-indicator" aria-hidden="true"></span>
          <button class="log-filter-btn active" data-filter="all" type="button">${t('logsFilterAll')}</button>
          <button class="log-filter-btn" data-filter="warn" type="button">${t('logsFilterWarn')}</button>
          <button class="log-filter-btn" data-filter="error" type="button">${t('logsFilterError')}</button>
        </div>
        <input class="log-search" type="search" data-role="log-search" placeholder="${esc(t('logsSearchPlaceholder'))}" aria-label="${esc(t('logsSearchPlaceholder'))}" />
        <button class="btn small" data-action="refresh" type="button">${t('logsRefresh')}</button>
        <button class="btn small" data-action="copy" type="button">${t('logsCopy')}</button>
      </div>
      <pre class="log-box" data-role="log">${t('logsReading')}</pre>
    </section>`;
  renderFeedback(root);
  bind(root);
  requestAnimationFrame(() => syncSegmentedIndicator($('.log-filters', root), { instant: true }));
  await load(root, current);
  if (current === serial && state.section === 'logs') root.dataset.ready = '1';
}

function parseLine(line) {
  try {
    const value = JSON.parse(line);
    const raw = value.ts;
    const date = typeof raw === 'number' || /^\d+$/.test(String(raw ?? ''))
      ? new Date(Number(raw || 0))
      : new Date(raw);
    const stamp = Number.isNaN(date.getTime())
      ? '--:--:--'
      : `${String(date.getHours()).padStart(2, '0')}:${String(date.getMinutes()).padStart(2, '0')}:${String(date.getSeconds()).padStart(2, '0')}`;
    const level = String(value.level || 'info').toLowerCase();
    const fields = Object.entries(value.fields || {})
      .map(([key, item]) => `${key}=${item}`)
      .join('  ');
    return {
      level,
      text: `${stamp}  ${level.toUpperCase().padEnd(5)}  ${value.message || ''}${fields ? `  ${fields}` : ''}`,
    };
  } catch {
    return { level: 'info', text: line };
  }
}

function filteredText() {
  const needle = query.trim().toLowerCase();
  const visible = allEntries.filter((entry) => {
    if (levelFilter === 'error' && entry.level !== 'error') return false;
    if (levelFilter === 'warn' && entry.level !== 'warn' && entry.level !== 'error') return false;
    if (needle && !entry.text.toLowerCase().includes(needle)) return false;
    return true;
  });
  return visible.map((entry) => entry.text).join('\n');
}

function renderBox(root) {
  const box = $('[data-role="log"]', root);
  if (!box) return;
  const text = filteredText();
  box.textContent = text || t('logsEmpty');
  requestAnimationFrame(() => {
    if (box.isConnected) box.scrollTop = box.scrollHeight;
  });
}

async function load(root, current = serial) {
  try {
    const reply = await call('logs.tail', { maxLines: 800 });
    if (current !== serial || state.section !== 'logs') return;
    allEntries = (reply.lines || []).map(parseLine);
    renderBox(root);
  } catch (error) {
    if (current !== serial || state.section !== 'logs') return;
    const box = $('[data-role="log"]', root);
    if (box) box.textContent = error.message;
  }
}

let searchTimer = null;

function bind(root) {
  root.oninput = (event) => {
    if (event.target.matches('[data-role="log-search"]')) {
      query = event.target.value || '';
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => {
        if (state.section === 'logs') renderBox(root);
      }, 100);
    }
  };
  root.onclick = async (event) => {
    const filterBtn = event.target.closest('[data-filter]');
    if (filterBtn) {
      levelFilter = filterBtn.dataset.filter;
      for (const btn of root.querySelectorAll('[data-filter]')) {
        btn.classList.toggle('active', btn === filterBtn);
      }
      syncSegmentedIndicator(filterBtn.closest('.log-filters'));
      renderBox(root);
      return;
    }
    const target = event.target.closest('[data-action]');
    if (!target) return;
    try {
      if (target.dataset.action === 'open') {
        await call('openFolder', { which: 'logs' });
      } else if (target.dataset.action === 'refresh') {
        await load(root, serial);
      } else if (target.dataset.action === 'copy') {
        const text = filteredText();
        await navigator.clipboard.writeText(text);
        toast(t('logsCopied'));
      } else if (target.dataset.action === 'clear') {
        const reply = await call('logs.clear');
        await load(root, serial);
        toast(reply.removed > 0
          ? t('logsCleared', { count: reply.removed })
          : t('logsNothingCleared'));
      } else if (target.dataset.action === 'export') {
        const reply = await call('diagnostics.export', {});
        if (reply.cancelled) return;
        toast(reply.ok ? t('diagnosticsSaved', { path: reply.path || '' }) : t('diagnosticsFailed'));
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}
