import { $, esc, state } from './core.js';
import { t } from './l10n.js';
import { openModal } from './modal.js';
import { isNewYear2027Window, summarizeNewYearStats } from './newyear-2027-state.js';

const SEEN_KEY = 'fgm-newyear-2027-seen';
const STYLE_ID = 'fgm-newyear-2027-style';
const PALETTE = ['#F6D28B', '#E9A944', '#FF6B7A', '#FFF5E0', '#F3B86A'];

let modalOpen = false;
let shownThisSession = false;
let stylePromise = null;

function ensureNewYearStyles() {
  if (document.getElementById(STYLE_ID)) return Promise.resolve();
  if (stylePromise) return stylePromise;
  stylePromise = new Promise((resolve) => {
    const link = document.createElement('link');
    link.id = STYLE_ID;
    link.rel = 'stylesheet';
    link.href = 'newyear-2027.css';
    link.onload = () => resolve();
    link.onerror = () => resolve();
    document.head.appendChild(link);
  });
  return stylePromise;
}

function isSeen() {
  try {
    return localStorage.getItem(SEEN_KEY) === '1';
  } catch {
    return false;
  }
}

function markSeen(preview) {
  if (preview) return;
  try {
    localStorage.setItem(SEEN_KEY, '1');
  } catch {}
  document.querySelector('.ny-topbar-dot')?.remove();
}

function shouldAnimateEffects() {
  if (document.documentElement.dataset.swRender === '1') return false;
  try {
    return !window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  } catch {
    return true;
  }
}

function createFireworks(canvas) {
  if (!canvas || !shouldAnimateEffects()) {
    return { burst: () => {}, stop: () => {} };
  }
  const ctx = canvas.getContext('2d');
  if (!ctx) return { burst: () => {}, stop: () => {} };

  let width = 0;
  let height = 0;
  let rafId = 0;
  let stopped = false;
  const particles = [];

  const resize = () => {
    const rect = canvas.getBoundingClientRect();
    const dpr = Math.min(window.devicePixelRatio || 1, 2);
    width = Math.max(1, Math.round(rect.width));
    height = Math.max(1, Math.round(rect.height));
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  };
  resize();

  const spawnBurst = (cx, cy, count = 28) => {
    if (stopped) return;
    const baseColor = PALETTE[Math.floor(Math.random() * PALETTE.length)];
    for (let i = 0; i < count; i += 1) {
      const angle = (Math.PI * 2 * i) / count + (Math.random() - 0.5) * 0.28;
      const speed = 1.2 + Math.random() * 2.8;
      particles.push({
        x: cx,
        y: cy,
        vx: Math.cos(angle) * speed,
        vy: Math.sin(angle) * speed - 0.65,
        radius: 1.3 + Math.random() * 1.9,
        alpha: 0.95,
        decay: 0.015 + Math.random() * 0.012,
        color: i % 4 === 0 ? '#FFF7E8' : baseColor,
      });
    }
    if (!rafId) rafId = requestAnimationFrame(step);
  };

  const step = () => {
    if (stopped) return;
    ctx.clearRect(0, 0, width, height);
    for (let i = particles.length - 1; i >= 0; i -= 1) {
      const p = particles[i];
      p.x += p.vx;
      p.y += p.vy;
      p.vx *= 0.975;
      p.vy = p.vy * 0.975 + 0.042;
      p.alpha -= p.decay;
      if (p.alpha <= 0.02) {
        particles.splice(i, 1);
        continue;
      }
      ctx.globalAlpha = p.alpha;
      ctx.fillStyle = p.color;
      ctx.beginPath();
      ctx.arc(p.x, p.y, p.radius, 0, Math.PI * 2);
      ctx.fill();
    }
    ctx.globalAlpha = 1;
    if (particles.length > 0) {
      rafId = requestAnimationFrame(step);
    } else {
      rafId = 0;
    }
  };

  return {
    burst: (xRatio = 0.5, yRatio = 0.42, count = 28) => {
      if (!width || !height) resize();
      spawnBurst(width * xRatio, height * yRatio, count);
    },
    stop: () => {
      stopped = true;
      if (rafId) cancelAnimationFrame(rafId);
      rafId = 0;
      particles.length = 0;
    },
  };
}

export async function initNewYear2027Badge({ preview = false } = {}) {
  if (!isNewYear2027Window(new Date(), preview)) return false;
  await ensureNewYearStyles();
  const topbar = $('.topbar');
  const langBox = $('.lang-box', topbar);
  if (!topbar || !langBox) return false;

  let pill = $('#newyear-2027-pill', topbar);
  const unseen = preview || !isSeen();
  if (!pill) {
    pill = document.createElement('button');
    pill.id = 'newyear-2027-pill';
    pill.type = 'button';
    pill.className = 'ny-topbar-pill';
    topbar.insertBefore(pill, langBox);
  }
  pill.title = t('newYear2027BadgeTooltip');
  pill.setAttribute('aria-label', t('newYear2027BadgeTooltip'));
  pill.innerHTML = `<span aria-hidden="true">✦</span><span>2027</span>${unseen ? '<span class="ny-topbar-dot" aria-hidden="true"></span>' : ''}`;
  pill.onclick = () => {
    openNewYear2027Modal({ preview });
  };
  return true;
}

export async function openNewYear2027Modal({ preview = false } = {}) {
  if (modalOpen) return false;
  await ensureNewYearStyles();
  modalOpen = true;
  shownThisSession = true;

  const stats = summarizeNewYearStats({
    gpu: state.gpu,
    games: state.games,
    modes: state.modes,
  });
  const gpuText = stats.shortGpuName || t('newYear2027GpuFallback');
  const activeText = stats.activeCount > 0
    ? t('newYear2027ActiveCount', { count: stats.activeCount })
    : t('newYear2027ActiveReady');
  const greetingHtml = stats.shortGpuName
    ? esc(t('newYear2027BodyWithGpu', { gpu: stats.shortGpuName }))
    : esc(t('newYear2027BodyGeneric'));
  const formattedGreeting = greetingHtml.replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>');

  let fireworks = null;
  const timers = [];

  const { overlay, close } = openModal({
    html: `
      <section class="modal newyear-modal" role="dialog" aria-modal="true" aria-labelledby="ny-2027-title">
        <div class="ny-hero">
          <canvas class="ny-canvas" aria-hidden="true"></canvas>
          <button class="icon-btn ny-close" data-ny-close type="button" aria-label="${esc(t('close'))}">✕</button>
          <div class="ny-hero-inner">
            <span class="ny-kicker">✦ ${esc(t('newYear2027Kicker'))}</span>
            <h2 class="ny-year" id="ny-2027-title" aria-label="2027">
              <span class="ny-year-static">202</span><span class="ny-digit-slot" aria-hidden="true"><span class="ny-digit-track"><span class="ny-digit-item">6</span><span class="ny-digit-item">7</span></span></span>
            </h2>
            <p class="ny-subtitle">${esc(t('newYear2027Subtitle'))}</p>
          </div>
        </div>
        <div class="ny-body">
          <div class="ny-bento">
            <div class="ny-stat">
              <span class="ny-stat-label">${esc(t('newYear2027StatGpu'))}</span>
              <span class="ny-stat-value" title="${esc(stats.fullGpuName || gpuText)}">${esc(gpuText)}</span>
            </div>
            <div class="ny-stat">
              <span class="ny-stat-label">${esc(t('newYear2027StatGames'))}</span>
              <span class="ny-stat-value">${esc(t('newYear2027GamesCount', { count: stats.gameCount }))}</span>
            </div>
            <div class="ny-stat">
              <span class="ny-stat-label">${esc(t('newYear2027StatBoost'))}</span>
              <span class="ny-stat-value">${esc(activeText)}</span>
            </div>
          </div>
          <p class="ny-message">${formattedGreeting}</p>
          <p class="ny-signoff">—— FrameGen Manager-Next · 2027.01.01</p>
        </div>
        <footer class="ny-foot">
          <button class="btn ny-btn-gold" data-ny-confirm type="button">${esc(t('newYear2027Confirm'))}</button>
        </footer>
      </section>`,
    onClose: () => {
      modalOpen = false;
      timers.forEach((id) => clearTimeout(id));
      fireworks?.stop();
      markSeen(preview);
    },
  });

  const canvas = $('.ny-canvas', overlay);
  const track = $('.ny-digit-track', overlay);
  fireworks = createFireworks(canvas);

  if (shouldAnimateEffects()) {
    timers.push(setTimeout(() => track?.classList.add('rolled'), 200));
    timers.push(setTimeout(() => fireworks.burst(0.24, 0.36, 26), 240));
    timers.push(setTimeout(() => fireworks.burst(0.76, 0.34, 28), 640));
    timers.push(setTimeout(() => fireworks.burst(0.50, 0.28, 32), 1080));
  } else {
    track?.classList.add('rolled');
  }

  $('[data-ny-close]', overlay).onclick = close;
  $('[data-ny-confirm]', overlay).onclick = close;
  return true;
}

export async function showNewYear2027Once({ preview = false } = {}) {
  if (shownThisSession) return false;
  if (!isNewYear2027Window(new Date(), preview)) return false;
  if (!preview && isSeen()) return false;
  return openNewYear2027Modal({ preview });
}
