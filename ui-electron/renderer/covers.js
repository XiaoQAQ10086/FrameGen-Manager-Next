import { $$, call, state } from './core.js';

const FAIL_TTL_MS = 10 * 60 * 1000;
const MAX_ACTIVE = 3;
const APPLY_CHUNK = 12;
const failed = new Map();
const inFlight = new Set();
const upgraded = new Set();
const queue = [];
let active = 0;

function isIconFallback(url) {
  return typeof url === 'string' && /\/cache\/icons\/[^/]+\.png$/i.test(url);
}

const observer = new IntersectionObserver((entries) => {
  for (const entry of entries) {
    if (!entry.isIntersecting) continue;
    observer.unobserve(entry.target);
    enqueue(entry.target.dataset.cover);
  }
}, { rootMargin: '200px 0px' });

function gameById(id) {
  return state.games.find((game) => game.id === id);
}

function placeholder(game) {
  const node = document.createElement('div');
  node.className = 'thumb ph2';
  if (game) node.dataset.cover = game.id;
  node.textContent = game?.name ? game.name.slice(0, 1) : '?';
  return node;
}

function applyCoverToNode(node, id, url) {
  if (!node.isConnected) return null;
  if (node.tagName === 'IMG') {
    if (node.src !== url) node.src = url;
    return node;
  }
  const game = gameById(id);
  const image = document.createElement('img');
  image.className = node.classList.contains('removed-initial')
    ? 'removed-cover'
    : (node.classList.contains('thumb') ? 'thumb' : '');
  image.dataset.cover = id;
  image.src = url;
  image.alt = '';
  image.loading = 'lazy';
  image.decoding = 'async';
  image.addEventListener('error', () => {
    delete state.covers[id];
    failed.set(id, Date.now());
    if (image.isConnected) image.replaceWith(placeholder(game));
  }, { once: true });
  node.replaceWith(image);
  return image;
}

function applyCover(id, url) {
  for (const node of $$(`[data-cover="${CSS.escape(id)}"]`)) {
    applyCoverToNode(node, id, url);
  }
}

function enqueue(id) {
  if (!id || inFlight.has(id)) return;
  const current = state.covers[id];
  const needsUpgrade = isIconFallback(current) && !state.settings?.localCoversOnly && !upgraded.has(id);
  if (current && !needsUpgrade) return;
  const at = failed.get(id);
  if (at && Date.now() - at < FAIL_TTL_MS) return;
  if (!queue.includes(id)) queue.push(id);
  pump();
}

async function pump() {
  while (active < MAX_ACTIVE && queue.length) {
    const id = queue.shift();
    const current = state.covers[id];
    const needsUpgrade = isIconFallback(current) && !state.settings?.localCoversOnly && !upgraded.has(id);
    if ((current && !needsUpgrade) || inFlight.has(id)) continue;
    active += 1;
    inFlight.add(id);
    try {
      const cover = await call('cover', { gameId: id });
      upgraded.add(id);
      if (cover.url && cover.url !== current) {
        state.covers[id] = cover.url;
        applyCover(id, cover.url);
      } else if (!current) {
        failed.set(id, Date.now());
      }
    } catch {
      failed.set(id, Date.now());
    } finally {
      inFlight.delete(id);
      active -= 1;
    }
    pump();
  }
}

let preloadedKey = '';
let preloadingKey = '';

let syncSerial = 0;

function syncNodes() {
  const token = ++syncSerial;
  const pending = [];
  for (const node of $$('[data-cover]')) {
    const id = node.dataset.cover;
    if (!id) continue;
    const current = state.covers[id];
    if (current) {
      const needsUpgrade = isIconFallback(current) && !state.settings?.localCoversOnly && !upgraded.has(id);
      if (node.tagName !== 'IMG' || node.src !== current) {
        pending.push([node, id, current, needsUpgrade]);
      } else if (needsUpgrade) {
        observer.observe(node);
      }
      continue;
    }
    observer.observe(node);
  }
  if (!pending.length) return;
  let offset = 0;
  const flush = () => {
    if (token !== syncSerial) return;
    const end = Math.min(offset + APPLY_CHUNK, pending.length);
    for (let i = offset; i < end; i += 1) {
      const [node, id, url, needsUpgrade] = pending[i];
      const activeNode = applyCoverToNode(node, id, url);
      if (activeNode && needsUpgrade) observer.observe(activeNode);
    }
    offset = end;
    if (offset < pending.length) requestAnimationFrame(flush);
  };
  flush();
}

async function preloadCovers(ids, key) {
  try {
    const reply = await call('covers', { gameIds: ids });
    for (const cover of reply.covers || []) {
      if (cover.id && cover.url) {
        state.covers[cover.id] = cover.url;
      } else if (cover.gameId && cover.url) {
        state.covers[cover.gameId] = cover.url;
      }
    }
  } catch {
    // Fall back to per-card loading below.
  }
  if (preloadingKey === key) {
    preloadedKey = key;
    preloadingKey = '';
  }
  syncNodes();
}

export function loadCovers() {
  if (state.settings?.showCovers === false) return;
  const ids = state.games.map((game) => game.id);
  const key = ids.join('|');
  if (key !== preloadedKey) {
    const valid = new Set(ids);
    for (const id of Object.keys(state.covers)) {
      if (!valid.has(id)) delete state.covers[id];
    }
    for (const id of failed.keys()) {
      if (!valid.has(id)) failed.delete(id);
    }
    for (const id of upgraded) {
      if (!valid.has(id)) upgraded.delete(id);
    }
  }
  if (key && key !== preloadedKey) {
    if (key !== preloadingKey) {
      preloadingKey = key;
      preloadCovers(ids, key);
    }
    return;
  }
  syncNodes();
}
