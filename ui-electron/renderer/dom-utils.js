import { t } from './l10n.js';

export const $ = (selector, root = document) => root.querySelector(selector);
export const $$ = (selector, root = document) => [...root.querySelectorAll(selector)];

const stroke = 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"';
export const folderIcon = `<svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" focusable="false" ${stroke}><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/></svg>`;
export const trashIcon = `<svg viewBox="0 0 24 24" width="16" height="16" aria-hidden="true" focusable="false" ${stroke}><path d="M3 6h18"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/><path d="M10 11v6"/><path d="M14 11v6"/></svg>`;
export const githubIcon = `<svg class="github-icon" viewBox="0 0 16 16" width="16" height="16" aria-hidden="true" focusable="false" fill="currentColor"><path d="M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0 0 16 8c0-4.42-3.58-8-8-8z"/></svg>`;

export const esc = (value) =>
  String(value ?? '').replace(/[&<>"']/g, (ch) => ({
    '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;',
  }[ch]));

/** Shrinks text (never wraps) until it fits its pill, down to `min` px. */
export function fitText(root, selector, min = 9) {
  const elements = $$(selector, root);
  if (!elements.length) return;
  for (const element of elements) {
    element.style.fontSize = '';
  }
  const adjustments = [];
  for (const element of elements) {
    const client = element.clientWidth;
    const scroll = element.scrollWidth;
    if (!client || scroll <= client + 0.5) continue;
    const base = parseFloat(getComputedStyle(element).fontSize) || 13;
    const size = Math.max(min, Math.floor((base * (client / scroll)) * 2) / 2);
    adjustments.push({ element, client, size });
  }
  if (!adjustments.length) return;
  for (const item of adjustments) {
    item.element.style.fontSize = `${item.size}px`;
  }
  const nudges = [];
  for (const item of adjustments) {
    if (item.size > min && item.element.scrollWidth > item.client + 0.5) {
      nudges.push(item);
    }
  }
  for (const item of nudges) {
    item.element.style.fontSize = `${Math.max(min, item.size - 0.5)}px`;
  }
}

export const prettyPath = (value) => {
  let text = String(value ?? '').replace(/\//g, '\\');
  if (text.startsWith('\\\\')) {
    text = `\\\\${text.slice(2).replace(/\\{2,}/g, '\\')}`;
  } else {
    text = text.replace(/\\{2,}/g, '\\');
  }
  if (text.length > 3 && text.endsWith('\\')) {
    text = text.replace(/\\+$/, '');
  }
  return text.length > 1 && text[1] === ':' ? text[0].toUpperCase() + text.slice(1) : text;
};

export const apiLabel = (value) => {
  const text = String(value ?? 'unknown');
  return text.toLowerCase() === 'unknown' ? t('smUnknown') : text.toUpperCase();
};

export const sourceLabel = (source) => {
  const key = String(source || '').toLowerCase();
  return ({
    steam: t('sourceSteam'),
    epic: t('sourceEpic'),
    xbox: t('sourceXbox'),
    manual: t('sourceManual'),
    loose: t('sourceLoose'),
    wegame: t('sourceWeGame'),
  }[key] || source || t('smUnknown'));
};

export const stateLabel = (state) => ({
  installed: t('frameGenStateInstalled'),
  outdated: t('frameGenStateOutdated'),
  partial: t('frameGenStatePartial'),
  conflict: t('frameGenStateConflict'),
  installedWithoutManifest: t('frameGenStateNoManifest'),
  notDeployed: t('frameGenStateNotDeployed'),
}[state] || t('frameGenStateNotDeployed'));

export const hagsLabel = (hags) => ({
  on: t('gpuHagsOn'), off: t('gpuHagsOff'), pending: t('gpuHagsPending'),
  unsupported: t('gpuHagsUnsupported'), unknown: t('gpuHagsUnknown'),
}[hags] || t('gpuHagsUnknown'));

export const hagsClass = (hags) =>
  (hags === 'on' ? 'ok' : (hags === 'off' || hags === 'pending' ? 'warn' : 'dim'));

export const proxyOwnerLabel = (owner) => ({
  framegen: t('proxyOwnerFramegen'),
  dlss5: t('proxyOwnerDlss5'),
  anr: t('proxyOwnerAnr'),
  frayxel: t('navFrayxel'),
  smoothMotion: t('proxyOwnerSmoothMotion'),
  reframework: t('proxyOwnerReframework'),
  other: t('proxyOwnerOther'),
}[owner] || owner || t('smUnknown'));

/** Integrates one 1D damped harmonic oscillator axis with 2 substeps for 60-240Hz stability. */
export function stepSpringAxis(pos, vel, target, dt, stiffness = 440, damping = 34) {
  const step = Math.min(Math.max(Number(dt) || 0, 0), 0.032) / 2;
  let p = pos;
  let v = vel;
  for (let i = 0; i < 2; i += 1) {
    const accel = (target - p) * stiffness - v * damping;
    v += accel * step;
    p += v * step;
  }
  return [p, v];
}

const springIndicators = new WeakMap();

/** Interruptible, velocity-preserving spring slider for segmented pill indicators. */
export function moveSpringIndicator(container, activeItem, indicator, { instant = false } = {}) {
  if (!container || !activeItem || !indicator) return;
  const tx = activeItem.offsetLeft;
  const ty = activeItem.offsetTop;
  const tw = activeItem.offsetWidth;
  const th = activeItem.offsetHeight;
  if (!tw || !th) return;

  let st = springIndicators.get(indicator);
  if (!st) {
    st = {
      x: tx, y: ty, w: tw, h: th,
      vx: 0, vy: 0, vw: 0, vh: 0,
      tx, ty, tw, th,
      rafId: 0, lastTime: 0, placed: false,
    };
    springIndicators.set(indicator, st);
  }

  const reduced = typeof window !== 'undefined'
    && Boolean(window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches);

  const paint = (x, y, w, h) => {
    indicator.style.transform = `translate3d(${x.toFixed(2)}px, ${y.toFixed(2)}px, 0)`;
    indicator.style.width = `${Math.max(0, w).toFixed(2)}px`;
    indicator.style.height = `${Math.max(0, h).toFixed(2)}px`;
    indicator.style.opacity = '1';
  };

  if (instant || reduced || !st.placed) {
    if (st.rafId) {
      cancelAnimationFrame(st.rafId);
      st.rafId = 0;
    }
    st.x = st.tx = tx;
    st.y = st.ty = ty;
    st.w = st.tw = tw;
    st.h = st.th = th;
    st.vx = st.vy = st.vw = st.vh = 0;
    st.placed = true;
    paint(tx, ty, tw, th);
    return;
  }

  st.tx = tx;
  st.ty = ty;
  st.tw = tw;
  st.th = th;
  if (st.rafId) return;

  st.lastTime = performance.now();
  const tick = (now) => {
    if (!indicator.isConnected) {
      st.rafId = 0;
      return;
    }
    const dt = Math.min(Math.max((now - st.lastTime) / 1000, 0.001), 0.032);
    st.lastTime = now;
    [st.x, st.vx] = stepSpringAxis(st.x, st.vx, st.tx, dt);
    [st.y, st.vy] = stepSpringAxis(st.y, st.vy, st.ty, dt);
    [st.w, st.vw] = stepSpringAxis(st.w, st.vw, st.tw, dt);
    [st.h, st.vh] = stepSpringAxis(st.h, st.vh, st.th, dt);

    const settled = Math.abs(st.x - st.tx) < 0.08 && Math.abs(st.vx) < 0.4
      && Math.abs(st.y - st.ty) < 0.08 && Math.abs(st.vy) < 0.4
      && Math.abs(st.w - st.tw) < 0.08 && Math.abs(st.vw) < 0.4
      && Math.abs(st.h - st.th) < 0.08 && Math.abs(st.vh) < 0.4;

    if (settled) {
      st.x = st.tx;
      st.y = st.ty;
      st.w = st.tw;
      st.h = st.th;
      st.vx = st.vy = st.vw = st.vh = 0;
      st.rafId = 0;
      paint(st.tx, st.ty, st.tw, st.th);
      return;
    }
    paint(st.x, st.y, st.w, st.h);
    st.rafId = requestAnimationFrame(tick);
  };
  st.rafId = requestAnimationFrame(tick);
}

/** Positions or spring-glides the `.seg-indicator` inside a segmented control container. */
export function syncSegmentedIndicator(container, { instant = false, itemSelector = '.active' } = {}) {
  if (!container) return;
  const indicator = container.querySelector('.seg-indicator');
  const active = container.querySelector(itemSelector);
  if (!indicator || !active) return;
  moveSpringIndicator(container, active, indicator, { instant });
}
