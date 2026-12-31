// 탭마다 하나씩 두는 그림과 글상자 고르기 상태: 보이는 쪽의 목록, 골라진 것, 끌기.
// 화면 부품·앱에 기대지 않는다(백엔드·문서만 받고, 고침은 부르는 쪽이 넘겨 주는 편집 세션으로 보낸다).
import { shiftRef } from '../edit/follow';
import { BackendError } from '../backend';
import type { Rect } from '../chrome/contextTool';
import type { EditorSession } from '../edit/editor.svelte';
import { PICTURES_PAGES_MAX } from '../protocol';
import type { Backend, CaptionSet, ControlShift, DocId, EditCmd, EditResult, PagePictures, PicCrop, PicFlip, PicItem, PicRef, Placement } from '../protocol';
import type { BoxChange } from './boxLook';
import { move, resize, toCommand, type Handle, type Room } from './handles';
import { cropCommand, cropTo, flipSeen, noCrop, wholeRect } from './shape';

/** 실패는 던지지 않는다(문서가 닫히는 중일 수 있다). 백엔드 오류가 아닌 것(코드 잘못)만 다시 던진다. */
function quiet(e: unknown): void {
  if (!(e instanceof BackendError)) throw e;
}

export function samePicRef(a: PicRef, b: PicRef): boolean {
  return (
    a.section === b.section &&
    a.para === b.para &&
    a.control === b.control &&
    a.cell.length === b.cell.length &&
    a.cell.every((c, i) => c.control === b.cell[i].control && c.cell === b.cell[i].cell && c.para === b.cell[i].para)
  );
}

/** 글상자의 테두리로 치는 폭(쪽 px). 안쪽은 좁게: 여백 없는 상자의 첫 글자를 누를 수 있어야 한다. */
export const BOX_EDGE = { out: 4, in: 2 };

/** 점이 글상자의 테두리에 있는가. 안쪽은 글을 고치는 자리다. */
function onEdge(it: PicItem, x: number, y: number): boolean {
  const [left, top, right, bottom] = [x - it.x, y - it.y, it.x + it.width - x, it.y + it.height - y];
  const near = Math.min(left, top, right, bottom);
  return near >= -BOX_EDGE.out && near <= BOX_EDGE.in;
}

/** 고칠 수 있는 데까지: 모두, 크기와 지우기만(ODT), 지우기만(크기와 자리를 적을 수 없는 마크다운). */
export type PicReach = 'all' | 'size' | 'drop';

const rectOf = (it: PicItem): Rect => ({ left: it.x, top: it.y, width: it.width, height: it.height });
const sameRect = (a: Rect, b: Rect): boolean => a.left === b.left && a.top === b.top && a.width === b.width && a.height === b.height;

interface DragStart {
  kind: 'move' | Handle;
  item: PicItem;
  rect: Rect;
  x: number;
  y: number;
  revision: number;
  page: Room;
  /** 자르는 중이면 원래 그림이 차지할 네모. */
  whole: Rect | null;
}

/** 마지막으로 놓은 끌기: 어느 그림을 어느 수정 번호에서 보냈는가. `held`는 앞의 끌기를 기다리느라 아직 보내지 못한 것이 놓인 네모다. */
interface Put {
  at: PicRef;
  revision: number;
  held: Rect | null;
  sent: Promise<EditResult | null>;
}

export class PictureSession {
  /** 쪽 번호 → 그 쪽의 그림(핵심부 목록 차례). 물은 쪽만 있다. */
  items = $state.raw<Map<number, PicItem[]>>(new Map());
  /** 골라진 그림(지금 목록의 항목). 목록에서 아직 못 찾았으면 null. */
  selected = $state.raw<PicItem | null>(null);
  /** 커서가 든 글상자의 자리(`DocView`가 적는다). */
  inside = $state.raw<PicRef | null>(null);
  /** 테를 두를 것: 골라진 것, 없으면 커서가 든 글상자. */
  readonly shown = $derived<PicItem | null>(this.selected ?? (this.inside ? this.findItem(this.inside) : null));
  /** 끄는 중이면 그 종류와 미리 보기 네모(쪽 px, 골라진 그림의 쪽). */
  drag = $state.raw<{ kind: 'move' | Handle; rect: Rect } | null>(null);
  /** 골라진 그림을 자르는 중이다: 손잡이가 크기가 아니라 자를 변을 옮긴다. 다른 것을 고르거나 자를 수 없게 되면 끝난다. */
  private cutting = $state(false);
  readonly cropping = $derived.by(() => this.cutting && this.selected !== null && !this.selected.locked && noCrop(this.selected) === null && !this.plain);
  /** 목록이 온 문서 수정 번호(핵심부가 준 값). 아직 없으면 -1. */
  revision = $state(-1);

  private readonly backend: Backend;
  private readonly docId: DocId;
  /** 고른 그림의 자리. 목록이 다시 오면 이것으로 다시 잡는다. */
  private ref: PicRef | null = null;
  /** 마지막으로 원한 쪽(보이는 쪽 ±1). */
  private wanted: number[] = [];
  /** 마지막으로 물은 편집 세션 수정 번호. */
  private askedRev: number | null = null;
  /** 목록 요청 세대. 수정 번호가 바뀌어 다시 물으면 오른다(늦은 응답을 버린다). */
  private gen = 0;
  private asking = new Set<number>();
  private start: DragStart | null = null;
  private put: Put | null = null;
  /** 마지막으로 다시 물은 목록이 올 때. */
  private listed: Promise<void> = Promise.resolve();
  /** 90도씩 돌리는 중: 그동안 더 누른 몫. */
  private turning: { more: number } | null = null;
  /** 돌린 뒤 목록이 다시 오기 전의 각도. 그동안 고른 항목의 각도는 옛것이다. */
  private turned: number | null = null;
  /** 뒤집은 뒤 목록이 다시 오기 전의 모양(`turned`와 같다). */
  private flipped: PicFlip | null = null;
  private flipping: Promise<unknown> = Promise.resolve();

  /** 자리와 모양은 바꿀 수 없는 문서다. */
  readonly plain: boolean;

  constructor(backend: Backend, docId: DocId, readonly reach: PicReach = 'all') {
    this.plain = reach !== 'all';
    this.backend = backend;
    this.docId = docId;
  }

  /** 보이는 쪽(그 ±1쪽을 묻는다). 수정 번호가 바뀌면 원하는 쪽 전부를 다시, 아니면 모르는 쪽만 묻는다. */
  want(pages: number[], revision: number): void {
    const set = new Set<number>();
    for (const p of pages) for (const q of [p - 1, p, p + 1]) if (q >= 0) set.add(q);
    this.wanted = [...set].sort((a, b) => a - b);
    if (revision !== this.askedRev) {
      this.askedRev = revision;
      this.reload();
      return;
    }
    const missing = this.wanted.filter((p) => !this.items.has(p) && !this.asking.has(p));
    if (missing.length > 0) void this.fetch(missing, this.gen, false);
  }

  /** 원하는 쪽 전부를 다시 묻고, 오면 목록을 통째로 바꾼다. */
  private reload(): void {
    this.gen++;
    this.asking.clear();
    this.listed = this.fetch(this.wanted, this.gen, true);
  }

  private async fetch(pages: number[], gen: number, replace: boolean): Promise<void> {
    for (const p of pages) this.asking.add(p);
    let got: PagePictures[];
    try {
      const chunks: number[][] = [];
      for (let i = 0; i < pages.length; i += PICTURES_PAGES_MAX) chunks.push(pages.slice(i, i + PICTURES_PAGES_MAX));
      got = await Promise.all(chunks.map((c) => this.backend.docPictures(this.docId, c)));
    } catch (e) {
      quiet(e);
      if (gen === this.gen) for (const p of pages) this.asking.delete(p);
      return;
    }
    if (gen !== this.gen) return;
    for (const p of pages) this.asking.delete(p);
    const next = replace ? new Map<number, PicItem[]>() : new Map(this.items);
    for (const r of got) {
      for (const pg of r.pages) next.set(pg.page, pg.pictures);
      this.revision = Math.max(this.revision, r.revision);
    }
    this.items = next;
    if (replace) this.turned = this.flipped = null;
    this.resolve(replace);
  }

  private findItem(at: PicRef): PicItem | null {
    for (const list of this.items.values()) for (const it of list) if (samePicRef(it.at, at)) return it;
    return null;
  }

  /** 고른 자리로 목록의 항목을 다시 잡는다. strict면(목록을 통째로 받았을 때) 못 찾으면 고르기를 푼다. */
  private resolve(strict: boolean): void {
    if (!this.ref) return;
    const it = this.findItem(this.ref);
    if (it) this.selected = it;
    else if (strict) {
      this.ref = null;
      this.selected = null;
    }
  }

  /** 점(쪽 px)을 덮는 그림이나, 테두리가 그 점에 있는 글상자. z 큰 것, 같으면 목록 뒤 것. 그 위에 놓인 글상자가 점을 덮으면 그 그림은 아니다. 없으면 null. */
  pick(page: number, x: number, y: number): PicItem | null {
    let best: PicItem | null = null;
    for (const it of this.items.get(page) ?? []) {
      if (it.box ? !onEdge(it, x, y) : x < it.x || x > it.x + it.width || y < it.y || y > it.y + it.height) continue;
      if (it.over.some(([left, top, w, h]) => x >= left && x <= left + w && y >= top && y <= top + h)) continue;
      if (!best || it.z >= best.z) best = it;
    }
    return best;
  }

  /** 그림을 고른다(null이면 푼다). 지금 목록에 없으면 목록이 다시 올 때 잡는다. 끄는 중이면 끌기를 버린다. */
  select(at: PicRef | null): void {
    this.cancelDrag();
    if (!at || !this.ref || !samePicRef(at, this.ref)) {
      this.cutting = false;
      this.turned = this.flipped = null;
    }
    this.ref = at;
    this.selected = at ? this.findItem(at) : null;
  }

  /** 순번이 어떻게 달라졌는지 모른다(되돌리기·다시 하기): 고르기를 풀고 오가던 목록 요청을 버린다. */
  forget(): void {
    this.gen++;
    this.asking.clear();
    this.select(null);
  }

  /** 그림이나 쪽 컨트롤이 들어오거나 빠져 순번이 밀렸다. 목록이 다시 오기 전에 고른 자리와 아는 항목을 맞춘다. 끄는 중이면 버린다. */
  shift(shift: ControlShift): void {
    this.cancelDrag();
    // 밀리기 전에 물은 답은 버린다(바뀐 수정 번호로 다시 묻는다).
    this.gen++;
    this.asking.clear();
    const move = (it: PicItem): PicItem[] => {
      const at = shiftRef(it.at, shift);
      return at ? [{ ...it, at }] : [];
    };
    this.items = new Map([...this.items].map(([page, list]) => [page, list.flatMap(move)]));
    if (!this.ref) return;
    this.ref = shiftRef(this.ref, shift);
    this.selected = this.ref && this.selected ? (move(this.selected)[0] ?? null) : null;
  }

  /**
   * 끌기 시작. x·y는 골라진 그림이 놓인 쪽의 쪽 px, editorRevision은 지금 편집 세션 수정 번호.
   * 몸통(move)은 떠 있는 그림만, 잠긴 그림은 끌지 않는다. page는 옮기거나 키울 때 넘지 않을 쪽 크기(쪽 px, 없으면 자르지 않는다).
   */
  beginDrag(
    kind: 'move' | Handle,
    x: number,
    y: number,
    editorRevision: number,
    page: Room = { width: Infinity, height: Infinity },
  ): void {
    const it = this.shown;
    if (!it || it.locked || this.reach === 'drop') return;
    if (kind === 'move' && (it.placement === 'inline' || this.plain)) return;
    const rect = (!this.cropping && this.put && samePicRef(this.put.at, it.at) && this.put.held) || rectOf(it);
    this.start = { kind, item: it, rect, x, y, revision: editorRevision, page, whole: this.cropping && kind !== 'move' ? wholeRect(it) : null };
    this.drag = { kind, rect };
  }

  /** 끄는 점(쪽 px)으로 미리 보기 네모를 옮긴다. */
  dragTo(x: number, y: number): void {
    const s = this.start;
    if (!s) return;
    const dx = x - s.x;
    const dy = y - s.y;
    const rect = s.kind === 'move' ? move(s.rect, dx, dy, s.page) : s.whole ? cropTo(s.rect, s.kind, dx, dy, s.whole) : resize(s.rect, s.kind, dx, dy, s.item.placement === 'inline', s.item.box, s.page);
    this.drag = { kind: s.kind, rect };
  }

  /** 끌기를 보내지 않고 버린다. */
  cancelDrag(): void {
    this.start = null;
    this.drag = null;
  }

  /**
   * 놓았다. 끌기 시작 때와 수정 번호가 같고 편집 세션이 조용할 때만 SetPicture 하나를 보낸다.
   * 그 사이의 고침이 바로 앞에 놓은 끌기뿐이면 그것이 끝난 뒤에 보낸다. 아니면 보내지 않고 목록을 다시 묻는다(그림 자리가 바뀌었을 수 있다).
   * 보내지 않았으면 false다.
   */
  async endDrag(ed: EditorSession): Promise<boolean> {
    const s = this.start;
    const end = this.drag?.rect;
    this.cancelDrag();
    if (!s || !end) return true;
    const before = this.put;
    if (ed.revision === s.revision && ed.quiet && !before?.held) {
      const mine: Put = { at: s.item.at, revision: s.revision, held: null, sent: Promise.resolve(null) };
      mine.sent = this.release(ed, s, end, s.item, (this.put = mine));
      await mine.sent;
      return true;
    }
    if (!before || (!before.held && before.revision !== s.revision)) {
      this.reload();
      return false;
    }
    const mine: Put = { at: s.item.at, revision: s.revision, held: end, sent: Promise.resolve(null) };
    this.put = mine;
    let lost = false;
    mine.sent = this.afterPut(ed, s, mine, before).then(async (it) => {
      mine.held = null;
      // 제자리에 놓아 보낼 것이 없으면 그 뒤에 끈 것은 앞의 끌기를 잇는다.
      if (it) return (await this.release(ed, s, end, it, mine)) ?? (sameRect(s.rect, end) ? before.sent : null);
      lost = true;
      this.reload();
      return null;
    });
    await mine.sent;
    return !lost;
  }

  /** `s`에서 `end`까지 끈 것을 그림 `it`에 보낸다. */
  private async release(ed: EditorSession, s: DragStart, end: Rect, it: PicItem, mine: Put): Promise<EditResult | null> {
    const cmd = s.whole ? cropCommand({ ...s.item, at: it.at }, end) : toCommand(it.at, s.rect, end, it.placement === 'inline' || !!it.inBox);
    if (!cmd) return null;
    // 목록이 다시 올 때까지 테가 옛 자리로 튀지 않게 놓은 네모를 먼저 보인다.
    const shape = cmd.kind === 'ShapePicture' && cmd.crop && it.shape ? { shape: { ...it.shape, crop: cmd.crop } } : {};
    const put = { ...it, x: it.x + end.left - s.rect.left, y: it.y + end.top - s.rect.top, width: end.width, height: end.height, ...shape };
    if (this.selected === it) this.selected = put;
    this.items = new Map([...this.items].map(([page, list]) => [page, list.map((o) => (o === it ? put : o))]));
    mine.at = it.at;
    mine.revision = ed.revision;
    return this.send(ed, cmd);
  }

  /**
   * 앞에 놓은 끌기(`before`)가 끝나기 전에 다시 끌었다: 그것이 끝나고 목록이 다시 오면 그 그림의 항목을 준다. 그 사이에 다른 고침이 있었거나
   * 그림이 끌기 시작한 크기가 아니면 null이다. 기다리는 동안 테는 놓은 네모에 둔다.
   */
  private async afterPut(ed: EditorSession, s: DragStart, mine: Put, before: Put): Promise<PicItem | null> {
    const held = { kind: s.kind, rect: mine.held! };
    this.drag = held;
    try {
      const r = await before.sent;
      if (!r) return null;
      const now = r.picture ?? before.at;
      // 다른 그림을 끌었으면, 앞의 그림이 제자리의 글에 그대로 달려 있을 때만 이 그림의 순번도 그대로다.
      if (samePicRef(before.at, s.item.at)) mine.at = now;
      else if (!samePicRef(now, before.at)) return null;
      await ed.idle();
      await this.listed;
      if (!ed.quiet || ed.revision !== r.revision) return null;
      const it = this.findItem(mine.at);
      if (!it || it.locked) return null;
      // 커진 그림은 글에 밀려 조금 옮겨질 수 있다. 자리는 끌기 시작한 곳과의 차이로 보내니 크기만 본다.
      return Math.abs(it.width - s.rect.width) < 1 && Math.abs(it.height - s.rect.height) < 1 ? it : null;
    } finally {
      if (this.drag === held) this.drag = null;
    }
  }

  /** 골라진 그림을 지운다. */
  async remove(ed: EditorSession): Promise<void> {
    const it = this.selected;
    if (!it || it.locked) return;
    await this.send(ed, { kind: 'DeletePicture', target: it.at }, true);
  }

  /** 골라진 그림의 배치를 바꾼다. */
  async setPlacement(ed: EditorSession, p: Placement): Promise<void> {
    const it = this.selected;
    if (!it || it.locked || this.plain) return;
    await this.send(ed, { kind: 'SetPicture', target: it.at, width: null, height: null, natural: false, dx: 0, dy: 0, placement: p });
  }

  /** 골라진 그림을 원래 크기로. */
  async natural(ed: EditorSession): Promise<void> {
    const it = this.selected;
    if (!it || it.locked || this.reach === 'drop') return;
    await this.send(ed, { kind: 'SetPicture', target: it.at, width: null, height: null, natural: true, dx: 0, dy: 0, placement: null });
  }

  /** 자르기를 켜고 끈다. 켤 수 없는 그림이면 그대로다. */
  crop(on: boolean): void {
    this.cancelDrag();
    this.cutting = on;
  }

  /** 골라진 그림의 지금 각도. */
  get angle(): number {
    return this.turned ?? this.selected?.shape?.angle ?? 0;
  }

  /** 골라진 그림이 지금 뒤집힌 모양. */
  get flips(): PicFlip {
    return this.flipped ?? this.selected?.shape?.flip ?? { horz: false, vert: false };
  }

  /** 골라진 그림을 자르거나 돌리거나 뒤집는다. 'same'은 이미 그런 모양이고, 'small'은 자르면 너무 작아져 그대로 두었다. */
  async setShape(ed: EditorSession, change: { crop?: PicCrop; angle?: number; flip?: PicFlip }): Promise<'changed' | 'same' | 'small' | 'failed'> {
    const it = this.selected;
    if (!it?.shape || it.locked || this.plain) return 'failed';
    const rev = ed.revision;
    let small = false;
    const r = await this.send(ed, { kind: 'ShapePicture', target: it.at, ...change }, false, (e) => (small = !!change.crop && e.code === 'BAD_ARGS'));
    if (!r) return small ? 'small' : 'failed';
    // 그사이 다른 그림을 골랐으면 그 그림의 각도가 아니다.
    if (this.ref && samePicRef(this.ref, r.picture ?? it.at)) {
      this.turned = change.angle ?? this.turned;
      this.flipped = change.flip ?? this.flipped;
    }
    return r.revision === rev ? 'same' : 'changed';
  }

  /** 골라진 그림을 지금 각도에서 `by`도 더 돌린다. 앞서 누른 것이 아직 도는 중이면 끝난 뒤에 그만큼 더 돌린다. */
  async turn(ed: EditorSession, by: number): Promise<void> {
    if (this.turning) return void (this.turning.more += by);
    const job = (this.turning = { more: by });
    const at = this.ref;
    try {
      while (job.more % 360 !== 0) {
        const angle = (this.angle + job.more) % 360;
        job.more = 0;
        const done = await this.setShape(ed, { angle });
        if (done !== 'changed' || !at || !this.ref || !samePicRef(at, this.ref)) return;
      }
    } finally {
      this.turning = null;
    }
  }

  /** 골라진 그림을 보이는 그대로 뒤집는다. 잇달아 누르면 앞의 것이 끝난 뒤의 모양에서 뒤집는다. */
  flip(ed: EditorSession, way: keyof PicFlip): Promise<'changed' | 'same' | 'small' | 'failed'> {
    const at = this.ref;
    const done = this.flipping.then(() => (at && this.ref && samePicRef(at, this.ref) ? this.setShape(ed, flipSeen(way, this.flips, this.angle)) : 'failed' as const));
    this.flipping = done.catch(() => undefined);
    return done;
  }

  /** 골라진 그림의 캡션을 달거나 고치거나(null이면) 없앤다. */
  async setCaption(ed: EditorSession, caption: CaptionSet | null): Promise<'changed' | 'failed'> {
    const it = this.selected;
    if (!it || it.box || it.locked || this.plain) return 'failed';
    return (await this.send(ed, { kind: 'PictureCaption', target: it.at, caption })) ? 'changed' : 'failed';
  }

  /** 골라졌거나 커서가 든 글상자의 선과 배경을 바꾼다. 'same'은 이미 그런 모양이다. */
  async setLook(ed: EditorSession, change: BoxChange): Promise<'changed' | 'same' | 'failed'> {
    const it = this.shown;
    if (!it?.box || it.locked) return 'failed';
    const rev = ed.revision;
    const r = await this.send(ed, { kind: 'SetBox', target: it.at, ...change });
    return !r ? 'failed' : r.revision === rev ? 'same' : 'changed';
  }

  /**
   * 그림 명령 하나를 혼자 보낸다. 줄에 앞선 고침이 있으면 끝나기를 기다리고, 그동안 수정 번호가 바뀌었으면
   * (그림 자리가 밀렸을 수 있다) 보내지 않는다. 결과가 오든 거절되든 목록을 다시 묻는다. `known`이 참을 주는 거절은 부른 쪽이 말한다.
   */
  private async send(ed: EditorSession, cmd: EditCmd, clear = false, known?: (e: BackendError) => boolean): Promise<EditResult | null> {
    if (!ed.quiet) {
      const rev = ed.revision;
      await ed.idle();
      if (ed.revision !== rev) {
        this.reload();
        return null;
      }
    }
    // 커서가 그 글상자 안이면 크기나 자리, 모양을 바꿔도 거기 둔다.
    const stay = (cmd.kind === 'SetPicture' || cmd.kind === 'SetBox') && this.inside !== null && samePicRef(cmd.target, this.inside);
    let r: EditResult | null;
    if (known) {
      const { result, error } = await ed.tryBatch([cmd]);
      if (error && !known(error)) ed.tell(error);
      r = result;
    } else r = await ed.applyBatch([cmd], stay);
    if (r) {
      this.askedRev = r.revision;
      if (clear) this.select(null);
      else if (r.picture && this.ref) {
        // 고른 그림은 그대로 둔 채 자리만 새로 잡는다(목록이 오면 새 항목으로 바뀐다).
        this.ref = r.picture;
      }
    }
    this.reload();
    return r;
  }
}
