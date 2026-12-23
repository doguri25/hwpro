// 클립보드 HTML에 든 표를 칸 글의 격자로 읽는다. 브라우저와 워드의 글(text/plain)은 칸 안 줄바꿈을 감싸지 않고 합친 칸과 빈 첫
// 칸의 자리를 적지 않아, 글만으로는 값이 제 열에 가지 않는다. HTML은 글로만 읽고 문서나 화면에 넣지 않는다.
import type { Block } from './cellClip';

export interface HtmlTable {
  /** 합친 칸을 펼친 칸 글(왼쪽 위에만 글이 있다). 줄마다 칸 수가 다를 수 있다. 너무 크면 null. */
  grid: Block | null;
  /** 칸이 하나뿐이다(합친 칸이라도). */
  single: boolean;
  /** 칸 안에 표가 또 들었다: 그 칸의 글은 믿을 것이 못 된다. */
  nested: boolean;
  /** 칸 안에서 줄을 바꾸는 표시(br)로 나눈 줄이 있다. */
  broken: boolean;
}

/** 펼친 칸 수의 한도(colspan·rowspan으로 부풀린 표를 막는다). */
const GRID_MAX = 200_000;

const SKIP = new Set(['STYLE', 'SCRIPT', 'TITLE', 'TEMPLATE', 'RT', 'RP']);
const BLOCKS = new Set(
  'ADDRESS ARTICLE ASIDE BLOCKQUOTE CENTER DD DIV DL DT FIGCAPTION FIGURE FOOTER FORM H1 H2 H3 H4 H5 H6 HEADER HR LI MAIN NAV OL P PRE SECTION TABLE TBODY TD TFOOT TH THEAD TR UL'.split(' '),
);

const styleOf = (e: Element): string => e.getAttribute('style') ?? '';
const hidden = (e: Element): boolean => e.hasAttribute('hidden') || /display\s*:\s*none/i.test(styleOf(e));
const displayOf = (e: Element | null): string => /(?:^|;)\s*display\s*:\s*([a-z-]+)\s*(?:!|;|$)/i.exec(e ? styleOf(e) : '')?.[1].toLowerCase() ?? '';
/**
 * 줄을 나누는 태그인가. flex·grid 상자의 자식은 무엇이든 한 덩이씩 놓이므로 나눈다. 그 밖에는 어떻게 보이게 했는지(`display`)를
 * 먼저 보고, 적지 않았으면 태그 이름을 따른다.
 */
const isBlock = (e: Element): boolean => {
  if (/^(?:inline-)?(?:flex|grid)$/.test(displayOf(e.parentElement))) return true;
  const show = displayOf(e);
  if (/^inline(?:-|$)/.test(show)) return false;
  return BLOCKS.has(e.tagName) || /^(?:block|flow-root|flex|grid|table|list-item)$/.test(show);
};
/** 칸 폭만 정하는 빈 줄인가(워드와 엑셀이 합친 칸이 있는 표의 끝에 붙인다). */
const widthsOnly = (tr: Element): boolean => tr.getAttribute('height') === '0' && !/\S/.test(tr.textContent ?? '');

/** 노드가 표 하나뿐이면(표 밖에 글이 없고 표가 둘이 아니다) 그 표. */
function only(root: Node): HTMLTableElement | null {
  const tables: Element[] = [];
  const text = (n: Node): boolean => {
    for (let c = n.firstChild; c; c = c.nextSibling) {
      if (c.nodeType === Node.TEXT_NODE) {
        if (/\S/.test(c.nodeValue ?? '')) return true;
      } else if (c.nodeType === Node.ELEMENT_NODE) {
        const e = c as Element;
        if (SKIP.has(e.tagName) || hidden(e)) continue;
        if (e.tagName === 'TABLE') tables.push(e);
        else if (text(e)) return true;
      }
    }
    return false;
  };
  return !text(root) && tables.length === 1 ? (tables[0] as HTMLTableElement) : null;
}

/** 칸의 글: 화면에 보이는 대로 빈칸을 접고, 문단과 br마다 줄을 나눈다. `broken`은 br 뒤에 줄이 더 있는가. */
function cellText(td: Element): { text: string; broken: boolean } {
  const lines: string[] = [];
  let line = '';
  let [br, broken] = [false, false];
  /** `end`: 줄을 바꾸는 표시라 빈 줄이라도 한 줄이다. */
  const flush = (end: boolean) => {
    if (end || line !== '') {
      lines.push(line);
      broken ||= br;
    }
    br ||= end;
    line = '';
  };
  const walk = (n: Node, pre: boolean): void => {
    for (let c = n.firstChild; c; c = c.nextSibling) {
      if (c.nodeType === Node.TEXT_NODE) {
        const s = c.nodeValue ?? '';
        if (pre) {
          s.split(/\r\n?|\n/).forEach((part, i) => {
            if (i > 0) flush(true);
            line += part;
          });
        } else {
          const t = s.replace(/[ \t\r\n\f]+/g, ' ');
          line += line === '' || line.endsWith(' ') ? t.replace(/^ /, '') : t;
        }
      } else if (c.nodeType === Node.ELEMENT_NODE) {
        const e = c as Element;
        if (SKIP.has(e.tagName) || hidden(e)) continue;
        if (e.tagName === 'BR') {
          flush(true);
          continue;
        }
        const block = isBlock(e);
        if (block) flush(false);
        const space = /white-space\s*:\s*([a-z-]+)/i.exec(styleOf(e))?.[1];
        walk(e, space ? /^(pre|break-spaces)/i.test(space) : pre || e.tagName === 'PRE');
        if (block) flush(false);
      }
    }
  };
  walk(td, /white-space\s*:\s*(pre|break-spaces)/i.test(styleOf(td)));
  flush(false);
  return { text: lines.map((s) => (/\S/.test(s) ? s.replace(/ $/, '').replace(/\u00a0/g, ' ') : '')).join('\n'), broken };
}

function read(table: HTMLTableElement): HtmlTable {
  const grid: Block = [];
  /** 열마다, 위에서 내려온 합친 칸이 덮을 남은 줄 수. */
  let hold: number[] = [];
  let section: Node | null = null;
  /** `used`는 칸이 시작한 열까지의 수: 그 오른쪽은 표 폭을 채우려고 크게 적은 colspan일 뿐 없는 열이다. */
  let [count, cells, widest, used] = [0, 0, 0, 0];
  let [nested, broken] = [false, false];
  for (const tr of Array.from(table.rows)) {
    if (hidden(tr)) continue;
    // 합친 칸은 머리·몸통·꼬리 묶음을 넘지 못한다.
    if (tr.parentNode !== section) [hold, section] = [[], tr.parentNode];
    if (widthsOnly(tr)) {
      // 세지 않는 줄도 합친 칸이 덮는 한 줄은 차지한다.
      hold = hold.map((n) => Math.max(0, n - 1));
      continue;
    }
    const row: string[] = [];
    let c = 0;
    const under = () => {
      for (; hold[c] > 0; c++) {
        row[c] = '';
        hold[c]--;
      }
    };
    for (const td of Array.from(tr.cells)) {
      if (hidden(td)) continue;
      under();
      cells++;
      used = Math.max(used, c + 1);
      nested ||= td.querySelector('table') !== null;
      const { text, broken: br } = cellText(td);
      broken ||= br;
      const below = td.rowSpan === 0 ? Infinity : td.rowSpan - 1;
      for (let k = 0; k < td.colSpan; k++, c++) {
        row[c] = k === 0 ? text : '';
        hold[c] = below;
      }
    }
    for (; c < hold.length; c++) under();
    if (row.length === 0) continue;
    grid.push(Array.from(row, (s) => s ?? ''));
    count += row.length;
    widest = Math.max(widest, row.length);
    if (count > GRID_MAX || grid.length * widest > GRID_MAX) return { grid: null, single: false, nested, broken };
  }
  return { grid: grid.map((r) => r.slice(0, used)), single: cells === 1, nested, broken };
}

/** HTML이 표 하나뿐이면 그 표. 표 하나만 감싼 한 칸짜리 틀은 안의 표로 본다. 아니면 null. */
export function htmlTable(html: string): HtmlTable | null {
  if (!/<table/i.test(html)) return null;
  let table = only(new DOMParser().parseFromString(html, 'text/html').body);
  let got = table && read(table);
  while (table && got?.single && got.nested) {
    const inside: HTMLTableElement | null = only(Array.from(table.rows).flatMap((r) => Array.from(r.cells)).filter((c) => !hidden(c))[0]);
    if (!inside) break;
    table = inside;
    got = read(inside);
  }
  return got && (!got.grid || got.grid.length > 0) ? got : null;
}
