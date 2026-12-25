import { $, call, esc, toast } from './core.js';
import { t } from './l10n.js';
import { renderMarkdown } from './markdown.js';
import { openModal } from './modal.js';

const QUARK_URL = 'https://pan.quark.cn/s/adea7ed4f2b2';
const BAIDU_URL = 'https://pan.baidu.com/s/1hL4B4WJEV0ui6hVqxiPvRg?pwd=1234';

let open = false;

function formatSpeed(bytesPerSecond) {
  if (!Number.isFinite(bytesPerSecond) || bytesPerSecond <= 0) return '';
  const mb = bytesPerSecond / 1024 / 1024;
  if (mb >= 1) return `${mb.toFixed(1)} MB/s`;
  return `${Math.max(1, Math.round(bytesPerSecond / 1024))} KB/s`;
}

export async function autoCheckUpdate() {
  let lastError = null;
  for (let attempt = 0; attempt < 2; attempt += 1) {
    try {
      const info = await call('update.check', { force: false });
      if (info.available) {
        showUpdateDialog(info);
        return { available: true, upToDate: false };
      }
      return { available: false, upToDate: true };
    } catch (error) {
      lastError = error;
      // Startup checks are silent: offline or no manifest is not an error.
      // A missing manifest means there is no published update to install.
      if (error.code === 'UpdateNotFound') {
        return { available: false, upToDate: true };
      }
      if (attempt === 0) {
        await new Promise((resolve) => setTimeout(resolve, 2500));
      }
    }
  }
  return {
    available: false,
    upToDate: false,
    updateError: lastError?.code || '',
  };
}

export function showUpdateDialog(info) {
  if (open) return;
  open = true;

  let downloading = false;
  let pendingInstaller = '';
  let closed = false;
  let cancelled = false;
  let timer = null;
  let polling = false;
  let lastBytes = 0;
  let lastTime = 0;
  let lowSpeedSince = 0;

  const stopPolling = () => {
    if (timer) clearInterval(timer);
    timer = null;
  };

  const { overlay, close } = openModal({
    html: `
    <section class="modal update-modal" role="dialog" aria-modal="true">
      <header class="modal-head">
        <div>
          <h2>${t('updateTitle')}</h2>
          <p class="muted">${esc(t('updateAvailable', { version: info.version }))}</p>
        </div>
        <button class="icon-btn" data-update-close type="button">✕</button>
      </header>
      <div class="update-versions">
        <div><span>${t('updateCurrent')}</span><b>v${esc(info.currentVersion || '')}</b></div>
        <div><span>${t('updateLatestVersion')}</span><b class="update-new">v${esc(info.version || '')}</b></div>
      </div>
      <h3 class="update-notes-title">${t('updateNotes')}</h3>
      <div class="update-notes md-body">${renderMarkdown((info.notes || '').trim() || t('updateNoNotes'))}</div>
      <div class="update-progress hidden" data-role="update-progress">
        <div class="update-bar"><i data-role="update-bar"></i></div>
        <div class="update-meta">
          <span data-role="update-percent">0%</span>
          <span data-role="update-speed"></span>
        </div>
      </div>
      <footer class="modal-foot update-foot">
        <div class="foot-actions">
          <button class="btn" data-update-quark type="button">${t('updateQuark')}</button>
          <button class="btn" data-update-baidu type="button">${t('updateBaidu')}</button>
        </div>
        <div class="foot-actions">
          <button class="btn" data-update-cancel type="button">${t('updateModalLater')}</button>
          <button class="btn success" data-update-start type="button">${t('updateDownload')}</button>
        </div>
      </footer>
    </section>`,
    canClose: () => !downloading,
    onClose: () => {
      if (closed) return;
      if (downloading && !cancelled) {
        cancelled = true;
        call('operation.cancel').catch(() => {});
      }
      stopPolling();
      closed = true;
      open = false;
    },
  });

  const progress = $('[data-role="update-progress"]', overlay);
  const bar = $('[data-role="update-bar"]', overlay);
  const percent = $('[data-role="update-percent"]', overlay);
  const speedNode = $('[data-role="update-speed"]', overlay);
  const cancelButton = $('[data-update-cancel]', overlay);
  const startButton = $('[data-update-start]', overlay);
  const quarkButton = $('[data-update-quark]', overlay);
  const baiduButton = $('[data-update-baidu]', overlay);

  const closeButtons = overlay.querySelectorAll('[data-update-close]');
  const setCloseDisabled = (disabled) => {
    closeButtons.forEach((button) => {
      button.disabled = disabled;
    });
  };

  const resetIdle = () => {
    downloading = false;
    setCloseDisabled(false);
    startButton.disabled = false;
    startButton.textContent = t('updateDownload');
    cancelButton.textContent = t('updateModalLater');
    cancelButton.classList.remove('danger');
    quarkButton.disabled = false;
    baiduButton.disabled = false;
    stopPolling();
  };

  const poll = () => {
    lastBytes = 0;
    lastTime = performance.now();
    lowSpeedSince = 0;
    timer = setInterval(async () => {
      if (polling || document.hidden) return;
      polling = true;
      try {
        const reply = await call('operation.progress');
        const progress = reply.progress || reply;
        if (progress.active === false || (progress.kind && progress.kind !== 'updateDownload')) return;
        const done = Number(progress.done || 0);
        const total = Number(progress.total || 0);
        const now = performance.now();
        const elapsed = Math.max(0.2, (now - lastTime) / 1000);
        const speed = done > lastBytes ? (done - lastBytes) / elapsed : 0;
        lastBytes = done;
        lastTime = now;
        const fraction = total > 0 ? Math.min(1, done / total) : 0;
        bar.style.width = `${Math.max(1, fraction * 100)}%`;
        percent.textContent = total > 0 ? `${Math.round(fraction * 100)}%` : '…';
        if (done <= 0) {
          speedNode.textContent = t('updateProbing');
          lowSpeedSince = 0;
        } else if (speed > 0 && speed < 50 * 1024) {
          if (!lowSpeedSince) lowSpeedSince = now;
          const speedText = formatSpeed(speed);
          speedNode.textContent = now - lowSpeedSince >= 6000
            ? `${speedText} · ${t('updateLowSpeedHint')}`
            : speedText;
        } else {
          lowSpeedSince = 0;
          speedNode.textContent = speed > 0 ? formatSpeed(speed) : '';
        }
      } catch {
        // Keep the last rendered progress; the download reports real failures.
      } finally {
        polling = false;
      }
    }, 500);
  };

  closeButtons.forEach((button) => button.addEventListener('click', () => {
    if (!downloading) close();
  }));
  const openNetdisk = async (url) => {
    try {
      await window.fgm.openUrl(url);
    } catch (error) {
      toast(error?.message || String(error), 'error');
    }
  };
  quarkButton.addEventListener('click', () => openNetdisk(QUARK_URL));
  baiduButton.addEventListener('click', () => openNetdisk(BAIDU_URL));
  const notesBox = $('.update-notes', overlay);
  if (notesBox) {
    notesBox.addEventListener('click', (event) => {
      const link = event.target.closest?.('a[data-external-url]');
      if (!link) return;
      event.preventDefault();
      openNetdisk(link.dataset.externalUrl);
    });
  }

  cancelButton.addEventListener('click', async () => {
    if (downloading) {
      cancelled = true;
      call('operation.cancel').catch(() => {});
      close();
      toast(t('updateCancelled'));
      return;
    }
    close();
  });

  startButton.addEventListener('click', async () => {
    if (downloading) return;
    if (pendingInstaller) {
      startButton.disabled = true;
      startButton.textContent = t('updateInstalling');
      try {
        await call('update.install', { path: pendingInstaller });
        window.fgm.quit();
      } catch (error) {
        startButton.disabled = false;
        startButton.textContent = t('updateRunInstaller');
        toast(t('updateInstallFailed', { reason: error.message }), 'error');
      }
      return;
    }
    downloading = true;
    cancelled = false;
    pendingInstaller = '';
    setCloseDisabled(true);
    startButton.disabled = true;
    startButton.textContent = t('updateDownloading');
    cancelButton.textContent = t('updateCancelDownload');
    cancelButton.classList.add('danger');
    progress.classList.remove('hidden');
    bar.style.width = '1%';
    percent.textContent = '0%';
    speedNode.textContent = t('updateProbing');
    poll();

    try {
      const reply = await call('update.download');
      if (closed) return;
      if (!reply.path) {
        resetIdle();
        progress.classList.add('hidden');
        toast(t('updateLatest'));
        return;
      }
      stopPolling();
      downloading = false;
      setCloseDisabled(false);
      bar.style.width = '100%';
      percent.textContent = '100%';
      speedNode.textContent = '';
      cancelButton.textContent = t('updateClose');
      cancelButton.classList.remove('danger');
      pendingInstaller = reply.path;
      if (reply.portable) {
        startButton.textContent = t('updateRunInstaller');
        startButton.disabled = false;
        startButton.classList.remove('success');
        toast(t('updatePortableHint'));
      } else {
        startButton.textContent = t('updateInstalling');
        try {
          await call('update.install', { path: reply.path });
          window.fgm.quit();
        } catch (error) {
          startButton.textContent = t('updateRunInstaller');
          startButton.disabled = false;
          toast(t('updateInstallFailed', { reason: error.message }), 'error');
        }
      }
    } catch (error) {
      if (closed) return;
      if (cancelled) {
        close();
        toast(t('updateCancelled'));
        return;
      }
      resetIdle();
      toast(t('updateInstallFailed', { reason: error.message }), 'error');
    }
  });
}
