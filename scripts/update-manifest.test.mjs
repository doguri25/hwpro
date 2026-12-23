import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { checkHigher, compareVersions, makeManifest, notesFromText, wrap } from './update-manifest.mjs';

const V = '0.1.0-demo.3';
const NAMES = [
  `bitgeul_${V}_macos_arm64.app.tar.gz`,
  `bitgeul_${V}_ubuntu22.04_amd64.deb`,
  `bitgeul_${V}_ubuntu24.04_amd64.deb`,
];
const SIG = '-----BEGIN SSH SIGNATURE-----\nAAAA\n-----END SSH SIGNATURE-----\n';

function folder(t, names) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'update-manifest-'));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  for (const n of names) fs.writeFileSync(path.join(dir, n), n);
  return dir;
}
const make = (dir, version = V) => makeManifest({ dir, version, notes: ['하나'], date: '2026-12-22' });

test('목록 글: 세 갈래의 이름·크기·SHA-256, dmg는 무시', (t) => {
  const m = JSON.parse(make(folder(t, [...NAMES, `bitgeul_${V}_macos_arm64.dmg`, 'SHA256SUMS.txt'])));
  assert.equal(m.app, 'kr.bitgeul.editor');
  assert.equal(m.version, V);
  assert.deepEqual(Object.keys(m.files), ['macos-arm64', 'ubuntu22.04-amd64', 'ubuntu24.04-amd64']);
  assert.deepEqual(m.files['macos-arm64'], {
    name: NAMES[0],
    bytes: NAMES[0].length,
    sha256: createHash('sha256').update(NAMES[0]).digest('hex'),
  });
});

test('틀린 이름·버전·빠진 갈래·빈 파일 거절', (t) => {
  assert.throws(() => make(folder(t, [...NAMES, 'bitgeul_0.1.0-demo.2_ubuntu22.04_amd64.deb'])), /파일 이름/);
  assert.throws(() => make(folder(t, [...NAMES, '빛글.app.tar.gz'])), /파일 이름/);
  assert.throws(() => make(folder(t, NAMES.slice(1))), /갈래가 빠졌/);
  for (const bad of ['v0.1.0', '0.1', '0.1.0-rc.1', '0.1.0-demo.', '00.1.0', '']) {
    assert.throws(() => make(folder(t, NAMES), bad), /버전 꼴/, bad);
  }
  const dir = folder(t, NAMES);
  fs.writeFileSync(path.join(dir, NAMES[0]), '');
  assert.throws(() => make(dir), /파일 크기/);
});

test('버전 견주기: 데모 번호는 숫자로, 정식판이 데모보다 높다', () => {
  assert.equal(compareVersions('0.1.0-demo.10', '0.1.0-demo.9'), 1);
  assert.equal(compareVersions('0.1.0', '0.1.0-demo.99'), 1);
  assert.equal(compareVersions('0.1.1-demo.1', '0.1.0'), 1);
  assert.equal(compareVersions('0.1.0-demo.3', '0.1.0-demo.3'), 0);
  assert.equal(compareVersions('0.9.0', '0.10.0'), -1);
});

test('check: 첫 게시는 통과, 낮거나 같은 버전과 깨진 목록은 거절', (t) => {
  const current = wrap(make(folder(t, NAMES)), SIG);
  checkHigher(V, undefined);
  checkHigher('0.1.0-demo.4', current);
  assert.throws(() => checkHigher(V, current), /높지 않/);
  assert.throws(() => checkHigher('0.1.0-demo.2', current), /높지 않/);
  assert.throws(() => checkHigher('0.1.0-demo.4', '{}'));
});

test('wrap: 서명한 글을 그대로 싣고, 틀린 글·서명은 거절', (t) => {
  const manifest = `${make(folder(t, NAMES))}\n`;
  const latest = JSON.parse(wrap(manifest, SIG));
  assert.deepEqual(latest, { schema: 1, manifest, signature: SIG });
  assert.throws(() => wrap(manifest, 'AAAA'), /서명/);
  assert.throws(() => wrap(manifest.replace('kr.bitgeul.editor', 'x'), SIG), /app/);
});

test('바뀐 것 글: 달라진 것 절의 목록만, 다섯 줄·120자까지', () => {
  const md = ['# 제목', '## 데모 1에서 달라진 것', '**고친 것**', '- `가` **나**', `- ${'다'.repeat(200)}`, '- 3', '- 4', '- 5', '- 6', '## 설치', '- 밖'].join('\n');
  const notes = notesFromText(md);
  assert.equal(notes.length, 5);
  assert.equal(notes[0], '가 나');
  assert.equal([...notes[1]].length, 120);
  assert.deepEqual(notesFromText('한 줄\n\n- 두 줄\n'), ['한 줄', '두 줄']);
});

// 같은 사례를 핵심부(`update::notes`)의 시험도 읽는다: 앱이 보이는 "이번 판에서 바뀐 것"과 게시한 목록의 글이 어긋나지 않게.
test('바뀐 것 글: 앱과 함께 쓰는 사례', () => {
  const cases = JSON.parse(fs.readFileSync(new URL('./fixtures/notes-cases.json', import.meta.url), 'utf8'));
  assert.ok(cases.length > 0);
  for (const c of cases) assert.deepEqual(notesFromText(c.text), c.notes, c.name);
});
