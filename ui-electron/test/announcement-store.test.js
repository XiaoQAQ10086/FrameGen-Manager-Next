const test = require('node:test');
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

let mod;
test.before(async () => {
  mod = await import(pathToFileURL(path.resolve(__dirname, '../renderer/announcement-store.js')).href);
});

test('remote announcement merges ahead of built-in and overrides matching id', () => {
  const builtin = [
    { id: 'old-1', publishedAt: '2026-11-29', title: 'Old built-in', summary: 'Old' },
  ];
  const remote = [
    { id: 'new-1', publishedAt: '2026-12-30', title: 'Urgent remote notice', summary: 'Check this' },
    { id: 'old-1', publishedAt: '2026-11-29', title: 'Updated remote copy', summary: 'Fixed link' },
  ];

  const merged = mod.mergeAnnouncements(builtin, remote);
  assert.deepEqual(merged.map((item) => item.id), ['new-1', 'old-1']);
  assert.equal(merged[1].title, 'Updated remote copy');
});

test('remote hidden tombstone removes obsolete built-in announcement', () => {
  const builtin = [
    { id: 'old-1', publishedAt: '2026-11-29', title: 'Old built-in' },
    { id: 'old-2', publishedAt: '2026-12-01', title: 'Keep me' },
  ];
  const remote = [{ id: 'old-1', hidden: true }];

  const merged = mod.mergeAnnouncements(builtin, remote);
  assert.deepEqual(merged.map((item) => item.id), ['old-2']);
});

test('remote merge sanitizes unsafe links and traversal image paths', () => {
  const merged = mod.mergeAnnouncements([], [
    {
      id: 'sec-1',
      publishedAt: '2026-12-30',
      title: 'Security test',
      images: [
        { src: 'announcement/safe.png', layout: 'wide' },
        { src: '../secret.png', layout: 'wide' },
        { src: 'https://evil.example/a.png', layout: 'wide' },
      ],
      links: [
        { label: 'Good', url: 'https://github.com/XiaoQAQ10086/FrameGen-Manager-Next' },
        { label: 'Bad JS', url: 'javascript:alert(1)' },
        { label: 'Bad HTTP', url: 'http://insecure.example' },
      ],
    },
  ]);

  assert.equal(merged.length, 1);
  assert.deepEqual(merged[0].images.map((img) => img.src), ['announcement/safe.png']);
  assert.deepEqual(merged[0].links.map((link) => link.url), ['https://github.com/XiaoQAQ10086/FrameGen-Manager-Next']);
});

test('repository announcements.json is valid schema v1', () => {
  const raw = fs.readFileSync(path.resolve(__dirname, '../../announcements.json'), 'utf8');
  const parsed = JSON.parse(raw);
  assert.equal(parsed.schemaVersion, 1);
  assert.ok(Array.isArray(parsed.announcements));
  assert.ok(parsed.announcements.length >= 1);
  const merged = mod.mergeAnnouncements([], parsed.announcements);
  assert.equal(merged.length, parsed.announcements.length);
});
