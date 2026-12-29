#!/usr/bin/env node
// 설치 파일에 실리는 남의 코드의 허가서 알림을 모아 src-tauri/resources/THIRD-PARTY-NOTICES.txt 로 쓴다(두 번째 바퀴 L1).
//
// 사용:
//   node scripts/notices.mjs               파일을 다시 만든다.
//   node scripts/notices.mjs --check       만든 결과가 저장소의 파일과 바이트까지 같은지 본다(CI). 다르면 종료 코드 1.
//   node scripts/notices.mjs --out 경로    다른 곳에 쓴다(두 번 돌려 비교할 때).
//   node scripts/notices.mjs --self-test   허용하지 않은 허가·글 없는 꾸러미를 일부러 끼운 시험(저장소를 읽지 않는다).
//
// 모으는 것(실제로 묶이는 것만):
//  - Rust: `cargo tree -p bitgeul -e normal`을 대상 aarch64-apple-darwin과 x86_64-unknown-linux-gnu 두 번 돌려 합친다
//    (앱이 켜는 기능 그대로, 개발·빌드 전용 의존 제외. proc-macro는 코드를 만드는 데 쓰여 결과물에 스며들므로 넣는다).
//    허가·저장소 주소는 `cargo metadata`에서, 허가서 글은 이미 내려받은 꾸러미 폴더(LICENSE*·COPYING*·NOTICE*·UNLICENSE*)에서 읽는다.
//  - 화면: `vite build`가 만드는 묶음에 든 모듈이 속한 npm 꾸러미(빌드 결과는 쓰지 않는다).
//  - 글꼴(ui/public/licenses/fonts), whisper.cpp·ggml(whisper-rs-sys 안), 음성 모델과 한자 낱말표(scripts/notices-extra/).
// 네트워크를 쓰지 않는다(cargo는 --offline --locked, 꾸러미는 미리 내려받아 두어야 한다: `cargo fetch --locked`, `pnpm -C ui install`).
//
// 허가 고르기: `MIT OR Apache-2.0`처럼 고를 수 있으면 RANK 순서로 가장 앞선 것(MIT)을 고른다. 그 허가서 글이 꾸러미에 없고 다른
// 선택지가 있으면 다음 것으로 넘어간다. 허용 목록(RANK)에 없는 허가(GPL·AGPL·LGPL 등)만 남으면 이름을 적고 실패한다.
// MPL-2.0은 허용하되 이름을 따로 알린다(파일 단위 공개 조건이라 사람이 정한다).
// 허가서 글이 꾸러미에 없으면 이름을 적고 실패한다. 단 보유자 줄이 없는 표준 글(Apache-2.0·Unlicense·CC0·MPL-2.0)은 같은 글을 가진
// 다른 꾸러미의 것으로 갈음하고, 그것도 안 되는 꾸러미는 GAPS에 이름을 적어야 통과한다(그 경우 알림 파일에 "원문 없음"으로 밝힌다).
import { spawnSync } from 'node:child_process';
import { createRequire } from 'node:module';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const OUT_DEFAULT = path.join(ROOT, 'src-tauri/resources/THIRD-PARTY-NOTICES.txt');
const TARGETS = ['aarch64-apple-darwin', 'x86_64-unknown-linux-gnu'];

/** 허용하는 허가와 고르는 차례(앞설수록 먼저). */
const RANK = [
  'MIT', 'MIT-0', 'ISC', 'BSD-2-Clause', 'BSD-3-Clause', 'Zlib', '0BSD', 'Unlicense', 'CC0-1.0',
  'Apache-2.0', 'Apache-2.0 WITH LLVM-exception', 'BSL-1.0', 'Unicode-3.0', 'OFL-1.1', 'CDLA-Permissive-2.0', 'IJG',
  'MPL-2.0',
];
/** 알리되 막지는 않는 허가. */
const FLAGGED = new Set(['MPL-2.0']);
/** 보유자 줄이 없는 표준 글이라 다른 꾸러미의 같은 글로 갈음할 수 있는 허가. */
const CANON_IDS = ['Apache-2.0', 'Unlicense', 'CC0-1.0', 'MPL-2.0'];
/** 꾸러미 폴더 맨 위가 아닌 곳에 허가서가 있는 꾸러미(번들한 소스 것). 이름 → 폴더 맨 위로부터의 상대 경로. */
const EXTRA_FILES = {
  'whisper-rs-sys': ['whisper.cpp/LICENSE'],
};
/** 알림 파일에 따로 절을 둬서 싣기 때문에 꾸러미 절에서 뺀다(npm). */
const NPM_SKIP = new Set(['pretendard']);
/**
 * 꾸러미에는 허가서가 없지만 원 저장소에는 있는 것. 그 판을 낸 커밋(꾸러미의 .cargo_vcs_info.json)의 LICENSE를
 * scripts/notices-extra/upstream/에 그대로 두고 싣는다(2026-12-22에 받음). 판이 바뀌면 다시 받아 확인해야 하므로 판까지 맞아야 쓴다.
 */
const UPSTREAM = {
  // github.com/dropbox/rust-alloc-no-stdlib @0a81fd6928ea
  'alloc-stdlib 0.3.0': 'rust-alloc-no-stdlib.txt',
  // github.com/OpenByteDev/dlopen2 @cc80e4a0a90d
  'dlopen2 0.8.2': 'dlopen2.txt',
  'dlopen2_derive 0.4.3': 'dlopen2.txt',
  // github.com/nicoburns/wuff @0bb77cb34481
  'wuff 0.2.10': 'wuff.txt',
};
/**
 * 허가서 원문이 꾸러미에도 원 저장소에도 없어 SPDX 표기와 저장소 주소로만 알리는 것. 새로 생기면 사람이 보고 여기에 적는다.
 * objc2 넷: 저장소의 LICENSE.md가 "the MIT license"라고만 밝히고 보유자 줄과 글을 두지 않는다(2026-12-22 확인).
 */
const GAPS = new Set(['block2', 'objc2', 'objc2-encode', 'objc2-foundation']);

// ---------- SPDX 식 ----------

/** 식을 AST로: {id}, {and:[…]}, {or:[…]}. `A WITH B`는 한 낱말 "A WITH B"로 묶는다. 옛 표기 `/`는 OR로 본다. */
export function parseSpdx(expr) {
  const toks = expr.replace(/\//g, ' OR ').match(/\(|\)|[^\s()]+/g) ?? [];
  let i = 0;
  const peek = () => toks[i];
  function primary() {
    const t = toks[i++];
    if (t === undefined) throw new Error(`허가 식이 끝났습니다: ${expr}`);
    if (t === '(') {
      const e = orExpr();
      if (toks[i++] !== ')') throw new Error(`닫는 괄호가 없습니다: ${expr}`);
      return e;
    }
    if (t === ')' || t === 'AND' || t === 'OR' || t === 'WITH') throw new Error(`자리가 틀린 낱말 ${t}: ${expr}`);
    if (peek() === 'WITH') {
      i++;
      const ex = toks[i++];
      return { id: `${t} WITH ${ex}` };
    }
    return { id: t };
  }
  function andExpr() {
    const xs = [primary()];
    while (peek() === 'AND') { i++; xs.push(primary()); }
    return xs.length === 1 ? xs[0] : { and: xs };
  }
  function orExpr() {
    const xs = [andExpr()];
    while (peek() === 'OR') { i++; xs.push(andExpr()); }
    return xs.length === 1 ? xs[0] : { or: xs };
  }
  const e = orExpr();
  if (i !== toks.length) throw new Error(`식 끝에 남은 낱말: ${expr}`);
  return e;
}

/** 식을 만족시키는 길마다 "함께 지켜야 할 허가 모음"을 낸다(중복 없이, 정렬해서). */
export function alternatives(node) {
  if (node.id !== undefined) return [[node.id]];
  if (node.or) return node.or.flatMap(alternatives);
  let acc = [[]];
  for (const part of node.and) {
    const next = [];
    for (const a of acc) for (const b of alternatives(part)) next.push([...new Set([...a, ...b])]);
    acc = next;
  }
  return acc;
}

const rankOf = (id) => { const r = RANK.indexOf(id); return r < 0 ? Infinity : r; };
const cmp = (a, b) => (a < b ? -1 : a > b ? 1 : 0);

/** 허용하는 길만 남겨 차례대로(모음의 가장 뒤처진 허가가 앞선 것, 같으면 합이 작은 것, 같으면 글자 차례). */
export function allowedAlternatives(expr) {
  const alts = alternatives(parseSpdx(expr)).map((a) => [...a].sort((x, y) => rankOf(x) - rankOf(y) || cmp(x, y)));
  const ok = alts.filter((a) => a.every((id) => rankOf(id) !== Infinity));
  const key = (a) => [Math.max(...a.map(rankOf)), a.map(rankOf).reduce((s, r) => s + r, 0)];
  ok.sort((a, b) => {
    const [ka, kb] = [key(a), key(b)];
    return ka[0] - kb[0] || ka[1] - kb[1] || cmp(a.join('+'), b.join('+'));
  });
  return { ok, all: alts };
}

// ---------- 허가서 글 ----------

const LICENSE_FILE = /^(licen[sc]e|copying|notice|unlicense|readme\.ijg)/i;

/** 글 안에 어떤 허가가 들어 있는지(여러 허가를 묶은 파일이면 여러 개). 모르면 빈 집합. */
export function sniffIds(name, text) {
  const t = text.toLowerCase().replace(/\s+/g, ' ');
  const ids = new Set();
  if (/apache license/.test(t) && /version 2\.0/.test(t)) ids.add('Apache-2.0');
  if (/mozilla public license/.test(t)) ids.add('MPL-2.0');
  if (/free and unencumbered software released into the public domain/.test(t)) ids.add('Unlicense');
  if (/sil open font license/.test(t)) ids.add('OFL-1.1');
  if (/boost software license/.test(t)) ids.add('BSL-1.0');
  if (/creative commons/.test(t) && /cc0|public domain dedication/.test(t)) ids.add('CC0-1.0');
  if (/unicode license v3|unicode-3\.0/.test(t)) ids.add('Unicode-3.0');
  if (/permission is hereby granted, free of charge/.test(t)) {
    ids.add(/provided that the above copyright notice|shall be included in all copies/.test(t) ? 'MIT' : 'MIT-0');
  }
  if (/permission to use, copy, modify, and\/or distribute this software for any purpose/.test(t)) {
    ids.add(/provided that the above copyright notice/.test(t) ? 'ISC' : '0BSD');
  }
  if (/redistribution and use in source and binary forms/.test(t)) {
    ids.add(/neither the name|the name of the copyright holder|may be used to endorse/.test(t) ? 'BSD-3-Clause' : 'BSD-2-Clause');
  }
  if (/this software is provided 'as-is'|altered source versions must be plainly marked/.test(t)) ids.add('Zlib');
  if (/independent jpeg group/.test(t)) ids.add('IJG');
  if (ids.size === 0) {
    const n = name.toLowerCase();
    if (/mit/.test(n)) ids.add('MIT');
    else if (/apache/.test(n)) ids.add('Apache-2.0');
    else if (/unlicense/.test(n)) ids.add('Unlicense');
  }
  return ids;
}

const normText = (s) => s.replace(/\r\n?/g, '\n').replace(/[ \t]+$/gm, '').replace(/^\n+/, '').replace(/\n*$/, '\n');

/**
 * 꾸러미 하나의 허가를 정하고 글을 고른다.
 * pkg = { name, version, license(SPDX 식 또는 빈 글), files:[{name,text}], repository? }
 * canon = { 허가id: 표준 글 }  — 보유자 줄이 없는 글을 갈음할 때 쓴다.
 * 반환 { status:'ok'|'fail'|'gap', ids, texts:[글…], reason }
 */
export function resolvePackage(pkg, canon) {
  if (!pkg.license) return { status: 'fail', ids: [], texts: [], reason: '허가 표기(license)가 없음' };
  let alts;
  try {
    alts = allowedAlternatives(pkg.license);
  } catch (e) {
    return { status: 'fail', ids: [], texts: [], reason: `허가 식을 읽지 못함: ${e.message}` };
  }
  if (alts.ok.length === 0) {
    return { status: 'fail', ids: [], texts: [], reason: `허용하지 않은 허가: ${pkg.license}` };
  }
  const files = pkg.files.map((f) => ({ ...f, text: normText(f.text), ids: sniffIds(f.name, f.text) }));
  for (const alt of alts.ok) {
    const picked = new Map(); // 글 → true (중복 없이)
    const covered = new Set();
    const apache = alt.includes('Apache-2.0') || alt.includes('Apache-2.0 WITH LLVM-exception');
    for (const f of files) {
      const isNotice = /^notice/i.test(f.name);
      const hit = [...f.ids].filter((id) => alt.includes(id) || (id === 'Apache-2.0' && apache));
      if (hit.length > 0 || f.ids.size === 0 || (isNotice && apache)) {
        picked.set(f.text, true);
        hit.forEach((id) => covered.add(id));
        if (f.ids.size === 0) alt.forEach((id) => covered.add(id));
      }
    }
    for (const id of alt) {
      const base = id.replace(/ WITH .*/, '');
      if (!covered.has(id) && !covered.has(base) && CANON_IDS.includes(base) && canon[base]) {
        picked.set(canon[base], true);
        covered.add(id);
      }
    }
    if (alt.every((id) => covered.has(id))) {
      return { status: 'ok', ids: alt, texts: [...picked.keys()], reason: '' };
    }
  }
  // 어느 길도 글이 모자란다. 가장 앞선 길로 이름만 알린다.
  return { status: 'gap', ids: alts.ok[0], texts: [], reason: '허가서 글이 꾸러미에 없음' };
}

/** 표준 글: 같은 허가로 읽히는 글 가운데 가장 많이 나온 것. */
export function buildCanon(pkgs) {
  const count = {};
  for (const p of pkgs) {
    for (const f of p.files) {
      const text = normText(f.text);
      for (const id of sniffIds(f.name, f.text)) {
        if (!CANON_IDS.includes(id)) continue;
        // 한 글에 허가가 여럿 들었거나 보유자 줄이 붙어 짧아진 글은 표준으로 쓰지 않는다.
        if (sniffIds(f.name, f.text).size !== 1) continue;
        ((count[id] ??= new Map()).set(text, (count[id].get(text) ?? 0) + 1));
      }
    }
  }
  const canon = {};
  for (const [id, m] of Object.entries(count)) {
    canon[id] = [...m.entries()].sort((a, b) => b[1] - a[1] || b[0].length - a[0].length || cmp(a[0], b[0]))[0][0];
  }
  return canon;
}

/** 여러 꾸러미를 정해 `{ results:[{pkg,res}], failures:[글], gaps:[pkg], flagged:[pkg] }`로. */
export function resolveAll(pkgs, { gaps = GAPS } = {}) {
  const canon = buildCanon(pkgs);
  const results = [];
  const failures = [];
  const gapList = [];
  const flagged = [];
  for (const pkg of pkgs) {
    const res = resolvePackage(pkg, canon);
    if (res.status === 'fail') failures.push(`${pkg.name} ${pkg.version}: ${res.reason}`);
    else if (res.status === 'gap') {
      if (gaps.has(pkg.name)) gapList.push(pkg);
      else failures.push(`${pkg.name} ${pkg.version}: ${res.reason} (허가 ${pkg.license}). 원 저장소의 허가서를 받아 UPSTREAM에 더하거나, 거기에도 없으면 GAPS에 적어야 합니다`);
    }
    if (res.ids.some((id) => FLAGGED.has(id))) flagged.push(pkg);
    results.push({ pkg, res });
  }
  return { results, failures, gaps: gapList, flagged };
}

// ---------- 알림 글 만들기 ----------

function wrapList(items, indent, width = 100) {
  const lines = [];
  let cur = indent;
  for (const [i, it] of items.entries()) {
    const piece = it + (i < items.length - 1 ? ', ' : '');
    if (cur.trim() !== '' && cur.length + piece.length > width) {
      lines.push(cur.trimEnd());
      cur = indent;
    }
    cur += piece;
  }
  if (cur.trim() !== '') lines.push(cur.trimEnd());
  return lines.join('\n');
}

const RULE = '='.repeat(78);
const THIN = '-'.repeat(78);

/** 같은 글끼리 묶어 "[번호] 꾸러미 목록 / 글" 덩어리로. 번호는 prefix 뒤에 1부터. */
function groupSection(entries, prefix) {
  // entries: [{label:'name version', texts:[글]}]
  const byText = new Map();
  for (const e of entries) {
    for (const t of e.texts) {
      if (!byText.has(t)) byText.set(t, []);
      byText.get(t).push(e.label);
    }
  }
  // 많이 쓰인 글이 먼저, 같으면 글자 차례
  const groups = [...byText.entries()].sort((a, b) => b[1].length - a[1].length || cmp(a[0], b[0]));
  const out = [];
  groups.forEach(([text, labels], i) => {
    const names = [...new Set(labels)].sort(cmp);
    out.push(`[${prefix}-${i + 1}] 이 글이 적용되는 꾸러미 ${names.length}개`);
    out.push(wrapList(names, '  '));
    out.push(THIN);
    out.push(text.trimEnd());
    out.push('');
    out.push('');
  });
  return { text: out.join('\n'), groups: groups.length };
}

function licenseTable(results) {
  const count = new Map();
  for (const { res } of results) {
    const k = res.ids.length ? res.ids.join(' + ') : '(없음)';
    count.set(k, (count.get(k) ?? 0) + 1);
  }
  return [...count.entries()].sort((a, b) => b[1] - a[1] || cmp(a[0], b[0]));
}

/**
 * 알림 파일 전체 글. input = { fonts:{readme, files:[{name,text}]}, whisper:{text}, model:{text}, hanja:{text}, rust:{…resolveAll 결과}, npm:{…} }
 */
export function renderNotices(input) {
  const out = [];
  const rustEntries = input.rust.results.filter((r) => r.res.status === 'ok').map((r) => ({ label: `${r.pkg.name} ${r.pkg.version}`, texts: r.res.texts }));
  const npmEntries = input.npm.results.filter((r) => r.res.status === 'ok').map((r) => ({ label: `${r.pkg.name} ${r.pkg.version}`, texts: r.res.texts }));
  const rustSec = groupSection(rustEntries, '3');
  const npmSec = groupSection(npmEntries, '4');

  out.push('빛글에 함께 실린 남의 코드·글꼴·음성 모델의 허가서 알림');
  out.push(RULE);
  out.push('');
  out.push('빛글은 아래 소프트웨어와 글꼴을 쓰고, 음성 모델은 사용자가 시작할 때 내려받아 씁니다. 이 글은 그 허가 조건이 요구하는');
  out.push('저작권 알림과 허가서 글을 함께 드리려고 모았습니다. 허가서 글은 각 꾸러미가 낸 파일 그대로이고, 같은 글은 한 번만');
  out.push('싣고 그 글이 적용되는 꾸러미 이름을 위에 묶어 적었습니다. 이 파일은 scripts/notices.mjs가 만듭니다(손으로 고치지 않습니다).');
  out.push('');
  out.push('차례');
  out.push('  1. 글꼴');
  out.push('  2. 음성 인식(whisper.cpp·ggml)과 음성 모델');
  out.push(`  3. Rust 꾸러미 ${input.rust.results.length}개`);
  out.push(`  4. 화면(npm) 꾸러미 ${input.npm.results.length}개`);
  out.push('  5. 한자 낱말표');
  if (input.rust.gaps.length + input.npm.gaps.length > 0) out.push('  6. 허가서 원문이 꾸러미에 들어 있지 않은 꾸러미');
  out.push('');
  out.push('고를 수 있는 허가(예: MIT 또는 Apache-2.0)는 MIT를 택했고, 그 글이 꾸러미에 없을 때만 다음 것을 택했습니다.');
  out.push('');
  out.push('Rust 꾸러미의 택한 허가별 개수');
  for (const [k, n] of licenseTable(input.rust.results)) out.push(`  ${String(n).padStart(4)}  ${k}`);
  out.push('');
  out.push('화면 꾸러미의 택한 허가별 개수');
  for (const [k, n] of licenseTable(input.npm.results)) out.push(`  ${String(n).padStart(4)}  ${k}`);
  out.push('');
  out.push('');

  // 1. 글꼴
  out.push(RULE);
  out.push('1. 글꼴');
  out.push(RULE);
  out.push('');
  out.push(normText(input.fonts.readme).trimEnd());
  out.push('');
  for (const f of input.fonts.files) {
    out.push(THIN);
    out.push(`원문: ${f.name}`);
    out.push(THIN);
    out.push(normText(f.text).trimEnd());
    out.push('');
  }
  out.push('');
  out.push('화면 꾸러미로 들어 있는 글꼴(@fontsource/gothic-a1, @fontsource/ibm-plex-sans-kr)의 허가서는 4절에 있습니다.');
  out.push('');
  out.push('');

  // 2. 음성
  out.push(RULE);
  out.push('2. 음성 인식(whisper.cpp·ggml)과 음성 모델');
  out.push(RULE);
  out.push('');
  out.push(normText(input.whisper.text).trimEnd());
  out.push('');
  out.push(normText(input.model.text).trimEnd());
  out.push('');
  out.push('');

  // 3. Rust
  out.push(RULE);
  out.push(`3. Rust 꾸러미 ${input.rust.results.length}개`);
  out.push(RULE);
  out.push('');
  if (input.rust.flagged.length > 0) {
    out.push('다음 꾸러미는 Mozilla Public License 2.0(MPL-2.0)입니다. 빛글은 이 꾸러미들의 소스를 고치지 않고 쓰며, 소스는');
    out.push('crates.io에서 받을 수 있습니다(https://crates.io/crates/<이름>/<판>):');
    out.push(wrapList(input.rust.flagged.map((p) => `${p.name} ${p.version}`).sort(cmp), '  '));
    out.push('');
  }
  out.push(rustSec.text.trimEnd());
  out.push('');
  out.push('');

  // 4. npm
  out.push(RULE);
  out.push(`4. 화면(npm) 꾸러미 ${input.npm.results.length}개`);
  out.push(RULE);
  out.push('');
  out.push(npmSec.text.trimEnd());
  out.push('');
  out.push('');

  // 5. 한자
  out.push(RULE);
  out.push('5. 한자 낱말표');
  out.push(RULE);
  out.push('');
  out.push(normText(input.hanja.text).trimEnd());
  out.push('');
  out.push('');

  // 6. 원문 없음
  const gaps = [...input.rust.gaps, ...input.npm.gaps];
  if (gaps.length > 0) {
    out.push(RULE);
    out.push('6. 허가서 원문이 꾸러미에 들어 있지 않은 꾸러미');
    out.push(RULE);
    out.push('');
    out.push('아래 꾸러미는 허가 표기(SPDX)만 있고, 꾸러미와 원 저장소 어디에도 보유자 줄이 든 허가서 원문이 없습니다. 표기와 저장소 주소를 알립니다.');
    out.push('');
    for (const p of gaps.sort((a, b) => cmp(a.name + a.version, b.name + b.version))) {
      out.push(`  ${p.name} ${p.version}`);
      out.push(`    허가: ${p.license}`);
      if (p.repository) out.push(`    저장소: ${p.repository}`);
    }
    out.push('');
  }
  return out.join('\n').replace(/\n{4,}/g, '\n\n\n').replace(/\n*$/, '\n');
}

// ---------- 저장소에서 읽기 ----------

function readFileSafe(p) {
  return fs.readFileSync(p, 'utf8');
}

function licenseFilesIn(dir, extra = []) {
  const files = [];
  for (const n of fs.readdirSync(dir).sort()) {
    const p = path.join(dir, n);
    if (LICENSE_FILE.test(n) && fs.statSync(p).isFile()) files.push({ name: n, text: readFileSafe(p) });
  }
  for (const rel of extra) {
    const p = path.join(dir, rel);
    if (fs.existsSync(p)) files.push({ name: rel, text: readFileSafe(p) });
  }
  return files;
}

function run(cmd, args, opts = {}) {
  // CI는 CARGO_TERM_COLOR=always를 둔다. 색 부호가 섞이면 줄을 읽지 못하므로 늘 끈다.
  const env = { ...process.env, CARGO_TERM_COLOR: 'never', NO_COLOR: '1', FORCE_COLOR: '0' };
  const r = spawnSync(cmd, args, { encoding: 'utf8', maxBuffer: 512 * 1024 * 1024, env, ...opts });
  if (r.status !== 0) throw new Error(`${cmd} ${args.join(' ')} 실패(${r.status}): ${(r.stderr ?? '').slice(-2000)}`);
  return r.stdout;
}

/** 앱(src-tauri의 bitgeul)이 링크하는 registry 꾸러미를 두 대상에서 합쳐 [{name, version}]로. */
function rustLinked() {
  const set = new Map();
  for (const target of TARGETS) {
    const text = run('cargo', ['tree', '-p', 'bitgeul', '--locked', '--offline', '--target', target, '-e', 'normal', '--prefix', 'none', '-f', '{p}'], { cwd: ROOT });
    for (const raw of text.split('\n')) {
      const line = raw.trim();
      if (!line) continue;
      const m = /^(\S+) v(\S+)(?: \(proc-macro\))?(?: \((.*?)\))?(?: \(\*\))?$/.exec(line.replace(/ \(\*\)$/, '').replace(/ \(proc-macro\)/, ''));
      if (!m) throw new Error(`cargo tree 줄을 읽지 못함: ${line}`);
      const [, name, version, src] = m;
      if (src && src.startsWith('/')) continue; // 우리 꾸러미(경로)
      if (src) throw new Error(`registry가 아닌 출처의 꾸러미: ${line}`);
      set.set(`${name}\0${version}`, { name, version });
    }
  }
  return [...set.values()].sort((a, b) => cmp(a.name, b.name) || cmp(a.version, b.version));
}

function rustPackages() {
  const meta = JSON.parse(run('cargo', ['metadata', '--locked', '--offline', '--format-version', '1'], { cwd: ROOT }));
  const byKey = new Map(meta.packages.map((p) => [`${p.name}\0${p.version}`, p]));
  return rustLinked().map(({ name, version }) => {
    const p = byKey.get(`${name}\0${version}`);
    if (!p) throw new Error(`cargo metadata에 없는 꾸러미: ${name} ${version}`);
    const dir = path.dirname(p.manifest_path);
    if (!fs.existsSync(dir)) throw new Error(`꾸러미 폴더가 없음(cargo fetch --locked 필요): ${name} ${version}`);
    let files = licenseFilesIn(dir, EXTRA_FILES[name] ?? []);
    if (p.license_file && !files.some((f) => f.name === p.license_file)) {
      const lf = path.join(dir, p.license_file);
      if (fs.existsSync(lf)) files.push({ name: p.license_file, text: readFileSafe(lf) });
    }
    const up = UPSTREAM[`${name} ${version}`];
    if (up && files.length === 0) files = [{ name: 'LICENSE', text: readFileSafe(path.join(ROOT, 'scripts/notices-extra/upstream', up)) }];
    return { name, version, license: p.license ?? '', repository: p.repository ?? '', files };
  });
}

/** vite build가 묶는 모듈이 속한 npm 꾸러미. 빌드 결과는 메모리에만 둔다. */
async function npmPackages() {
  const ui = path.join(ROOT, 'ui');
  if (!fs.existsSync(path.join(ui, 'node_modules'))) throw new Error('ui/node_modules가 없음: pnpm -C ui install --frozen-lockfile 먼저');
  const require = createRequire(path.join(ui, 'package.json'));
  const vite = await import(require.resolve('vite'));
  const ids = new Set();
  const cwd = process.cwd();
  process.chdir(ui);
  try {
    await vite.build({
      root: ui,
      logLevel: 'silent',
      build: { write: false, outDir: path.join(ui, 'dist-notices-unused'), reportCompressedSize: false },
      plugins: [{
        name: 'notices-collect',
        buildEnd() { for (const id of this.getModuleIds()) ids.add(id); },
        generateBundle(_o, bundle) {
          for (const f of Object.values(bundle)) {
            if (f.type === 'asset') for (const o of f.originalFileNames ?? []) ids.add(path.resolve(ui, o));
            else for (const m of Object.keys(f.modules ?? {})) ids.add(m);
          }
        },
      }],
    });
  } finally {
    process.chdir(cwd);
  }
  const roots = new Map(); // 꾸러미 폴더 → true
  for (const raw of ids) {
    const id = raw.replace(/[?#].*$/, '');
    const i = id.lastIndexOf('/node_modules/');
    if (i < 0) continue;
    const rest = id.slice(i + '/node_modules/'.length).split('/');
    const n = rest[0].startsWith('@') ? 2 : 1;
    if (rest.length < n) continue;
    roots.set(id.slice(0, i + '/node_modules/'.length) + rest.slice(0, n).join('/'), true);
  }
  const pkgs = [];
  for (const dir of [...roots.keys()].sort()) {
    const j = JSON.parse(readFileSafe(path.join(dir, 'package.json')));
    if (NPM_SKIP.has(j.name)) continue;
    const lic = typeof j.license === 'string' ? j.license : (j.license?.type ?? '');
    const repo = typeof j.repository === 'string' ? j.repository : (j.repository?.url ?? '');
    pkgs.push({ name: j.name, version: j.version, license: lic, repository: repo, files: licenseFilesIn(dir) });
  }
  return pkgs.sort((a, b) => cmp(a.name, b.name) || cmp(a.version, b.version));
}

function staticSections() {
  const fontsDir = path.join(ROOT, 'ui/public/licenses/fonts');
  const names = fs.readdirSync(fontsDir).filter((n) => fs.statSync(path.join(fontsDir, n)).isDirectory()).sort();
  const fonts = {
    readme: readFileSafe(path.join(fontsDir, 'README.txt')),
    files: names.map((n) => ({ name: `${n}/OFL.txt`, text: readFileSafe(path.join(fontsDir, n, 'OFL.txt')) })),
  };
  const sysDir = rustPackagesDirOf('whisper-rs-sys');
  const wtext = readFileSafe(path.join(sysDir, 'whisper.cpp/LICENSE'));
  const whisper = {
    text: [
      '음성 인식 엔진 whisper.cpp(와 그 안의 텐서 라이브러리 ggml)',
      THIN,
      '빛글은 whisper-rs(Unlicense)를 거쳐 whisper.cpp를 앱 안에 링크합니다. whisper.cpp와 ggml의 소스는 whisper-rs-sys 꾸러미 안에',
      '들어 있고(whisper.cpp/ 폴더, ggml은 그 안의 ggml/ 폴더) 아래 MIT 허가서 하나가 둘 다에 적용됩니다(ggml/ 폴더에는 따로 허가서',
      '파일이 없습니다). 원문(whisper.cpp/LICENSE):',
      '',
      normText(wtext).trimEnd(),
    ].join('\n'),
  };
  const modelExtra = readFileSafe(path.join(ROOT, 'scripts/notices-extra/whisper-model.txt'));
  const hanja = readFileSafe(path.join(ROOT, 'scripts/notices-extra/hanja.txt'));
  return { fonts, whisper, model: { text: modelExtra }, hanja: { text: hanja } };
}

function rustPackagesDirOf(name) {
  const meta = JSON.parse(run('cargo', ['metadata', '--locked', '--offline', '--format-version', '1'], { cwd: ROOT }));
  const p = meta.packages.find((x) => x.name === name);
  if (!p) throw new Error(`꾸러미가 없음: ${name}`);
  return path.dirname(p.manifest_path);
}

async function generate() {
  // 화면 빌드가 알림 글을 `?raw`로 끌어오므로 파일이 없으면 빈 파일을 먼저 둔다(꾸러미 목록에는 영향이 없다).
  if (!fs.existsSync(OUT_DEFAULT)) {
    fs.mkdirSync(path.dirname(OUT_DEFAULT), { recursive: true });
    fs.writeFileSync(OUT_DEFAULT, '');
  }
  const rust = resolveAll(await Promise.resolve(rustPackages()));
  const npm = resolveAll(await npmPackages());
  const stat = staticSections();
  const failures = [...rust.failures.map((f) => `[Rust] ${f}`), ...npm.failures.map((f) => `[화면] ${f}`)];
  return { text: failures.length ? '' : renderNotices({ ...stat, rust, npm }), failures, rust, npm };
}

function report(g) {
  const lines = [];
  lines.push(`Rust 꾸러미 ${g.rust.results.length}개, 화면 꾸러미 ${g.npm.results.length}개`);
  for (const [name, r] of [['Rust', g.rust], ['화면', g.npm]]) {
    for (const [k, n] of licenseTable(r.results)) lines.push(`  ${name} ${String(n).padStart(4)}  ${k}`);
    if (r.flagged.length) lines.push(`  ${name} MPL-2.0 꾸러미(사람이 정함): ${r.flagged.map((p) => `${p.name} ${p.version}`).join(', ')}`);
    if (r.gaps.length) lines.push(`  ${name} 허가서 원문 없음(GAPS): ${r.gaps.map((p) => `${p.name} ${p.version}`).join(', ')}`);
  }
  console.error(lines.join('\n'));
}

// ---------- 자기 시험 ----------

function selfTest() {
  const MIT_TEXT = 'MIT License\n\nCopyright (c) 2020 Someone\n\nPermission is hereby granted, free of charge, to any person obtaining a copy\nof this software, to deal in the Software without restriction, subject to the following conditions:\n\nThe above copyright notice and this permission notice shall be included in all copies.\n';
  const APACHE_TEXT = '                                 Apache License\n                           Version 2.0, January 2004\n';
  const UNLICENSE_TEXT = 'This is free and unencumbered software released into the public domain.\n';
  const GPL_TEXT = 'GNU GENERAL PUBLIC LICENSE\nVersion 3, 29 June 2007\n';
  const mit = (name, extra = {}) => ({ name, version: '1.0.0', license: 'MIT', repository: '', files: [{ name: 'LICENSE', text: MIT_TEXT }], ...extra });
  const apache = { name: 'canon-src', version: '1.0.0', license: 'Apache-2.0', repository: '', files: [{ name: 'LICENSE-APACHE', text: APACHE_TEXT }] };

  // 식 읽기와 고르기
  assert.deepEqual(allowedAlternatives('MIT OR Apache-2.0').ok[0], ['MIT']);
  assert.deepEqual(allowedAlternatives('Apache-2.0/MIT').ok[0], ['MIT']);
  assert.deepEqual(allowedAlternatives('Unlicense OR MIT').ok[0], ['MIT']);
  assert.deepEqual(allowedAlternatives('(MIT OR Apache-2.0) AND Unicode-3.0').ok[0], ['MIT', 'Unicode-3.0']);
  assert.deepEqual(allowedAlternatives('Apache-2.0 WITH LLVM-exception OR GPL-3.0-only').ok.map((a) => a.join('+')), ['Apache-2.0 WITH LLVM-exception']);
  assert.equal(allowedAlternatives('GPL-3.0-only').ok.length, 0);
  assert.equal(allowedAlternatives('MIT AND GPL-2.0-or-later').ok.length, 0);
  assert.equal(allowedAlternatives('GPL-3.0-only OR MIT').ok[0][0], 'MIT');

  // 허용하지 않은 허가는 이름을 적고 실패
  for (const lic of ['GPL-3.0-only', 'AGPL-3.0-or-later', 'LGPL-2.1-only', 'MIT AND GPL-3.0-only', 'SSPL-1.0', 'LicenseRef-custom']) {
    const r = resolveAll([mit('bad-crate', { license: lic, files: [{ name: 'LICENSE', text: GPL_TEXT }] })]);
    assert.equal(r.failures.length, 1, lic);
    assert.match(r.failures[0], /bad-crate 1\.0\.0: 허용하지 않은 허가/, lic);
  }
  // 고를 수 있으면 허용 쪽을 고른다
  {
    const r = resolveAll([mit('either', { license: 'GPL-3.0-only OR MIT' })]);
    assert.equal(r.failures.length, 0);
    assert.deepEqual(r.results[0].res.ids, ['MIT']);
  }
  // 허가서 글이 없으면 이름을 적고 실패, GAPS에 있으면 통과하되 gaps로 알린다
  {
    const nofile = mit('no-text', { files: [] });
    const r = resolveAll([nofile, mit('fine')]);
    assert.equal(r.failures.length, 1);
    assert.match(r.failures[0], /no-text 1\.0\.0: 허가서 글이 꾸러미에 없음/);
    const r2 = resolveAll([nofile], { gaps: new Set(['no-text']) });
    assert.equal(r2.failures.length, 0);
    assert.equal(r2.gaps.length, 1);
  }
  // 표준 글(Apache)은 다른 꾸러미 것으로 갈음한다. MIT는 보유자 줄이 있어 갈음하지 않는다.
  {
    const dual = { name: 'dual', version: '1.0.0', license: 'MIT OR Apache-2.0', repository: '', files: [] };
    const r = resolveAll([apache, dual]);
    assert.equal(r.failures.length, 0);
    assert.deepEqual(r.results[1].res.ids, ['Apache-2.0']);
    assert.equal(r.results[1].res.texts[0], normText(APACHE_TEXT));
    const r2 = resolveAll([apache, mit('only-mit', { files: [] })]);
    assert.equal(r2.failures.length, 1);
  }
  // 허가 표기가 없는 꾸러미
  assert.match(resolveAll([mit('nolic', { license: '' })]).failures[0], /허가 표기\(license\)가 없음/);
  // MPL-2.0은 막지 않고 알린다
  {
    const mpl = { name: 'mpl-crate', version: '1.0.0', license: 'MPL-2.0', repository: '', files: [{ name: 'LICENSE', text: 'Mozilla Public License Version 2.0\n' }] };
    const r = resolveAll([mpl]);
    assert.equal(r.failures.length, 0);
    assert.equal(r.flagged.length, 1);
  }
  // 만든 글이 두 번 만들어도 같고, 같은 글은 한 번만 실린다
  {
    const mk = () => {
      const unl = { name: 'unl', version: '2.0.0', license: 'Unlicense', repository: '', files: [{ name: 'UNLICENSE', text: UNLICENSE_TEXT }] };
      return resolveAll([mit('a'), mit('b'), unl]);
    };
    const stat = { fonts: { readme: 'R\n', files: [{ name: 'X/OFL.txt', text: 'O\n' }] }, whisper: { text: 'W\n' }, model: { text: 'M\n' }, hanja: { text: 'H\n' } };
    const t1 = renderNotices({ ...stat, rust: mk(), npm: resolveAll([]) });
    const t2 = renderNotices({ ...stat, rust: mk(), npm: resolveAll([]) });
    assert.equal(t1, t2);
    assert.equal(t1.split('Permission is hereby granted').length - 1, 1);
    assert.match(t1, /\[3-1\] 이 글이 적용되는 꾸러미 2개\n  a 1\.0\.0, b 1\.0\.0/);
  }
  console.log('notices.mjs --self-test 통과');
}

// ---------- 진입 ----------

async function main() {
  const args = process.argv.slice(2);
  if (args.includes('--self-test')) { selfTest(); return; }
  const check = args.includes('--check');
  const oi = args.indexOf('--out');
  const out = oi >= 0 ? path.resolve(args[oi + 1]) : OUT_DEFAULT;
  if (check && !fs.existsSync(out)) {
    console.error(`${path.relative(ROOT, out)}가 없습니다. node scripts/notices.mjs 로 만드세요.`);
    process.exit(1);
  }
  const g = await generate();
  report(g);
  if (g.failures.length) {
    console.error(`\n실패 ${g.failures.length}건:`);
    for (const f of g.failures) console.error(`  - ${f}`);
    process.exit(1);
  }
  if (check) {
    const have = fs.readFileSync(out, 'utf8');
    if (have !== g.text) {
      const a = have.split('\n');
      const b = g.text.split('\n');
      let i = 0;
      while (i < a.length && i < b.length && a[i] === b[i]) i++;
      console.error(`${path.relative(ROOT, out)}가 지금 꾸러미와 다릅니다(${i + 1}째 줄부터). node scripts/notices.mjs 로 다시 만들어 함께 올리세요.`);
      process.exit(1);
    }
    console.error(`${path.relative(ROOT, out)}가 지금 꾸러미와 같습니다(${Buffer.byteLength(g.text)} 바이트).`);
    return;
  }
  fs.mkdirSync(path.dirname(out), { recursive: true });
  fs.writeFileSync(out, g.text);
  console.error(`${path.relative(ROOT, out)} ${Buffer.byteLength(g.text)} 바이트를 썼습니다.`);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((e) => { console.error(e.stack ?? String(e)); process.exit(1); });
}
