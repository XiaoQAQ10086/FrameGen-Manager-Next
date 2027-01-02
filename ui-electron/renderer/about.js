import { $, call, esc, hideProgress, showProgress, state, syncSegmentedIndicator, toast } from './core.js';
import { t } from './l10n.js';
import { applyTheme } from './theme.js';
import { showUpdateDialog } from './update.js';

let settings = {};
let paths = {};
let version = '';
let checkingUpdate = false;

const BILIBILI_URL = 'https://space.bilibili.com/627382426?spm_id_from=333.1369.0.0';
const DOUYIN_URL = 'https://www.douyin.com/user/MS4wLjABAAAA8FdJN02m2c0E7n6Hm-vAdyBus6OxreOePrDWQHucoq7c5pmkVqBzjCu09qdjFN0b?from_tab_name=main&vid=7713081765314036969';

export async function renderAbout(root) {
  try {
    const [settingsReply, pathsReply, versionReply] = await Promise.all([
      call('settings.get'),
      state.paths ? Promise.resolve(state.paths) : call('paths'),
      state.version ? Promise.resolve(state.version) : call('version'),
    ]);
    settings = settingsReply.settings || {};
    paths = pathsReply || {};
    version = versionReply || '';
    state.settings = settings;
    if (!state.paths && pathsReply) state.paths = pathsReply;
    if (!state.version && versionReply) state.version = versionReply;
  } catch (error) {
    toast(error.message, 'error');
  }
  root.innerHTML = `
    <section class="page about-page">
      <header class="page-head"><h1>${t('navAbout')}</h1></header>
      <div class="form-panel">
        <section class="panel">
          <div class="ctitle">${t('aboutSoftwareVersion')}</div>
          <div class="kv2 stacked"><b class="about-version">v${esc(version)}</b><span>${t('aboutDescription')}</span></div>
          <div class="about-actions">
            <button class="btn success" data-action="update" type="button">${t('aboutCheckUpdates')}</button>
            <button class="btn" data-action="quark" type="button">${t('aboutQuark')}</button>
            <button class="btn" data-action="baidu" type="button">${t('aboutBaidu')}</button>
          </div>
          <div class="about-links">
            <section class="panel about-link">
              <div class="ctitle">${t('aboutGithub')}</div>
              <div class="path" title="${esc(paths.repository || '')}">${esc(paths.repository || '')}</div>
              <button class="btn wide" data-action="github" type="button">${t('aboutOpenRepo')}</button>
            </section>
            <section class="panel about-link">
              <div class="ctitle">${t('aboutLicenses')}</div>
              <p class="hint">${t('aboutLicensesHint')}</p>
              <button class="btn wide" data-action="licenses" type="button">${t('aboutOpenLicenses')}</button>
            </section>
          </div>
        </section>
        <section class="panel">
          <div class="ctitle">${t('appearanceTitle')}</div>
          <div class="appearance-choices" role="group" aria-label="${esc(t('appearanceTitle'))}">
            <span class="seg-indicator" aria-hidden="true"></span>
            ${themeChoice('system', t('themeSystem'))}
            ${themeChoice('light', t('themeLight'))}
            ${themeChoice('dark', t('themeDark'))}
          </div>
          <p class="hint">${t('appearanceHint')}</p>
          <div class="kv2"><span>${t('aboutSoftwareRendering')}<br><small class="muted">${t('aboutSoftwareRenderingHint')}</small></span>
            <label class="switch"><input type="checkbox" data-setting="softwareRendering" ${settings.softwareRendering ? 'checked' : ''}><span></span></label></div>
        </section>
        <section class="panel">
          <div class="ctitle">${t('authorMediaTitle')}</div>
          <p class="hint">${t('authorMediaHint')}</p>
          <div class="author-media">
            <button class="media-link" data-action="bilibili" type="button">
              <span class="media-icon"><img src="icons/bilibili.svg" alt="" /></span>
              <span class="media-copy"><b>${t('authorBilibili')}</b><small>${t('authorBilibiliHint')}</small></span>
              <span class="media-arrow" aria-hidden="true">↗</span>
            </button>
            <button class="media-link" data-action="douyin" type="button">
              <span class="media-icon"><img src="icons/douyin.svg" alt="" /></span>
              <span class="media-copy"><b>${t('authorDouyin')}</b><small>${t('authorDouyinHint')}</small></span>
              <span class="media-arrow" aria-hidden="true">↗</span>
            </button>
          </div>
        </section>
        <section class="panel">
          <div class="ctitle">${t('aboutStartup')}</div>
          <div class="kv2"><span>${t('aboutStartupScan')}<br><small class="muted">${t('aboutStartupScanHint')}</small></span>
            <label class="switch"><input type="checkbox" data-setting="autoScanOnStartup" ${settings.autoScanOnStartup ? 'checked' : ''}><span></span></label></div>
          <div class="kv2"><span>${t('aboutLocalCovers')}<br><small class="muted">${t('aboutLocalCoversHint')}</small></span>
            <label class="switch"><input type="checkbox" data-setting="localCoversOnly" ${settings.localCoversOnly ? 'checked' : ''}><span></span></label></div>
        </section>
        <section class="panel">
          <div class="ctitle">${t('aboutReEngine')}</div>
          <div class="kv2"><span>${t('aboutReEngineInstall')}<br><small class="muted">${t('aboutReEngineHint')}</small></span>
            <label class="switch"><input type="checkbox" data-setting="autoInstallReframework" ${settings.autoInstallReframework !== false ? 'checked' : ''}><span></span></label></div>
        </section>
        <section class="panel">
          <div class="ctitle">${t('aboutFeedback')}</div>
          <p class="hint">${t('aboutFeedbackBody')}</p>
        </section>
      </div>
    </section>`;
  bind(root);
  requestAnimationFrame(() => syncSegmentedIndicator($('.appearance-choices', root), { instant: true }));
  root.dataset.ready = '1';
}

function themeChoice(value, label) {
  const active = (settings.theme || 'system') === value;
  return `<button class="theme-choice ${active ? 'active' : ''}" data-action="theme" data-theme-choice="${value}" type="button">${esc(label)}</button>`;
}

function bind(root) {
  root.onchange = async (event) => {
    const input = event.target.closest('[data-setting]');
    if (!input) return;
    const key = input.dataset.setting;
    const prevSettings = settings;
    const prevStateSettings = state.settings;
    const next = {
      ...state.settings,
      ...settings,
      [key]: input.checked,
      theme: state.settings.theme || settings.theme,
      language: state.settings.language ?? settings.language,
      reframeworkChannel: state.settings.reframeworkChannel ?? settings.reframeworkChannel,
      announcementSeen: state.settings.announcementSeen ?? settings.announcementSeen,
    };
    settings = next;
    state.settings = { ...next };
    try {
      await call('settings.set', next);
      toast(key === 'softwareRendering' ? t('settingsRestartRequired') : t('settingsSaved'));
    } catch (error) {
      settings = prevSettings;
      state.settings = prevStateSettings;
      input.checked = !input.checked;
      toast(error.message, 'error');
    }
  };
  root.onclick = async (event) => {
    const target = event.target.closest('[data-action]');
    if (!target) return;
    const action = target.dataset.action;
    try {
      if (action === 'theme') {
        const preference = target.dataset.themeChoice || 'system';
        const next = {
          ...state.settings,
          ...settings,
          theme: preference,
          language: state.settings.language ?? settings.language,
          reframeworkChannel: state.settings.reframeworkChannel ?? settings.reframeworkChannel,
          announcementSeen: state.settings.announcementSeen ?? settings.announcementSeen,
        };
        settings = next;
        state.settings = { ...next };
        applyTheme(preference, { animate: true });
        root.querySelectorAll('[data-theme-choice]').forEach((node) => {
          node.classList.toggle('active', node.dataset.themeChoice === preference);
        });
        syncSegmentedIndicator($('.appearance-choices', root));
        await call('settings.set', next);
        toast(t('settingsSaved'));
        return;
      }
      if (action === 'github') {
        window.fgm.openUrl(paths.repository || 'https://github.com/XiaoQAQ10086/FrameGen-Manager-Next');
      } else if (action === 'bilibili') {
        window.fgm.openUrl(BILIBILI_URL);
      } else if (action === 'douyin') {
        window.fgm.openUrl(DOUYIN_URL);
      } else if (action === 'quark') {
        window.fgm.openUrl(paths.netdiskUrl || 'https://pan.quark.cn');
      } else if (action === 'baidu') {
        window.fgm.openUrl('https://pan.baidu.com/s/1hL4B4WJEV0ui6hVqxiPvRg?pwd=1234');
      } else if (action === 'licenses') {
        await call('openFolder', { which: 'licenses' });
      } else if (action === 'update') {
        if (checkingUpdate) return;
        checkingUpdate = true;
        target.disabled = true;
        target.classList.add('btn-loading');
        target.innerHTML = `<span class="btn-spinner" aria-hidden="true"></span><span>${esc(t('updateChecking'))}</span>`;
        showProgress(t('updateChecking'), false);
        try {
          const reply = await call('update.check', { force: true });
          if (!reply.available) {
            toast(t('updateLatest'));
          } else {
            showUpdateDialog(reply);
          }
        } catch (error) {
          toast(t('updateCheckFailed', { reason: error.message }), 'error');
        } finally {
          checkingUpdate = false;
          hideProgress();
          if (target.isConnected) {
            target.disabled = false;
            target.classList.remove('btn-loading');
            target.textContent = t('aboutCheckUpdates');
          }
        }
      }
    } catch (error) {
      toast(error.message, 'error');
    }
  };
}
