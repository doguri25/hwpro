import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import type { CheckFinding, EditCmd, EditResult, SelRect, TextPos } from '../protocol';
import CheckCard from './CheckCard.svelte';
import CheckMarks from './CheckMarks.svelte';
import { CheckSession, type CheckEditor } from './checkSession.svelte';
import { CHECK_TEXT, findingNote } from './checkText';

const at = (para: number, offset: number): TextPos => ({ section: 0, para, offset, cell: [] });
const PARAS = ['때: 2026.12.1', '첨부: 계획서', '??', '모임 2026.3.2, 2026.4.5'];

/** 편집 세션 대신: 묶음을 `docEdit` 한 번으로 보내고 바뀐 것을 알린다. */
class Editor implements CheckEditor {
  revision = 0;
  sent: EditCmd[][] = [];
  changed: (rev: number) => void = () => {};
  constructor(
    private backend: FakeBackend,
    private docId: string,
  ) {}
  async applyBatch(cmds: EditCmd[]): Promise<EditResult | null> {
    this.sent.push(cmds);
    return this.take(await this.backend.docEdit(this.docId, cmds).catch(() => null));
  }
  dispatch(): void {
    void this.backend.docUndo(this.docId).then((r) => this.take(r));
  }
  private take(r: EditResult | null) {
    if (r) {
      this.revision = r.revision;
      this.changed(r.revision);
    }
    return r;
  }
}

function setup(paragraphs = PARAS) {
  const backend = new FakeBackend();
  const { docId } = backend.addEditable('a.hwp', paragraphs);
  const editor = new Editor(backend, docId);
  const said: string[] = [];
  const shownAt: SelRect[][] = [];
  const host = { editable: true, settle: async () => {} };
  const check = new CheckSession(backend, {
    say: (t) => void said.push(t),
    editor: () => (host.editable ? editor : null),
    settle: () => host.settle(),
    reveal: (r) => void shownAt.push(r),
  });
  editor.changed = (rev) => check.docChanged(docId, rev);
  const text = () => backend.committedTextOf(docId);
  const checks = () => backend.calls.filter((c) => c.name === 'doc_check').length;
  return { backend, docId, editor, said, shownAt, host, check, text, checks };
}

beforeEach(() => void vi.useFakeTimers());
let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

describe('CheckSession', () => {
  test('찾은 곳을 차례로 보이고 끝에서 처음으로 돌아간다', async () => {
    const s = setup();
    expect(await s.check.open(s.docId)).toBe(true);
    expect(s.check.shown?.total).toBe(5);
    expect(s.check.current?.text).toBe('2026.12.1');
    s.check.next(-1);
    expect(s.check.current?.text).toBe('2026.4.5');
    s.check.next();
    s.check.next();
    expect(s.check.current?.text).toBe('첨부');
    await vi.advanceTimersByTimeAsync(0);
    expect(s.shownAt.length).toBeGreaterThan(0);
    s.check.close();
    expect(s.check.shown).toBeNull();
    expect(s.editor.sent).toEqual([]);
  });

  test('틀린 곳이 없으면 카드 없이 알린다', async () => {
    const s = setup(['맞는 글']);
    expect(await s.check.open(s.docId)).toBe(true);
    expect(s.check.shown).toBeNull();
    expect(s.said).toEqual(['고칠 표기를 찾지 못했습니다.']);
  });

  test('고치면 찾아 바꾸기 명령 하나로 보내고 다음 곳으로 간다', async () => {
    const s = setup();
    await s.check.open(s.docId);
    await s.check.fix();
    expect(s.editor.sent).toEqual([[{ kind: 'ReplaceRange', start: at(0, 3), end: at(0, 12), text: '2026. 12. 1.', expect: '2026.12.1' }]]);
    expect(s.text()[0]).toBe('때: 2026. 12. 1.');
    expect(s.check.shown?.total).toBe(4);
    expect(s.check.current?.text).toBe('첨부');
    expect(s.check.stale).toBe(false);
    // 고친 글이 없는 곳은 고치지 않는다.
    s.check.next();
    expect(s.check.current?.fix).toBeNull();
    await s.check.fix();
    expect(s.editor.sent).toHaveLength(1);
  });

  test('모두 고치기는 확실한 것만 한 묶음으로, 뒤에서부터 보낸다. 잠긴 곳은 건너뛰고 센다', async () => {
    const s = setup();
    s.backend.lockParagraph(s.docId, 0);
    await s.check.open(s.docId);
    s.check.next(-1);
    expect(s.check.sure.map((f) => f.text)).toEqual(['2026.3.2', '2026.4.5']);
    await s.check.fixAll();
    expect(s.editor.sent).toHaveLength(1);
    expect(s.editor.sent[0].map((c) => (c.kind === 'ReplaceRange' ? c.expect : ''))).toEqual(['2026.4.5', '2026.3.2']);
    expect(s.text()).toEqual([PARAS[0], PARAS[1], PARAS[2], '모임 2026. 3. 2., 2026. 4. 5.']);
    expect(s.said).toEqual(['2곳을 고쳤습니다. Ctrl+Z로 한 번에 되돌릴 수 있습니다. 잠긴 1곳은 그대로입니다. 남은 2곳은 하나씩 살펴보세요.']);
    // 남은 곳은 처음부터 보인다.
    expect(s.check.at).toBe(0);
    // 되돌리기 한 번에 모두 돌아오고, 조용해지면 다시 검사한다.
    s.check.undo();
    await vi.advanceTimersByTimeAsync(0);
    expect(s.check.stale).toBe(true);
    expect(s.text()).toEqual(PARAS);
    await vi.advanceTimersByTimeAsync(1000);
    expect(s.check.stale).toBe(false);
    expect(s.check.shown?.total).toBe(5);
  });

  test('마지막 곳까지 고치면 카드를 닫고 알린다', async () => {
    const s = setup(['2026.12.1']);
    await s.check.open(s.docId);
    await s.check.fix();
    expect(s.check.shown).toBeNull();
    expect(s.said).toEqual([CHECK_TEXT.done]);
  });

  test('검사한 뒤 문서가 바뀌었으면 고치지 않고 다시 검사한다', async () => {
    const s = setup();
    await s.check.open(s.docId);
    await s.editor.applyBatch([{ kind: 'InsertText', at: at(0, 0), text: '새 ' }]);
    expect(s.check.stale).toBe(true);
    await s.check.fix();
    expect(s.editor.sent).toHaveLength(1);
    expect(s.said).toEqual([CHECK_TEXT.stale]);
    expect(s.check.current?.start).toEqual(at(0, 5));
    await s.check.fix();
    expect(s.text()[0]).toBe('새 때: 2026. 12. 1.');
  });

  test('기다리는 동안 닫으면 고치지 않는다. 겹친 Enter는 버린다', async () => {
    const s = setup();
    await s.check.open(s.docId);
    s.host.settle = async () => s.check.close();
    await s.check.fix();
    expect(s.editor.sent).toEqual([]);
    s.host.settle = async () => {};
    await s.check.open(s.docId);
    await Promise.all([s.check.fix(), s.check.fix()]);
    expect(s.editor.sent).toHaveLength(1);
  });

  test('거절되면 아무 말도 덧붙이지 않고 다시 검사한다', async () => {
    const s = setup();
    await s.check.open(s.docId);
    s.backend.rejectNextEdit('BAD_POSITION');
    const before = s.checks();
    await s.check.fix();
    expect(s.checks()).toBe(before + 1);
    expect(s.said).toEqual([]);
    expect(s.check.current?.text).toBe('2026.12.1');
  });

  test('보기만 되는 문서는 보이기만 한다', async () => {
    const s = setup();
    s.host.editable = false;
    await s.check.open(s.docId);
    expect(s.check.sure).toEqual([]);
    await s.check.fix();
    await s.check.fixAll();
    expect(s.editor.sent).toEqual([]);
  });

  test('검사하지 못하면 카드를 닫고 까닭을 알린다', async () => {
    const s = setup();
    expect(await s.check.open('d9')).toBe(false);
    expect(s.check.shown).toBeNull();
    expect(s.said).toHaveLength(1);
  });
});

describe('까닭 줄', () => {
  const f = { message: '까닭.', fix: 'ㄱ', sure: true, locked: false } as CheckFinding;
  test('고칠 수 없거나 확실하지 않으면 덧붙인다', () => {
    expect(findingNote(f, true)).toBe('까닭.');
    expect(findingNote({ ...f, sure: false }, true)).toBe(`까닭. ${CHECK_TEXT.unsure}`);
    expect(findingNote({ ...f, sure: false, fix: null }, true)).toBe('까닭.');
    expect(findingNote({ ...f, locked: true }, true)).toBe(`까닭. ${CHECK_TEXT.locked}`);
    expect(findingNote(f, false)).toBe(`까닭. ${CHECK_TEXT.viewOnly}`);
  });
});

describe('CheckCard', () => {
  async function card(paragraphs = PARAS) {
    const s = setup(paragraphs);
    await s.check.open(s.docId);
    const onclose = vi.fn();
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(CheckCard, { target, props: { session: s.check, onclose } });
    cleanup.push(() => void unmount(comp));
    const settle = async () => {
      flushSync();
      await vi.advanceTimersByTimeAsync(0);
      flushSync();
    };
    await settle();
    const names = () => [...target.querySelectorAll('button')].map((b) => b.getAttribute('aria-label') ?? [...b.querySelectorAll('span')].map((x) => x.textContent).join(' '));
    const key = async (k: string, init: KeyboardEventInit = {}) => {
      const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init });
      (document.activeElement ?? target).dispatchEvent(e);
      await settle();
      return e;
    };
    return { ...s, target, onclose, names, key, settle };
  }

  test('제안 카드에 까닭과 고친 글을 보이고 고치기 단추에 초점을 둔다', async () => {
    const c = await card();
    expect(c.target.querySelector('section')?.getAttribute('aria-label')).toBe('표기 검사 1 / 5');
    expect(c.target.querySelector('h2')?.textContent).toBe('날짜 표기');
    expect(c.names()).toEqual(['고치기 Enter', '다음 →', '확실한 3곳 모두 고치기', '닫기 Esc']);
    expect(document.activeElement?.className).toContain('ok');
  });

  test('→는 다음, ←는 앞, Esc는 닫기. 누르고 있는 Enter는 듣지 않는다', async () => {
    const c = await card();
    await c.key('ArrowRight');
    expect(c.target.querySelector('h2')?.textContent).toBe('붙임 표시');
    await c.key('ArrowRight');
    // 알리기만 하는 곳은 고치기 단추가 없고 다음 단추가 초점을 받는다.
    expect(c.names()[0]).toBe('다음 →');
    expect(document.activeElement?.textContent).toContain('다음');
    await c.key('ArrowLeft');
    expect(document.activeElement?.textContent).toContain('고치기');
    expect((await c.key('Enter', { repeat: true })).defaultPrevented).toBe(true);
    expect((await c.key('Enter')).defaultPrevented).toBe(false);
    await c.key('Escape');
    expect(c.onclose).toHaveBeenCalledTimes(1);
  });

  test('종이에 초점이 있으면 다시 검사해도 빼앗지 않는다', async () => {
    const c = await card();
    const paper = document.createElement('input');
    document.body.append(paper);
    paper.focus();
    await c.editor.applyBatch([{ kind: 'InsertText', at: at(1, 0), text: '새 ' }]);
    await vi.advanceTimersByTimeAsync(1000);
    await c.settle();
    expect(c.check.stale).toBe(false);
    expect(document.activeElement).toBe(paper);
  });
});

describe('CheckMarks', () => {
  test('보이는 쪽의 네모와 여백 띠를 그리고, 낡으면 거둔다', async () => {
    const s = setup();
    await s.check.open(s.docId);
    s.check.want(0, 0);
    await vi.advanceTimersByTimeAsync(0);
    const target = document.createElement('div');
    document.body.append(target);
    const places = [{ page: 0, left: 100, top: 10, scale: 1, width: 600, height: 800 }];
    const comp = mount(CheckMarks, { target, props: { session: s.check, places, zoom: 1 } });
    cleanup.push(() => void unmount(comp));
    flushSync();
    expect(target.querySelectorAll('[data-testid="check-mark"]')).toHaveLength(5);
    expect(target.querySelectorAll('.check-mark.current')).toHaveLength(1);
    // 한 줄에 둘이 있어도 띠는 하나다.
    expect(target.querySelectorAll('.mark')).toHaveLength(4);
    await s.editor.applyBatch([{ kind: 'InsertText', at: at(1, 0), text: '새 ' }]);
    flushSync();
    expect(target.querySelectorAll('[data-testid="check-mark"], .mark')).toHaveLength(0);
  });
});
