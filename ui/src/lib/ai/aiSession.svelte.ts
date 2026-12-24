// 말로 고치기(첫 바퀴 D3): 고른 글과 요청 말을 핵심부에 보내고(`ai_suggest`) 제안을 받아 종이 위 네모와 카드로 보인다.
// Enter(accept)는 `ReplaceRange` 묶음을 편집 세션으로 한 번 보내고(되돌리기 한 번에 모두 돌아온다), Esc(dismiss)는 카드만 닫는다.
// 화면은 문서 글을 모아 보내지 않는다 — 문서 번호와 고른 범위, 요청 말만 보낸다. 요청 말·문서 글을 콘솔에 찍지 않는다.
import { BackendError, type AiSuggestion } from '../backend';
import type { DocId, EditCmd, EditResult, FindRange, FindRects, SelRect, TextPos } from '../protocol';
import { AI_TEXT, aiErrorText } from './aiText';

/** 이 세션이 쓰는 백엔드 몫. */
export interface AiBackend {
  aiSuggest(docId: DocId, from: TextPos, to: TextPos, prompt: string): Promise<AiSuggestion>;
  aiCancel(): Promise<void>;
  docFindRects(docId: DocId, ranges: FindRange[]): Promise<FindRects>;
}

/** 반영에 쓰는 편집 세션 몫(`EditorSession`). */
export interface AiEditor {
  readonly revision: number;
  applyBatch(cmds: EditCmd[]): Promise<EditResult | null>;
}

/** 보낼 때 부르는 쪽이 주는 것. */
export interface AiTarget {
  docId: DocId;
  /** 문서 차례로 놓은 비지 않은 선택. 없으면 null(보내지 않는다). */
  range: { from: TextPos; to: TextPos } | null;
  editor: AiEditor;
  /** 밀린 입력이 핵심부에 닿을 때까지 기다린다(수정 번호를 맞추려고). */
  settle?: () => Promise<void>;
}

/** 띄운 제안. */
export interface Shown {
  docId: DocId;
  /** 보낼 때의 수정 번호. 다르면 버린다. */
  revision: number;
  resp: AiSuggestion;
  /** 바뀔 곳마다의 네모(`doc_find_rects`, 찾기 덧그림과 같은 길). 못 받으면 빈 열. */
  rects: SelRect[][];
  editor: AiEditor;
}

export type SendOutcome = 'noSelection' | 'busy' | 'shown' | 'nothing' | 'stale' | 'cancelled' | 'failed';
export type AcceptOutcome = 'applied' | 'stale' | 'rejected' | 'none';

export class AiSession {
  /** 답을 기다리는 중(입력 막대가 처리 중 빛을 띤다). */
  asking = $state(false);
  /** 띄운 제안(카드·네모). */
  shown = $state.raw<Shown | null>(null);
  private seq = 0;
  private cancelledSeq = 0;

  constructor(
    private backend: AiBackend,
    private say: (text: string, ms?: number) => void,
  ) {}

  /** 입력 막대의 고치기 Enter. 선택이 없으면 보내지 않고 알린다. */
  async send(prompt: string, t: AiTarget): Promise<SendOutcome> {
    if (!t.range) {
      this.say(AI_TEXT.noSelection, 5000);
      return 'noSelection';
    }
    if (this.asking) return 'busy';
    const my = ++this.seq;
    this.shown = null;
    this.asking = true;
    this.say(AI_TEXT.asking, 60_000);
    try {
      await t.settle?.();
      // 기다리는 동안 그만뒀으면 보내지 않는다: 핵심부의 그만두기는 이미 간 요청에만 듣는다.
      if (my <= this.cancelledSeq) return 'cancelled';
      const revision = t.editor.revision;
      const resp = await this.backend.aiSuggest(t.docId, t.range.from, t.range.to, prompt);
      if (my <= this.cancelledSeq) return 'cancelled';
      if (t.editor.revision !== revision) {
        this.say(AI_TEXT.stale, 5000);
        return 'stale';
      }
      if (resp.changes.length === 0) {
        this.say(resp.note || AI_TEXT.nothing, 6000);
        return 'nothing';
      }
      const rects = await this.backend
        .docFindRects(t.docId, resp.changes.map((c) => ({ start: c.start, end: c.end })))
        .then((r) => (r.revision === revision && r.rects.length === resp.changes.length ? r.rects : []))
        .catch(() => []);
      if (my <= this.cancelledSeq) return 'cancelled';
      if (t.editor.revision !== revision) {
        this.say(AI_TEXT.stale, 5000);
        return 'stale';
      }
      this.say('', 1);
      this.shown = { docId: t.docId, revision, resp, rects, editor: t.editor };
      return 'shown';
    } catch (e) {
      if (my <= this.cancelledSeq) return 'cancelled';
      if (e instanceof BackendError) {
        this.say(aiErrorText(e.code, e.message), 6000);
        return e.code === 'AI_STALE' ? 'stale' : e.code === 'AI_CANCELLED' ? 'cancelled' : 'failed';
      }
      this.say(e instanceof Error ? e.message : AI_TEXT.nothing, 6000);
      return 'failed';
    } finally {
      if (my === this.seq) this.asking = false;
    }
  }

  /** 요청 중 Esc: 핵심부에 그만두라고 하고 답이 와도 버린다. 기다리는 요청이 없으면 아무것도 하지 않고 false. */
  cancel(): boolean {
    if (!this.asking) return false;
    this.cancelledSeq = this.seq;
    this.asking = false;
    this.say(AI_TEXT.cancelled, 4000);
    void this.backend.aiCancel().catch(() => {});
    return true;
  }

  /** 카드의 Enter: 바뀔 글자만(`edits`) `ReplaceRange` 묶음 하나로 보낸다. 문서 뒤쪽부터 넣어 앞 자리가 밀리지 않게 한다. */
  async accept(): Promise<AcceptOutcome> {
    const s = this.shown;
    if (!s) return 'none';
    this.shown = null;
    if (s.editor.revision !== s.revision) {
      this.say(AI_TEXT.stale, 5000);
      return 'stale';
    }
    const cmds: EditCmd[] = s.resp.changes
      .flatMap((c) => c.edits)
      .sort((a, b) => comparePos(b.start, a.start))
      .map((e) => ({ kind: 'ReplaceRange', start: e.start, end: e.end, text: e.text, expect: e.expect }));
    const r = await s.editor.applyBatch(cmds);
    if (r === null) return 'rejected';
    this.say(AI_TEXT.applied(s.resp.changes.length), 5000);
    return 'applied';
  }

  /** 카드의 Esc: 카드와 네모만 닫는다(문서·기록 그대로). */
  dismiss(): void {
    this.shown = null;
  }
}

/** 같은 컨테이너 안 문서 차례(구역 → 문단(칸이면 칸 문단) → 글자). */
function comparePos(a: TextPos, b: TextPos): number {
  const leaf = (p: TextPos) => (p.cell.length ? p.cell[p.cell.length - 1].para : p.para);
  return a.section - b.section || a.para - b.para || leaf(a) - leaf(b) || a.offset - b.offset;
}
