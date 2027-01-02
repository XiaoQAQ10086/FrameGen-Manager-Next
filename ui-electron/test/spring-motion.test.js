const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const rendererDir = path.resolve(__dirname, '..', 'renderer');

test('spring physics: stepSpringAxis converges smoothly with zero NaN and carries momentum on reversal', async () => {
  const { stepSpringAxis } = await import(pathToFileURL(path.join(rendererDir, 'dom-utils.js')).href);

  // 1. Convergence from 0 -> 100 at 120Hz.
  let pos = 0;
  let vel = 0;
  let peak = 0;
  for (let i = 0; i < 120; i += 1) {
    [pos, vel] = stepSpringAxis(pos, vel, 100, 1 / 120);
    assert.ok(Number.isFinite(pos) && Number.isFinite(vel), 'spring state must stay finite');
    if (pos > peak) peak = pos;
  }
  assert.ok(Math.abs(pos - 100) < 0.05, `expected convergence near 100, got ${pos}`);
  assert.ok(Math.abs(vel) < 0.5, `expected velocity settled near 0, got ${vel}`);
  assert.ok(peak > 100 && peak < 104, `expected gentle Apple overshoot (100-104), got ${peak}`);

  // 2. Mid-flight target reversal preserves existing momentum (no instant velocity cut).
  pos = 0;
  vel = 0;
  for (let i = 0; i < 6; i += 1) {
    [pos, vel] = stepSpringAxis(pos, vel, 200, 1 / 120);
  }
  const velBeforeReverse = vel;
  assert.ok(velBeforeReverse > 500, `expected strong positive mid-flight velocity, got ${velBeforeReverse}`);
  const [posAfter, velAfter] = stepSpringAxis(pos, vel, 0, 1 / 120);
  assert.ok(posAfter > pos, `first frame after reversal must carry momentum before turning (${pos} -> ${posAfter})`);
  assert.ok(velAfter < velBeforeReverse, 'reversal must immediately apply restoring force toward new target');
  let curP = posAfter;
  let curV = velAfter;
  for (let i = 0; i < 140; i += 1) {
    [curP, curV] = stepSpringAxis(curP, curV, 0, 1 / 120);
  }
  assert.ok(Math.abs(curP) < 0.05, `expected reversed spring to settle at 0, got ${curP}`);
});

test('motion.css: uses analytical linear() spring curves and ease-out exits (no ease-in)', () => {
  const css = fs.readFileSync(path.join(rendererDir, 'motion.css'), 'utf8');
  assert.match(css, /--motion-spring-snappy:\s*linear\(/, 'expected analytical linear() snappy spring');
  assert.match(css, /--motion-spring-fluid:\s*linear\(/, 'expected analytical linear() fluid spring');
  assert.match(css, /--motion-spring-smooth:\s*linear\(/, 'expected analytical linear() smooth spring');
  assert.doesNotMatch(
    css,
    /--motion-exit:\s*cubic-bezier\(\s*0\.4\s*,\s*0\s*,\s*1\s*,\s*1\s*\)/,
    'UI exits must use ease-out, never ease-in',
  );
  assert.match(css, /--motion-exit:\s*cubic-bezier\(\s*0\.23\s*,\s*1\s*,\s*0\.32\s*,\s*1\s*\)/);
});

test('styles-views.css: scan button loading state uses inline spinner instead of overlapping ::after', () => {
  const css = fs.readFileSync(path.join(rendererDir, 'styles-views.css'), 'utf8');
  assert.doesNotMatch(
    css,
    /\.btn\.scan\.loading::after\b/,
    'scan button must use inline .btn-spinner rather than an overlapping ::after pseudo-element',
  );
  assert.doesNotMatch(
    css,
    /\.btn\.scan\.loading\s*\{[^}]*color\s*:\s*transparent/i,
    'scan button must not hide text via color: transparent (overridden by dark-mode rules)',
  );
});
