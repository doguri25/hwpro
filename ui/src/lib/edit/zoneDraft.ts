// 머리말·꼬리말 만들기(N5 ⑥)의 규칙 가운데 상태가 없는 것: 아직 없는 자리의 커서, 그 자리에서 입력마다 할 일, 컨트롤 순번 밀림.
// 상태와 차례는 `EditorSession`이 지킨다.
import type { CaretRect, MarginKind, TextPos, ZoneInfo } from '../protocol';
import type { Intent } from './intentQueue';

/** 아직 없는 머리말·꼬리말에 보이는 커서의 높이(쪽 px. 10pt 글 한 줄). */
const DRAFT_LINE = 40 / 3;

/** 아직 없는 자리의 커서: 왼쪽 끝, 머리말은 여백 안 맨 위 줄, 꼬리말은 맨 아래 줄. */
export function draftCaret(z: Pick<ZoneInfo, 'page' | 'which' | 'rect'>): CaretRect {
  const height = Math.min(DRAFT_LINE, z.rect.height);
  return { page: z.page, x: z.rect.x, y: z.which === 'header' ? z.rect.y : z.rect.y + z.rect.height - height, height };
}

/**
 * 아직 없는 자리에서 의도 하나가 할 일. `make`: 먼저 만들고 이어 보낸다. `skip`: 아무 일도 하지 않는다(옮길 글도 지울 글도
 * 없다). `say`: 할 수 없다고 알린다. `pass`: 본문에 있을 때와 같다.
 */
export function draftStep(i: Intent): 'make' | 'skip' | 'say' | 'pass' {
  switch (i.kind) {
    case 'type':
    case 'compose':
    case 'paste':
      return i.text === '' ? 'skip' : 'make';
    case 'enter':
      return 'make';
    case 'zoneTool':
      return i.tool === 'page' || i.tool === 'pages' ? 'make' : 'pass';
    case 'backspace':
    case 'delete':
    case 'cut':
    case 'eraseSelection':
    case 'move':
    case 'selectAll':
    case 'extendTo':
      return 'skip';
    case 'place':
      return i.extend ? 'skip' : 'pass';
    case 'pageBreak':
    case 'note':
      return 'say';
    default:
      return 'pass';
  }
}

/** 이번에 들어와서 만든 것. 비운 채 나가면 치운다. */
export interface Made {
  which: MarginKind;
  /** 만든 것의 처음. 홀짝으로 나눴으면 홀수 쪽용이고 짝수 쪽용은 바로 뒤 컨트롤이다. */
  at: TextPos;
  /** 만든 뒤의 고침 수. 0이면 되돌리기로 치운다. */
  edits: number;
  /** 모든 쪽에 쓰는 것으로 만들었다. 그러면 홀짝으로 나눈 둘이 모두 이번에 만든 것이다. */
  both: boolean;
  /** 지금 홀짝으로 나뉘어 있다. */
  split: boolean;
}

/** `made`의 컨트롤들(차례대로). */
export function madeSpots(m: Made): TextPos[] {
  const [step] = m.at.cell;
  return m.split ? [m.at, { ...m.at, cell: [{ ...step, control: step.control + 1 }] }] : [m.at];
}

/**
 * `host` 문단의 컨트롤 순번 `from`부터 `n`개를 넣은(음수면 뺀) 뒤의 `pos`. 같은 문단에 붙은 표의 칸 자리만 달라진다: 새 컨트롤은
 * 표보다 앞에 놓인다.
 */
export function shiftControls(pos: TextPos, host: TextPos, from: number, n: number): TextPos {
  const [top, ...rest] = pos.cell;
  if (!top || pos.section !== host.section || pos.para !== host.para || top.control < from + Math.max(0, -n)) return pos;
  return { ...pos, cell: [{ ...top, control: top.control + n }, ...rest] };
}
