// 입력 막대의 세 가지 방식. 첫 글자로 가른다.
//  - 그냥 쓰면 AI에게 고쳐 달라는 말(edit)
//  - "/" 로 시작하면 명령(command)
//  - 따옴표로 시작하면 찾기(find)
import { FIND_GUIDE, REPLACE_GUIDE, REPLACE_LABEL } from '../find/findText';
import { FORMAT_TEXT } from '../format/formatText';
import type { CommandItem } from './commandList';

export type InputMode = 'edit' | 'command' | 'find';

const QUOTES = ['"', '“', '”', "'", '‘', '’'];

export function detectMode(text: string): InputMode {
  const c = text.trimStart()[0];
  if (c === '/') return 'command';
  if (c && QUOTES.includes(c)) return 'find';
  return 'edit';
}

/** 방식 표시용 접두(/, 따옴표)를 뺀 본문. 찾기는 닫는 따옴표도 뺀다. */
export function stripPrefix(text: string, mode: InputMode): string {
  const t = text.trimStart();
  if (mode === 'command') return t.slice(1).trim();
  if (mode === 'find') {
    const body = t.slice(1);
    return QUOTES.includes(body.slice(-1)) ? body.slice(0, -1) : body;
  }
  return text.trim();
}

export const modeInfo: Record<InputMode, { label: string; placeholder: string; guide: string }> = {
  edit: {
    label: '고치기',
    placeholder: '고칠 내용을 적으세요',
    guide: '적은 말대로 AI가 고칠 곳을 보여 줍니다. Enter로 보내고, 보낼 글은 Shift+Enter로 봅니다.',
  },
  command: {
    label: '명령',
    placeholder: FORMAT_TEXT.placeholder,
    guide: '명령입니다. Enter로 실행합니다.',
  },
  find: {
    label: '찾기',
    placeholder: '찾을 말을 따옴표 안에 적으세요',
    guide: FIND_GUIDE,
  },
};

/** 찾기 방식 중 바꾸기(`"찾을 말" "바꿀 말"`)일 때의 이름표와 안내. */
export const replaceInfo = { label: REPLACE_LABEL, guide: REPLACE_GUIDE };

/**
 * 명령 목록의 범위. `para`(Alt+T)는 문단 명령만: 정렬·줄 간격·들여쓰기·여백·문단 간격·번호·글머리표·수준·스타일과
 * 스타일 후보 줄, 마크다운의 종류 줄. 글자 명령과 `/그림`은 뺀다.
 */
export type CommandScope = 'all' | 'para';

const PARA_COMMANDS = new Set([
  '왼쪽', '가운데', '오른쪽', '양쪽', '배분', '나눔', '줄간격', '들여쓰기', '왼여백', '오른여백', '문단위', '문단아래',
  '글머리표', '번호', '수준', '스타일',
]);

export function scopeItems(items: CommandItem[], scope: CommandScope): CommandItem[] {
  if (scope === 'all') return items;
  return items.filter((it) => it.always || it.id.startsWith('block:') || (it.id.startsWith('cmd:') && PARA_COMMANDS.has(it.id.slice(4))) || it.id.startsWith('arg:스타일:'));
}
