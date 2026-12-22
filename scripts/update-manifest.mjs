#!/usr/bin/env node
// 자동 업데이트 목록 만들기(계획: docs/superpowers/plans/2026-12-22-auto-update.md "목록 꼴"). Node 표준만 쓴다.
//
//   make  --dir <폴더> --version <버전> --notes <글 파일> [--date YYYY-MM-DD]   서명할 목록 글을 찍는다
//   wrap  --manifest <목록 글> --signature <.sig>                              latest.json을 찍는다
//   check --version <버전> [--current <지금의 latest.json>]                     지금 것보다 높지 않으면 실패한다
//
// 앱은 틀린 것이 하나라도 있으면 목록을 통째로 거절하므로, 여기서도 틀리면 고쳐 쓰지 않고 실패한다
// (바뀐 것 글만은 보이기만 하는 것이라 다섯 줄·120자로 줄인다). 크기 한도는 1000 단위로 빡빡하게 본다.
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';

const APP = 'kr.bitgeul.editor';
const MAX_FILE = 200_000_000;
const MAX_LATEST = 64_000;
const MAX_NOTES = 5;
const MAX_NOTE_CHARS = 120;
const VERSION = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-demo\.(0|[1-9]\d*))?$/;
/** 갈래(BITGEUL_UPDATE_TARGET) → 게시 파일 이름. release.yml의 publish 작업이 붙이는 이름과 같아야 한다. */
const FILES = {
  'macos-arm64': (v) => `bitgeul_${v}_macos_arm64.app.tar.gz`,
  'ubuntu22.04-amd64': (v) => `bitgeul_${v}_ubuntu22.04_amd64.deb`,
  'ubuntu24.04-amd64': (v) => `bitgeul_${v}_ubuntu24.04_amd64.deb`,
};

function parseVersion(version) {
  const m = VERSION.exec(version ?? '');
  if (!m) throw new Error(`버전 꼴이 다릅니다(예: 0.1.0 또는 0.1.0-demo.3): ${version}`);
  // 데모 번호가 없는 정식판은 같은 번호의 모든 데모보다 높다(semver).
  return [Number(m[1]), Number(m[2]), Number(m[3]), m[4] === undefined ? Infinity : Number(m[4])];
}

export function compareVersions(a, b) {
  const x = parseVersion(a);
  const y = parseVersion(b);
  for (let i = 0; i < x.length; i++) {
    if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  }
  return 0;
}

/** "## …달라진 것" 절이 있으면 그 절의 목록 줄, 없으면 빈 줄이 아닌 모든 줄. */
export function notesFromText(text) {
  const lines = text.split(/\r?\n/);
  const start = lines.findIndex((l) => /^##\s.*달라진 것/.test(l));
  let picked = lines;
  if (start >= 0) {
    const rest = lines.slice(start + 1);
    const end = rest.findIndex((l) => /^##\s/.test(l));
    picked = rest.slice(0, end < 0 ? rest.length : end).filter((l) => /^\s*-\s/.test(l));
  }
  return picked
    .map((l) => l.replace(/^\s*-\s+/, '').replace(/\*\*|`/g, '').trim())
    .filter(Boolean)
    .slice(0, MAX_NOTES)
    .map((l) => {
      const chars = [...l];
      return chars.length > MAX_NOTE_CHARS ? `${chars.slice(0, MAX_NOTE_CHARS - 1).join('')}…` : l;
    });
}

export function validateManifest(m) {
  const fail = (what) => {
    throw new Error(`목록 글이 틀렸습니다: ${what}`);
  };
  if (m?.app !== APP) fail('app');
  parseVersion(m.version);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(m.published)) fail('published');
  if (!Array.isArray(m.notes) || m.notes.length > MAX_NOTES) fail('notes');
  if (m.notes.some((n) => typeof n !== 'string' || [...n].length > MAX_NOTE_CHARS)) fail('notes');
  for (const [target, nameOf] of Object.entries(FILES)) {
    const f = m.files?.[target];
    if (!f) fail(`갈래가 빠졌습니다(${target})`);
    if (f.name !== nameOf(m.version)) fail(`파일 이름(${target})`);
    if (!Number.isInteger(f.bytes) || f.bytes < 1 || f.bytes > MAX_FILE) fail(`파일 크기(${target})`);
    if (!/^[0-9a-f]{64}$/.test(f.sha256)) fail(`SHA-256(${target})`);
  }
}

export function makeManifest({ dir, version, notes, date }) {
  parseVersion(version);
  const expected = Object.values(FILES).map((nameOf) => nameOf(version));
  // dmg·SHA256SUMS는 함께 있어도 된다. 업데이트 파일 꼴인데 이름이 다르면 버전이나 갈래가 어긋난 것이다.
  const stray = fs.readdirSync(dir).filter((n) => /\.(deb|app\.tar\.gz)$/.test(n) && !expected.includes(n));
  if (stray.length) throw new Error(`파일 이름이 다릅니다: ${stray.join(', ')}`);
  const files = {};
  for (const [target, nameOf] of Object.entries(FILES)) {
    const name = nameOf(version);
    const full = path.join(dir, name);
    if (!fs.existsSync(full)) throw new Error(`갈래가 빠졌습니다(${target}): ${name}`);
    const data = fs.readFileSync(full);
    files[target] = { name, bytes: data.length, sha256: createHash('sha256').update(data).digest('hex') };
  }
  const manifest = {
    app: APP,
    version,
    published: date ?? new Date().toISOString().slice(0, 10),
    notes,
    files,
  };
  validateManifest(manifest);
  return JSON.stringify(manifest);
}

/** 서명은 manifest 글의 바이트에 한 것이므로 글을 한 글자도 바꾸지 않고 싣는다. */
export function wrap(manifest, signature) {
  validateManifest(JSON.parse(manifest));
  if (!signature.startsWith('-----BEGIN SSH SIGNATURE-----\n')) throw new Error('서명 파일 꼴이 다릅니다.');
  const latest = JSON.stringify({ schema: 1, manifest, signature });
  if (Buffer.byteLength(latest) > MAX_LATEST) throw new Error('latest.json이 너무 큽니다.');
  return latest;
}

/** `current`는 지금의 latest.json 글. 없으면(첫 게시) 어느 버전이든 된다. */
export function checkHigher(version, current) {
  parseVersion(version);
  if (current === undefined) return;
  const now = JSON.parse(JSON.parse(current).manifest).version;
  if (compareVersions(version, now) <= 0) {
    throw new Error(`지금 목록의 버전(${now})보다 높지 않습니다: ${version}`);
  }
}

function main(argv) {
  const [command, ...rest] = argv;
  const names = {
    make: ['dir', 'version', 'notes', 'date'],
    wrap: ['manifest', 'signature'],
    check: ['version', 'current'],
  }[command];
  if (!names) throw new Error('쓰임새: update-manifest.mjs make|wrap|check …(파일 머리 참고)');
  const { values } = parseArgs({
    args: rest,
    options: Object.fromEntries(names.map((n) => [n, { type: 'string' }])),
  });
  for (const n of names) {
    if (values[n] === undefined && n !== 'date' && n !== 'current') throw new Error(`--${n}이 필요합니다.`);
  }
  const read = (file) => fs.readFileSync(file, 'utf8');
  if (command === 'make') {
    process.stdout.write(makeManifest({ ...values, notes: notesFromText(read(values.notes)) }));
  } else if (command === 'wrap') {
    process.stdout.write(wrap(read(values.manifest), read(values.signature)));
  } else {
    checkHigher(values.version, values.current === undefined ? undefined : read(values.current));
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    main(process.argv.slice(2));
  } catch (error) {
    console.error(error.message);
    process.exit(1);
  }
}
