// 양식 채우기(`/채우기`): 문서의 빈칸을 보이고, 붙여 넣은 자료에서 찾은 값과 직접 적은 값을 골라 한 번에 넣는다. 넣기 전에는 문서를 바꾸지 않는다.
// 빈칸과 규칙은 핵심부(`form_read`)가 정한다. AI로 나머지를 찾는 일은 `FormAi`가 하고(보내는 내용 카드의 Enter로만 나간다), 답은 여기서 규칙이
// 채우지 못한 칸에만 들인다.
//
// - 값의 차례: 직접 적은 것 → 규칙이 찾은 것 → AI가 찾은 것. 자료에 적힌 그대로가 아닌 AI의 값은 골라 두지 않는다.
// - AI의 값은 물을 때의 자료에서 나온 것이다. 자료가 그 글을 품고 있을 때만(덧붙이기) 들이고 둔다. 아니면 모두 버린다: 두 사람의 것이 섞이지 않는다.
// - 적던 것은 문서마다 메모리에만 둔다: 카드를 닫았다 다시 열어도 남고, 넣거나 문서를 닫으면 지운다(답을 기다리는 중에 넣었으면 자료는 남는다).
//   문서 글과 자료를 콘솔에 찍지 않는다.
import { BackendError, type AiCancelTarget } from '../backend';
import { CardSend, type CardHost } from '../ai/cardSend.svelte';
import type { AiPreview } from '../ai/aiPreview.svelte';
import type { AiPrepared, CaretAt, DocId, EditCmd, FormBlank, FormFilled, FormSheet, SelRect, TextPos } from '../protocol';
import { FORM_TEXT, formErrorText } from './formText';

export interface FormBackend {
  formRead(docId: DocId, text: string): Promise<FormSheet>;
  aiPrepareFill(docId: DocId, text: string): Promise<AiPrepared>;
  aiFill(docId: DocId, prepId: string): Promise<FormFilled>;
  aiCancel(target?: AiCancelTarget): Promise<void>;
  docCaret(docId: DocId, pos: TextPos): Promise<CaretAt | null>;
}

/** 편집 세션의 몫. */
export interface FormEditor {
  readonly revision: number;
  /** 한 묶음으로 보낸다. 거절당하면 까닭을 알리고 null. */
  applyBatch(cmds: EditCmd[]): Promise<unknown>;
}

export interface FormHost {
  /** `docId`를 주면 그 문서의 일이다: 보고 있지 않으면 이름을 붙인다. */
  say(text: string, ms?: number, docId?: DocId): void;
  settle(docId: DocId): Promise<void>;
  editor(): FormEditor | null;
  reveal(rects: SelRect[]): void;
  /** 카드가 화면에 보이는가. */
  seen(): boolean;
}

/** 값이 어디서 왔는가. */
export type By = 'me' | 'rule' | 'ai' | 'none';
export interface FormRow {
  /** 문서를 다시 읽어도 같은 빈칸을 가리킨다: 이름들과, 그 이름의 몇째인지. */
  key: string;
  blank: FormBlank;
  name: string;
  value: string;
  by: By;
  /** 자료에 적힌 그대로다(직접 적은 것도). */
  sure: boolean;
  /** 넣을 곳으로 골랐다. */
  on: boolean;
  /** 직접 적은 값과 다른, 자료에 적힌 값. 자료를 다음 사람 것으로 바꿔도 직접 적은 값은 남는다. */
  theirs?: string;
}

/** 문서마다 적던 것. */
interface Draft {
  text: string;
  /** 직접 적은 값. */
  mine: Record<string, string>;
  /** AI가 찾은 값. */
  ai: Record<string, { value: string; sure: boolean }>;
  /** AI가 그 값을 찾은 자료. */
  from: string;
  /** 직접 고르거나 뺀 것. 값이 바뀌면 지운다. */
  picked: Record<string, boolean>;
  /** AI의 답에 대한 말. */
  note: string;
  /** AI의 답을 받은 적이 있다. */
  asked: boolean;
  /** 열쇠가 가리키는 빈칸들. */
  of: readonly FormBlank[];
}
const EMPTY: Draft = { text: '', mine: {}, ai: {}, from: '', picked: {}, note: '', asked: false, of: [] };

/** 자료를 적다가 이만큼 멈추면 다시 맞춰 본다. */
export const PAUSE_MS = 250;
/** 카드를 띄운 채 문서를 고치면 이만큼 조용한 뒤에 다시 읽는다. */
const REREAD_MS = 600;
/** 핵심부의 한도(`form::MAX_TEXT`, `form::MAX_BLANKS`). */
export const TEXT_MAX = 20_000;
export const BLANKS_MAX = 300;

/** 빈칸마다의 열쇠. */
export function keysOf(blanks: readonly FormBlank[]): string[] {
  const seen = new Map<string, number>();
  return blanks.map((b) => {
    const name = b.names.join('\u0000');
    const n = seen.get(name) ?? 0;
    seen.set(name, n + 1);
    return `${name}\u0000${n}`;
  });
}

/** 빈칸의 문단이나 칸. */
const spotOf = ({ at }: FormBlank): string => JSON.stringify([at.section, at.para, at.cell]);

/**
 * 문서를 고친 뒤 옛 열쇠가 새 열쇠의 무엇인지. 같은 이름의 빈칸 수가 그대로면 차례가 같은 것이다. 달라졌으면(하나를 종이에서 채웠다 따위)
 * 차례가 밀렸으니 같은 문단이나 칸에 있는 것만 잇고 나머지는 버린다. 문단이 밀려 자리로도 알 수 없으면 모두 버린다: 다른 빈칸에 들어가는 것보다 낫다.
 */
export function keysAfter(was: readonly FormBlank[], now: readonly FormBlank[]): Map<string, string> {
  const byName = (blanks: readonly FormBlank[]) => {
    const keys = keysOf(blanks);
    const all = new Map<string, { key: string; spot: string }[]>();
    blanks.forEach((b, i) => {
      const name = b.names.join('\u0000');
      all.set(name, [...(all.get(name) ?? []), { key: keys[i], spot: spotOf(b) }]);
    });
    return all;
  };
  const [old, fresh] = [byName(was), byName(now)];
  const same = [...old].filter(([name, list]) => fresh.get(name)?.length === list.length);
  const still = same.every(([name, list]) => list.every((b, i) => fresh.get(name)![i].spot === b.spot));
  const out = new Map(same.flatMap(([, list]) => list.map((b): [string, string] => [b.key, b.key])));
  if (!still) return out;
  for (const [name, list] of old) {
    if (fresh.get(name)?.length === list.length) continue;
    for (const b of list) {
      const next = fresh.get(name)?.find((n) => n.spot === b.spot);
      if (next) out.set(b.key, next.key);
    }
  }
  return out;
}

const carried = <T,>(all: Record<string, T>, to: Map<string, string>): Record<string, T> =>
  Object.fromEntries(Object.entries(all).flatMap(([k, v]) => (to.has(k) ? [[to.get(k)!, v]] : [])));

/** 문서에 넣을 수 있는 한 줄로: 줄 바꿈과, 핵심부가 받지 않는 글자(워드에서 붙인 줄 바꿈 U+000B 따위)는 빈칸이 된다. */
const oneLine = (s: string): string => s.replace(/[\u0000-\u0008\u000A-\u001F\u007F-\u009F\u2028\u2029\uFFFC\uFFFE\uFFFF]+/g, ' ');

/** 자료 `text`가 `was`를 그대로 품고 있다: 앞뒤에 덧붙이기만 했다. 끝의 번호나 낱말에 이어 적었으면 고친 것이다. */
export function keeps(text: string, was: string): boolean {
  const old = was.trim();
  if (old === '') return true;
  for (let i = text.indexOf(old); i >= 0; i = text.indexOf(old, i + 1)) {
    if (!/[\p{L}\p{N}]$|\p{N}[-.,:/~]$/u.test(text.slice(0, i)) && !/^[\p{L}\p{N}]|^[-.,:/~]\p{N}/u.test(text.slice(i + old.length))) return true;
  }
  return false;
}

const without = <T,>(all: Record<string, T>, key: string): Record<string, T> => {
  const { [key]: _, ...rest } = all;
  return rest;
};

export class FormSession {
  /** 읽은 빈칸들. 없으면 카드가 없다. */
  shown = $state.raw<FormSheet | null>(null);
  docId = $state<DocId | null>(null);
  at = $state(0);
  /** 지금 빈칸의 자리(종이에 칠한다). */
  rects = $state.raw<SelRect[]>([]);
  /** 자료를 읽지 못한 까닭. */
  trouble = $state('');
  busy = $state(false);
  private drafts = $state.raw<Readonly<Record<DocId, Draft>>>({});

  private readonly now = $derived<Draft>((this.docId !== null && this.drafts[this.docId]) || EMPTY);
  readonly text = $derived(this.now.text);
  readonly note = $derived(this.now.note);
  readonly asked = $derived(this.now.asked);
  readonly rows = $derived.by<FormRow[]>(() => {
    const { shown, now: draft } = this;
    if (!shown) return [];
    const keys = keysOf(shown.blanks);
    const ruled = new Map(shown.fills.map((f) => [f.blank, f.value]));
    return shown.blanks.map((blank, i): FormRow => {
      const key = keys[i];
      const [mine, rule, ai] = [draft.mine[key], ruled.get(i), draft.ai[key]];
      const by: By = mine !== undefined ? 'me' : rule !== undefined ? 'rule' : ai ? 'ai' : 'none';
      const value = mine ?? rule ?? ai?.value ?? '';
      const sure = by !== 'ai' || ai.sure;
      const theirs = by === 'me' && rule?.trim() !== value.trim() ? rule : undefined;
      return { key, blank, name: blank.names.join(' / '), value, by, sure, on: value.trim() !== '' && (draft.picked[key] ?? sure), theirs };
    });
  });
  readonly chosen = $derived(this.rows.filter((r) => r.on));
  /** AI에 물을 것이 있다: 자료를 적었고, 값이 없는 빈칸이 남았다. */
  readonly open = $derived(this.text.trim() !== '' && this.rows.some((r) => r.value.trim() === ''));

  private gen = 0;
  private looked = 0;
  private reads = 0;
  private timer: ReturnType<typeof setTimeout> | null = null;

  constructor(
    private backend: FormBackend,
    private host: FormHost,
    private ai: Pick<FormAi, 'waiting' | 'showing' | 'prepare' | 'cancel' | 'forget'>,
  ) {}

  /** 이 문서의 답을 기다린다. */
  get waiting(): boolean {
    return this.docId !== null && this.ai.waiting === this.docId;
  }

  /** 보내는 내용 카드가 떠 있는 동안에는 물러난다. */
  get aside(): boolean {
    return this.ai.showing;
  }

  private write(docId: DocId, d: Partial<Draft>): void {
    this.drafts = { ...this.drafts, [docId]: { ...(this.drafts[docId] ?? EMPTY), ...d } };
  }

  /** `/채우기`. 채울 곳이 있으면 카드를 띄우고 true. `text`를 주면 자료로 적는다. */
  async show(docId: DocId, text = ''): Promise<boolean> {
    this.close();
    this.docId = docId;
    if (text.trim() !== '') this.source(docId, text);
    const my = this.gen;
    await this.host.settle(docId).catch(() => {});
    if (my !== this.gen) return false;
    let sheet: FormSheet | null = null;
    try {
      sheet = await this.backend.formRead(docId, this.text);
    } catch (e) {
      if (my !== this.gen) return false;
      this.host.say(e instanceof BackendError ? formErrorText(e.code, e.message) : FORM_TEXT.failed, 5000);
    }
    if (my !== this.gen) return false;
    if (!sheet || sheet.blanks.length === 0) {
      if (sheet) this.host.say(sheet.locked > 0 ? FORM_TEXT.noneLocked : FORM_TEXT.none, 5000);
      this.docId = null;
      return false;
    }
    this.took(docId, sheet);
    return true;
  }

  /** 새로 읽은 빈칸들을 보인다. 적던 것은 그 빈칸을 따라간다. */
  private took(docId: DocId, sheet: FormSheet): Map<string, string> {
    const d = this.drafts[docId] ?? EMPTY;
    const to = keysAfter(d.of, sheet.blanks);
    this.write(docId, { of: sheet.blanks, mine: carried(d.mine, to), ai: carried(d.ai, to), picked: carried(d.picked, to) });
    this.shown = sheet;
    return to;
  }

  close(): void {
    this.gen++;
    this.looked++;
    this.stop();
    this.shown = null;
    this.docId = null;
    this.at = 0;
    this.rects = [];
    this.trouble = '';
    this.busy = false;
  }

  private stop(): void {
    if (this.timer !== null) clearTimeout(this.timer);
    this.timer = null;
  }

  /** 문서를 닫았거나 다시 열었다. */
  forget(docId: DocId): void {
    this.ai.forget(docId);
    if (this.docId === docId) this.close();
    if (docId in this.drafts) this.drafts = without(this.drafts, docId);
  }

  /** 자료를 고쳤다. 잠깐 멈추면 다시 맞춰 본다. */
  type(text: string): void {
    if (this.docId === null || text === this.text) return;
    this.source(this.docId, text);
    this.later(PAUSE_MS);
  }

  /** 자료를 적는다. AI가 값을 찾은 자료가 아니게 되면 그 값들을 거둔다. */
  private source(docId: DocId, text: string): void {
    const { ai, from, picked } = this.drafts[docId] ?? EMPTY;
    if (from === '' || keeps(text, from)) return this.write(docId, { text });
    const kept = Object.fromEntries(Object.entries(picked).filter(([k]) => !(k in ai)));
    this.write(docId, { text, ai: {}, from: '', picked: kept, note: '', asked: false });
  }

  /** 문서가 바뀌었다: 조용해지면 빈칸을 다시 찾는다. */
  docChanged(docId: DocId, revision: number): void {
    if (!this.shown || docId !== this.docId || revision === this.shown.revision || this.busy) return;
    this.rects = [];
    this.looked++;
    this.later(REREAD_MS);
  }

  private later(ms: number): void {
    this.stop();
    this.timer = setTimeout(() => {
      this.timer = null;
      void this.read();
    }, ms);
  }

  /** 빈칸을 다시 읽고 자료와 다시 맞춘다. 못 읽었거나 더 새 읽기가 있으면 null. */
  private async read(): Promise<FormSheet | null> {
    const { docId, text } = this;
    if (docId === null) return null;
    this.stop();
    const [my, turn] = [this.gen, ++this.reads];
    try {
      const sheet = await this.backend.formRead(docId, text);
      if (my !== this.gen || turn !== this.reads) return null;
      const was = this.rows[this.at]?.key ?? '';
      const now = this.took(docId, sheet).get(was);
      this.trouble = '';
      const near = this.rows.findIndex((r) => r.key === now);
      this.at = near >= 0 ? near : Math.min(this.at, Math.max(0, sheet.blanks.length - 1));
      return sheet;
    } catch (e) {
      if (my === this.gen && turn === this.reads) this.trouble = e instanceof BackendError ? formErrorText(e.code, e.message) : FORM_TEXT.failed;
      return null;
    }
  }

  /** 빈칸에 직접 적는다. 비우면 비운 것이다(규칙이나 AI의 값으로 돌아가지 않는다). */
  fill(key: string, value: string): void {
    if (this.docId === null) return;
    this.write(this.docId, { mine: { ...this.now.mine, [key]: oneLine(value) }, picked: without(this.now.picked, key) });
  }

  /** 넣을 곳으로 고르거나 뺀다. */
  pick(key: string, on: boolean): void {
    if (this.docId !== null) this.write(this.docId, { picked: { ...this.now.picked, [key]: on } });
  }

  /** `i`번 빈칸을 보고 있다: 종이에서 그 자리를 보인다. */
  look(i: number): void {
    this.at = i;
    void this.reveal();
  }

  private async reveal(): Promise<void> {
    const [my, docId, row] = [++this.looked, this.docId, this.rows[this.at]];
    if (docId === null || !row) return;
    const c = await this.backend.docCaret(docId, row.blank.at).catch(() => null);
    if (my !== this.looked) return;
    this.rects = c ? [{ page: c.page, x: c.x, y: c.y, width: 3, height: c.height }] : [];
    if (c) this.host.reveal(this.rects);
  }

  /** 고른 값을 한 묶음으로 넣는다. 넣었으면 카드를 닫고 true. 기다리는 사이 문서가 바뀌어 빈칸이 달라졌으면 넣지 않고 새 목록을 보인다. */
  async put(): Promise<boolean> {
    const { docId } = this;
    if (docId === null || this.busy || this.chosen.length === 0) return false;
    const my = this.gen;
    this.busy = true;
    try {
      // 막 고친 자료를 아직 맞춰 보지 않았으면 화면에 보인 값이 옛것이다.
      const fresh = this.timer === null;
      const want = this.chosen.map((r) => [r.key, r.value]);
      await this.host.settle(docId).catch(() => {});
      const ed = this.host.editor();
      if (my !== this.gen || !ed || !this.shown) return false;
      if (!fresh || ed.revision !== this.shown.revision) {
        const sheet = await this.read();
        if (my !== this.gen || !sheet) return false;
        const now = this.chosen.map((r) => [r.key, r.value]);
        if (JSON.stringify(now) !== JSON.stringify(want)) {
          this.host.say(FORM_TEXT.stale, 6000);
          return false;
        }
      }
      // 뒤에서부터 넣어 앞 자리가 밀리지 않게 한다.
      const list = this.chosen;
      const cmds = [...list].reverse().map((r): EditCmd => ({ kind: 'InsertText', at: r.blank.at, text: (r.blank.pad ? ' ' : '') + r.value.trim() }));
      // 거절은 편집 세션이 까닭을 알린다.
      const done = (await ed.applyBatch(cmds)) !== null;
      if (!done || my !== this.gen) return false;
      // 답을 기다리는 중이면 자료는 둔다: 답이 갈 곳이고, 다시 열면 나머지를 이어서 채운다.
      if (this.waiting) this.write(docId, { mine: {}, picked: {} });
      else this.drafts = without(this.drafts, docId);
      this.close();
      this.host.say(FORM_TEXT.done(list.length), 6000);
      return true;
    } finally {
      if (my === this.gen) this.busy = false;
    }
  }

  /** 남은 빈칸의 이름과 자료를 보내는 내용 카드로 보인다. 아직 보내지 않는다. */
  ask(): Promise<boolean> {
    return this.docId === null ? Promise.resolve(false) : this.ai.prepare(this.docId);
  }

  /** 그 문서의 답을 기다리는 중이면 그만두고 true. */
  giveUp(docId: DocId | null): boolean {
    return this.ai.cancel(docId);
  }

  /** 그 문서에 적은 자료. */
  textOf(docId: DocId): string {
    return this.drafts[docId]?.text ?? '';
  }

  /** AI의 답이 왔다. `sheet`와 `from`은 물을 때의 빈칸들과 자료다. */
  answered(docId: DocId, answer: FormFilled, sheet: FormSheet, from: string): void {
    const unseen = !this.shown || this.docId !== docId || !this.host.seen();
    if (!keeps(this.textOf(docId), from)) {
      this.write(docId, { asked: true, note: FORM_TEXT.changed });
      if (unseen) this.host.say(FORM_TEXT.changed, 8000, docId);
      return;
    }
    const keys = keysOf(sheet.blanks);
    const found: Draft['ai'] = {};
    for (const f of answer.fills) if (keys[f.blank] !== undefined) found[keys[f.blank]] = { value: f.value, sure: f.sure };
    const d = this.drafts[docId] ?? EMPTY;
    // 답을 기다리는 사이 빈칸을 다시 읽었을 수 있다.
    const ai = d.of.length > 0 ? carried(found, keysAfter(sheet.blanks, d.of)) : found;
    const picked = Object.fromEntries(Object.entries(d.picked).filter(([k]) => !(k in ai)));
    const unsure = answer.fills.filter((f) => !f.sure).length;
    this.write(docId, { ai, from, picked, asked: true, note: [FORM_TEXT.found(answer.fills.length, unsure, answer.dropped), answer.note].filter(Boolean).join(' ') });
    if (unseen) this.host.say(FORM_TEXT.arrived, 8000, docId);
  }
}

/** AI로 나머지 찾기. 짤 때의 빈칸들과 자료를 함께 들고 있다가 답과 같이 건넨다. */
export class FormAi extends CardSend<FormFilled> {
  constructor(
    backend: FormBackend,
    view: Pick<AiPreview, 'card' | 'open' | 'close' | 'sent'>,
    host: Omit<CardHost<FormFilled>, 'answered'> & { textOf(docId: DocId): string; answered(docId: DocId, answer: FormFilled, sheet: FormSheet, from: string): void },
  ) {
    const asked = new Map<DocId, { sheet: FormSheet; from: string }>();
    super(
      {
        kind: 'fill',
        make: async (docId) => {
          const text = host.textOf(docId);
          const sheet = await backend.formRead(docId, text);
          asked.set(docId, { sheet, from: text });
          return backend.aiPrepareFill(docId, text);
        },
        send: (docId, prepId) => backend.aiFill(docId, prepId),
        cancel: (target) => backend.aiCancel(target),
        text: FORM_TEXT,
        error: formErrorText,
      },
      view,
      {
        ...host,
        answered: (docId, answer) => {
          const was = asked.get(docId);
          asked.delete(docId);
          // 짠 사이에 문서가 바뀌었으면 번호가 어긋난다.
          if (was?.sheet.revision === answer.revision) host.answered(docId, answer, was.sheet, was.from);
          else host.say(FORM_TEXT.notDone, 7000, docId);
        },
      },
    );
  }
}
