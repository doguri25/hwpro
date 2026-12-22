import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import InputBar from '../chrome/InputBar.svelte';
import RecordPanel from './RecordPanel.svelte';
import { RecSession, type ConsentStore } from './recSession.svelte';
import { REC_TEXT, fmtClock } from './recText';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
});

async function settle(): Promise<void> {
  for (let i = 0; i < 6; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

function memoryConsent(): ConsentStore & { marks: number } {
  const c = { marks: 0, done: false, seen() { return this.done; }, markSeen() { this.done = true; this.marks++; } };
  return c;
}

function setup(pollMs = 1_000_000) {
  const backend = new FakeBackend();
  const doc = backend.addEditable('회의.hwp', ['가나다']);
  let now = 1_000;
  backend.recClock = () => now;
  const said: string[] = [];
  const consent = memoryConsent();
  const copied: string[] = [];
  const session = new RecSession(backend, (m) => void said.push(m), { pollMs, consent, writeClipboard: async (t) => void copied.push(t) });
  cleanup.push(() => session.dispose());
  return { backend, doc, said, consent, copied, session, tickMs: (n: number) => (now += n) };
}

describe('recSession', () => {
  test('줄이 쌓이고 recStatus를 받은 줄 수로 부른다', async () => {
    const s = setup();
    expect(await s.session.start(s.doc.docId)).toBe(true);
    expect(s.session.state).toBe('recording');
    s.backend.pushRecLine({ startMs: 0, endMs: 2000, text: '안녕하세요' });
    s.tickMs(3000);
    await s.session.poll();
    expect(s.session.ms).toBe(3000);
    expect(s.session.lines.map((l) => l.text)).toEqual(['안녕하세요']);
    s.backend.pushRecLine({ startMs: 2000, endMs: 4000, text: '회의를 시작합니다' });
    await s.session.poll();
    expect(s.session.lines.map((l) => l.text)).toEqual(['안녕하세요', '회의를 시작합니다']);
    const sinces = s.backend.calls.filter((c) => c.name === 'rec_status').map((c) => (c.args as { since?: number }).since);
    expect(sinces).toEqual([0, 1]);
  });

  test('lines가 없는 답은 빈 목록으로 다룬다', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    vi.spyOn(s.backend, 'recStatus').mockResolvedValue({ recording: true, ms: 4000 });
    await s.session.poll();
    expect(s.session.lines).toEqual([]);
    expect(s.session.ms).toBe(4000);
  });

  test('겹쳐 부르지 않는다', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    let release: () => void = () => {};
    const spy = vi.spyOn(s.backend, 'recStatus').mockImplementation(() => new Promise((r) => (release = () => r({ recording: true, ms: 1, lines: [] }))));
    const a = s.session.poll();
    const b = s.session.poll();
    release();
    await Promise.all([a, b]);
    expect(spy).toHaveBeenCalledTimes(1);
  });

  test('멈추면 RecInfo로 done이 되고 마지막 줄도 받는다', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    s.tickMs(65_000);
    s.backend.pushRecLine({ startMs: 0, endMs: 1000, text: '끝말' });
    expect(await s.session.stop()).toBe(true);
    expect(s.session.state).toBe('done');
    expect(s.session.info?.hasTranscript).toBe(true);
    expect(s.session.ms).toBe(65_000);
    expect(s.session.clock).toBe('01:05');
    expect(s.session.lines.map((l) => l.text)).toEqual(['끝말']);
    expect(await s.backend.recList(s.doc.docId)).toHaveLength(1);
  });

  test('멈춘 뒤에도 전사가 끝날 때까지 이어 묻고, 끝나면 그친다', async () => {
    vi.useFakeTimers();
    try {
      const s = setup(1000);
      const asked = () => s.backend.calls.filter((c) => c.name === 'rec_status').length;
      await s.session.start(s.doc.docId);
      s.backend.recLate = true;
      s.tickMs(65_000);
      expect(await s.session.stop()).toBe(true);
      expect(s.session.state).toBe('done');
      expect(s.session.finishing).toBe(true);
      expect(s.session.info?.hasTranscript).toBe(false);
      s.backend.pushRecLine({ startMs: 0, endMs: 5000, text: '늦은 줄' });
      await vi.advanceTimersByTimeAsync(1000);
      expect(s.session.lines.map((l) => l.text)).toEqual(['늦은 줄']);
      expect(s.session.finishing).toBe(true);
      s.backend.pushRecLine({ startMs: 5000, endMs: 9000, text: '마지막 줄' });
      s.backend.finishRecTranscript();
      await vi.advanceTimersByTimeAsync(1000);
      expect(s.session.lines.map((l) => l.text)).toEqual(['늦은 줄', '마지막 줄']);
      expect(s.session.finishing).toBe(false);
      // 멈춘 순간에는 거짓이었어도 글이 왔으니 요약할 수 있다. 길이는 멈춘 때의 것이다.
      expect(s.session.info?.hasTranscript).toBe(true);
      expect(s.session.ms).toBe(65_000);
      const n = asked();
      await vi.advanceTimersByTimeAsync(5000);
      expect(asked(), '끝나면 더 묻지 않는다').toBe(n);
    } finally {
      vi.useRealTimers();
    }
  });

  test('마무리 중에 닫거나 새로 녹음하면 이어 묻기를 그치고, 늦게 온 답은 버린다', async () => {
    vi.useFakeTimers();
    try {
      for (const how of ['닫기', '새 녹음', '내리기'] as const) {
        const s = setup(1000);
        await s.session.start(s.doc.docId);
        s.backend.recLate = true;
        await s.session.stop();
        expect(s.session.finishing).toBe(true);
        // 물음 하나가 날고 있는 때.
        let answer: () => void = () => {};
        const spy = vi.spyOn(s.backend, 'recStatus').mockImplementationOnce(
          () => new Promise((r) => (answer = () => r({ recording: false, recId: 'rec-1', ms: 9, transcribing: true, lines: [{ startMs: 0, endMs: 1, text: '옛 줄' }] }))),
        );
        await vi.advanceTimersByTimeAsync(1000);
        expect(spy).toHaveBeenCalledTimes(1);
        if (how === '닫기') expect(s.session.close()).toBe(true);
        else if (how === '새 녹음') expect(await s.session.start(s.doc.docId)).toBe(true);
        else s.session.dispose();
        expect(s.session.finishing, how).toBe(false);
        answer();
        await vi.advanceTimersByTimeAsync(0);
        expect(s.session.lines, how).toEqual([]);
        expect(s.session.ms, how).toBe(0);
        await vi.advanceTimersByTimeAsync(3000);
        expect(spy, how).toHaveBeenCalledTimes(how === '새 녹음' ? 4 : 1);
        s.session.dispose();
      }
    } finally {
      vi.useRealTimers();
    }
  });

  test('오류는 사용자 말 한 줄로', async () => {
    const s = setup();
    s.backend.recRejects.push('NO_MIC');
    expect(await s.session.start(s.doc.docId)).toBe(false);
    expect(s.session.state).toBe('idle');
    expect(s.said.at(-1)).toBe('마이크를 쓸 수 없습니다. 마이크가 연결돼 있는지, 빛글에 마이크 권한이 있는지 확인해 주세요.');
    s.backend.recRejects.push('REC_BUSY');
    await s.session.start(s.doc.docId);
    expect(s.said.at(-1)).toBe('이미 녹음 중입니다.');
    s.backend.recRejects.push('ENGINE_GONE');
    await s.session.start(s.doc.docId);
    expect(s.said.at(-1)).toBe('녹음을 시작하지 못했습니다.');
  });

  test('녹음 중에는 닫히지 않는다', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    expect(s.session.close()).toBe(false);
    expect(s.said.at(-1)).toBe(REC_TEXT.stillRecording);
    await s.session.stop();
    expect(s.session.close()).toBe(true);
    expect(s.session.open).toBe(false);
  });

  test('fmtClock', () => {
    expect(fmtClock(0)).toBe('00:00');
    expect(fmtClock(12_900)).toBe('00:12');
    expect(fmtClock(3_725_000)).toBe('1:02:05');
  });
});

describe('안내와 막대', () => {
  test('first_record_shows_consent_once', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    expect(s.session.showConsent).toBe(true);
    await s.session.stop();
    s.session.close();
    await s.session.start(s.doc.docId);
    expect(s.session.showConsent).toBe(false);
    expect(s.consent.marks).toBe(1);
    // 패널에도 한 번만 보인다.
    const target = document.createElement('div');
    document.body.append(target);
    const fresh = setup();
    await fresh.session.start(fresh.doc.docId);
    const comp = mount(RecordPanel, { target, props: { session: fresh.session } });
    cleanup.push(() => void unmount(comp));
    await settle();
    expect(target.querySelector('[data-testid="rec-consent"]')?.textContent).toBe(
      '녹음은 이 컴퓨터에만 저장됩니다. 소리는 밖으로 보내지 않습니다. 참석자에게 녹음 사실을 알리세요. 내가 참여하지 않은 다른 사람들의 대화를 몰래 녹음하면 처벌받을 수 있습니다.',
    );
  });

  test('record_ring_shows_elapsed', async () => {
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(InputBar, { target, props: { value: '', recording: '00:12' } });
    cleanup.push(() => void unmount(comp));
    await settle();
    expect(target.querySelector('[data-testid="rec-chip"]')?.textContent).toContain('녹음 중 00:12');
    expect(target.querySelector('.bar')?.hasAttribute('data-recording')).toBe(true);
    const off = document.createElement('div');
    document.body.append(off);
    const c2 = mount(InputBar, { target: off, props: { value: '' } });
    cleanup.push(() => void unmount(c2));
    await settle();
    expect(off.querySelector('[data-testid="rec-chip"]')).toBeNull();
  });
});

describe('RecordPanel', () => {
  function mountPanel(s: ReturnType<typeof setup>) {
    const target = document.createElement('div');
    document.body.append(target);
    const comp = mount(RecordPanel, { target, props: { session: s.session } });
    cleanup.push(() => void unmount(comp));
    return target;
  }

  test('모델이 없으면 첫 답을 받자마자 카드가 받기를 묻는다', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    const t = mountPanel(s);
    await settle();
    expect(t.querySelector('[data-testid="rec-model"]')).toBeNull();
    s.tickMs(6000);
    await s.session.poll();
    await settle();
    expect(t.querySelector('[data-testid="rec-model"] p')?.textContent).toBe(
      '말을 글로 받아 적으려면 음성 모델(약 550MB)을 한 번 받아야 합니다. 받는 동안에도 녹음됩니다.',
    );
    expect(t.querySelector('[data-testid="rec-nolines"]'), '같은 말을 두 번 하지 않는다').toBeNull();
    expect(s.backend.calls.some((c) => c.name === 'model_download'), '저절로 받지 않는다').toBe(false);
    expect(t.querySelector('[data-testid="rec-clock"]')?.textContent).toBe('00:06');
  });

  test('멈춘 뒤 저장 알림과 글 복사, 글이 없으면 복사 단추가 없다', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    const t = mountPanel(s);
    s.backend.pushRecLine({ startMs: 0, endMs: 1000, text: '첫째 줄' });
    s.backend.pushRecLine({ startMs: 1000, endMs: 2000, text: '둘째 줄' });
    s.tickMs(75_000);
    await s.session.poll();
    await settle();
    expect(t.querySelectorAll('.line')).toHaveLength(2);
    (t.querySelector('button.stop') as HTMLButtonElement).click();
    await settle();
    expect(t.querySelector('[data-testid="rec-saved"]')?.textContent).toBe('녹음을 저장했습니다 (01:15).');
    const copy = [...t.querySelectorAll('button')].find((b) => b.textContent === '글 복사') as HTMLButtonElement;
    copy.click();
    await settle();
    expect(s.copied).toEqual(['첫째 줄\n둘째 줄']);

    const e = setup();
    await e.session.start(e.doc.docId);
    const t2 = mountPanel(e);
    await e.session.stop();
    await settle();
    expect([...t2.querySelectorAll('button')].some((b) => b.textContent === '글 복사')).toBe(false);
  });

  test('Esc: 녹음 중이면 닫지 않고, 멈춘 뒤에는 닫는다', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    const t = mountPanel(s);
    await settle();
    const panel = t.querySelector('section') as HTMLElement;
    panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(s.session.open).toBe(true);
    expect(s.said.at(-1)).toBe('녹음 중입니다. 멈추려면 멈추기를 누르세요.');
    await s.session.stop();
    await settle();
    panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, isComposing: true }));
    expect(s.session.open).toBe(true);
    panel.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(s.session.open).toBe(false);
  });
});
