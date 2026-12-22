// 녹음·전사 둘째 판: 줄 목록이 통째로 바뀜(`rev`), 확정 전 글(`tail`), 전사 단계, 모델을 늦게 받기, 마이크 안내.
import { afterEach, describe, expect, test, vi } from 'vitest';
import { flushSync, mount, tick, unmount } from 'svelte';
import { FakeBackend } from '../backend.fake';
import { BackendError } from '../backend';
import { ModelState } from '../settings/modelState.svelte';
import RecordPanel from './RecordPanel.svelte';
import { RecSession } from './recSession.svelte';

let cleanup: (() => void)[] = [];
afterEach(() => {
  cleanup.forEach((f) => f());
  cleanup = [];
  document.body.innerHTML = '';
  vi.useRealTimers();
});

async function settle(): Promise<void> {
  for (let i = 0; i < 8; i++) {
    await tick();
    await Promise.resolve();
  }
  flushSync();
}

function setup(present = false) {
  const backend = new FakeBackend();
  const doc = backend.addEditable('회의.hwp', ['가나다']);
  let now = 1_000;
  backend.recClock = () => now;
  backend.voiceModel = { ...backend.voiceModel, present };
  const said: string[] = [];
  const model = new ModelState(backend, 1_000_000);
  const session = new RecSession(backend, (m) => void said.push(m), { pollMs: 1_000_000, consent: { seen: () => true, markSeen() {} }, model });
  cleanup.push(() => session.dispose(), () => model.dispose());
  const called = (name: string) => backend.calls.filter((c) => c.name === name);
  return { backend, doc, said, session, model, called, tickMs: (n: number) => (now += n) };
}

function panel(s: ReturnType<typeof setup>, props: Record<string, unknown> = {}) {
  const target = document.createElement('div');
  document.body.append(target);
  const comp = mount(RecordPanel, { target, props: { session: s.session, ...props } });
  cleanup.push(() => void unmount(comp));
  const at = (id: string) => target.querySelector<HTMLElement>(`[data-testid="${id}"]`);
  const button = (name: string) => [...target.querySelectorAll('button')].find((b) => b.textContent?.startsWith(name));
  return { target, at, button, lines: () => [...target.querySelectorAll('.line:not(.tail) .x')].map((e) => e.textContent) };
}

const line = (startMs: number, text: string) => ({ startMs, endMs: startMs + 1000, text });

describe('자라는 글', () => {
  test('rev가 바뀌면 처음부터 다시 받아 한 번에 바꾼다(그 사이 옛 줄을 비우지 않는다)', async () => {
    const s = setup(true);
    await s.session.start(s.doc.docId);
    s.backend.pushRecLine(line(0, '안녕하새요'));
    s.backend.pushRecLine(line(1000, '회이를'));
    await s.session.poll();
    s.backend.replaceRecLines([line(0, '안녕하세요. 회의를')]);
    const seen: number[] = [];
    const real = s.backend.recStatus.bind(s.backend);
    vi.spyOn(s.backend, 'recStatus').mockImplementation(async (since) => {
      seen.push(s.session.lines.length);
      return real(since);
    });
    await s.session.poll();
    expect(s.session.lines.map((l) => l.text)).toEqual(['안녕하세요. 회의를']);
    expect(seen).toEqual([2, 2]);
    expect(s.called('rec_status').map((c) => (c.args as { since: number }).since)).toEqual([0, 2, 0]);
    // 그 뒤로는 다시 새 줄만.
    s.backend.pushRecLine(line(2000, '시작합니다'));
    await s.session.poll();
    expect(s.session.lines).toHaveLength(2);
    expect((s.called('rec_status').at(-1)!.args as { since: number }).since).toBe(1);
  });

  test('확정 전 글은 줄 아래에 옅게 보이고 읽어 주지 않는다. 멈추면 사라진다', async () => {
    const s = setup(true);
    await s.session.start(s.doc.docId);
    const p = panel(s);
    s.backend.pushRecLine(line(0, '첫 줄'));
    s.backend.recTail = { startMs: 1000, text: '아직 듣는' };
    await s.session.poll();
    await settle();
    expect(p.at('rec-tail')?.textContent).toBe('00:01아직 듣는');
    expect(p.at('rec-tail')?.getAttribute('aria-hidden')).toBe('true');
    expect(p.at('rec-tail')?.closest('[role="log"]')).toBeNull();
    expect(p.target.querySelector('[role="log"]')?.getAttribute('aria-live')).toBe('polite');
    expect(p.lines()).toEqual(['첫 줄']);
    await s.session.stop();
    await settle();
    expect(p.at('rec-tail')).toBeNull();
  });

  test('바로잡는 중: 한 줄과 진행, 글 복사·글 넣기는 되고 요약은 끝난 뒤에. 통째로 바뀐 글은 읽어 주지 않는다', async () => {
    const s = setup(true);
    const sent: string[] = [];
    await s.session.start(s.doc.docId);
    const p = panel(s, { onsummarize: () => {}, oninsert: async (t: string) => void sent.push(t) });
    s.backend.pushRecLine(line(0, '첫 줄'));
    s.backend.recLate = true;
    s.backend.recStage = 'refine';
    s.backend.recHeardMs = 25_000;
    s.tickMs(100_000);
    await s.session.stop();
    await settle();
    expect(p.at('rec-finishing')?.textContent).toBe('처음부터 다시 듣고 바로잡는 중');
    expect(p.target.querySelector('[role="progressbar"]')?.getAttribute('aria-valuenow')).toBe('25');
    expect(p.target.querySelector('[role="log"]')?.getAttribute('aria-live')).toBe('off');
    expect(p.button('글 복사')).toBeDefined();
    expect(p.button('요약하기')).toBeUndefined();
    p.button('글 넣기')!.click();
    await settle();
    expect(sent).toEqual(['첫 줄']);
    s.backend.recStage = null;
    s.backend.finishRecTranscript([line(0, '첫째 줄입니다')]);
    await s.session.poll();
    await settle();
    expect(p.lines()).toEqual(['첫째 줄입니다']);
    expect(p.at('rec-finishing')).toBeNull();
    expect(p.button('요약하기')).toBeDefined();
  });

  test('줄이 통째로 바뀌어도 올려 보던 때의 줄이 같은 자리에 있다', async () => {
    const s = setup(true);
    await s.session.start(s.doc.docId);
    for (let i = 0; i < 20; i++) s.backend.pushRecLine(line(i * 1000, `줄 ${i}`));
    await s.session.poll();
    const p = panel(s);
    await settle();
    // jsdom에는 자리가 없으므로 줄 하나를 20px로 친다.
    const box = p.target.querySelector<HTMLElement>('.lines')!;
    Object.defineProperty(box, 'scrollHeight', { configurable: true, get: () => p.target.querySelectorAll('.line').length * 20 });
    Object.defineProperty(box, 'clientHeight', { configurable: true, value: 100 });
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockImplementation(function (this: HTMLElement) {
      const i = [...p.target.querySelectorAll('.line')].indexOf(this);
      const top = i < 0 ? 0 : i * 20 - box.scrollTop;
      return { top, bottom: top + (i < 0 ? 100 : 20), height: 20, left: 0, right: 0, width: 0 } as DOMRect;
    });
    cleanup.push(() => vi.restoreAllMocks());
    box.scrollTop = 200; // 10초의 줄이 맨 위
    box.dispatchEvent(new Event('scroll'));
    // 두 줄씩 합쳐진 글: 10초의 줄은 다섯째가 된다.
    s.backend.replaceRecLines(Array.from({ length: 10 }, (_, i) => line(i * 2000, `합친 줄 ${i}`)));
    await s.session.poll();
    await settle();
    expect(box.scrollTop).toBe(100);
  });

  test('소리가 안 들어오면 알리고, 들어오면 사라진다', async () => {
    const s = setup(true);
    await s.session.start(s.doc.docId);
    const p = panel(s);
    s.backend.recSilent = true;
    await s.session.poll();
    await settle();
    expect(p.at('rec-silent')?.textContent).toBe('마이크에서 소리가 들어오지 않습니다. 마이크가 꺼져 있거나 막혀 있는지 확인해 주세요.');
    s.backend.recSilent = false;
    await s.session.poll();
    await settle();
    expect(p.at('rec-silent')).toBeNull();
  });

  test('전사가 망가지면 까닭을 말하고, 멈춘 뒤에 다시 받아 적을 수 있다', async () => {
    const s = setup(true);
    await s.session.start(s.doc.docId);
    const p = panel(s);
    s.backend.recStage = 'failed';
    await s.session.poll();
    await settle();
    expect(p.at('rec-stage')?.textContent).toBe('글로 받아 적지 못하고 있습니다. 녹음은 그대로 이어집니다.');
    expect(p.button('다시 받아 적기')).toBeUndefined();
    await s.session.stop();
    await settle();
    s.backend.recStage = null;
    p.button('다시 받아 적기')!.click();
    await settle();
    expect(s.called('rec_transcribe')).toHaveLength(1);
    expect(s.session.finishing).toBe(true);
    s.backend.finishRecTranscript([line(0, '이번에는 됐다')]);
    await s.session.poll();
    await settle();
    expect(p.lines()).toEqual(['이번에는 됐다']);
    expect(s.session.info?.hasTranscript).toBe(true);
  });

  test('옛 핵심부(새 칸 없음)에서도 지금처럼 된다', async () => {
    const s = setup();
    s.backend.recOld = true;
    await s.session.start(s.doc.docId);
    const p = panel(s, { onsummarize: () => {} });
    s.backend.pushRecLine(line(0, '첫 줄'));
    s.backend.recLate = true;
    await s.session.poll();
    expect(s.session.stage).toBe('live');
    await s.session.stop();
    await settle();
    expect(p.at('rec-finishing')?.textContent).toBe('받아 적기를 마무리하는 중…');
    expect(p.target.querySelector('[role="progressbar"]')).toBeNull();
    s.backend.finishRecTranscript();
    await s.session.poll();
    await settle();
    expect(s.session.stage).toBe('done');
    expect(p.button('요약하기')).toBeDefined();
    expect(p.at('rec-model')).toBeNull();
  });
});

describe('음성 모델을 패널에서 받기', () => {
  test('녹음 중에 받으면 진행이 보이고, 놓이면 카드가 사라지고 처음부터 받아 적는다', async () => {
    const s = setup();
    s.backend.modelSlow = true;
    await s.session.start(s.doc.docId);
    const p = panel(s);
    s.tickMs(3000);
    await s.session.poll();
    await settle();
    p.button('받기')!.click();
    await settle();
    s.backend.voiceModel = { ...s.backend.voiceModel, received: s.backend.voiceModel.bytes * 0.42 };
    await s.model.refresh();
    await s.session.poll();
    await settle();
    expect(s.session.stage).toBe('waiting');
    expect(p.at('rec-model')?.textContent).toContain('42%');
    expect(p.target.querySelector('[role="progressbar"]')?.getAttribute('aria-valuenow')).toBe('42');
    expect(p.button('받기 멈추기')).toBeDefined();
    s.backend.voiceModel = { ...s.backend.voiceModel, present: true, downloading: false };
    s.backend.recStage = 'catchup';
    s.backend.recHeardMs = 1500;
    await s.model.refresh();
    await s.session.poll();
    await settle();
    expect(p.at('rec-model')).toBeNull();
    expect(p.at('rec-stage')?.textContent).toBe('처음부터 받아 적는 중');
    expect(p.target.querySelector('[role="progressbar"]')?.getAttribute('aria-valuenow')).toBe('50');
    expect(s.called('rec_transcribe'), '녹음 중에는 핵심부가 스스로 따라잡는다').toHaveLength(0);
  });

  test('멈춘 뒤에 받아도 놓이는 대로 그 녹음을 글로 바꾼다', async () => {
    const s = setup();
    s.backend.modelSlow = true;
    await s.session.start(s.doc.docId);
    const p = panel(s, { onsummarize: () => {} });
    await s.session.stop();
    await settle();
    expect(p.at('rec-model')?.textContent).toContain('다 받으면 이 녹음을 글로 받아 적습니다.');
    p.button('받기')!.click();
    await settle();
    s.backend.voiceModel = { ...s.backend.voiceModel, present: true, downloading: false };
    await s.model.refresh();
    await settle();
    expect(s.called('rec_transcribe').map((c) => c.args)).toEqual([{ recId: s.session.info!.recId }]);
    expect(p.at('rec-finishing')?.textContent).toBe('처음부터 받아 적는 중');
    s.backend.finishRecTranscript([line(0, '늦게 받아 적은 글')]);
    await s.session.poll();
    await settle();
    expect(p.lines()).toEqual(['늦게 받아 적은 글']);
    expect(p.button('요약하기')).toBeDefined();
  });

  test('받는 중에 패널을 닫아도 놓이면 글로 바꾼다. 그동안 새로 녹음하지 못하면 까닭을 말한다', async () => {
    const s = setup();
    s.backend.modelSlow = true;
    await s.session.start(s.doc.docId);
    await s.session.stop();
    const id = s.session.info!.recId;
    await s.session.getModel();
    expect(s.session.close()).toBe(true);
    s.backend.voiceModel = { ...s.backend.voiceModel, present: true, downloading: false };
    await s.model.refresh();
    await settle();
    expect(s.called('rec_transcribe').map((c) => c.args)).toEqual([{ recId: id }]);
    s.backend.recRejects.push('REC_BUSY');
    expect(await s.session.start(s.doc.docId)).toBe(false);
    expect(s.said).toEqual(['앞 녹음을 받아 적고 있습니다. 끝난 뒤에 다시 눌러 주세요.']);
  });

  test('핵심부가 먼저 그 녹음을 받아 적고 있으면(REC_BUSY) 이어 본다', async () => {
    const s = setup();
    s.backend.modelSlow = true;
    await s.session.start(s.doc.docId);
    await s.session.stop();
    const id = s.session.info!.recId;
    await s.session.getModel();
    vi.spyOn(s.backend, 'recTranscribe').mockRejectedValue(new BackendError({ code: 'REC_BUSY', message: '' }));
    vi.spyOn(s.backend, 'recStatus').mockResolvedValue({ recording: false, recId: id, ms: 0, transcribing: true, lines: [], stage: 'refine' });
    s.backend.voiceModel = { ...s.backend.voiceModel, present: true, downloading: false };
    await s.model.refresh();
    await settle();
    expect(s.session.finishing).toBe(true);
    expect(s.said).toEqual([]);
  });

  test('실패하면 까닭과 다시 받기, 멈추면 처음 물음으로', async () => {
    const s = setup();
    s.backend.modelSlow = true;
    await s.session.start(s.doc.docId);
    const p = panel(s);
    await s.session.poll();
    await settle();
    p.button('받기')!.click();
    await settle();
    s.backend.voiceModel = { ...s.backend.voiceModel, downloading: false, error: 'MODEL_DOWNLOAD_FAILED' };
    await s.model.refresh();
    await s.session.poll();
    await settle();
    expect(p.target.querySelector('[data-testid="rec-model"] .warn')?.textContent).toBe(s.model.errorText);
    expect(s.model.errorText).not.toBe('');
    p.button('다시 받기')!.click();
    await settle();
    p.button('받기 멈추기')!.click();
    await settle();
    expect(s.called('model_cancel')).toHaveLength(1);
    expect(s.called('model_delete'), '받은 것은 지우지 않는다').toHaveLength(0);
    expect(p.at('rec-model')?.textContent).toContain('한 번 받아야 합니다');
    expect(s.session.recording, '녹음은 그대로다').toBe(true);
  });

  test('모델은 있는데 글이 없는 멈춘 녹음은 "글로 받아 적기"', async () => {
    const s = setup();
    await s.session.start(s.doc.docId);
    s.backend.recStage = 'off';
    await s.session.stop();
    s.backend.voiceModel = { ...s.backend.voiceModel, present: true };
    s.model.status = { ...s.backend.voiceModel };
    const p = panel(s);
    await settle();
    s.backend.recStage = null;
    p.button('글로 받아 적기')!.click();
    await settle();
    expect(s.called('rec_transcribe')).toHaveLength(1);
  });
});

describe('마이크 권한', () => {
  test('MIC_DENIED면 패널에 남겨 두고, 설정 열기는 넘겨받았을 때만. 다시 시작하면 사라진다', async () => {
    const s = setup();
    vi.spyOn(s.backend, 'recStart').mockRejectedValueOnce(new BackendError({ code: 'MIC_DENIED' as never, message: '' }));
    expect(await s.session.start(s.doc.docId)).toBe(false);
    expect(s.said).toEqual([]);
    expect(s.session.open).toBe(true);
    expect(s.session.recording).toBe(false);
    const plain = panel(s);
    await settle();
    expect(plain.at('rec-denied')?.textContent).toContain('빛글이 마이크를 쓰도록 허락해 주세요.');
    expect(plain.button('설정 열기')).toBeUndefined();
    let opened = 0;
    const mac = panel(s, { onmicsettings: () => opened++ });
    await settle();
    mac.button('설정 열기')!.click();
    expect(opened).toBe(1);
    expect(await s.session.start(s.doc.docId)).toBe(true);
    await settle();
    expect(mac.at('rec-denied')).toBeNull();
  });
});
