(() => {
  const KEY = 'fgm-theme';
  let preference = 'system';
  try {
    preference = localStorage.getItem(KEY) || 'system';
  } catch {}
  if (preference !== 'dark' && preference !== 'light') preference = 'system';
  const dark =
    preference === 'dark' ||
    (preference === 'system' &&
      window.matchMedia &&
      window.matchMedia('(prefers-color-scheme: dark)').matches);
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  document.documentElement.dataset.themePreference = preference;
  document.documentElement.style.colorScheme = dark ? 'dark' : 'light';
})();
