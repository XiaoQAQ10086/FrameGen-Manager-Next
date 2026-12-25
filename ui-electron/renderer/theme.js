const KEY = 'fgm-theme';
const systemDark = window.matchMedia('(prefers-color-scheme: dark)');
let preference = 'system';

export function normalizeTheme(value) {
  return value === 'dark' || value === 'light' ? value : 'system';
}

export function resolvedTheme(value = preference) {
  const normalized = normalizeTheme(value);
  if (normalized === 'dark') return 'dark';
  if (normalized === 'light') return 'light';
  return systemDark.matches ? 'dark' : 'light';
}

let themeSwitchTimer = null;

function commitTheme(pref, resolved, persist) {
  document.documentElement.dataset.theme = resolved;
  document.documentElement.dataset.themePreference = pref;
  document.documentElement.style.colorScheme = resolved;
  try {
    window.fgm?.setWindowTheme?.(resolved);
  } catch {}
  if (persist) {
    try {
      localStorage.setItem(KEY, pref);
    } catch {}
  }
  window.dispatchEvent(
    new CustomEvent('fgm-theme-change', {
      detail: { preference: pref, resolved },
    }),
  );
}

export function applyTheme(value, { persist = true, animate = false } = {}) {
  const previousResolved = document.documentElement.dataset.theme;
  preference = normalizeTheme(value);
  const resolved = resolvedTheme(preference);
  const shouldAnimate = animate
    && previousResolved
    && previousResolved !== resolved
    && !window.matchMedia?.('(prefers-reduced-motion: reduce)')?.matches;

  if (!shouldAnimate) {
    commitTheme(preference, resolved, persist);
    return;
  }

  const swRender = document.documentElement.dataset.swRender === '1';
  if (!swRender && typeof document.startViewTransition === 'function') {
    try {
      document.startViewTransition(() => commitTheme(preference, resolved, persist));
      return;
    } catch {}
  }

  clearTimeout(themeSwitchTimer);
  document.documentElement.classList.add('theme-switching');
  commitTheme(preference, resolved, persist);
  themeSwitchTimer = setTimeout(() => {
    document.documentElement.classList.remove('theme-switching');
  }, 260);
}

export function initTheme() {
  let stored = 'system';
  try {
    stored = localStorage.getItem(KEY) || 'system';
  } catch {}
  applyTheme(stored, { persist: false });
  systemDark.addEventListener('change', () => {
    if (document.documentElement.dataset.themePreference === 'system') {
      applyTheme('system', { persist: false });
    }
  });
  return preference;
}

export function themePreference() {
  return preference;
}
