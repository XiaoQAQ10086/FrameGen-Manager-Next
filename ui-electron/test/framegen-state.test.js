const test = require('node:test');
const assert = require('node:assert/strict');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

const stateUrl = pathToFileURL(path.join(__dirname, '..', 'renderer', 'framegen-state.js')).href;
const stubT = (key) => key;

test('framegenPrimaryActionMeta blocks deploy while modes load or conflicting modes are active', async () => {
  const { framegenPrimaryActionMeta } = await import(stateUrl);

  const pending = framegenPrimaryActionMeta({}, false, stubT);
  assert.equal(pending.blocked, true);
  assert.equal(pending.blockedTitle, 'libraryStatusLoading');

  const smConflict = framegenPrimaryActionMeta({ smoothMotion: 'on' }, true, stubT);
  assert.equal(smConflict.blocked, true);
  assert.equal(smConflict.blockedTitle, 'smConflict');
  assert.equal(smConflict.action, 'deploy');

  const anrConflict = framegenPrimaryActionMeta({ anr: 'installed' }, true, stubT);
  assert.equal(anrConflict.blocked, true);
  assert.equal(anrConflict.blockedTitle, 'anrConflict');

  const frayxelConflict = framegenPrimaryActionMeta({ frayxel: 'installed' }, true, stubT);
  assert.equal(frayxelConflict.blocked, true);
  assert.equal(frayxelConflict.blockedTitle, 'frayxelConflict');
});

test('framegenPrimaryActionMeta exposes restore for installed and update for outdated', async () => {
  const { framegenPrimaryActionMeta } = await import(stateUrl);

  const installed = framegenPrimaryActionMeta({ framegen: 'installed', smoothMotion: 'on' }, true, stubT);
  assert.equal(installed.deployed, true);
  assert.equal(installed.blocked, false);
  assert.equal(installed.action, 'restore');
  assert.equal(installed.label, 'restore');

  const outdated = framegenPrimaryActionMeta({ framegen: 'outdated' }, true, stubT);
  assert.equal(outdated.deployed, true);
  assert.equal(outdated.action, 'deploy');
  assert.equal(outdated.label, 'update');
});
