const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

async function loadMarkdown() {
  const file = path.join(__dirname, '..', 'renderer', 'markdown.js');
  return import(pathToFileURL(file).href);
}

test('renderMarkdown formats GitHub headings, nested lists, inline code and bare # spacers', async () => {
  const { renderMarkdown } = await loadMarkdown();
  const sample = [
    '## ✨ 新增功能',
    '- **在线增量更新（`packs.json`）**',
    '  - 支持 `framegen.sm86` 与 **REFramework**',
    '#',
    '## 🐛 修复',
    '- 已修复 `dlssg_sm86` 的日志问题',
  ].join('\r\n');

  const html = renderMarkdown(sample);

  assert.match(html, /<h2 class="md-h2">✨ 新增功能<\/h2>/);
  assert.match(html, /<ul><li><strong>在线增量更新（<code>packs\.json<\/code>）<\/strong>/);
  assert.match(html, /<ul><li>支持 <code>framegen\.sm86<\/code> 与 <strong>REFramework<\/strong>\s*<\/li><\/ul>/);
  assert.match(html, /<div class="md-spacer" aria-hidden="true"><\/div>/);
  assert.doesNotMatch(html, />\s*#\s*</);
  assert.match(html, /<code>dlssg_sm86<\/code>/);
});

test('renderMarkdown escapes raw HTML and only allows https links', async () => {
  const { renderMarkdown } = await loadMarkdown();
  const sample = [
    '<script>alert(1)</script>',
    '[GitHub](https://github.com/XiaoQAQ10086/FrameGen-Manager-Next)',
    '[Evil](javascript:alert(1))',
  ].join('\n');

  const html = renderMarkdown(sample);

  assert.doesNotMatch(html, /<script>/i);
  assert.match(html, /&lt;script&gt;alert\(1\)&lt;\/script&gt;/);
  assert.match(html, /data-external-url="https:\/\/github\.com\/XiaoQAQ10086\/FrameGen-Manager-Next"/);
  assert.doesNotMatch(html, /<a\b[^>]*javascript:/i);
  assert.doesNotMatch(html, /data-external-url="javascript:/i);
});

test('renderMarkdown preserves long changelogs without truncation', async () => {
  const { renderMarkdown } = await loadMarkdown();
  const lines = Array.from({ length: 120 }, (_, i) => `- 条目 #${i + 1}：说明内容`);
  const html = renderMarkdown(lines.join('\n'));

  assert.match(html, /条目 #1：说明内容/);
  assert.match(html, /条目 #120：说明内容/);
});
