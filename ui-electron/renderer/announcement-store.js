const STORAGE_KEY = 'fgm-remote-announcements-v1';

/**
 * Built-in fallback announcements used offline and before the first remote sync.
 * Remote entries from `announcements.json` merge by `id` (remote wins) and can
 * also hide obsolete built-in entries with `"hidden": true`.
 */
export const BUILTIN_ANNOUNCEMENTS = [
  {
    id: '2026-12-30-newyear-2027',
    version: '2.8.0',
    publishedAt: '2026-12-30',
    title: {
      zh: '提前祝大家 2027 元旦快乐！跨年限定彩蛋已就位',
      en: 'Happy New Year 2027 in advance! A limited New Year surprise is ready',
    },
    summary: {
      zh: '感谢大家的陪伴与支持',
      en: 'Thank you all for your support',
    },
    sections: [
      {
        body: {
          zh: '祝大家元旦快乐、万事顺遂，新的一年玩每一款游戏都**帧帧丝滑、1% Low 稳如泰山、零闪退零鬼影** QwQ',
          en: 'Wishing everyone a joyful New Year and all the best — may every game in 2027 run **silky-smooth with rock-solid 1% lows, zero crashes, and zero ghosting** QwQ',
        },
      },
    ],
    images: [
      {
        src: 'announcement/newyear-2027-heart.jpg',
        layout: 'portrait',
        width: 356,
        height: 355,
        alt: {
          zh: '2027 元旦快乐比心配图',
          en: 'Happy New Year 2027 heart illustration',
        },
      },
    ],
  },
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
        url: 'https://pan.baidu.com/s/1hL4B4WJEV0ui6hVqxiPvRg?pwd=1234',
      },
    ],
  },
];

function hasText(value) {
  if (typeof value === 'string') return value.trim().length > 0;
  if (value && typeof value === 'object') {
    return Object.values(value).some((v) => typeof v === 'string' && v.trim().length > 0);
  }
  return false;
}

function sanitizeImage(image) {
  if (!image || typeof image !== 'object') return null;
  if (typeof image.src !== 'string' || !/^announcement\/[A-Za-z0-9._-]+$/.test(image.src)) {
    return null;
  }
  return {
    src: image.src,
    layout: image.layout === 'portrait' ? 'portrait' : 'wide',
    width: Number(image.width) || 0,
    height: Number(image.height) || 0,
    alt: image.alt ?? '',
    caption: image.caption ?? '',
  };
}

function sanitizeLink(link) {
  if (!link || typeof link !== 'object') return null;
  if (typeof link.url !== 'string' || !/^https:\/\//i.test(link.url)) return null;
  if (!hasText(link.label)) return null;
  return { label: link.label, url: link.url };
}

function sanitizeAnnouncement(item) {
  if (!item || typeof item !== 'object') return null;
  const id = typeof item.id === 'string' ? item.id.trim() : '';
  if (!id || id.length > 128) return null;
  if (item.hidden === true) return { id, hidden: true };
  if (!hasText(item.title)) return null;
  return {
    id,
    version: typeof item.version === 'string' ? item.version.trim() : '',
    publishedAt: typeof item.publishedAt === 'string' ? item.publishedAt.trim() : '',
    title: item.title,
    summary: item.summary ?? '',
    sections: Array.isArray(item.sections)
      ? item.sections.filter((sec) => sec && typeof sec === 'object')
      : [],
    images: Array.isArray(item.images) ? item.images.map(sanitizeImage).filter(Boolean) : [],
    links: Array.isArray(item.links) ? item.links.map(sanitizeLink).filter(Boolean) : [],
  };
}

export function mergeAnnouncements(builtin = BUILTIN_ANNOUNCEMENTS, remote = []) {
  const hiddenIds = new Set();
  const ordered = [];
  const byId = new Map();

  const addEntry = (raw, orderBase) => {
    const clean = sanitizeAnnouncement(raw);
    if (!clean) return;
    if (clean.hidden) {
      hiddenIds.add(clean.id);
      byId.delete(clean.id);
      return;
    }
    if (hiddenIds.has(clean.id)) return;
    if (!byId.has(clean.id)) {
      byId.set(clean.id, { item: clean, order: orderBase + ordered.length });
      ordered.push(clean.id);
    }
  };

  if (Array.isArray(remote)) {
    remote.forEach((entry) => addEntry(entry, 0));
  }
  if (Array.isArray(builtin)) {
    builtin.forEach((entry) => addEntry(entry, 10000));
  }

  return [...byId.values()]
    .sort((left, right) => {
      const dateCmp = String(right.item.publishedAt || '').localeCompare(String(left.item.publishedAt || ''));
      return dateCmp !== 0 ? dateCmp : left.order - right.order;
    })
    .map((entry) => entry.item);
}

function loadCachedRemote() {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    return Array.isArray(parsed) ? parsed : [];
  } catch {
    return [];
  }
}

function saveCachedRemote(items) {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(items));
  } catch {}
}

let activeAnnouncements = mergeAnnouncements(BUILTIN_ANNOUNCEMENTS, loadCachedRemote());
let inFlightSync = null;

export function getAnnouncements() {
  return activeAnnouncements;
}

export function getLatestAnnouncement() {
  return activeAnnouncements[0] || null;
}

export function getAnnouncementById(id) {
  return activeAnnouncements.find((item) => item.id === id) || null;
}

export async function syncRemoteAnnouncements(fetcher, { force = false } = {}) {
  if (inFlightSync && !force) return inFlightSync;
  const previousJson = JSON.stringify(activeAnnouncements);
  const previousLatestId = activeAnnouncements[0]?.id || '';
  const job = (async () => {
    try {
      const reply = typeof fetcher === 'function' ? await fetcher({ force }) : null;
      if (!reply || !Array.isArray(reply.announcements)) {
        return { updated: false, latestChanged: false, latest: getLatestAnnouncement() };
      }
      if (reply.source !== 'offline') {
        saveCachedRemote(reply.announcements);
        activeAnnouncements = mergeAnnouncements(BUILTIN_ANNOUNCEMENTS, reply.announcements);
      }
      const nextJson = JSON.stringify(activeAnnouncements);
      const nextLatest = getLatestAnnouncement();
      return {
        updated: nextJson !== previousJson,
        latestChanged: Boolean(nextLatest?.id && nextLatest.id !== previousLatestId),
        latest: nextLatest,
      };
    } catch {
      return { updated: false, latestChanged: false, latest: getLatestAnnouncement() };
    } finally {
      if (inFlightSync === job) inFlightSync = null;
    }
  })();
  inFlightSync = job;
  return job;
}
