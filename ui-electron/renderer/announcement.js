import { $, call, esc, state } from './core.js';
import { language, t } from './l10n.js';

/**
 * Announcement content. Bump `id` whenever a new notice should be shown once.
 * Text fields may be a string or `{ zh, en }`; the current UI language wins.
 */
export const ANNOUNCEMENTS = [
  {
  id: '2026-11-29-credits',
  version: '2.4.11',
  publishedAt: '2026-11-29',
  title: {
    zh: '感谢某位“刺客”帮忙搬运，但麻烦别删我名字和软件名好吗(ﾉ´∀｀*)ﾉ︵┻━┻',
    en: 'Thanks to a certain “Assassin” for reposting — but please keep my name and the app name, okay? (ﾉ´∀｀*)ﾉ︵┻━┻',
  },
  summary: {
    zh: '近期发现有人**未注明原作者及软件名称**，将本软件转存至网盘进行**二次传播**。请通过正规渠道下载。',
    en: 'Someone recently reposted this app to a cloud drive **without crediting the author or app name**. Please download only through official channels.',
  },
  sections: [
    {
      body: {
        zh: '近期有用户反映（抖音ID：刺客边风（主页） B站ID：刺客边风）在未注明原作者及软件名称的情况下，对本软件转存至网盘进行**二次传播**。这位刺客朋友不仅很热心的在视频中**抹除了软件名称**，还把我毕业了。我并没有对你进行人身攻击和辱骂吧，你咋把我毕业了？不不不我无疑是愤怒的。还有你的视频介绍给我介绍对了喂，别乱误导。',
        en: 'Users recently reported that the Douyin account “刺客边风（主页）” and the Bilibili account “刺客边风” reposted this app to a cloud drive for **secondary distribution** without crediting the original author or app name. This “Assassin” friend not only **removed the app name** from the video, but also kicked me out. I never attacked or insulted you — why did you do that? No, no, I am definitely angry. And please describe the app correctly in your video instead of misleading viewers.',
      },
    },
    {
      heading: { zh: '这里强调一下', en: 'To be clear' },
      bullets: {
        zh: [
          '软件是**完全开源免费（MIT 协议）**的，但 MIT 协议规定**不能去名**。任何二次分发**必须保留原作者的版权声明与许可证**。',
          '本人**坚决抵制**这种**抹除原作者信息、试图将开源成果据为己有或用于引流的“倒卖/搬运”行为**。',
        ],
        en: [
          'This app is **completely open source and free (MIT license)**, but the MIT license **does not allow removing the author attribution**. Any redistribution **must retain the original copyright notice and license**.',
          'I **firmly oppose** behavior that **removes the original author, claims open-source work as one’s own, or uses it for traffic farming (“reselling/reposting”)**.',
        ],
      },
    },
    {
      body: {
        zh: '最后感谢大家的支持，请通过**正规渠道下载**，**谨防安全风险**(=^‥^=)',
        en: 'Finally, thank you all for your support. Please use **official download channels** and **avoid security risks** (=^‥^=)',
      },
    },
  ],
  images: [
    {
      src: 'announcement/accuser-bilibili.png',
      layout: 'wide',
      width: 756,
      height: 319,
      alt: {
        zh: 'B站账号“刺客边风”的主页与视频列表截图',
        en: 'Screenshot of the Bilibili account “刺客边风” profile and videos',
      },
      caption: {
        zh: 'B站账号「刺客边风」页面截图',
        en: 'Bilibili account “刺客边风” page screenshot',
      },
    },
    {
      src: 'announcement/accuser-douyin.jpg',
      layout: 'portrait',
      width: 1080,
      height: 1106,
      alt: {
        zh: '抖音账号“刺客边风（主页）”的主页截图',
        en: 'Screenshot of the Douyin account “刺客边风（主页）” profile',
      },
      caption: {
        zh: '抖音账号「刺客边风（主页）」页面截图',
        en: 'Douyin account “刺客边风（主页）” page screenshot',
      },
    },
  ],
  links: [
    {
      label: { zh: 'GitHub 仓库', en: 'GitHub repository' },
      url: 'https://github.com/XiaoQAQ10086/FrameGen-Manager-Next',
    },
    {
      label: { zh: '夸克网盘', en: 'Quark Drive' },
      url: 'https://pan.quark.cn/s/adea7ed4f2b2',
    },
    {
      label: { zh: '百度网盘（提取码 1234）', en: 'Baidu Drive (code 1234)' },
      url: 'https://pan.baidu.com/s/1ieLOM0EkKQeHnh6bHk9aDw?pwd=1234',
    },
  ],
}];

export function latestAnnouncement() {
  return [...ANNOUNCEMENTS].sort(byDateDesc)[0] || null;
}

const HIDDEN_KEY = 'fgm-announcement-hidden';
const COLLAPSED_KEY = 'fgm-announcement-collapsed';
let dialogOpen = false;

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
function byDateDesc(a, b) {
  return String(b.publishedAt || '').localeCompare(String(a.publishedAt || ''));
}

function announcementById(id) {
  return ANNOUNCEMENTS.find((item) => item.id === id) || null;
}

function formatDate(value) {
  if (!value) return '';
  const [year, month, day] = String(value).split('-').map(Number);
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
  if (!id) return;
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
    (link) => typeof link.url === 'string' && /^https?:\/\//i.test(link.url),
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
  const overlay = document.createElement('div');
  overlay.className = 'overlay';
  overlay.innerHTML = `
    <section class="modal announcement-modal" role="dialog" aria-modal="true" aria-labelledby="announcement-title">
      <header class="announcement-head">
        <div class="announcement-mark" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="22" height="22"><path d="M4 10v4a2 2 0 0 0 2 2h2l5 4V4L8 8H6a2 2 0 0 0-2 2Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/><path d="M17 9a4 4 0 0 1 0 6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg>
        </div>
        <div class="announcement-heading">
          <span class="announcement-kicker">${esc(announcement.version || '')}${announcement.publishedAt ? ` · ${esc(formatDate(announcement.publishedAt))}` : ''}</span>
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
    </section>`;
  $('#modal-root').appendChild(overlay);
  const body = $('.announcement-body', overlay);
  if (body) body.scrollTop = 0;

  const close = () => {
    if (!dialogOpen) return;
    dialogOpen = false;
    markSeen(announcement.id);
    overlay.remove();
  };
  $('[data-announcement-close]', overlay).onclick = close;
  $('[data-announcement-confirm]', overlay).onclick = close;
  overlay.addEventListener('click', (event) => {
    if (event.target === overlay) close();
  });
  overlay.querySelectorAll('[data-announcement-link]').forEach((button) => {
    button.onclick = () => window.fgm.openUrl(button.dataset.announcementLink);
  });
  return true;
}

let timelineOpen = false;

export function openAnnouncementTimeline() {
  if (!ANNOUNCEMENTS.length || timelineOpen) return false;
  timelineOpen = true;
  const announcements = [...ANNOUNCEMENTS].sort(byDateDesc);
  const overlay = document.createElement('div');
  overlay.className = 'overlay';
  overlay.innerHTML = `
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
    </section>`;
  $('#modal-root').appendChild(overlay);

  const close = () => {
    timelineOpen = false;
    overlay.remove();
  };
  overlay.querySelectorAll('[data-timeline-close]').forEach((button) => {
    button.onclick = close;
  });
  overlay.addEventListener('click', (event) => {
    if (event.target === overlay) close();
  });
  overlay.querySelectorAll('[data-announcement-id]').forEach((button) => {
    button.onclick = () => {
      const item = announcementById(button.dataset.announcementId);
      if (item) openAnnouncement(item);
    };
  });
  return true;
}

export function initAnnouncementBar() {
  const bar = $('#announcement-bar');
  const latest = latestAnnouncement();
  if (!bar || !latest?.id) return;
  if (isHiddenForSession()) {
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

export function showAnnouncementOnce() {
  const latest = latestAnnouncement();
  if (!latest?.id) return false;
  if (state.settings?.announcementSeen === latest.id) return false;
  return openAnnouncement(latest);
}
