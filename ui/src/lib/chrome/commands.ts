// 입력 막대의 명령("/그림", "/굵게", "/표" 따위). 그림은 M3c, 글자·문단 모양은 M3d(이름 표는 format/formatCmds), 표는 M3e(table/tableCmds),
// 기록 부채(`/기록`)는 M3g. 첫 바퀴 기능 명령(`/pdf`·`/인쇄`·`/쪽`·`/설정`·`/모두제거`·`/녹음`·`/녹음목록`·`/요약`·`/음성모델`·`/업데이트`·`/ai`)과 표기 검사(`/검사`, K1)는 P0이
// 이름만 읽고(인자는 `arg`에 그대로), 실행과 인자 풀기는 `features/barCommands.ts`의 `runFeature`가 한다.
import { PAGE_BREAK_TEXT } from '../edit/pageBreakText';
import { TOC_TEXT } from '../toc/toc';
import { HANJA_TEXT } from '../hanja/hanjaText';
import { CAPTION_TEXT } from '../caption/caption';
import { BOX_LOOK_TEXT, BOX_MAKE_TEXT, SHAPE_TEXT } from '../picture/pictureText';
import { PAGE_NUMBER_TEXT } from '../edit/pageNumberText';
import { PAGE_SETUP_TEXT } from '../edit/pageSetupText';
import { ENDNOTE_TEXT, MARGIN_NAMES, NOTE_TEXT, ZONE_TEXT, zoneTools } from '../edit/zoneText';
import type { NewDocFormat, ZoneInfo } from '../protocol';
import { docCaps, type DocCaps } from '../format/docCaps';
import { isFormatCmdName } from '../format/formatCmds';
import { HISTORY_TEXT } from '../history/historyText';
import { keysFor } from '../keys';
import { REC_TEXT } from '../rec/recText';
import { MEMO_TEXT } from '../memo/memoText';
import { ANCHOR_TEXT } from '../link/anchorText';
import { FORM_TEXT } from '../form/formText';
import { BRIEF_TEXT } from '../brief/briefText';
import { SOURCE_TEXT } from '../source/sourceText';
import { SLOT_TEXT } from '../edit/slotText';
import { LOOK_TEXT } from '../theme/lookText';
import { WORDS_TEXT } from '../settings/wordsText';
import { UPDATE_TEXT } from '../update/updateText';
import { isBlockCmdName } from '../markdown/blockKinds';
import { TABLE_COMMANDS, isTableCmd, tableItemId, type TableCmdDef, type TableGroup } from '../table/tableCmds';
import { AI_TEXT } from '../ai/aiText';
import type { CommandItem } from './commandList';
import { OUTSIDE_TEXT } from '../docs/outsideText';
import { RECENT_TEXT } from '../recent/recentText';
import { COPY_TEXT } from './copyText';
import { CONVERT_TEXT, FORMAT_NAMES, type ConvertTarget } from '../convert/convertText';
import { NEW_DOC_TEXT } from './newDocText';

export type BarCommand =
  | { kind: 'picture' }
  | { kind: 'newDoc'; format: NewDocFormat }
  | { kind: 'open' }
  | { kind: 'copy' }
  | { kind: 'history' }
  | { kind: 'changes' }
  | { kind: 'reload' }
  | { kind: 'painter'; act: 'copy' | 'paste' }
  | { kind: 'pasteRich' }
  | { kind: 'format'; name: string; arg: string }
  | { kind: 'table'; name: string; arg: string }
  | FeatureCommand
  | { kind: 'unknown'; name: string };

/** 첫 바퀴 기능 명령의 종류. 이름은 `FEATURE_NAMES`. */
export type FeatureKind = 'form' | 'link' | 'bookmark' | 'pdf' | 'print' | 'pages' | 'settings' | 'wipe' | 'record' | 'recordings' | 'summary' | 'voiceModel' | 'pageBreak' | 'pageNumber' | 'pageSetup' | 'header' | 'footer' | 'oddEven' | 'firstHidden' | 'totalPages' | 'dropHeader' | 'dropFooter' | 'footnote' | 'dropNote' | 'endnote' | 'dropEndnote' | 'check' | 'review' | 'memo' | 'brief' | 'source' | 'slot' | 'update' | 'words' | 'textBox' | 'pictureCrop' | 'pictureTurn' | 'pictureFlip' | 'caption' | 'toc' | 'theme' | 'effects' | 'symbol' | 'hanja' | 'recent' | 'ai' | 'convert';
/** 기능 명령 하나. `arg`는 이름 뒤 글(앞뒤 공백만 지움). 풀기는 각 기능 과제가 `runFeature`에서 한다. */
export type FeatureCommand = { kind: FeatureKind; arg: string };

/** 입력 막대 이름 → 기능 종류. 모양·표 명령 이름과 겹치지 않는다(`bar_command_parses_new_names`가 지킨다). */
export const FEATURE_NAMES: Readonly<Record<string, FeatureKind>> = {
  pdf: 'pdf',
  인쇄: 'print',
  쪽: 'pages',
  설정: 'settings',
  모두제거: 'wipe',
  녹음: 'record',
  녹음목록: 'recordings',
  요약: 'summary',
  음성모델: 'voiceModel',
  낱말: 'words',
  글상자: 'textBox',
  그림자르기: 'pictureCrop',
  그림돌리기: 'pictureTurn',
  그림뒤집기: 'pictureFlip',
  캡션: 'caption',
  차례: 'toc',
  목차: 'toc',
  쪽나누기: 'pageBreak',
  쪽번호: 'pageNumber',
  용지: 'pageSetup',
  여백: 'pageSetup',
  머리말: 'header',
  꼬리말: 'footer',
  홀짝: 'oddEven',
  첫쪽감추기: 'firstHidden',
  전체쪽수: 'totalPages',
  머리말지우기: 'dropHeader',
  꼬리말지우기: 'dropFooter',
  각주: 'footnote',
  각주지우기: 'dropNote',
  미주: 'endnote',
  미주지우기: 'dropEndnote',
  검사: 'check',
  맞춤법: 'review',
  문장검토: 'review',
  메모: 'memo',
  링크: 'link',
  책갈피: 'bookmark',
  공문: 'brief',
  원문: 'source',
  채우기: 'form',
  양식: 'form',
  채울곳: 'slot',
  누름틀: 'slot',
  업데이트: 'update',
  테마: 'theme',
  효과: 'effects',
  기호: 'symbol',
  특수문자: 'symbol',
  한자: 'hanja',
  최근: 'recent',
  다른형식: 'convert',
  ai: 'ai',
};

export function isFeatureCommand(c: BarCommand): c is FeatureCommand {
  return Object.values(FEATURE_NAMES).includes(c.kind as FeatureKind);
}

/** 명령 글(앞의 `/`는 있어도 없어도 된다)을 읽는다. 이름은 첫 낱말, 인자는 그 뒤(앞뒤 공백만 지우고 가운데 공백은 지킨다). */
export function parseCommand(text: string): BarCommand {
  const t = text.trim().replace(/^\//, '').trim();
  const m = /^(\S*)\s*([\s\S]*)$/.exec(t);
  const name = m?.[1] ?? '';
  const rest = (m?.[2] ?? '').trim();
  if (name === '그림') {
    const shape = /^(자르기|돌리기|뒤집기)(?:\s+([\s\S]*))?$/.exec(rest);
    return shape ? { kind: shape[1] === '자르기' ? 'pictureCrop' : shape[1] === '돌리기' ? 'pictureTurn' : 'pictureFlip', arg: shape[2] ?? '' } : { kind: 'picture' };
  }
  // 새문서는 인자 없음(hwpx) 또는 `hwp`·`hwpx`·`md`(`마크다운`)·`odt`만 받는다. 새마크다운·새odt는 `/새문서 md`·`/새문서 odt`와 같고 인자가 없다. 열기(`/파일 열기`·`/문서 열기`도 같다)는 인자를 받지 않는다.
  if (name === '새문서') {
    const f = rest.toLowerCase();
    if (f === '' || f === 'hwpx') return { kind: 'newDoc', format: 'hwpx' };
    if (f === 'hwp') return { kind: 'newDoc', format: 'hwp' };
    if (f === 'md' || f === '마크다운') return { kind: 'newDoc', format: 'md' };
    if (f === 'odt') return { kind: 'newDoc', format: 'odt' };
    return { kind: 'unknown', name: t };
  }
  if (name === '새마크다운') return rest === '' ? { kind: 'newDoc', format: 'md' } : { kind: 'unknown', name: t };
  if (name.toLowerCase() === '새odt') return rest === '' ? { kind: 'newDoc', format: 'odt' } : { kind: 'unknown', name: t };
  if (name === '열기') return rest === '' ? { kind: 'open' } : { kind: 'unknown', name: t };
  if (/^(?:파일|문서)\s*열기$/.test(t)) return { kind: 'open' };
  if (name === COPY_TEXT.commandName) return rest === '' ? { kind: 'copy' } : { kind: 'unknown', name: t };
  // 기록 부채 펼치기. 인자를 받지 않는다.
  if (name === HISTORY_TEXT.commandName) return rest === '' ? { kind: 'history' } : { kind: 'unknown', name: t };
  // 서식 복사(`/서식 복사`·`/서식 붙이기`).
  if (name === '서식' && (rest === '복사' || rest === '붙이기')) return { kind: 'painter', act: rest === '복사' ? 'copy' : 'paste' };
  // 바깥에서 바뀐 파일 다시 읽기(`/바뀐 것 불러오기`).
  if ((name === '바뀐' && rest === '것 불러오기') || (name === '바뀐것' && (rest === '' || rest === '불러오기'))) return { kind: 'reload' };
  // 복사한 글을 서식까지 붙이기(`/서식까지 붙이기`). 고른 곳에 모양만 입히는 `/서식 붙이기`와 다르다.
  if ((name === '서식까지' && rest === '붙이기') || (name === '서식까지붙이기' && rest === '')) return { kind: 'pasteRich' };
  // 바뀐 곳 보기(`/바뀐 곳`).
  if ((name === '바뀐' && rest === '곳') || (name === '바뀐곳' && rest === '')) return { kind: 'changes' };
  // 다른 형식으로 저장(`/다른 형식`, `/hwpx로 저장`). 인자는 바꿀 형식이다.
  const convert = /^(hwpx?|md|odt|마크다운)(?:으?로)(?:\s*(?:바꿔\s*)?저장)?$/i.exec(t);
  if (convert) return { kind: 'convert', arg: convert[1].toLowerCase() };
  if (name === '다른' && /^형식(?:으로)?(?:\s*저장)?$/.test(rest)) return { kind: 'convert', arg: '' };
  // 기능 명령. 영어 이름(`/pdf`)은 대소문자를 가리지 않는다.
  const feature = Object.hasOwn(FEATURE_NAMES, name.toLowerCase()) ? FEATURE_NAMES[name.toLowerCase()] : undefined;
  if (feature) return { kind: feature, arg: rest };
  if (isTableCmd(name, rest)) return { kind: 'table', name, arg: rest };
  // `/제목`·`/본문`은 마크다운에서만 되는 이름이다. 다른 형식에서는 모양 명령의 길이 없는 명령이라고 알린다.
  if (isFormatCmdName(name) || isBlockCmdName(name)) return { kind: 'format', name, arg: (m?.[2] ?? '').trim() };
  return { kind: 'unknown', name };
}

/** 명령 목록의 표 무리. `group`을 주면 그 무리(넣기: Alt+Insert, 지우기: Alt+Delete)만 보인다. */
export function tableCommandItems(group?: TableGroup, caps: Pick<DocCaps, 'tableLooks' | 'tableMake'> = docCaps(null)): CommandItem[] {
  const can = (d: TableCmdDef) => (d.name === '표' || d.name === '표지우기' ? caps.tableMake : d.plain || caps.tableLooks);
  return TABLE_COMMANDS.filter((d) => (group === undefined || d.group === group) && can(d)).map((d) => ({
    id: tableItemId(d.name),
    name: d.name,
    hint: d.guide,
  }));
}

/** 명령 목록의 문서 줄(`/새문서`·`/열기`). 문서를 고치는 명령이 아니라서 잠긴 문서·보기 전용·칸 선택 중에도 켜져 있다. 맥은 `Cmd+N`·`Cmd+O`(M3d 모양 명령의 표기와 같다). */
export function docCommandItems(opts: { mac?: boolean } = {}): CommandItem[] {
  const mac = opts.mac ?? false;
  return [
    { id: 'newDoc', name: '새문서', hint: NEW_DOC_TEXT.commandHint, keys: mac ? 'Cmd+N' : 'Ctrl+N' },
    { id: 'open', name: '열기', alias: '파일 열기', hint: NEW_DOC_TEXT.openCommandHint, keys: mac ? 'Cmd+O' : 'Ctrl+O' },
  ];
}

/** 명령 목록의 사본 줄. 사본은 원본을 고치지 않아 잠긴 문서에서도 되지만, 고칠 수 없는 문서는 못 만든다. */
export function copyItem(opts: { mac?: boolean; disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'copy', name: COPY_TEXT.commandName, hint: COPY_TEXT.commandHint, keys: opts.mac ? 'Cmd+Shift+S' : 'Ctrl+Shift+S' };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 다른 형식으로 저장 줄. 먼저 권하는 형식(`hwpx`)으로 쳐도 걸린다. `md`와 `odt`는 새 문서의 이름이라 두지 않는다. */
export function convertItem(to: readonly ConvertTarget[], opts: { disabled?: boolean } = {}): CommandItem {
  const names = to.map((f) => FORMAT_NAMES[f]);
  const row: CommandItem = { id: 'convert', name: CONVERT_TEXT.commandName, alias: to[0], hint: CONVERT_TEXT.commandHint(names.join(', ')) };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 최근 문서 줄. 문서를 고치지 않아 늘 켜져 있다. */
export function recentItem(): CommandItem {
  return { id: 'recent', name: RECENT_TEXT.commandName, hint: RECENT_TEXT.commandHint };
}

/** 명령 목록의 새 마크다운 줄(`/새문서 md`와 같다). `md`로 쳐도, `마크다운`으로 쳐도 걸린다. 문서 줄처럼 늘 켜져 있다. */
export function newMarkdownItem(): CommandItem {
  return { id: 'newMarkdown', name: '새마크다운', alias: 'md', hint: NEW_DOC_TEXT.markdownCommandHint };
}

/** 명령 목록의 새 ODT 줄(`/새문서 odt`와 같다). 새 마크다운 줄처럼 늘 켜져 있다. */
export function newOdtItem(): CommandItem {
  return { id: 'newOdt', name: '새odt', alias: 'odt', hint: NEW_DOC_TEXT.odtCommandHint };
}

/** 명령 목록의 쪽 나누기 줄. 쪽을 나눌 수 없는 형식(마크다운·ODT)에서는 부르는 쪽이 넣지 않는다. */
export function pageBreakItem(opts: { mac?: boolean; disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'pageBreak', name: '쪽나누기', hint: PAGE_BREAK_TEXT.commandHint, keys: opts.mac ? 'Cmd+Enter' : 'Ctrl+Enter' };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 글상자 줄. 글상자를 적을 수 없는 형식(마크다운·ODT)에서는 부르는 쪽이 넣지 않는다. */
export function textBoxItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'textBox', name: BOX_MAKE_TEXT.commandName, hint: BOX_MAKE_TEXT.commandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 글상자 안에서 글을 쓰는 동안만 나오는 줄: 그 글상자의 선과 배경. 고르면 입력 막대에 이름을 채운다. */
export function boxLookItems(): CommandItem[] {
  const { commandName } = BOX_MAKE_TEXT;
  return [
    { id: 'textBoxLine', name: `${commandName} ${BOX_LOOK_TEXT.line}`, hint: BOX_LOOK_TEXT.lineHint },
    { id: 'textBoxFill', name: `${commandName} ${BOX_LOOK_TEXT.fill}`, hint: BOX_LOOK_TEXT.fillHint },
  ];
}

/** 명령 목록의 캡션 줄. 고르면 입력 막대에 이름과 지금 글을 채운다. */
export function captionItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'caption', name: CAPTION_TEXT.name, hint: CAPTION_TEXT.hint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 차례 줄. 고르면 바로 넣는다. */
export function tocItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'toc', name: TOC_TEXT.name, hint: TOC_TEXT.hint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 그림을 고른 동안만 나오는 줄: 자르기와 돌리기, 뒤집기. 고르면 입력 막대에 이름을 채운다. */
export function pictureShapeItems(): CommandItem[] {
  return [
    { id: 'pictureCrop', name: SHAPE_TEXT.cropName, hint: SHAPE_TEXT.cropHint },
    { id: 'pictureTurn', name: SHAPE_TEXT.turnName, hint: SHAPE_TEXT.turnHint },
    { id: 'pictureFlip', name: SHAPE_TEXT.flipName, hint: SHAPE_TEXT.flipHint },
  ];
}

/** 명령 목록의 쪽 번호 줄. 쪽 번호를 적을 수 없는 형식(마크다운·ODT)에서는 부르는 쪽이 넣지 않는다. */
export function pageNumberItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'pageNumber', name: '쪽번호', hint: PAGE_NUMBER_TEXT.commandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 용지 줄(`/여백`으로 쳐도 이 줄이다). 용지를 적을 수 없는 형식(마크다운·ODT)에서는 부르는 쪽이 넣지 않는다. */
export function pageSetupItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'pageSetup', name: '용지', alias: '여백', hint: PAGE_SETUP_TEXT.commandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 머리말·꼬리말 줄. 들어갈 수 없는 형식(마크다운·ODT)에서는 부르는 쪽이 넣지 않는다. */
export function marginItems(opts: { disabled?: boolean } = {}): CommandItem[] {
  return (['header', 'footer'] as const).map((id) => {
    const row: CommandItem = { id, name: MARGIN_NAMES[id], hint: ZONE_TEXT.commandHint };
    return opts.disabled ? { ...row, disabled: true } : row;
  });
}

/** 명령 목록의 각주 줄. 각주를 적을 수 없는 형식(마크다운·ODT)에서는 부르는 쪽이 넣지 않는다. */
export function noteItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'footnote', name: '각주', hint: NOTE_TEXT.commandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 각주에 들어가 있는 동안만 나오는 줄: 띠의 단추와 같다. */
export function dropNoteItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'dropNote', name: '각주지우기', hint: NOTE_TEXT.dropCommandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 미주 줄. 부르는 쪽의 규칙은 `noteItem`과 같다. */
export function endnoteItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'endnote', name: '미주', hint: ENDNOTE_TEXT.commandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 미주에 들어가 있는 동안만 나오는 줄. 띠에는 단추가 없다. */
export function dropEndnoteItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'dropEndnote', name: '미주지우기', hint: ENDNOTE_TEXT.dropCommandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 머리말·꼬리말에 들어가 있는 동안만 나오는 줄: 띠의 단추와 같다(켜짐도). `쪽번호`는 본문의 줄 대신이다. */
export function zoneToolItems(z: ZoneInfo): CommandItem[] {
  const ids = { oddEven: 'oddEven', firstHidden: 'firstHidden', page: 'pageNumber', pages: 'totalPages', drop: z.which === 'header' ? 'dropHeader' : 'dropFooter' } as const;
  const names = { ...ZONE_TEXT.commands, page: '쪽번호', drop: `${MARGIN_NAMES[z.which]}지우기` };
  return zoneTools(z).map((t) => ({
    id: ids[t.id],
    name: names[t.id],
    hint: ZONE_TEXT.commandHints[t.id],
    ...(t.pressed === undefined ? {} : { value: t.pressed ? '켬' : '끔' }),
    ...(t.why === null ? {} : { disabled: true }),
  }));
}

/** 명령 목록의 바뀐 것 불러오기 줄. 바깥에서 바뀐 것을 본 문서에서만 넣는다. */
export function reloadCommandItem(): CommandItem {
  return { id: 'reload', name: OUTSIDE_TEXT.reload, alias: '바뀐것', hint: OUTSIDE_TEXT.reloadHint };
}

/**
 * 명령 목록의 기록 줄(`/기록`: 지금 탭의 기록 부채 펼치기). 문서를 고치지 않으므로 보기 전용·잠긴 문서에서도 켜져 있고,
 * 지난 모습이 없어도 켜져 있다(펼치면 빈 상태를 보인다). 여는 글쇠는 두지 않는다(계획 "정해 둔 것").
 */
export function changesCommandItem(): CommandItem {
  return { id: 'changes', name: '바뀐 곳', alias: '바뀐곳', hint: '받은 원본과 견주어 바뀐 곳 보기' };
}

/** 양식 채우기 줄(`/채우기`). 고칠 수 없는 문서면 부르는 쪽이 끈다. */
export function formItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'form', name: FORM_TEXT.commandName, alias: FORM_TEXT.commandAlias, hint: FORM_TEXT.commandHint };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 원문 줄(`/원문`). 마크다운 문서에서만 보인다. */
export function sourceItem(): CommandItem {
  return { id: 'source', name: SOURCE_TEXT.commandName, hint: SOURCE_TEXT.commandHint };
}

/** 기한 줄(`/공문`). 읽기만 하므로 열린 문서면 늘 켜져 있다. */
export function briefItem(): CommandItem {
  return { id: 'brief', name: BRIEF_TEXT.commandName, hint: BRIEF_TEXT.commandHint };
}

/** 맞춤법과 문장 검토 줄(`/맞춤법`). 나눠 보다 남은 곳이 있으면(`rest`문단) 이어 보는 줄이 먼저다. 고칠 수 없는 문서면 꺼진다. */
export function reviewItems(opts: { rest?: number; disabled?: boolean } = {}): CommandItem[] {
  const off = opts.disabled ? { disabled: true } : {};
  return [
    ...(opts.rest ? [{ id: 'reviewOn', name: '맞춤법 이어서', hint: AI_TEXT.reviewOnHint(opts.rest), ...off }] : []),
    { id: 'review', name: '맞춤법', alias: '문장검토', hint: AI_TEXT.reviewHint, ...off },
  ];
}

/** 메모 줄(`/메모`). 메모를 달 수 있거나(`add`) 메모가 있는 문서에서 부르는 쪽이 넣는다. 보기는 보기만 되는 문서에서도 되므로 켜져 있다. */
export function memoItem(opts: { add?: boolean } = {}): CommandItem {
  return { id: 'memo', name: MEMO_TEXT.commandName, hint: opts.add ? MEMO_TEXT.addHint : MEMO_TEXT.commandHint };
}

/** 링크와 책갈피 줄(`/링크`, `/책갈피`). 적을 수 없는 형식(ODT)에서는 부르는 쪽이 넣지 않는다. 책갈피가 없는 형식(마크다운)이면(`titles`) 링크 줄뿐이다. 책갈피로 가기는 보기만 되는 문서에서도 된다. */
export function anchorItems(opts: { disabled?: boolean; titles?: boolean } = {}): CommandItem[] {
  const { link, bookmark } = ANCHOR_TEXT;
  return [
    { id: 'link', name: link.commandName, hint: opts.titles ? link.titleHint : link.commandHint, ...(opts.disabled ? { disabled: true } : {}) },
    ...(opts.titles ? [] : [{ id: 'bookmark', name: bookmark.commandName, hint: bookmark.commandHint }]),
  ];
}

/**
 * 서식 복사·붙이기 줄과 복사한 글을 서식까지 붙이는 줄. 고칠 수 없는 문서에서는 꺼진다. `textOnly`(미주)면 모양만 입히는 붙이기를 끈다
 * (서식까지 붙이기는 글이 들어간다).
 */
export function painterItems(opts: { mac?: boolean; disabled?: boolean; textOnly?: boolean } = {}): CommandItem[] {
  const keys = opts.mac ? 'Option+C' : 'Alt+C';
  const rows: CommandItem[] = [
    { id: 'painterCopy', name: '서식 복사', hint: '커서 자리의 글자·문단 모양 기억', keys },
    { id: 'painterPaste', name: '서식 붙이기', hint: '기억한 모양을 고른 곳에', keys },
    { id: 'pasteRich', name: '서식까지 붙이기', alias: '서식까지붙이기', hint: '복사한 글을 모양까지', keys: opts.mac ? 'Cmd+Option+V' : 'Ctrl+Alt+V' },
  ];
  return rows.map((r) => (opts.disabled || (opts.textOnly && r.id === 'painterPaste') ? { ...r, disabled: true } : r));
}

export function historyCommandItems(): CommandItem[] {
  return [{ id: 'history', name: HISTORY_TEXT.commandName, hint: HISTORY_TEXT.commandHint }];
}

/** 명령 목록의 녹음 줄(`/녹음`·`/녹음목록`·`/낱말`). 문서를 고치지 않으므로 늘 켜져 있다. */
export function recCommandItems(opts: { mac?: boolean } = {}): CommandItem[] {
  return [
    { id: 'record', name: '녹음', hint: REC_TEXT.commandHint, keys: keysFor(REC_TEXT.barKeys, opts.mac ?? false) },
    { id: 'recordings', name: '녹음목록', hint: REC_TEXT.listCommandHint },
    { id: 'words', name: '낱말', hint: WORDS_TEXT.commandHint },
  ];
}

/** 명령 목록의 쪽 줄(`/쪽`: 모두 보기, `/쪽 12`: 그 쪽으로). `/쪽`만 치고 Enter를 누르면 이 줄이 먼저 걸린다. */
export function pagesItem(): CommandItem {
  return { id: 'pages', name: '쪽', hint: '모두 보기 · /쪽 12로 바로 가기', keys: 'Alt+G' };
}

/** 명령 목록의 채울 곳 줄(`/채울곳`·`/누름틀`). 빈 곳이 `left`군데 남은 양식에서만 부르는 쪽이 넣는다. */
export function slotItem(left: number): CommandItem {
  return { id: 'slot', name: SLOT_TEXT.commandName, alias: SLOT_TEXT.commandAlias, hint: SLOT_TEXT.commandHint, value: SLOT_TEXT.left(left) };
}

/** 명령 목록의 기호 줄(`/기호`·`/특수문자`). 고르면 기호 목록이 뜬다. 보기만 문서면 부르는 쪽이 끈다. */
export function symbolItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'symbol', name: '기호', alias: '특수문자', hint: '○ ※ → ① ㎡ 따위 넣기' };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/** 명령 목록의 한자 줄(`/한자`). 고르면 한자 목록이 뜬다. */
export function hanjaItem(opts: { disabled?: boolean } = {}): CommandItem {
  const row: CommandItem = { id: 'hanja', name: HANJA_TEXT.commandName, hint: HANJA_TEXT.commandHint, keys: HANJA_TEXT.keys };
  return opts.disabled ? { ...row, disabled: true } : row;
}

/**
 * 명령 목록의 AI 줄(`/ai`·`/ai 끄기`·`/ai 켜기`). 문서를 고치지 않으므로 보기만 되는 문서에서도 켜져 있다(녹음 요약도 막는다).
 * 보기가 맨 앞이다: `/ai`까지만 치고 누른 Enter가 끄거나 켜지 않게.
 */
export function aiItems(): CommandItem[] {
  return [
    { id: 'ai', name: 'ai', hint: AI_TEXT.lookHint },
    { id: 'aiOff', name: 'ai 끄기', hint: AI_TEXT.offHint },
    { id: 'aiOn', name: 'ai 켜기', hint: AI_TEXT.onHint },
  ];
}

/** 명령 목록의 겉모습 줄(`/테마`·`/효과`). 문서를 고치지 않으므로 늘 켜져 있다. */
export function lookCommandItems(): CommandItem[] {
  return [
    { id: 'theme', name: '테마', hint: LOOK_TEXT.themeCommandHint },
    { id: 'effects', name: '효과', hint: LOOK_TEXT.effectsCommandHint },
  ];
}

/** 명령 목록의 업데이트 줄(`/업데이트`: 설정의 업데이트 구역). 문서를 고치지 않으므로 늘 켜져 있다. */
export function updateCommandItem(): CommandItem {
  return { id: 'update', name: '업데이트', hint: UPDATE_TEXT.commandHint };
}
