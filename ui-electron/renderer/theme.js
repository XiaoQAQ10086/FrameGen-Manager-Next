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

export function applyTheme(value, { persist = true } = {}) {
  preference = normalizeTheme(value);
  const resolved = resolvedTheme(preference);
  document.documentElement.dataset.theme = resolved;
  document.documentElement.dataset.themePreference = preference;
  document.documentElement.style.colorScheme = resolved;
  try {
    window.fgm?.setWindowTheme?.(resolved);
  } catch {}
  if (persist) {
    try {
      localStorage.setItem(KEY, preference);
    } catch {}
  }
  window.dispatchEvent(
    new CustomEvent('fgm-theme-change', {
      detail: { preference, resolved },
    }),
  );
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
