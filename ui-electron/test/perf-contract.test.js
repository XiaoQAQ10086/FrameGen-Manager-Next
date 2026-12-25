const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');

const uiRoot = path.resolve(__dirname, '..');
const rendererDir = path.join(uiRoot, 'renderer');

function listFiles(dir, ext) {
  return fs.readdirSync(dir)
    .filter((name) => name.endsWith(ext))
    .sort()
    .map((name) => ({
      name,
      content: fs.readFileSync(path.join(dir, name), 'utf8'),
    }));
}

function stripCssComments(css) {
  return css.replace(/\/\*[\s\S]*?\*\//g, '');
}

function staticImports(source) {
  const imports = [];
  for (const match of source.matchAll(/^\s*import\s+[\s\S]*?\s+from\s+['"]\.\/([^'"]+)['"];/gm)) {
    imports.push(match[1]);
  }
  return imports.sort();
}

const BACKDROP_FILTER_ALLOWLIST = new Set([
  '.nav',
  '.select-menu',
  '.modal',
  '.toast',
  '.global-progress',
]);

test('perf contract: renderer CSS restricts backdrop-filter to floating chrome allowlist and forbids root :has()', () => {
  const violations = [];
  for (const { name, content } of listFiles(rendererDir, '.css')) {
    const css = stripCssComments(content);
    for (const match of css.matchAll(/([^{}@]+)\{([^{}]*(?:-webkit-)?backdrop-filter\s*:[^}]*)\}/gi)) {
      const selectors = match[1]
        .split(',')
        .map((sel) => sel.trim())
        .filter(Boolean);
      const body = match[2];
      const decls = [...body.matchAll(/(?:-webkit-)?backdrop-filter\s*:\s*([^;]+)/gi)];
      const disablesBlur = decls.length > 0
        && decls.every((decl) => /^none(?:\s*!important)?$/i.test(decl[1].trim()));
      if (disablesBlur) continue;
      for (const selector of selectors) {
        if (!BACKDROP_FILTER_ALLOWLIST.has(selector)) {
          violations.push(
            `${name}: backdrop-filter on '${selector}' is forbidden (only floating overlays ${[...BACKDROP_FILTER_ALLOWLIST].join(', ')} allowed)`,
          );
        }
      }
    }
    if (/(?:^|[\s,}])(?:html|body|\.app-shell|#view)\b[^{]*:has\(/im.test(css)) {
      violations.push(`${name}: root-level :has() invalidates full-page style recalcs`);
    }
  }
  const themeCss = stripCssComments(fs.readFileSync(path.join(rendererDir, 'theme.css'), 'utf8'));
  assert.match(
    themeCss,
    /html\[data-sw-render="1"\][\s\S]*backdrop-filter\s*:\s*none/i,
    'theme.css must disable backdrop-filter in software-rendering mode',
  );
  assert.match(
    themeCss,
    /@media\s*\(\s*prefers-reduced-transparency\s*:\s*reduce\s*\)[\s\S]*backdrop-filter\s*:\s*none/i,
    'theme.css must disable backdrop-filter when prefers-reduced-transparency is enabled',
  );
  assert.deepEqual(violations, []);
});

test('perf contract: .app-shell modal blur stays static and <= 2px', () => {
  const css = stripCssComments(fs.readFileSync(path.join(rendererDir, 'styles-modals.css'), 'utf8'));
  const blurMatch = css.match(/\.app-shell\s*\{[^}]*filter\s*:\s*blur\(\s*([\d.]+)px\s*\)/i);
  assert.ok(blurMatch, 'expected static blur rule on .app-shell when body.modal-open');
  assert.ok(Number(blurMatch[1]) <= 2, `.app-shell blur must be <= 2px, got ${blurMatch[1]}px`);
  assert.doesNotMatch(
    css,
    /\.app-shell\s*\{[^}]*transition\s*:[^;]*filter/i,
    '.app-shell must not transition filter across animation frames',
  );
});

test('perf contract: modal animations live only in motion.css with no staggered option/panel animations', () => {
  const violations = [];
  for (const { name, content } of listFiles(rendererDir, '.css')) {
    const css = stripCssComments(content);
    if (name !== 'motion.css') {
      if (/(?:^|\n)\s*(?:\.overlay|\.modal)\s*\{[^}]*animation\s*:/i.test(css)) {
        violations.push(`${name}: duplicate .overlay/.modal animation (keep only in motion.css)`);
      }
    }
    if (/\.options\s+label[^{]*\{[^}]*animation(?:-delay)?\s*:/i.test(css)) {
      violations.push(`${name}: staggered .options label animations hurt modal open smoothness`);
    }
    if (/(?:^|\n)\s*\.panel\s*\{[^}]*animation\s*:/i.test(css)) {
      violations.push(`${name}: .panel entrance animation causes redundant boot/switch paints`);
    }
  }
  assert.deepEqual(violations, []);
});

test('perf contract: all modals mount through modal.js (no raw #modal-root appends)', () => {
  const violations = [];
  for (const { name, content } of listFiles(rendererDir, '.js')) {
    if (name === 'modal.js') continue;
    if (/#modal-root/.test(content)) {
      violations.push(`${name}: references #modal-root directly; use openModal() from ./modal.js`);
    }
  }
  assert.deepEqual(violations, []);
});

test('perf contract: cold-start entry modules stay within boot-critical import allowlist', () => {
  const appImports = staticImports(fs.readFileSync(path.join(rendererDir, 'app.js'), 'utf8'));
  const appAllowed = new Set([
    'core.js',
    'covers.js',
    'framegen.js',
    'l10n.js',
    'perf.js',
    'select.js',
    'theme.js',
  ]);
  const extraApp = appImports.filter((item) => !appAllowed.has(item));
  assert.deepEqual(
    extraApp,
    [],
    `app.js must lazy-import non-boot modules via import(): found ${extraApp.join(', ')}`,
  );

  const fgImports = staticImports(fs.readFileSync(path.join(rendererDir, 'framegen.js'), 'utf8'));
  const fgAllowed = new Set([
    'core.js',
    'covers.js',
    'framegen-state.js',
    'l10n.js',
  ]);
  const extraFg = fgImports.filter((item) => !fgAllowed.has(item));
  assert.deepEqual(
    extraFg,
    [],
    `framegen.js must lazy-import modal/action modules via import(): found ${extraFg.join(', ')}`,
  );

  const html = fs.readFileSync(path.join(rendererDir, 'index.html'), 'utf8');
  const cssLinks = [...html.matchAll(/<link\s+rel="stylesheet"/gi)];
  assert.ok(
    cssLinks.length <= 10,
    `index.html stylesheet count (${cssLinks.length}) exceeds cold-start budget of 10`,
  );
});

test('perf contract: setInterval is strictly restricted to short-lived operation progress pollers', () => {
  const allowed = new Set(['batch-restore.js', 'core.js', 'update.js']);
  const violations = [];
  for (const { name, content } of listFiles(rendererDir, '.js')) {
    if (/\bsetInterval\s*\(/.test(content) && !allowed.has(name)) {
      violations.push(`renderer/${name}: unapproved setInterval`);
    }
  }
  const mainJs = fs.readFileSync(path.join(uiRoot, 'main.js'), 'utf8');
  if (/\bsetInterval\s*\(/.test(mainJs)) {
    violations.push('main.js: unapproved setInterval');
  }
  for (const { name, content } of listFiles(path.join(uiRoot, 'main'), '.js')) {
    if (/\bsetInterval\s*\(/.test(content)) {
      violations.push(`main/${name}: unapproved setInterval`);
    }
  }
  assert.deepEqual(violations, []);
});

test('perf contract: select.js lazy-builds dropdown options and main.js reads boot settings once', () => {
  const selectJs = fs.readFileSync(path.join(rendererDir, 'select.js'), 'utf8');
  assert.match(selectJs, /function buildMenu\(/, 'select.js must separate lazy buildMenu() from syncTrigger()');
  assert.match(selectJs, /if \(openMenu === menu\) buildMenu\(/, 'refresh() must only rebuild menu when open');

  const mainJs = fs.readFileSync(path.join(uiRoot, 'main.js'), 'utf8');
  const reads = [...mainJs.matchAll(/\breadAppSettings\s*\(/g)];
  assert.equal(reads.length, 2, 'main.js should declare readAppSettings once and invoke it once at boot');
});
