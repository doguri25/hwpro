// 새 메모에 적을 이름(`/설정`의 "메모"). 기본은 비움이고 컴퓨터 계정 이름을 저절로 쓰지 않는다.
import { readStored, writeStored } from '../storage';

const KEY = 'bitgeul.memoAuthor';

export const readMemoAuthorRaw = (): string => readStored(KEY) ?? '';
export const writeMemoAuthor = (name: string): void => writeStored(KEY, name);
/** 문서에 적을 이름: 핵심부가 받지 않는 글자(제어 글자)와 앞뒤 빈칸을 뗀다. */
export const readMemoAuthor = (): string => readMemoAuthorRaw().replace(/[\p{Cc}\uFFFC\uFFFE\uFFFF]/gu, '').trim();
