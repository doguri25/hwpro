// 받은 공문의 할 일 정리하기를 앱 전체를 띄워 본다. 지키는 것 하나: 카드에 보여 주지 않은 글은 나가지 않는다.
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { BriefAsk, DocDue, TextPos } from '../protocol';
import { key, tabApps, type } from '../view/tabFixture';
import { aiClock } from '../ai/aiClock';
import { FIRST_KEY } from '../ai/aiPreview.svelte';
import { AI_ERROR_TEXT, AI_TEXT } from '../ai/aiText';
import { sized } from '../ai/sendSize';
import { BRIEF_TEXT, briefErrorText } from './briefText';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const pass = aiClock();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const sendCard = () => document.querySelector<HTMLElement>('[data-testid="send-card"]');
const all = (id: string) => [...document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)].map((e) => e.textContent);
const card = () => document.querySelector<HTMLElement>('[data-testid="brief-card"]');
const list = () => card()!.querySelector<HTMLElement>('ul')!;
const last = () => card()!.querySelector('li.ai')!.textContent!.trim();
const enter = (init: KeyboardEventInit = {}) => key(bar(), 'Enter', init);
const busy = () => bar().closest('.bar')!.getAttribute('aria-busy') === 'true';

function put(text: string): void {
  bar().focus();
  bar().value = text;
  bar().dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}

const at = (para: number, offset = 0): TextPos => ({ section: 0, para, offset, cell: [] });
const PARAS = ['발신: 빛글교육지원청', '1. 자료를 12. 5.까지 제출', '2. 학급에 안내', '문의 010-1234-5678', ''];
const SHOWN = [PARAS[0], PARAS[1], PARAS[2], '문의 〔전화1〕'];
const DUE: DocDue = { start: at(1, 7), end: at(1, 13), text: '12. 5.', label: PARAS[1], span: false, sure: true };
const ASKS: BriefAsk[] = [
  { what: '자료 내기', due: DUE, ruled: true, grounded: true },
  { what: '알리기', quote: { start: at(2, 3), end: at(2, 9), text: '학급에 안내' }, ruled: false, grounded: true },
];

beforeEach(() => localStorage.clear());

async function open({ paras = PARAS, dues = [DUE], asks = ASKS, outside = 0, viewOnly = false, delay = {} as { edit?: number } } = {}) {
  const s = await setup({ edit: 2, ask: 1, ...delay });
  const { docId } = s.fake.addEditable('다.hwp', paras);
  if (viewOnly) (s.fake as unknown as { model(id: string): { viewOnly?: string } }).model(docId).viewOnly = 'NOT_PRESERVABLE';
  s.fake.setDues(docId, dues, outside);
  s.fake.setBrief(docId, { asks });
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  const sent = () => s.fake.briefSent.map((r) => r.parts.map((p) => p.text));
  const command = async (text: string) => {
    put(text);
    enter();
    await s.calm();
  };
  /** `/공문`의 AI 줄을 눌러 보낼 글을 본다. 막 떠서 읽을 만큼 지나지는 않았다. */
  const look = async () => {
    await command('/공문');
    key(list(), 'End');
    key(list(), 'Enter');
    await s.calm();
    await drawn();
  };
  /** 그려졌다는 것은 다음 그림 뒤에 알려진다. */
  const drawn = async () => {
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    await s.calm();
  };
  const press = async (init: KeyboardEventInit = {}) => {
    enter(init);
    await s.calm();
  };
  return { ...s, docId, sent, command, look, drawn, press, text: () => s.fake.textOf(docId) };
}

describe('보고 보내기', () => {
  test('/공문 → AI 줄 Enter → 보낼 글 → Enter → 할 일. 카드에 적힌 글만 나가고 문서는 그대로다', async () => {
    const s = await open({ outside: 3 });
    const was = [s.text(), await s.fake.docStatus(s.docId)];
    await s.command('/공문');
    expect([card()!.querySelector('h2')!.textContent, last(), bar().value]).toEqual(['기한 1곳', BRIEF_TEXT.ask, '']);
    // 카드를 연 것만으로는 짜지도 않는다.
    expect(s.fake.calls.filter((c) => c.name.startsWith('ai_'))).toEqual([]);
    key(list(), 'End');
    key(list(), 'Enter');
    await s.calm();
    // 공문 카드는 물러나고 보낼 글이 모두 보인다. 가린 곳과 살피지 않은 글의 수도 말한다.
    expect([card(), document.activeElement === bar()]).toEqual([null, true]);
    expect([all('send-part'), all('send-request')]).toEqual([SHOWN, ['위 문서에서 할 일과 기한을 정리해 주세요.']]);
    expect(all('send-size')[0]).toContain('가림 1곳');
    expect(sendCard()!.textContent).toContain('본문과 표 밖의 글(글상자, 머리말, 각주, 캡션 등) 3문단은 살피지 않았고 보내지 않습니다.');
    expect(document.querySelectorAll('[data-testid="ai-paint"]')).toHaveLength(0);
    // 카드를 부른 Enter의 되풀이, 막 뜬 카드에 친 Enter, 조합을 끝내는 Enter로는 나가지 않는다.
    await s.drawn();
    await s.press({ repeat: true });
    await s.press();
    pass();
    await s.press({ repeat: true });
    await s.press({ isComposing: true });
    await s.press({ shiftKey: true });
    expect([s.sent(), !!sendCard()]).toEqual([[], true]);
    const seen = all('send-part');
    await s.press();
    expect(s.sent()).toEqual([seen]);
    // 나가는 요청에는 짜 둔 번호만 싣는다.
    expect(s.fake.calls.filter((c) => c.name === 'ai_brief').map((c) => Object.keys(c.args as object))).toEqual([['docId', 'prepId']]);
    expect([sendCard(), card()!.querySelector('h2')!.textContent, document.activeElement === list()]).toEqual([null, '기한 1곳 / 할 일 2가지', true]);
    expect([s.text(), await s.fake.docStatus(s.docId)]).toEqual(was);
    expect(localStorage.getItem(FIRST_KEY)).toBeNull();
  });

  test('녹음이 없는 문서의 /요약은 곧바로 보낼 글을 보인다. Enter 한 번에 나간다', async () => {
    const s = await open();
    await s.command('/요약');
    expect([all('send-part'), bar().value, s.sent()]).toEqual([SHOWN, '', []]);
    await s.drawn();
    pass();
    await s.press();
    expect([s.sent(), card()!.querySelector('h2')!.textContent]).toEqual([[SHOWN], '기한 1곳 / 할 일 2가지']);
  });

  test('Enter를 이어 두 번 쳐도 한 번만 나간다', async () => {
    const s = await open();
    await s.look();
    pass();
    enter();
    enter();
    await s.calm();
    expect(s.sent()).toEqual([SHOWN]);
  });

  test('막대의 보내기 단추도 카드의 Enter다: 읽을 만큼 지나야 보내고, 아래가 남았으면 아래로 넘긴다', async () => {
    const button = () => document.querySelector<HTMLButtonElement>('.bar button.enter')!;
    const click = async () => {
      button().click();
      await s.calm();
      await s.drawn();
    };
    let s = await open();
    await s.look();
    await click();
    expect([s.sent(), !!sendCard()]).toEqual([[], true]);
    pass();
    await click();
    expect([s.sent(), sendCard(), !!card()]).toEqual([[SHOWN], null, true]);
    // 카드가 없을 때 빈 막대의 단추는 아무것도 보내지 않는다.
    await click();
    expect(s.sent()).toHaveLength(1);
    await s.close();
    const undo = sized(100);
    try {
      const paras = Array.from({ length: 12 }, (_, i) => `글 ${i}`);
      s = await open({ paras });
      await s.look();
      const body = sendCard()!.querySelector<HTMLElement>('.body')!;
      pass();
      await click();
      expect([s.sent(), body.scrollTop > 0]).toEqual([[], true]);
      for (let i = 0; all('send-rest').length > 0 && i < 9; i++) {
        pass();
        await click();
      }
      expect(s.sent()).toEqual([]);
      pass();
      await click();
      expect(s.sent()).toEqual([paras]);
    } finally {
      undo();
    }
  });

  test('보기만 되는 문서에서도 된다', async () => {
    const s = await open({ viewOnly: true });
    await s.look();
    expect(all('send-part')).toEqual(SHOWN);
    pass();
    await s.press();
    expect([s.sent(), card()!.querySelector('h2')!.textContent]).toEqual([[SHOWN], '기한 1곳 / 할 일 2가지']);
  });

  test('돌아가기(Esc)는 보내지 않고 공문 카드로 돌아간다', async () => {
    const s = await open();
    await s.look();
    pass();
    key(bar(), 'Escape');
    await s.calm();
    expect([sendCard(), s.sent(), document.activeElement === list(), last()]).toEqual([null, [], true, BRIEF_TEXT.ask]);
  });

  test('막대에 글을 치거나, 종이로 가거나, 다른 문서로 가면 카드가 닫히고 나가지 않는다', async () => {
    const s = await open();
    const ways: [string, () => void][] = [
      ['막대', () => put('장소를')],
      ['종이', () => s.pressBody(2)],
      ['문서', () => s.go('나.hwp')],
    ];
    for (const [name, away] of ways) {
      await s.look();
      expect([name, !!sendCard()]).toEqual([name, true]);
      // 막 뜬 카드는 종이를 눌러도 닫히지 않는다: 그만큼은 지나게 한다.
      pass();
      pass();
      away();
      flushSync();
      expect([name, sendCard()]).toEqual([name, null]);
      put('');
      await s.press();
      expect([name, s.sent()]).toEqual([name, []]);
      s.go('다.hwp');
      await s.calm();
    }
  });

  test('막 뜬 카드는 종이를 눌러도 남고 초점이 막대로 돌아온다(두 번 누르기의 둘째 누름). 읽을 만큼 지나야 보내는 것은 그대로다', async () => {
    const s = await open();
    await s.command('/공문');
    card()!.querySelector<HTMLElement>('li.ai')!.click();
    await s.calm();
    await s.drawn();
    s.pressBody(4);
    await s.calm();
    expect([!!sendCard(), card(), document.activeElement === bar()]).toEqual([true, null, true]);
    // 그 누름이 읽을 시간을 줄이지 않는다.
    await s.press();
    expect([s.sent(), !!sendCard(), s.text()]).toEqual([[], true, PARAS]);
    pass();
    await s.press();
    expect([s.sent(), s.text()]).toEqual([[SHOWN], PARAS]);
  });

  test('처음 뜬 지 한참이면 아래로 넘긴 바로 뒤에도 종이로 가는 것은 그만두기다', async () => {
    const undo = sized(100);
    try {
      const s = await open({ paras: Array.from({ length: 12 }, (_, i) => `글 ${i}`) });
      await s.look();
      pass();
      pass();
      await s.press();
      await s.drawn();
      expect(!!sendCard()).toBe(true);
      s.pressBody(2);
      await s.calm();
      expect([sendCard(), !!card(), s.sent()]).toEqual([null, true, []]);
    } finally {
      undo();
    }
  });

  test('종이에서 잘 보이지 않는 글과 숨은 글자는 표시하고 수를 말한다', async () => {
    const s = await open({ paras: ['흰 글', '숨\u200b\u2060은 글자', '그냥 글'] });
    s.fake.onPrepared = (r) => (r.state === 'ready' ? { ...r, parts: r.parts.map((p) => ({ ...p, faint: p.text === '흰 글' })) } : r);
    await s.look();
    expect(all('send-row').map((t) => t!.trim())).toEqual([`${AI_TEXT.faint}흰 글`, `숨${AI_TEXT.hidden(2)}은 글자`, '그냥 글']);
    expect(sendCard()!.textContent).toContain('종이에서 잘 보이지 않는 글이 1문단에 있습니다. 숨은 글자가 2개 있습니다.');
    expect(sendCard()!.textContent).not.toContain('살피지 않았고');
  });

  test('한 화면을 넘으면 끝까지 내려 본 뒤의 Enter만 보낸다. 끌어서 건너뛰면 그곳부터 다시 보인다', async () => {
    const undo = sized(100);
    try {
      const paras = Array.from({ length: 12 }, (_, i) => `글 ${i}`);
      const s = await open({ paras });
      await s.look();
      const rest = () => all('send-rest')[0] ?? null;
      const body = sendCard()!.querySelector<HTMLElement>('.body')!;
      expect(rest()).toMatch(/^아래로 \d문단 더$/);
      // 막대를 끝까지 끌었다: 사이의 글을 보지 않았다.
      body.scrollTop = 140;
      body.dispatchEvent(new Event('scroll'));
      await s.drawn();
      pass();
      expect(rest()).toBe(AI_TEXT.sendSkipped);
      await s.press();
      expect(s.sent()).toEqual([]);
      expect(body.scrollTop).toBeLessThan(140);
      for (let i = 0; rest() !== null && i < 9; i++) {
        await s.drawn();
        pass();
        await s.press();
        expect(s.sent()).toEqual([]);
      }
      expect(rest()).toBeNull();
      await s.press();
      expect(s.sent()).toEqual([]);
      await s.drawn();
      pass();
      await s.press();
      expect(s.sent()).toEqual([paras]);
    } finally {
      undo();
    }
  });

  test('카드가 뜬 뒤 문서가 바뀌었으면 새 글을 다시 보이고, 그것을 본 뒤에만 보낸다', async () => {
    const s = await open();
    await s.look();
    pass();
    // 화면을 거치지 않은 바뀜이다.
    await s.fake.docEdit(s.docId, [{ kind: 'InsertText', at: at(2), text: '몰래 ' }]);
    await s.press();
    const next = [SHOWN[0], SHOWN[1], '몰래 2. 학급에 안내', SHOWN[3]];
    expect([s.sent(), all('send-part')]).toEqual([[], next]);
    await s.drawn();
    await s.press();
    expect(s.sent()).toEqual([]);
    pass();
    await s.press();
    expect(s.sent()).toEqual([next]);
  });

  test('못 보내는 문서는 까닭을 말하고 아무것도 나가지 않는다', async () => {
    const s = await open();
    for (const code of ['AI_NO_KEY', 'AI_OFF', 'AI_TOO_LONG'] as const) {
      s.fake.prepareRejects.push(code);
      await s.look();
      expect([sendCard(), s.notice()]).toEqual([null, code === 'AI_TOO_LONG' ? briefErrorText(code, '') : AI_ERROR_TEXT[code]]);
    }
    expect(s.sent()).toEqual([]);
  });

  test('아무렇게나 해도 나간 글은 그때 카드에 보이던 글이다', async () => {
    const s = await open({ delay: { edit: 5 } });
    let seed = 20261228;
    const dice = (n: number) => (seed = (seed * 1103515245 + 12345) & 0x7fffffff) % n;
    let sends = 0;
    for (let i = 0; i < 200; i++) {
      const n = s.sent().length;
      const before = all('send-part');
      switch (dice(13)) {
        case 0:
          put(['/공문', '/요약'][dice(2)]);
          enter();
          break;
        case 1:
        case 2:
        case 3:
          card()?.querySelector<HTMLElement>('li.ai')?.click();
          break;
        case 4:
          s.pressBody(dice(4));
          type(s.ta(), '가');
          if (dice(2)) bar().focus();
          break;
        case 5:
          await s.fake.docEdit(s.docId, [{ kind: 'InsertText', at: at(dice(4)), text: '나' }]);
          break;
        case 6:
          if (!dice(3)) {
            s.go('나.hwp');
            s.go('다.hwp');
          }
          break;
        default:
          if (sendCard()) await s.drawn();
          if (dice(3)) pass();
          bar().focus();
          enter();
      }
      flushSync();
      await s.calm(3, 5);
      if (s.sent().length > n) {
        sends++;
        expect(s.sent().length).toBe(n + 1);
        expect(before).toEqual(s.sent()[n]);
      }
      if (bar().value && dice(3)) put('');
    }
    expect(sends).toBeGreaterThan(5);
  });
});

describe('기다리기와 받은 답', () => {
  const title = () => card()!.querySelector('h2')!.textContent;
  async function sentOff(s: Awaited<ReturnType<typeof open>>) {
    let answer = () => {};
    const real = s.fake.aiBrief.bind(s.fake);
    s.fake.aiBrief = async (...a) => {
      const r = real(...a);
      await new Promise<void>((ok) => (answer = ok));
      return r;
    };
    await s.look();
    pass();
    await s.press();
    return async () => {
      answer();
      await s.calm();
    };
  }

  test('기다리는 동안 문서를 고칠 수 있고, 답이 와도 종이를 옮기거나 다시 보내지 않는다', async () => {
    const s = await open();
    const answer = await sentOff(s);
    expect(last()).toBe(BRIEF_TEXT.waiting);
    s.pressBody(0);
    type(s.ta(), '새');
    await s.calm();
    expect(s.text()[0]).toBe('새발신: 빛글교육지원청');
    await answer();
    await s.flush(700);
    await s.calm();
    expect([title(), card()!.querySelector('#brief-ai')!.textContent, s.sent().length]).toEqual(['기한 1곳 / 할 일 2가지', `${BRIEF_TEXT.written(1, false)} ${BRIEF_TEXT.changed}`, 1]);
    expect(document.activeElement).toBe(s.ta());
  });

  test('Esc는 카드에서도 막대에서도 종이에서도 그만두기다. 늦게 온 답은 버린다', async () => {
    const s = await open();
    for (const [name, where] of [['카드', list], ['막대', bar], ['종이', s.ta]] as const) {
      const answer = await sentOff(s);
      where().focus();
      key(where(), 'Escape');
      await s.calm();
      expect([name, last(), s.notice()]).toEqual([name, BRIEF_TEXT.ask, BRIEF_TEXT.cancelled]);
      await answer();
      expect([name, title()]).toEqual([name, '기한 1곳']);
      s.fake.aiBrief = Object.getPrototypeOf(s.fake).aiBrief;
    }
    expect(s.fake.calls.filter((c) => c.name === 'ai_cancel').map((c) => c.args)).toEqual(Array(3).fill({ target: 'brief' }));
  });

  test('카드를 떠나 있어도 막대가 기다리는 중임을 보이고, 막대와 종이의 Esc는 답을 거두지 않고 제 일을 한다', async () => {
    const s = await open();
    const ways: [string, () => void][] = [
      ['다른 문서', () => (s.go('나.hwp'), flushSync(), expect(busy()).toBe(false), s.go('다.hwp'))],
      ['기한 자리', () => (key(list(), 'Home'), key(list(), 'Enter'))],
    ];
    for (const [name, leave] of ways) {
      const answer = await sentOff(s);
      expect([name, busy()]).toEqual([name, true]);
      leave();
      await s.calm();
      expect([name, card(), busy()]).toEqual([name, null, true]);
      put('?자료');
      key(bar(), 'Escape');
      await s.calm();
      expect([name, bar().value, busy()]).toEqual([name, '', true]);
      s.ta().focus();
      key(s.ta(), 'Escape');
      await s.calm();
      expect([name, busy(), s.notice()]).not.toContain(BRIEF_TEXT.cancelled);
      await answer();
      expect([name, busy()]).toEqual([name, false]);
      await s.command('/공문');
      expect([name, title()]).toEqual([name, '기한 1곳 / 할 일 2가지']);
      s.fake.aiBrief = Object.getPrototypeOf(s.fake).aiBrief;
    }
    expect(s.fake.calls.filter((c) => c.name === 'ai_cancel')).toEqual([]);
  });

  test('다른 문서에 다녀와도 답이 있고 요청은 한 번이다. 문서를 닫으면 지운다', async () => {
    const s = await open();
    const answer = await sentOff(s);
    s.go('나.hwp');
    await s.calm();
    expect(card()).toBeNull();
    await answer();
    expect(s.notice()).toContain('다.hwp');
    expect(s.notice()).toContain(BRIEF_TEXT.arrived);
    s.go('다.hwp');
    await s.calm();
    await s.command('/공문');
    expect([title(), last(), s.sent().length]).toEqual(['기한 1곳 / 할 일 2가지', BRIEF_TEXT.again, 1]);
    // 다른 문서의 카드에는 이 답이 없다.
    s.go('나.hwp');
    await s.calm();
    await s.command('/공문');
    expect([title(), last()]).toEqual(['기한은 찾지 못했습니다', BRIEF_TEXT.ask]);
  });

  test('/ai 끄기는 기다리던 것도 그만둔다', async () => {
    const s = await open();
    const answer = await sentOff(s);
    await s.command('/ai 끄기');
    await answer();
    expect([title(), last(), s.fake.calls.some((c) => c.name === 'ai_cancel' && (c.args as { target?: string }).target === 'brief')]).toEqual(['기한 1곳', BRIEF_TEXT.ask, true]);
    s.fake.aiBrief = Object.getPrototypeOf(s.fake).aiBrief;
    await s.look();
    expect([sendCard(), s.notice(), s.sent().length]).toEqual([null, AI_ERROR_TEXT.AI_OFF, 1]);
  });
});

describe('답을 받은 뒤 문서를 고치면', () => {
  /** `para`째 문단에 적힌 날짜 `text`. 둘째 줄은 그 문단이다. */
  const dueIn = (paras: string[], para: number, text = '12. 5.'): DocDue => {
    const i = paras[para].indexOf(text);
    return { start: at(para, i), end: at(para, i + text.length), text, label: paras[para], span: false, sure: true };
  };
  const quoteIn = (paras: string[], para: number, text = paras[para]) => {
    const i = paras[para].indexOf(text);
    return { start: at(para, i), end: at(para, i + text.length), text };
  };
  const rows = () => [...card()!.querySelectorAll('[role="option"]:not(.ai)')].map((e) => e.textContent!.replace(/\s+/g, ' ').trim());
  type App = Awaited<ReturnType<typeof open>>;
  /** 답을 받고 카드를 닫는다. */
  async function received(s: App) {
    await s.look();
    pass();
    await s.press();
    key(list(), 'Escape');
    await s.calm();
  }
  /** 문단 하나를 지운다(글만이면 빈 문단이 남는다). */
  async function drop(s: App, para: number, whole = true) {
    s.pressBody(para);
    await s.calm();
    key(s.ta(), 'Home');
    key(s.ta(), whole ? 'ArrowDown' : 'End', { shiftKey: true });
    if (whole) key(s.ta(), 'Home', { shiftKey: true });
    await s.calm();
    key(s.ta(), 'Delete');
    await s.calm();
  }

  test('지운 기한의 할 일과 낼 곳은 같은 날짜의 다른 기한에 붙지 않고, 문서가 바뀌기 전의 기한이라고 적힌다', async () => {
    const P = ['1. 실적 자료를 12. 5.까지 제출', '2. 참가비를 12. 5.까지 납부', '끝'];
    const dues = [dueIn(P, 0), dueIn(P, 1)];
    const s = await open({
      paras: P,
      dues,
      asks: [
        { what: '실적 자료 내기', due: dues[0], quote: quoteIn(P, 0), where: quoteIn(P, 0, '실적'), ruled: true, grounded: true },
        { what: '참가비 내기', due: dues[1], quote: quoteIn(P, 1), ruled: true, grounded: true },
      ],
    });
    await received(s);
    await drop(s, 0);
    expect(s.text()).toEqual(P.slice(1));
    s.fake.setDues(s.docId, [dueIn(s.text(), 0)]);
    await s.command('/공문');
    expect(rows()).toEqual([`12. 5. ${P[1]} 할 일 참가비 내기`, `12. 5. ${BRIEF_TEXT.before} ${P[0]} 할 일 실적 자료 내기 낼 곳 실적`]);
    expect(card()!.querySelector('#brief-ai')!.textContent).toContain(BRIEF_TEXT.changed);
  });

  test('기한을 지운 할 일에서 Enter를 치면 시행일자의 같은 날짜로 가지 않고 찾을 수 없다고 알린다', async () => {
    const P = ['1. 실적 자료를 12. 5.까지 제출', '붙임', '시행 총무과-12(2026. 12. 5.)'];
    const due = dueIn(P, 0);
    const s = await open({ paras: P, dues: [due], asks: [{ what: '실적 자료 내기', due, quote: quoteIn(P, 0), ruled: true, grounded: true }] });
    await received(s);
    await drop(s, 0, false);
    expect(s.text()).toEqual(['', P[1], P[2]]);
    s.fake.setDues(s.docId, []);
    await s.command('/공문');
    expect([rows().length, document.querySelectorAll('.canvas .ai-mark').length]).toEqual([1, 0]);
    key(list(), 'Enter');
    await s.calm();
    expect([!!card(), s.notice()]).toEqual([true, BRIEF_TEXT.lost]);
  });
});
