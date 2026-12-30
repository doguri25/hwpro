// 양식 채우기(`/채우기`)를 앱 전체를 띄워 본다. 지키는 것 둘: 고른 값만 한 번에 들고, 카드에 보여 주지 않은 글은 나가지 않는다.
import { beforeEach, describe, expect, test, vi } from 'vitest';
import { flushSync } from 'svelte';
import type { FormBlank, TextPos } from '../protocol';
import { key, tabApps, type } from '../view/tabFixture';
import { aiClock } from '../ai/aiClock';
import { FORM_TEXT } from './formText';
import { keeps, keysAfter, keysOf, PAUSE_MS } from './formSession.svelte';

vi.setConfig({ testTimeout: 60_000 });
vi.mock('../backend', async (original) => (await import('../view/tabFixture')).fakeModule(original));

const { setup } = tabApps();
const pass = aiClock();
const bar = () => document.querySelector<HTMLInputElement>('input[aria-label="입력 막대"]')!;
const get = <T extends HTMLElement>(id: string) => document.querySelector<T>(`[data-testid="${id}"]`);
const all = (id: string) => [...document.querySelectorAll<HTMLElement>(`[data-testid="${id}"]`)].map((e) => e.textContent!.trim());
const card = () => get('form-card');
const source = () => get<HTMLTextAreaElement>('form-source')!;
const rows = () => [...document.querySelectorAll<HTMLElement>('[data-testid="form-row"]')];
const field = (i: number) => rows()[i].querySelector('textarea')!;
const box = (i: number) => rows()[i].querySelector<HTMLInputElement>('input')!;
/** 빈칸마다의 값과, 넣을 곳으로 골랐는가. */
const values = () => rows().map((_, i) => (field(i).value ? `${box(i).checked ? '' : '(뺌) '}${field(i).value}` : ''));

function put(el: HTMLInputElement | HTMLTextAreaElement, text: string): void {
  el.focus();
  el.value = text;
  el.dispatchEvent(new Event('input', { bubbles: true }));
  flushSync();
}

const PARAS = ['연수 신청서', '성명:', '연락처:', '신청 사유:', '확인자 성명:', '끝'];
const blank = (para: number, name: string): FormBlank => ({ at: { section: 0, para, offset: PARAS[para].length, cell: [] } as TextPos, kind: 'tail', names: [name], pad: true });
const BLANKS = [blank(1, '성명'), blank(2, '연락처'), blank(3, '신청 사유'), blank(4, '확인자 성명')];

beforeEach(() => localStorage.clear());

async function open({ blanks = BLANKS, viewOnly = false } = {}) {
  const s = await setup({ edit: 2, ask: 1 });
  const { docId } = s.fake.addEditable('신청서.hwp', PARAS);
  if (viewOnly) (s.fake as unknown as { model(id: string): { viewOnly?: string } }).model(docId).viewOnly = 'NOT_PRESERVABLE';
  s.fake.setForm(docId, blanks);
  s.fake.emitDocsAdded([await s.fake.docStatus(docId)]);
  await s.calm();
  const command = async (text: string) => {
    put(bar(), text);
    key(bar(), 'Enter');
    await s.calm();
  };
  /** 자료를 적고 맞춰 볼 때까지 기다린다. */
  const paste = async (text: string) => {
    put(source(), text);
    await new Promise((r) => setTimeout(r, PAUSE_MS + 20));
    await s.calm();
  };
  const drawn = async () => {
    await new Promise((r) => requestAnimationFrame(() => setTimeout(r)));
    await s.calm();
    pass();
  };
  const click = async (id: string) => {
    get<HTMLButtonElement>(id)!.click();
    await s.calm();
  };
  return { ...s, docId, command, paste, drawn, click, text: () => s.fake.textOf(docId), ai: () => s.fake.calls.filter((c) => c.name.startsWith('ai_')).map((c) => c.name) };
}

describe('자료로 채우기', () => {
  test('/채우기 → 붙여 넣기 → 넣기. 이름이 맞는 곳만 들고, 한 번에 되돌린다', async () => {
    const s = await open();
    await s.command('/채우기');
    expect([!!card(), document.activeElement === source(), bar().value]).toEqual([true, true, '']);
    expect(rows().map((_, i) => field(i).getAttribute('aria-label'))).toEqual(['성명', '연락처', '신청 사유', '확인자 성명']);
    expect(get<HTMLButtonElement>('form-put')!.disabled).toBe(true);
    await s.paste('성명: 홍길동\n연락처: 010-1234-5678\n취미: 독서');
    expect(values()).toEqual(['홍길동', '010-1234-5678', '', '']);
    expect([all('form-count'), all('form-spare')]).toEqual([[FORM_TEXT.count(2, 4)], [FORM_TEXT.spare(['취미'])]]);
    // 여기까지는 문서도 그대로고 아무것도 나가지 않았다.
    expect([s.text(), s.ai()]).toEqual([PARAS, []]);
    await s.click('form-put');
    expect(s.text()).toEqual(['연수 신청서', '성명: 홍길동', '연락처: 010-1234-5678', '신청 사유:', '확인자 성명:', '끝']);
    expect([card(), document.activeElement?.closest('.bar') ?? null]).toEqual([null, null]);
    key(document.activeElement as HTMLElement, 'z', { ctrlKey: true, code: 'KeyZ' });
    await s.calm();
    expect(s.text()).toEqual(PARAS);
  });

  test('빈칸에 직접 적고, 뺄 곳은 뺀다. Enter는 다음 빈칸, Ctrl+Enter는 넣기', async () => {
    const s = await open();
    await s.command('/양식 성명: 홍길동');
    expect([source().value, values()]).toEqual(['성명: 홍길동', ['홍길동', '', '', '']]);
    put(field(2), '새로 배우고\n싶어서');
    key(field(2), 'Enter');
    expect(document.activeElement).toBe(field(3));
    put(field(3), '김가온');
    box(0).click();
    flushSync();
    expect(values()).toEqual(['(뺌) 홍길동', '', '새로 배우고 싶어서', '김가온']);
    key(field(3), 'Enter');
    expect(document.activeElement).toBe(get('form-put'));
    key(field(3), 'Enter', { ctrlKey: true });
    await s.calm();
    expect(s.text()).toEqual(['연수 신청서', '성명:', '연락처:', '신청 사유: 새로 배우고 싶어서', '확인자 성명: 김가온', '끝']);
  });

  test('자료를 다음 사람 것으로 바꿔도 직접 적은 값은 남고, 자료의 값과 다르면 그 줄에 자료의 값을 보인다', async () => {
    const s = await open();
    const theirs = () => rows().map((r) => r.querySelector('[data-testid="form-theirs"]')?.textContent ?? '');
    await s.command('/채우기');
    await s.paste('성명: 김하나');
    put(field(2), '연구');
    expect(theirs()).toEqual(['', '', '', '']);
    await s.paste('성명: 이두리\n신청 사유: 새로 배우고 싶어서');
    expect([values(), theirs()]).toEqual([['이두리', '', '연구', ''], ['', '', FORM_TEXT.theirs('새로 배우고 싶어서'), '']]);
    // 비운 것도 직접 한 것이다. 같게 적으면 말할 것이 없다.
    put(field(2), '');
    expect(theirs()[2]).toBe('자료에는 새로 배우고 싶어서');
    put(field(2), '새로 배우고 싶어서 ');
    expect(theirs()[2]).toBe('');
    expect(FORM_TEXT.theirs('가'.repeat(40))).toBe(`자료에는 ${'가'.repeat(24)}…`);
  });

  test('닫아도 적던 것이 남고, 넣은 뒤에는 비운다', async () => {
    const s = await open();
    await s.command('/채우기');
    await s.paste('성명: 홍길동');
    put(field(1), '없음');
    key(field(1), 'Escape');
    await s.calm();
    expect([card(), s.text()]).toEqual([null, PARAS]);
    await s.command('/채우기');
    expect([source().value, values()]).toEqual(['성명: 홍길동', ['홍길동', '없음', '', '']]);
    await s.click('form-put');
    await s.command('/채우기');
    expect([source().value, values()]).toEqual(['', ['', '', '', '']]);
  });

  test('카드를 띄운 채 문서를 고쳐 빈칸의 자리가 밀리면 새 자리에 넣는다', async () => {
    const s = await open();
    await s.command('/채우기 성명: 홍길동');
    s.pressBody(1);
    await s.calm();
    type(s.ta(), '새 ');
    s.fake.setForm(s.docId, [{ ...BLANKS[0], at: { ...BLANKS[0].at, offset: 5 } }, ...BLANKS.slice(1)]);
    // 밀린 글이 닿기를 기다려 다시 읽고 넣는다. 같은 빈칸이면 묻지 않는다.
    await s.click('form-put');
    expect(s.text()[1]).toBe('새 성명: 홍길동');
    // 그사이 값이 달라졌으면 넣지 않고 다시 보인다.
    await s.command('/채우기 연락처: 없음');
    type(s.ta(), '가');
    s.fake.setForm(s.docId, BLANKS.slice(2));
    await s.click('form-put');
    expect([s.text()[2], !!card(), document.body.textContent!.includes(FORM_TEXT.stale)]).toEqual(['연락처:', true, true]);
  });

  test('같은 이름의 빈칸 하나를 종이에서 채워도 카드에 적은 값이 다른 빈칸으로 가지 않는다', async () => {
    const two = [blank(1, '성명'), blank(2, '연락처'), { ...blank(4, '성명') }];
    const s = await open({ blanks: two });
    await s.command('/채우기');
    put(field(0), '홍길동');
    put(field(2), '가온');
    s.pressBody(1);
    await s.calm();
    key(s.ta(), 'End');
    type(s.ta(), '나린');
    s.fake.setForm(s.docId, two.slice(1));
    await s.click('form-put');
    // 첫 빈칸에 적은 것은 버리고, 둘째 것은 제 빈칸을 따라간다. 목록이 달라졌으니 바로 넣지 않고 보인다.
    expect([values(), document.body.textContent!.includes(FORM_TEXT.stale)]).toEqual([['', '가온'], true]);
    expect([s.text()[2], s.text()[4]]).toEqual(['연락처:', '확인자 성명:']);
    await s.click('form-put');
    expect([s.text()[2], s.text()[4]]).toEqual(['연락처:', '확인자 성명: 가온']);
  });

  test('열쇠 잇기: 수가 그대로면 차례로, 달라졌으면 같은 자리만, 자리까지 밀렸으면 버린다', () => {
    const [a, b, c] = [blank(1, '성명'), blank(4, '성명'), blank(2, '연락처')];
    const move = (x: FormBlank, by: number): FormBlank => ({ ...x, at: { ...x.at, para: x.at.para + by } });
    const [first, second, third] = keysOf([a, b, c]);
    expect([...keysAfter([a, b, c], [move(a, 1), move(b, 1), move(c, 1)])]).toEqual([[first, first], [second, second], [third, third]]);
    expect([...keysAfter([a, b, c], [b, c])]).toEqual([[third, third], [second, first]]);
    expect([...keysAfter([a, b, c], [move(b, 1), move(c, 1)])]).toEqual([[third, third]]);
    expect([...keysAfter([a], [])]).toEqual([]);
  });

  test('붙여 넣은 줄 바꿈과 넣을 수 없는 글자는 빈칸이 된다', async () => {
    const s = await open();
    await s.command('/채우기');
    put(field(1), '서울\u000B강남\u2028역');
    expect(values()[1]).toBe('서울 강남 역');
  });

  test('채울 곳이 없거나 고칠 수 없으면 카드를 띄우지 않고 까닭을 말한다', async () => {
    let s = await open({ blanks: [] });
    await s.command('/채우기');
    expect([card(), document.body.textContent!.includes(FORM_TEXT.none)]).toEqual([null, true]);
    s = await open({ viewOnly: true });
    await s.command('/채우기');
    expect(card()).toBeNull();
  });

  test('같은 이름의 빈칸은 몇째인지로 가린다', () => {
    const keys = keysOf([blank(1, '성명'), blank(2, '연락처'), blank(3, '성명')]);
    expect(new Set(keys).size).toBe(3);
    expect(keysOf([blank(3, '성명'), blank(1, '성명')])).toEqual([keys[0], keys[2]]);
  });
});

describe('AI로 나머지 찾기', () => {
  const MATERIAL = '성명: 홍길동\n연락은 010-1234-5678이고 새로 배우고 싶어 신청합니다. 확인은 가온이 합니다.';
  const SENT = ['연락처', '신청 사유', '확인자 성명'];

  async function asked(
    answer: Record<string, { value: string; sure: boolean }> = { 연락처: { value: '010-1234-5678', sure: true }, '신청 사유': { value: '새로 배우고 싶어서', sure: false } },
    material = MATERIAL,
  ) {
    const s = await open();
    s.fake.fillAnswer = answer;
    s.fake.fillNote = '확인자의 성을 알 수 없습니다.';
    await s.command('/채우기');
    expect(get<HTMLButtonElement>('form-ask')!.disabled).toBe(true);
    await s.paste(material);
    await s.click('form-ask');
    await s.drawn();
    return s;
  }

  test('남은 빈칸의 이름과 자료만 카드에 보이고, 카드의 Enter로만 나간다. 자료와 다른 값은 골라 두지 않는다', async () => {
    const s = await asked();
    expect([card(), document.activeElement === bar(), s.ai()]).toEqual([null, true, ['ai_prepare']]);
    expect([all('send-part'), all('send-request')]).toEqual([SENT, [MATERIAL.replace('010-1234-5678', '〔전화1〕')]]);
    expect(get('send-card')!.textContent).toContain(FORM_TEXT.sendWhy);
    expect(s.fake.fillSent).toEqual([]);
    key(bar(), 'Enter');
    await s.calm();
    expect(s.fake.fillSent.map((r) => r.parts.map((p) => p.text))).toEqual([SENT]);
    expect([!!card(), get('send-card')]).toEqual([true, null]);
    expect(values()).toEqual(['홍길동', '010-1234-5678', '(뺌) 새로 배우고 싶어서', '']);
    expect(all('form-note')).toEqual([`${FORM_TEXT.found(2, 1, 0)} 확인자의 성을 알 수 없습니다.`]);
    // 답이 왔다고 문서가 바뀌지는 않는다.
    expect(s.text()).toEqual(PARAS);
    box(2).click();
    flushSync();
    await s.click('form-put');
    expect(s.text()).toEqual(['연수 신청서', '성명: 홍길동', '연락처: 010-1234-5678', '신청 사유: 새로 배우고 싶어서', '확인자 성명:', '끝']);
  });

  test.each([
    [{ 연락처: { value: '010-1234-5678', sure: false } }, 2, 'AI가 1곳의 값을 찾았습니다. 자료와 글자가 다르거나 낱말의 일부만 옮긴 1곳은 골라 두지 않았습니다. 맞으면 골라 주세요. 자료와 맞지 않는 값 2개는 뺐습니다.'],
    [{}, 1, 'AI가 찾은 값 1개는 자료와 맞지 않아 뺐습니다.'],
    [{}, 0, 'AI가 자료에서 더 찾은 값이 없습니다.'],
  ])('버린 값이 있으면 그 수를 말한다: %j %d', async (answer, dropped, said) => {
    const s = await asked(answer);
    const real = s.fake.aiFill.bind(s.fake);
    s.fake.aiFill = async (...a) => ({ ...(await real(...a)), dropped });
    key(bar(), 'Enter');
    await s.calm();
    expect(all('form-note')).toEqual([`${said} 확인자의 성을 알 수 없습니다.`]);
  });

  test('자료를 바꾸면 AI가 앞의 자료에서 찾은 값은 거둔다. 덧붙이기만 했으면 그대로 둔다', async () => {
    const s = await asked();
    key(bar(), 'Enter');
    await s.calm();
    await s.paste(`${MATERIAL}\n고맙습니다.`);
    expect(values()).toEqual(['홍길동', '010-1234-5678', '(뺌) 새로 배우고 싶어서', '']);
    await s.paste('성명: 김나린\n연락은 010-9999-8888');
    expect([values(), all('form-note')]).toEqual([['김나린', '', '', ''], []]);
  });

  test.each(['자료 칸에서', '막대에서'])('앞 사람의 짧은 값이 다음 사람의 자료에 우연히 들어 있어도 거둔다: %s 바꿈', async (where) => {
    const s = await asked({ '신청 사유': { value: '3', sure: true } });
    key(bar(), 'Enter');
    await s.calm();
    expect(values()).toEqual(['홍길동', '', '3', '']);
    if (where === '막대에서') await s.command('/채우기 성명: 김나린');
    else await s.paste('성명: 김나린\n5학년 3반이고 연락은 010-3456-7890');
    expect([values(), all('form-note'), all('form-ask')]).toEqual([['김나린', '', '', ''], [], [FORM_TEXT.ask]]);
  });

  /** AI의 답을 붙들어 둔다. 돌려주는 것을 부르면 화면에 온다. */
  function late(s: Awaited<ReturnType<typeof asked>>) {
    let go!: () => void;
    const gate = new Promise<void>((r) => (go = r));
    const real = s.fake.aiFill.bind(s.fake);
    s.fake.aiFill = async (...a) => real(...a).then((r) => gate.then(() => r));
    return async () => {
      go();
      await s.calm();
    };
  }

  // 다른 사람의 자료로 바꿨거나, 같은 사람의 번호에서 오타를 고쳤거나, 끝의 번호에 빠진 숫자를 이어 적었다.
  test.each([
    ['다른 사람', MATERIAL, '성명: 김나린\n연락처는 아직 모릅니다.', '김나린'],
    ['오타를 고침', MATERIAL, MATERIAL.replace('1234-5678', '1234-9999'), '홍길동'],
    ['끝에 이어 적음', '성명: 홍길동\n연락은 010-1234-567', '성명: 홍길동\n연락은 010-1234-5678', '홍길동'],
  ])('답을 기다리는 사이 자료가 바뀌면 앞 자료에서 찾은 값을 들이지 않고 그렇게 말한다. 곧바로 다시 찾을 수 있다: %s', async (_, first, next, name) => {
    const s = await asked(undefined, first);
    const come = late(s);
    key(bar(), 'Enter');
    await s.calm();
    await s.paste(next);
    await come();
    expect([source().value, values()]).toEqual([next, [name, '', '', '']]);
    expect([all('form-note'), all('form-ask'), get<HTMLButtonElement>('form-ask')!.disabled]).toEqual([[FORM_TEXT.changed], [FORM_TEXT.again], false]);
    await s.click('form-put');
    expect(s.text()).toEqual(['연수 신청서', `성명: ${name}`, '연락처:', '신청 사유:', '확인자 성명:', '끝']);
  });

  test('답을 기다리는 사이 자료를 덧붙이기만 했으면 그대로 들인다', async () => {
    const s = await asked();
    const come = late(s);
    key(bar(), 'Enter');
    await s.calm();
    await s.paste(`급합니다.\n${MATERIAL} 고맙습니다.`);
    await come();
    expect(values()).toEqual(['홍길동', '010-1234-5678', '(뺌) 새로 배우고 싶어서', '']);
  });

  test('자료를 바꾸고 다른 문서를 보는 동안 온 답은 버리고, 어느 문서인지 알림으로 말한다', async () => {
    const s = await asked();
    const come = late(s);
    key(bar(), 'Enter');
    await s.calm();
    await s.paste('성명: 김나린');
    await s.go('나.hwp');
    await come();
    expect(s.notice()).toBe(`신청서.hwp: ${FORM_TEXT.changed}`);
  });

  test('답을 기다리는 사이 맞은 것을 먼저 넣어도, 다시 열면 자료와 AI가 찾은 나머지가 있다', async () => {
    const s = await asked({ 연락처: { value: '010-1234-5678', sure: true }, '신청 사유': { value: '배우려고', sure: true } });
    const come = late(s);
    key(bar(), 'Enter');
    await s.calm();
    expect(values()).toEqual(['홍길동', '', '', '']);
    put(field(3), '김가온');
    await s.click('form-put');
    expect([card(), s.text()[1], s.text()[4]]).toEqual([null, '성명: 홍길동', '확인자 성명: 김가온']);
    s.fake.setForm(s.docId, BLANKS.slice(1, 3));
    await come();
    expect(s.notice()).toBe(FORM_TEXT.arrived);
    await s.command('/채우기');
    expect([source().value, values(), all('form-note')]).toEqual([MATERIAL, ['010-1234-5678', '배우려고'], [`${FORM_TEXT.found(2, 0, 0)} 확인자의 성을 알 수 없습니다.`]]);
    await s.click('form-put');
    expect(s.text().slice(1, 5)).toEqual(['성명: 홍길동', '연락처: 010-1234-5678', '신청 사유: 배우려고', '확인자 성명: 김가온']);
    // 기다리는 것이 없을 때 넣었으면 다음 사람을 위해 비운다.
    s.fake.setForm(s.docId, BLANKS.slice(0, 1));
    await s.command('/채우기');
    expect([source().value, values(), all('form-note')]).toEqual(['', [''], []]);
  });

  test('자료에 덧붙인 것과 고친 것을 가른다', () => {
    const was = '성명: 홍길동\n연락처 010-1111-222 ';
    for (const now of [was, was.trim(), `${was}\n끝`, `앞\n${was}`, '성명: 홍길동\n연락처 010-1111-222.', '성명: 홍길동\n연락처 010-1111-222, 교사']) expect([now, keeps(now, was)]).toEqual([now, true]);
    expect([keeps('성명', ''), keeps('', ' ')]).toEqual([true, true]);
    for (const now of ['', '성명: 홍길동', '성명: 홍길동\n연락처 010-1111-2222', '성명: 홍길동\n연락처 010-1111-222-3', '성명: 홍길동\n연락처 010-1111-222.5', '새성명: 홍길동\n연락처 010-1111-222']) expect([now, keeps(now, was)]).toEqual([now, false]);
  });

  test('카드에서 돌아가면 나가지 않고 적던 것이 그대로다', async () => {
    const s = await asked();
    key(bar(), 'Escape');
    await s.calm();
    expect([!!card(), source().value, s.fake.fillSent, s.ai()]).toEqual([true, MATERIAL, [], ['ai_prepare']]);
  });

  test('못 찾았으면 까닭을 말하고 문서와 적던 것은 그대로다', async () => {
    const s = await asked();
    s.fake.aiRejects = ['AI_OFFLINE'];
    key(bar(), 'Enter');
    await s.calm();
    expect(document.body.textContent).toContain('AI에 연결하지 못했습니다.');
    expect([values(), s.text()]).toEqual([['홍길동', '', '', ''], PARAS]);
  });
});

