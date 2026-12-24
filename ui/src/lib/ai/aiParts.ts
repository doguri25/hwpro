// AI 제안에서 바뀐 글자만 골라낸다: 카드의 고치기 전·후 표시, 종이 위의 취소선과 딱지.
// 넣기만 하는 고침은 이웃 글자 하나를 닻으로 붙들고 온다(`AiEdit`의 `expect`와 `text`에 함께 있다). 그 글자는 바뀐 것이 아니다.
import type { AiChange, AiEdit } from '../backend';
import type { Box } from '../edit/geometry';
import type { FindRange, SelRect } from '../protocol';
import { AI_TEXT } from './aiText';

/** 글 조각. `changed`면 지우거나 넣는 글자다. */
export interface Part {
  text: string;
  changed: boolean;
}

/** 종이 위 표시 하나(고침 하나). */
export interface Mark {
  /** 제안의 차례(0부터). */
  i: number;
  /** 넣기만 하면 닻 글자의 어느 쪽인가. 지우거나 바꾸면 null. */
  caret: 'before' | 'after' | null;
  /** 넣는 글. 지우기만 하면 빈 글. */
  put: string;
  range: FindRange;
  /** 네모. 못 받았으면 빈 열. */
  rects: SelRect[];
}

/** 넣기만 하는 고침이면 닻을 뗀 글과 놓일 쪽. */
function inserted(e: AiEdit): { caret: 'before' | 'after'; put: string } | null {
  if (e.text.startsWith(e.expect)) return { caret: 'after', put: e.text.slice(e.expect.length) };
  if (e.text.endsWith(e.expect)) return { caret: 'before', put: e.text.slice(0, -e.expect.length) };
  return null;
}

/** 제안들의 종이 위 표시(네모는 아직 비었다). */
export function marksOf(changes: AiChange[]): Mark[] {
  return changes.flatMap((c, i) =>
    c.edits.map((e) => ({ i, caret: null, put: e.text, ...inserted(e), range: { start: e.start, end: e.end }, rects: [] })),
  );
}

/** 카드에서 바뀐 글자 앞뒤로 보일 그대로인 글자 수와, 이만큼은 더 길어야 줄인다. */
const [KEEP, SLACK] = [24, 10];

/** 그대로인 긴 글을 바뀐 글자 둘레만 남기고 …로 줄인다(낱말 사이에서). `head`·`tail`: 앞·뒤에 바뀐 글자가 있다. */
function shorten(text: string, head: boolean, tail: boolean): string {
  const ch = [...text];
  if (ch.length <= (head && tail ? KEEP * 2 : KEEP) + SLACK) return text;
  const from = ch.slice(0, KEEP);
  const cut = from.lastIndexOf(' ');
  const first = head ? from.slice(0, ch[KEEP] !== ' ' && cut >= KEEP - SLACK ? cut : KEEP) : [];
  const to = ch.slice(-KEEP);
  const skip = to.indexOf(' ');
  const last = tail ? to.slice(ch[ch.length - KEEP - 1] !== ' ' && skip !== -1 && skip < SLACK ? skip + 1 : 0) : [];
  return `${first.join('')}…${last.join('')}`;
}

/** 카드에 보일 고치기 전·후를 바뀐 글자와 그대로인 글자로 나눈다. 바뀐 글자는 모두 보이고, 그대로인 긴 글은 두 줄 모두 같은 자리에서 줄인다. */
export function partsOf(c: AiChange): { before: Part[]; after: Part[] } {
  // 그대로인 글과 바뀐 곳을 번갈아 놓는다(그대로인 글은 바뀐 곳보다 하나 많고, 비어 있을 수 있다).
  const same = [''];
  const diff: { del: string; ins: string }[] = [];
  const ch = [...c.find];
  let at = 0;
  for (const e of c.edits) {
    const from = e.start.offset - c.start.offset;
    const ins = inserted(e);
    same[same.length - 1] += ch.slice(at, from).join('') + (ins?.caret === 'after' ? e.expect : '');
    diff.push({ del: ins ? '' : e.expect, ins: ins ? ins.put : e.text });
    same.push(ins?.caret === 'before' ? e.expect : '');
    at = from + [...e.expect].length;
  }
  same[same.length - 1] += ch.slice(at).join('');

  const line = (changed: (d: { del: string; ins: string }) => string) => {
    const out: Part[] = [];
    const add = (text: string, changed: boolean) => {
      const last = out[out.length - 1];
      if (text === '') return;
      if (last?.changed === changed) last.text += text;
      else out.push({ text, changed });
    };
    same.forEach((text, i) => {
      add(shorten(text, i > 0, i < diff.length), false);
      if (i < diff.length) add(changed(diff[i]), true);
    });
    return out;
  };
  return { before: line((d) => d.del), after: line((d) => d.ins) };
}

/** 딱지에 담을 글자 수. 더 긴 글은 카드가 보인다. */
const CHIP_MAX_CHARS = 20;
/** 딱지 너비 어림(px): 한글 한 자, 그 밖의 한 자, 양쪽 여백. */
const [WIDE, NARROW, PAD] = [12, 7.5, 18];

/** 새 글 딱지를 놓을 자리. 같은 줄에서 앞 딱지와 겹치는 것은 놓지 않는다(카드가 모두 보인다). */
export function chips(items: { box: Pick<Box, 'left' | 'top'>; put: string }[]): { left: number; top: number; text: string }[] {
  const out: { left: number; top: number; text: string; right: number }[] = [];
  for (const { box, put } of items) {
    const text = put.trim() || (put && AI_TEXT.space);
    const n = [...text];
    if (n.length === 0 || n.length > CHIP_MAX_CHARS) continue;
    const right = box.left + PAD + n.reduce((w, c) => w + (c.codePointAt(0)! < 0x1100 ? NARROW : WIDE), 0);
    if (out.some((o) => Math.abs(o.top - box.top) < 22 && box.left < o.right && o.left < right)) continue;
    out.push({ left: box.left, top: box.top, text, right });
  }
  return out.map(({ left, top, text }) => ({ left, top, text }));
}
