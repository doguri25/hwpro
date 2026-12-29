#!/usr/bin/env node
// 한자 바꾸기(`/한자`)의 낱말표를 만든다: libhangul의 hanja.txt(BSD-3-Clause)에서 뜻과 소리가 적힌 글자와, 그 글자들로만 된 넉 자까지의 낱말을 고른다.
//
// 사용: node scripts/hanja.mjs <hanja.txt> [나갈 파일]
//
// 지금 것은 우분투 꾸러미 libhangul-data 0.1.0+git20230314-2build1의 /usr/share/libhangul/hanja/hanja.txt로 만들었다(2026-12-29).
// 한 줄이 소리 하나다: `가 家/집_가 價/값_가`, `가격 價格 加擊`. 차례는 원본 그대로(자주 쓰는 것이 앞)다.
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const [src, out = path.join(path.dirname(fileURLToPath(import.meta.url)), '../ui/src/lib/hanja/hanja.txt')] = process.argv.slice(2);
if (!src) {
  console.error('사용: node scripts/hanja.mjs <hanja.txt> [나갈 파일]');
  process.exit(2);
}
const rows = fs
  .readFileSync(src, 'utf8')
  .split('\n')
  .filter((l) => l !== '' && !l.startsWith('#'))
  .map((l) => {
    const [sound, hanja, ...hint] = l.split(':');
    return { sound, hanja, hint: hint.join(':').trim() };
  });
const size = (s) => [...s].length;
const known = new Set(rows.filter((r) => size(r.hanja) === 1 && r.hint !== '').map((r) => r.hanja));
const table = new Map();
for (const { sound, hanja, hint } of rows) {
  if (!/^[가-힣]{1,4}$/.test(sound)) continue;
  const one = size(hanja) === 1;
  if (one ? hint === '' || size(sound) !== 1 : size(hanja) !== size(sound) || ![...hanja].every((c) => known.has(c))) continue;
  const list = table.get(sound) ?? [];
  if (!table.has(sound)) table.set(sound, list);
  list.push(one ? `${hanja}/${hint.replace(/\s+/g, '_')}` : hanja);
}
fs.writeFileSync(out, [...table].map(([sound, list]) => `${sound} ${list.join(' ')}\n`).join(''));
console.log(`소리 ${table.size}개, 한자 ${known.size}자, ${fs.statSync(out).size.toLocaleString('en')}바이트`);
