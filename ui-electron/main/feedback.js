const fs = require('node:fs');
const path = require('node:path');

const FEEDBACK_API = 'https://laobiao-feedback.pages.dev/api/feedback';
const FEEDBACK_QUERY = 'https://laobiao-feedback.pages.dev/api/feedback/query';
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function registerFeedbackHandlers({ ipcMain, app, rootDir }) {
  const feedbackUa = `FrameGen-Manager-Next/${app.getVersion()}`;
  const historyPath = () => path.join(process.env.FGM_DATA_DIR, 'state', 'feedback-history.json');

  function feedbackKey() {
    if (process.env.FGM_FEEDBACK_KEY) return process.env.FGM_FEEDBACK_KEY;
    try {
      return JSON.parse(fs.readFileSync(path.join(rootDir, 'feedback.local.json'), 'utf8')).uploadKey || '';
    } catch {
      return '';
    }
  }

  function loadHistory() {
    try {
      const items = JSON.parse(fs.readFileSync(historyPath(), 'utf8'));
      return Array.isArray(items) ? items : [];
    } catch {
      return [];
    }
  }

  function saveHistory(items) {
    const trimmed = items.slice(0, 30);
    const target = historyPath();
    fs.mkdirSync(path.dirname(target), { recursive: true });
    const tmp = `${target}.tmp.${process.pid}.${Date.now()}`;
    fs.writeFileSync(tmp, JSON.stringify(trimmed, null, 2), 'utf8');
    fs.renameSync(tmp, target);
  }

  function sanitizedHistory(sourceItems) {
    const list = Array.isArray(sourceItems) ? sourceItems : loadHistory();
    return list.map(({ id, time, summary, type, statusText, reply, lastReadReply, lastReadStatus }) => {
      const statusPending = !statusText || statusText === '待处理';
      const text = statusText || '待处理';
      const unread = (reply && reply !== (lastReadReply || ''))
        || (text === '已完成' && lastReadStatus !== '已完成');
      return {
        id,
        time,
        summary,
        type,
        statusText: text,
        statusPending,
        reply: reply || '',
        unread: Boolean(unread),
      };
    });
  }

  async function queryOne(item) {
    const url = `https://laobiao-feedback.pages.dev/api/feedback/status?id=${encodeURIComponent(item.id)}&k=${encodeURIComponent(item.key)}`;
    const response = await fetch(url, {
      headers: { 'User-Agent': feedbackUa },
      signal: AbortSignal.timeout(4000),
    });
    const data = await response.json().catch(() => ({}));
    return response.ok && data.ok ? data : null;
  }

  ipcMain.handle('fgm:feedbackSubmit', async (_event, payload = {}) => {
    const key = feedbackKey();
    if (!key) {
      return { ok: false, error: { code: 'unauthorized', message: '客户端缺少反馈密钥，请更新软件。' } };
    }
    const description = String(payload.description || '').trim();
    if (!description) {
      return { ok: false, error: { code: 'description_required', message: '请填写详细说明。' } };
    }
    if (description.length > 5000) {
      return { ok: false, error: { code: 'description_too_long', message: '详细说明不能超过 5000 字符。' } };
    }
    const type = payload.type === 'suggestion' ? 'suggestion' : 'issue';
    const contact = String(payload.contact || '').slice(0, 200);
    const meta = JSON.stringify(payload.meta || {}).slice(0, 4000);
    let logBuffer = null;
    let logName = '';
    if (payload.logPath) {
      try {
        const resolvedLogPath = fs.realpathSync(String(payload.logPath));
        const allowedRoots = [process.env.FGM_DATA_DIR, app.getPath('temp')]
          .filter(Boolean)
          .map((dir) => {
            try {
              return fs.realpathSync(dir).toLowerCase();
            } catch {
              return path.resolve(dir).toLowerCase();
            }
          });
        const lowerPath = resolvedLogPath.toLowerCase();
        const insideAllowed = allowedRoots.some(
          (root) => lowerPath === root || lowerPath.startsWith(`${root}${path.sep}`),
        );
        if (!insideAllowed || !lowerPath.endsWith('.zip')) {
          return { ok: false, error: { code: 'log_invalid', message: '日志压缩包路径无效。' } };
        }
        logBuffer = await fs.promises.readFile(resolvedLogPath);
        if (logBuffer.length > 2 * 1024 * 1024) {
          return { ok: false, error: { code: 'log_too_large', message: '日志压缩包超过 2MB。' } };
        }
        logName = path.basename(resolvedLogPath);
      } catch {
        return { ok: false, error: { code: 'log_missing', message: '日志压缩包读取失败，请重试。' } };
      }
    }

    for (let attempt = 0; attempt < 3; attempt += 1) {
      try {
        const form = new FormData();
        form.set('type', type);
        form.set('description', description);
        form.set('app', 'FrameGen Manager Next');
        form.set('version', String(payload.version || ''));
        form.set('contact', contact);
        form.set('meta', meta);
        if (logBuffer) {
          form.set('log', new Blob([logBuffer], { type: 'application/zip' }), logName);
        }
        const response = await fetch(FEEDBACK_API, {
          method: 'POST',
          headers: { 'x-upload-key': key, 'User-Agent': feedbackUa },
          body: form,
          signal: AbortSignal.timeout(90000),
        });
        const data = await response.json().catch(() => ({}));
        if (response.ok && data.ok) {
          const items = loadHistory();
          items.unshift({
            id: data.id,
            key: data.key,
            time: Date.now(),
            type,
            summary: description.slice(0, 160),
            statusText: data.statusText || '待处理',
            reply: '',
          });
          saveHistory(items);
          return { ok: true, id: data.id, statusText: data.statusText || '待处理' };
        }
        if (response.status >= 500 && attempt < 2) {
          await sleep(attempt === 0 ? 2000 : 5000);
          continue;
        }
        if (response.status === 401) {
          return { ok: false, error: { code: 'unauthorized', message: '客户端版本过旧，请下载新版后再反馈。' } };
        }
        return { ok: false, error: { code: data.error || 'upload_failed', message: `上传失败（HTTP ${response.status}）。` } };
      } catch (error) {
        if (attempt < 2) {
          await sleep(attempt === 0 ? 2000 : 5000);
          continue;
        }
        return { ok: false, error: { code: 'network', message: `网络错误：${error.message || error}` } };
      }
    }
    return { ok: false, error: { code: 'upload_failed', message: '上传失败，请稍后重试。' } };
  });

  ipcMain.handle('fgm:feedbackHistory', async (_event, payload = {}) => {
    const items = loadHistory();
    let syncFailed = false;
    let syncError = '';
    if (items.length && feedbackKey()) {
      let batch = null;
      try {
        const response = await fetch(FEEDBACK_QUERY, {
          method: 'POST',
          headers: { 'content-type': 'application/json', 'User-Agent': feedbackUa },
          body: JSON.stringify(items.map((item) => ({ id: item.id, k: item.key }))),
          signal: AbortSignal.timeout(8000),
        });
        const data = await response.json().catch(() => ({}));
        if (data.ok && Array.isArray(data.items)) batch = data.items;
        else syncError = `HTTP ${response.status}`;
      } catch (error) {
        syncError = String(error.message || error);
      }
      if (!batch) {
        const singles = [];
        for (const item of items.slice(0, 5)) {
          try {
            const remote = await queryOne(item);
            if (remote) singles.push({ ...remote, ok: true });
          } catch {}
        }
        if (singles.length) batch = singles;
        else syncFailed = true;
      }
      if (batch) {
        const byId = new Map(batch.filter((item) => item.ok).map((item) => [item.id, item]));
        // Re-read disk right before saving so feedback submitted/deleted while
        // the remote fetch was in flight is never overwritten.
        const fresh = loadHistory();
        for (const item of fresh) {
          const remote = byId.get(item.id);
          if (remote) {
            item.statusText = remote.statusText || item.statusText;
            item.reply = remote.reply || '';
          }
        }
        saveHistory(fresh);
      }
    }
    let latest = loadHistory();
    if (payload.markRead) {
      for (const item of latest) {
        item.lastReadReply = item.reply || '';
        item.lastReadStatus = item.statusText || '';
      }
      saveHistory(latest);
    }
    const history = sanitizedHistory(latest);
    return {
      ok: true,
      items: history,
      hasUnread: history.some((item) => item.unread),
      syncFailed,
      syncError,
    };
  });

  ipcMain.handle('fgm:feedbackDelete', (_event, id) => {
    saveHistory(loadHistory().filter((item) => item.id !== String(id)));
    return { ok: true };
  });
}

module.exports = { registerFeedbackHandlers };
