// 눈에 보이지 않는 글자를 찾는다. 띠와 카드가 그 자리에 적는 것(SendCard)과 곧장 보내도 되는지 가리는 것(pickedOnly)이 같은 목록을 본다.

/** 핵심부 `link::is_hidden`과 같다. 이모지를 잇는 U+200D는 보이는 글이라 뺀다. */
const HIDDEN = '\\u00ad\\u034f\\u061c\\u115f\\u1160\\u180b-\\u180f\\u200b\\u200c\\u200e\\u200f\\u2028-\\u202e\\u2060-\\u206f\\u3164\\ufeff\\uffa0\\ufff0-\\ufffb\\u{e0000}-\\u{e0fff}';
const SPLIT = new RegExp(`(〔[^〔〕]{1,12}〕|(?:[${HIDDEN}]|\\u200d(?!\\p{Extended_Pictographic}))+)`, 'u');

/** 가린 자리표, 보이지 않는 글자, 그대로인 글로 나눈다. */
export const pieces = (text: string) => text.split(SPLIT).map((t, i) => ({ t, kind: i % 2 === 0 ? 'plain' : t[0] === '〔' ? 'masked' : 'hidden' }));

/** 보이지 않는 글자의 수. */
export const veiled = (text: string): number => pieces(text).reduce((n, p) => n + (p.kind === 'hidden' ? [...p.t].length : 0), 0);
