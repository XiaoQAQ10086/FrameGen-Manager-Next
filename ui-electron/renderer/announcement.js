import { $, call, esc, state } from './core.js';
import { language, t } from './l10n.js';
import { openModal } from './modal.js';
import {
  BUILTIN_ANNOUNCEMENTS,
  getAnnouncementById,
  getAnnouncements,
  getLatestAnnouncement,
  syncRemoteAnnouncements,
} from './announcement-store.js';

export const ANNOUNCEMENTS = BUILTIN_ANNOUNCEMENTS;

export function latestAnnouncement() {
  return getLatestAnnouncement();
}

const HIDDEN_KEY = 'fgm-announcement-hidden';
const COLLAPSED_KEY = 'fgm-announcement-collapsed';
let dialogOpen = false;
let timelineOpen = false;

function text(value) {
  if (value == null) return '';
  if (typeof value === 'string') return value;
  return value[language()] ?? value.zh ?? value.en ?? '';
}

function list(value) {
  if (Array.isArray(value)) return value;
  if (!value || typeof value !== 'object') return [];
  return value[language()] ?? value.zh ?? value.en ?? [];
}

function inline(value) {
  return esc(String(value ?? '')).replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');
}

function formatDate(value) {
  if (!value) return '';
  const [datePart] = String(value).split('T');
  const [year, month, day] = datePart.split('-').map(Number);
  if (!year || !month || !day) return String(value);
  const date = new Date(year, month - 1, day);
  if (Number.isNaN(date.getTime())) return String(value);
  return new Intl.DateTimeFormat(language() === 'zh' ? 'zh-CN' : 'en-US', {
    year: 'numeric',
    month: 'long',
    day: 'numeric',
  }).format(date);
}

function isHiddenForSession() {
  const latest = latestAnnouncement();
  if (!latest) return true;
  try {
    return sessionStorage.getItem(HIDDEN_KEY) === latest.id;
  } catch {
    return false;
  }
}

function markSeen(id) {
  const latest = latestAnnouncement();
  if (!id || !latest?.id || id !== latest.id) return;
  state.settings = { ...state.settings, announcementSeen: id };
  document.querySelector('.announcement-bar-dot')?.remove();
  call('settings.set', state.settings).catch(() => {});
}

function renderSections(announcement) {
  return (announcement.sections || [])
    .map((section) => {
      const heading = text(section.heading);
      const body = text(section.body);
      const bullets = list(section.bullets).filter(Boolean);
      return `
        <section class="announcement-section">
          ${heading ? `<h3>${esc(heading)}</h3>` : ''}
          ${body ? `<p>${inline(body)}</p>` : ''}
          ${bullets.length ? `<ul>${bullets.map((item) => `<li>${inline(item)}</li>`).join('')}</ul>` : ''}
        </section>`;
    })
    .join('');
}

function renderImages(announcement) {
  const images = (announcement.images || []).filter(
    (image) =>
      typeof image.src === 'string' &&
      /^announcement\/[A-Za-z0-9._-]+$/.test(image.src),
  );
  if (!images.length) return '';
  return `
    <div class="announcement-images">
      ${images
        .map(
          (image) => `
        <figure class="announcement-figure ${image.layout === 'portrait' ? 'portrait' : 'wide'}">
          <img src="${esc(image.src)}" alt="${esc(text(image.alt))}" width="${Number(image.width) || ''}" height="${Number(image.height) || ''}" loading="lazy" decoding="async" />
          ${text(image.caption) ? `<figcaption>${inline(text(image.caption))}</figcaption>` : ''}
        </figure>`,
        )
        .join('')}
    </div>`;
}

function renderLinks(announcement) {
  const links = (announcement.links || []).filter(
    (link) => typeof link.url === 'string' && /^https:\/\//i.test(link.url),
  );
  if (!links.length) return '';
  return `
    <div class="announcement-links">
      ${links
        .map(
          (link) =>
            `<button class="btn small" type="button" data-announcement-link="${esc(link.url)}">${esc(text(link.label))}<span aria-hidden="true">↗</span></button>`,
        )
        .join('')}
    </div>`;
}

export function openAnnouncement(target = latestAnnouncement()) {
  const announcement = target || latestAnnouncement();
  if (!announcement?.id || dialogOpen) return false;
  dialogOpen = true;
  const { overlay, close } = openModal({
    html: `
    <section class="modal announcement-modal" role="dialog" aria-modal="true" aria-labelledby="announcement-title">
      <header class="announcement-head">
        <div class="announcement-mark" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="22" height="22"><path d="M4 10v4a2 2 0 0 0 2 2h2l5 4V4L8 8H6a2 2 0 0 0-2 2Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><path d="M17 9a4 4 0 0 1 0 6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>
        </div>
        <div class="announcement-heading">
          <span class="announcement-kicker">${esc(announcement.version || '')}${announcement.publishedAt ? `${announcement.version ? ' · ' : ''}${esc(formatDate(announcement.publishedAt))}` : ''}</span>
          <h2 id="announcement-title">${inline(text(announcement.title))}</h2>
        </div>
        <button class="icon-btn" data-announcement-close type="button" aria-label="${esc(t('announcementClose'))}">✕</button>
      </header>
      <p class="announcement-summary">${inline(text(announcement.summary))}</p>
      <div class="announcement-body">${renderSections(announcement)}${renderImages(announcement)}</div>
      ${renderLinks(announcement)}
      <footer class="modal-foot announcement-foot">
        <span class="muted small">${esc(t('announcementOnceHint'))}</span>
        <button class="btn success" data-announcement-confirm type="button">${esc(t('announcementConfirm'))}</button>
      </footer>
    </section>`,
    onClose: () => {
      if (!dialogOpen) return;
      dialogOpen = false;
      markSeen(announcement.id);
    },
  });
  const body = $('.announcement-body', overlay);
  if (body) body.scrollTop = 0;

  $('[data-announcement-close]', overlay).onclick = close;
  $('[data-announcement-confirm]', overlay).onclick = close;
  overlay.querySelectorAll('[data-announcement-link]').forEach((button) => {
    button.onclick = () => window.fgm.openUrl(button.dataset.announcementLink);
  });
  return true;
}

export function openAnnouncementTimeline() {
  const announcements = getAnnouncements();
  if (!announcements.length || timelineOpen) return false;
  timelineOpen = true;
  const { overlay, close } = openModal({
    html: `
    <section class="modal announcement-timeline-modal" role="dialog" aria-modal="true" aria-labelledby="announcement-timeline-title">
      <header class="announcement-head">
        <div class="announcement-mark" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="22" height="22"><path d="M6 3v18M6 7h6M6 12h9M6 17h5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/><circle cx="16" cy="7" r="2.2" fill="none" stroke="currentColor" stroke-width="1.6"/><circle cx="18" cy="17" r="2.2" fill="none" stroke="currentColor" stroke-width="1.6"/></svg>
        </div>
        <div class="announcement-heading">
          <span class="announcement-kicker">${esc(t('announcementTimelineKicker'))}</span>
          <h2 id="announcement-timeline-title">${esc(t('announcementTimelineTitle'))}</h2>
        </div>
        <button class="icon-btn" data-timeline-close type="button" aria-label="${esc(t('announcementClose'))}">✕</button>
      </header>
      <p class="announcement-summary">${esc(t('announcementTimelineHint', { count: announcements.length }))}</p>
      <div class="announcement-timeline">
        ${announcements
          .map(
            (announcement, index) => `
          <article class="announcement-timeline-item ${index === 0 ? 'latest' : ''}">
            <span class="announcement-timeline-dot" aria-hidden="true"></span>
            <button class="announcement-timeline-card" type="button" data-announcement-id="${esc(announcement.id)}">
              <span class="announcement-timeline-meta">
                <time datetime="${esc(announcement.publishedAt || '')}">${esc(formatDate(announcement.publishedAt))}</time>
                ${announcement.version ? `<span class="announcement-timeline-version">v${esc(announcement.version)}</span>` : ''}
                ${index === 0 ? `<span class="badge mode">${esc(t('announcementLatest'))}</span>` : ''}
              </span>
              <h3>${inline(text(announcement.title))}</h3>
              <p>${inline(text(announcement.summary))}</p>
              <span class="announcement-timeline-read">${esc(t('announcementRead'))} <span aria-hidden="true">→</span></span>
            </button>
          </article>`,
          )
          .join('')}
      </div>
      <footer class="modal-foot">
        <span class="muted small">${esc(t('announcementTimelineFooter'))}</span>
        <button class="btn" data-timeline-close type="button">${esc(t('announcementClose'))}</button>
      </footer>
    </section>`,
    onClose: () => {
      timelineOpen = false;
    },
  });
  overlay.querySelectorAll('[data-timeline-close]').forEach((button) => {
    button.onclick = close;
  });
  overlay.querySelectorAll('[data-announcement-id]').forEach((button) => {
    button.onclick = () => {
      const item = getAnnouncementById(button.dataset.announcementId);
      if (item) openAnnouncement(item);
    };
  });
  // Refresh remote feed quietly in the background when the user opens the timeline.
  syncAnnouncements().catch(() => {});
  return true;
}

export function initAnnouncementBar() {
  const bar = $('#announcement-bar');
  const latest = latestAnnouncement();
  if (!bar) return;
  if (!latest?.id || isHiddenForSession()) {
    bar.classList.add('hidden');
    return;
  }
  const unseen = state.settings?.announcementSeen !== latest.id;
  let collapsed = false;
  try {
    // Store the collapsed announcement id, not a boolean: a new announcement
    // starts expanded even if the previous one was collapsed.
    collapsed = localStorage.getItem(COLLAPSED_KEY) === latest.id;
  } catch {}
  bar.classList.toggle('collapsed', collapsed);
  bar.innerHTML = `
    <button class="announcement-bar-icon" type="button" title="${esc(`${formatDate(latest.publishedAt)} · ${text(latest.title)}`)}" aria-label="${esc(collapsed ? t('announcementExpand') : t('announcementTimelineOpen'))}">
      <svg viewBox="0 0 24 24" width="17" height="17" aria-hidden="true"><path d="M4 10v4a2 2 0 0 0 2 2h2l5 4V4L8 8H6a2 2 0 0 0-2 2Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><path d="M17 9a4 4 0 0 1 0 6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>
      ${unseen ? '<span class="announcement-bar-dot" aria-hidden="true"></span>' : ''}
    </button>
    <span class="announcement-bar-date">${esc(formatDate(latest.publishedAt))}</span>
    <span class="announcement-bar-text">
      <b>${inline(text(latest.title))}</b>
      <span>${inline(text(latest.summary))}</span>
    </span>
    <button class="btn small announcement-bar-open" type="button">${esc(t('announcementTimelineOpen'))}</button>
    <button class="announcement-bar-collapse" type="button" aria-label="${esc(t('announcementCollapse'))}">
      <svg viewBox="0 0 24 24" width="15" height="15" aria-hidden="true"><path d="M6 15l6-6 6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>
    </button>
    <button class="announcement-bar-close" type="button" aria-label="${esc(t('announcementDismiss'))}">✕</button>`;
  bar.classList.remove('hidden');

  const setCollapsed = (value) => {
    bar.classList.toggle('collapsed', value);
    const iconBtn = $('.announcement-bar-icon', bar);
    if (iconBtn) {
      iconBtn.setAttribute('aria-label', value ? t('announcementExpand') : t('announcementTimelineOpen'));
    }
    try {
      if (value) {
        localStorage.setItem(COLLAPSED_KEY, latest.id);
      } else {
        localStorage.removeItem(COLLAPSED_KEY);
      }
    } catch {}
  };
  $('.announcement-bar-icon', bar).onclick = () => {
    if (bar.classList.contains('collapsed')) {
      setCollapsed(false);
    } else {
      openAnnouncementTimeline();
    }
  };
  $('.announcement-bar-open', bar).onclick = () => openAnnouncementTimeline();
  $('.announcement-bar-collapse', bar).onclick = () => setCollapsed(true);
  $('.announcement-bar-close', bar).onclick = () => {
    try {
      sessionStorage.setItem(HIDDEN_KEY, latest.id);
    } catch {}
    bar.classList.add('hidden');
  };
}

export async function syncAnnouncements({ force = false } = {}) {
  const result = await syncRemoteAnnouncements(
    ({ force: forceFetch }) => call('announcements.fetch', { force: forceFetch }),
    { force },
  );
  if (result.updated || result.latestChanged) {
    initAnnouncementBar();
  }
  return result;
}

export function showAnnouncementOnce() {
  const latest = latestAnnouncement();
  if (!latest?.id) return false;
  if (state.settings?.announcementSeen === latest.id) return false;
  return openAnnouncement(latest);
}
