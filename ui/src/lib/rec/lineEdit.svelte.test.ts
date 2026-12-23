// 받아 적은 글 고치기(R3b): 두 번 누르기와 한 번 누르기 가르기, 조합 중의 Enter, 함께 바꾼 알림과 되돌리기. 소리 장치는 가짜다.
import { afterEach, beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { WordList } from '../settings/wordList.svelte';
import { WORDS_TEXT } from '../settings/wordsText';
import FixNote from './FixNote.svelte';
import RecordPanel from './RecordPanel.svelte';
import { RecPlayer, type PlayerContext } from './player.svelte';
import { RecSession } from './recSession.svelte';
import { REC_TEXT, fixText } from './recText';
import SummaryCard from './SummaryCard.svelte';
import { SummarySession } from './summarySession.svelte';
import { SUMMARY_TEXT } from './summaryText';

const seen = { seen: () => true, markSeen() {} };
let cleanup: (() => void)[] = [];
beforeEach(() => void vi.useFakeTimers());
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 12; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

const TEXTS = ['행전실에서 받았습니다', '둘째 줄', '행전실로 보냅니다'];

/** 멈춘 녹음(줄 셋)과 그 패널. */
async function panel() {
  const backend = new FakeBackend();
  const doc = backend.addEditable('회의.hwp', ['가나다']);
  let now = 1_000;
  backend.recClock = () => now;
  const said: string[] = [];
  const copied: string[] = [];
  const rec = new RecSession(backend, (m) => void said.push(m), { pollMs: 1_000_000, consent: seen, writeClipboard: async (t) => void copied.push(t) });
  await rec.start(doc.docId);
  TEXTS.forEach((text, i) => backend.pushRecLine({ startMs: i * 5000, endMs: i * 5000 + 4000, text }));
  now += 15_000;
  await rec.poll();
  await rec.stop();
  const played: number[] = [];
  const silent = { currentTime: 0, destination: {}, resume: async () => {}, createBuffer: () => ({ duration: 0, getChannelData: () => new Float32Array() }) };
  const player = new RecPlayer({ recAudio: async (_id, fromMs) => (played.push(fromMs), new Promise<never>(() => {})) }, (m) => void said.push(m), {
    makeContext: () => silent as unknown as PlayerContext,
    blocked: () => rec.recording,
  });
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(RecordPanel, { target, props: { session: rec, player } });
  cleanup.push(() => void unmount(comp), () => player.dispose(), () => rec.dispose());
  await settle();
  const line = (i: number) => target.querySelectorAll<HTMLElement>('.line')[i];
  const mouse = (i: number, type: string, detail: number) => line(i).dispatchEvent(new MouseEvent(type, { bubbles: true, cancelable: true, detail }));
  const twice = async (i: number) => {
    mouse(i, 'click', 1);
    mouse(i, 'click', 2);
    mouse(i, 'dblclick', 2);
    await settle();
  };
  const field = () => target.querySelector<HTMLTextAreaElement>('.line textarea');
  const write = (text: string) => {
    field()!.value = text;
    field()!.dispatchEvent(new Event('input', { bubbles: true }));
  };
  const key = async (el: HTMLElement, k: string, more: KeyboardEventInit = {}) => {
    const e = new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...more });
    el.dispatchEvent(e);
    await settle();
    return e;
  };
  const texts = () => [...target.querySelectorAll('.line .x')].map((x) => x.textContent);
  const button = (label: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.trim() === label);
  const edits = () => backend.calls.filter((c) => c.name === 'rec_edit').map((c) => c.args);
  return { backend, rec, said, copied, player, played, target, line, mouse, twice, field, write, key, texts, button, edits };
}

describe('줄 누르기와 고치기', () => {
  test('한 번 누르면 잠깐 뒤에 틀고, 두 번 누르면 틀지 않고 그 자리에서 고친다', async () => {
    const p = await panel();
    p.mouse(1, 'click', 1);
    await settle();
    expect(p.played, '두 번째 누름을 기다린다').toEqual([]);
    vi.advanceTimersByTime(300);
    await settle();
    expect(p.played).toEqual([4700]);
    expect(p.field()).toBeNull();

    // 나오는 줄은 기다리지 않고 바로 멈춘다.
    p.mouse(1, 'click', 1);
    expect(p.player.playing).toBeNull();

    await p.twice(2);
    vi.advanceTimersByTime(1000);
    await settle();
    expect(p.played, '두 번 누르기는 소리를 켜지 않는다').toEqual([4700]);
    expect(p.field()?.value).toBe('행전실로 보냅니다');
    expect(document.activeElement).toBe(p.field());
  });

  test('글쇠: Enter로 누르면 바로 틀고, F2로 고치고, Esc는 그만두며 패널은 남는다', async () => {
    const p = await panel();
    p.mouse(0, 'click', 0);
    await settle();
    expect(p.played).toEqual([0]);

    await p.key(p.line(0), 'F2');
    expect(p.player.playing, '고치는 동안은 조용하다').toBeNull();
    p.write('다른 글');
    await p.key(p.field()!, 'Escape');
    expect(p.field()).toBeNull();
    expect(p.texts()).toEqual(TEXTS);
    expect(p.edits()).toEqual([]);
    expect(p.rec.open).toBe(true);
    expect(document.activeElement).toBe(p.line(0));
  });

  test('조합 중 Enter는 고치기를 끝내지 않는다', async () => {
    const p = await panel();
    await p.twice(1);
    p.write('둘째 주');
    await p.key(p.field()!, 'Enter', { isComposing: true });
    await p.key(p.field()!, 'Enter', { keyCode: 229 } as KeyboardEventInit);
    await p.key(p.field()!, 'Escape', { isComposing: true });
    expect(p.field()?.value).toBe('둘째 주');
    expect(p.edits()).toEqual([]);

    p.write('둘째  줄입니다\n');
    const e = await p.key(p.field()!, 'Enter');
    expect(e.defaultPrevented).toBe(true);
    expect(p.field()).toBeNull();
    expect(p.texts()[1]).toBe('둘째 줄입니다');
    expect(p.edits()).toEqual([{ recId: p.rec.info!.recId, edits: [{ line: 1, was: '둘째 줄', text: '둘째 줄입니다' }], spread: true }]);
    expect(document.activeElement).toBe(p.line(1));
  });

  test('다른 곳을 누르면 마치고, 그대로면 보내지 않는다', async () => {
    const p = await panel();
    await p.twice(1);
    p.field()!.blur();
    await settle();
    expect(p.field()).toBeNull();
    expect(p.edits()).toEqual([]);

    await p.twice(1);
    p.write('고친 줄');
    p.field()!.blur();
    await settle();
    expect(p.texts()[1]).toBe('고친 줄');
    expect(p.edits()).toHaveLength(1);
  });

  test('고치는 중에 녹음 글쇠를 누르면 친 글을 먼저 저장한다', async () => {
    const p = await panel();
    await p.twice(1);
    p.write('고친 줄');
    p.field()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'r', code: 'KeyR', ctrlKey: true, altKey: true, bubbles: true }));
    await p.rec.start(p.rec.docId!);
    await settle();
    expect(p.edits()).toHaveLength(1);
    expect(p.rec.lines).toEqual([]);
    expect(p.rec.fix).toBeNull();
  });

  test('바로잡는 중이면 고치지 않고 까닭을 말한다', async () => {
    const p = await panel();
    p.rec.finishing = true;
    await settle();
    await p.twice(0);
    expect(p.field()).toBeNull();
    expect(p.said.at(-1)).toBe(REC_TEXT.editBusy);
  });

  test('저장하지 못하면 친 글을 둔 채 다시 고치게 한다', async () => {
    const p = await panel();
    p.backend.recEditRejects = ['WRITE_FAILED'];
    await p.twice(1);
    p.write('고친 줄');
    await p.key(p.field()!, 'Enter');
    expect(p.said.at(-1)).toBe(REC_TEXT.editFailed);
    expect(p.field()?.value).toBe('고친 줄');
    expect(p.rec.lines[1].text, '저장된 글은 그대로다').toBe('둘째 줄');
    await p.key(p.field()!, 'Enter');
    expect(p.texts()[1]).toBe('고친 줄');
  });

  test('비운 줄은 자리를 지키되 복사에는 들어가지 않는다', async () => {
    const p = await panel();
    await p.twice(1);
    p.write('');
    await p.key(p.field()!, 'Enter');
    expect(p.texts()[1]).toBe(REC_TEXT.emptied);
    p.button(REC_TEXT.copy)!.click();
    await settle();
    expect(p.copied).toEqual(['행전실에서 받았습니다\n행전실로 보냅니다']);
  });
});

describe('함께 바꾼 알림', () => {
  test('몇 곳을 고쳤는지 알리고, 되돌리면 방금 고친 곳만 남는다', async () => {
    const p = await panel();
    p.backend.recWord = { from: '행전실', to: '행정실' };
    await p.twice(0);
    p.write('행정실에서 받았습니다');
    await p.key(p.field()!, 'Enter');
    expect(p.texts()).toEqual(['행정실에서 받았습니다', '둘째 줄', '행정실로 보냅니다']);
    expect(p.target.querySelector('[data-testid="rec-fix"] p')?.textContent).toBe("'행전실' 2곳을 '행정실'로 고쳤습니다");

    p.button(REC_TEXT.undo)!.click();
    await settle();
    expect(p.texts()).toEqual(['행정실에서 받았습니다', '둘째 줄', '행전실로 보냅니다']);
    expect(p.edits().at(-1)).toMatchObject({ spread: false });
    expect(p.target.querySelector('[data-testid="rec-fix"]')).toBeNull();
    expect(document.activeElement, '초점은 고친 줄로').toBe(p.line(0));
  });

  test('줄에서 Ctrl+Z로도 되돌린다', async () => {
    const p = await panel();
    p.backend.recWord = { from: '행전실', to: '행정실' };
    await p.key(p.line(0), 'F2');
    p.write('행정실에서 받았습니다');
    await p.key(p.field()!, 'Enter');
    await p.key(p.line(0), 'z', { code: 'KeyZ', ctrlKey: true });
    expect(p.texts()[2]).toBe('행전실로 보냅니다');
  });

  test('고친 글이 있으면 다시 받아 적기는 한 번 알리고 한 번 더 눌러야 시작한다', async () => {
    const p = await panel();
    p.backend.voiceModel = { ...p.backend.voiceModel, present: true };
    await p.rec.model.refresh();
    p.rec.stage = 'failed';
    await p.twice(1);
    p.write('고친 줄');
    await p.key(p.field()!, 'Enter');
    const started = () => p.backend.calls.filter((c) => c.name === 'rec_transcribe').length;
    p.button(REC_TEXT.transcribeAgain)!.click();
    await settle();
    expect(started()).toBe(0);
    expect(p.target.querySelector('[data-testid="rec-again-loses"]')?.textContent).toBe(REC_TEXT.againLoses);
    p.button(REC_TEXT.transcribeAgain)!.click();
    await settle();
    expect(started()).toBe(1);
    expect(p.rec.edited).toBe(false);
  });

  test('글: 여러 곳, 한 곳, 받침', () => {
    expect(fixText({ from: '행전실', to: '행정실', count: 4 })).toBe("'행전실' 4곳을 '행정실'로 고쳤습니다");
    expect(fixText({ from: '김가운', to: '김가온', count: 1 })).toBe("'김가운'을 '김가온'으로 고쳤습니다");
    expect(fixText({ from: '늘봄학고', to: '늘봄학교', count: 1 })).toBe("'늘봄학고'를 '늘봄학교'로 고쳤습니다");
  });

  test('낱말 목록에는 누를 때만 넣고, 이미 있으면 단추가 없다. 잠시 뒤 사라지되 위에 있으면 남는다', async () => {
    const backend = new FakeBackend();
    backend.words = ['늘봄학교'];
    const show = async (to: string) => {
      const target = document.createElement('div');
      document.body.append(target);
      const ongone = vi.fn();
      const fix = { line: 0, from: '가', to, count: 1, undo: [] };
      const comp = mount(FixNote, { target, props: { fix, words: new WordList(backend), onundo: () => {}, ongone, stayMs: 1000 } });
      cleanup.push(() => void unmount(comp));
      await settle();
      return { target, ongone, box: target.querySelector<HTMLElement>('[data-testid="rec-fix"]')! };
    };
    const a = await show('행정실');
    expect(backend.words).toEqual(['늘봄학교']);
    a.box.dispatchEvent(new PointerEvent('pointerenter'));
    await settle();
    vi.advanceTimersByTime(5000);
    expect(a.ongone).not.toHaveBeenCalled();
    a.target.querySelector('button')!.click();
    await settle();
    expect(backend.words).toEqual(['늘봄학교', '행정실']);
    expect(a.target.querySelector('p')?.textContent).toBe(WORDS_TEXT.added);
    expect(a.target.querySelector('button')).toBeNull();
    a.box.dispatchEvent(new PointerEvent('pointerleave'));
    await settle();
    vi.advanceTimersByTime(1000);
    expect(a.ongone).toHaveBeenCalledTimes(1);

    const b = await show('늘봄학교');
    expect(b.target.querySelector('button')).toBeNull();
  });
});

test('요약을 보이는 중에 글을 고치면 바뀌었다고만 적고 다시 보내지 않는다', async () => {
  const p = await panel();
  const summary = new SummarySession(p.backend, () => {}, { consent: seen });
  p.rec.onedit = (id) => summary.textChanged(id);
  await summary.run(p.rec.info!.recId);
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(SummaryCard, { target, props: { session: summary } });
  cleanup.push(() => void unmount(comp));
  await settle();
  expect(target.querySelector('[data-testid="summary-stale"]')).toBeNull();
  await p.twice(1);
  p.write('고친 줄');
  await p.key(p.field()!, 'Enter');
  expect(target.querySelector('[data-testid="summary-stale"]')?.textContent).toBe(SUMMARY_TEXT.stale);
  expect(p.backend.calls.filter((c) => c.name === 'ai_summarize')).toHaveLength(1);
});
