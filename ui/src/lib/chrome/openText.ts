// 처음 화면·여는 중·열기 실패에 보이는 글을 만드는 순수 함수들.
import type { DocStatus, OpenStage } from '../protocol';

// 영문 글자 이름을 읽을 때 받침으로 끝나는 것: 엘, 엠, 엔, 알.
const LATIN_BATCHIM = new Set(['l', 'm', 'n', 'r']);
// 숫자를 읽을 때 받침으로 끝나는 것: 영, 일, 삼, 육, 칠, 팔.
const DIGIT_BATCHIM = new Set(['0', '1', '3', '6', '7', '8']);

/** 이름 끝 글자에 받침이 있는가. 판단할 글자가 없으면 null. */
function batchim(name: string): boolean | null {
  const chars = [...name];
  for (let i = chars.length - 1; i >= 0; i--) {
    const c = chars[i];
    const code = c.codePointAt(0)!;
    if (code >= 0xac00 && code <= 0xd7a3) return (code - 0xac00) % 28 !== 0;
    if (/[0-9]/.test(c)) return DIGIT_BATCHIM.has(c);
    if (/[A-Za-z]/.test(c)) return LATIN_BATCHIM.has(c.toLowerCase());
    // 공백·기호는 건너뛰고 앞 글자를 본다.
  }
  return null;
}

/** 이름 뒤의 조사: "을"이나 "를". 판단할 글자가 없으면 "을(를)". */
export function eulReul(name: string): '을' | '를' | '을(를)' {
  const b = batchim(name);
  return b === null ? '을(를)' : b ? '을' : '를';
}

/** 이름 뒤의 조사: "이"나 "가". 판단할 글자가 없으면 "이(가)". */
export function iGa(name: string): '이' | '가' | '이(가)' {
  const b = batchim(name);
  return b === null ? '이(가)' : b ? '이' : '가';
}

export const failedTitle = (name: string): string => `${name}${eulReul(name)} 열지 못했습니다`;

/** 문서 알약 안의 짧은 상태 글. */
export function pillStatus(s: DocStatus): string {
  if (s.state === 'opening') return '여는 중';
  if (s.state === 'failed') return '열지 못함';
  return `${s.pageCount}쪽`;
}

export function openingStageText(stage: OpenStage): string {
  return stage === 'queued' ? '차례를 기다리는 중' : stage === 'reading' ? '파일을 읽는 중' : '쪽을 나누는 중';
}

/** 열 수 있는 형식 안내(환영 화면의 놓는 자리 아래 줄). hwp·hwpx는 받은 모습 그대로, 마크다운·ODT는 글을 고칠 수 있다. */
export const OPENABLE_TEXT = 'hwp, hwpx를 받은 모습 그대로 엽니다. 마크다운(md)·ODT도 열 수 있습니다';
