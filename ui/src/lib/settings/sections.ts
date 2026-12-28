// `/설정` 섬의 구역 목록. 첫 바퀴 P0은 빈 목록만 둔다. 기능 과제가 한 줄씩 더한다:
//   A3: { id: 'wipe', title: '빛글과 데이터 모두 제거', component: WipeSection }
//   D1: { id: 'key', title: 'API 키', component: KeySection }
//   E2: { id: 'model', title: '음성 모델', component: ModelSection } (넣음)
//   R3b: { id: 'words', title: '녹음 낱말', component: WordsSection } (넣음)
//   U3: { id: 'update', title: '업데이트', component: UpdateSection } (넣음)
//   { id: 'memo', title: '메모', component: MemoSection } (넣음)
//   { id: 'defaults', title: '기본 앱', component: DefaultsSection } (넣음)
//   { id: 'storage', title: '이 컴퓨터에 두는 것', component: StorageSection } (넣음)
//   L1: { id: 'licenses', title: '쓴 꾸러미와 허가서', component: LicensesSection } (넣음)
// 구역 컴포넌트는 props 없이 그려진다(필요한 것은 스스로 `backend`에서 읽는다). 경로는 보이지 않는다(이름·크기만).
import type { Component } from 'svelte';
import LookSection from './LookSection.svelte';
import { LOOK_TEXT } from '../theme/lookText';
import KeySection from './KeySection.svelte';
import ModelSection from './ModelSection.svelte';
import WordsSection from './WordsSection.svelte';
import { WORDS_TEXT } from './wordsText';
import { MODEL_TEXT } from './modelText';
import { KEY_TEXT } from './keyText';
import UpdateSection from './UpdateSection.svelte';
import { UPDATE_TEXT } from '../update/updateText';
import DefaultsSection from './DefaultsSection.svelte';
import { DEFAULTS_TEXT } from '../defaults/defaultsText';
import StorageSection from './StorageSection.svelte';
import { STORAGE_TEXT } from './storageText';
import WipeSection from './WipeSection.svelte';
import LicensesSection from './LicensesSection.svelte';
import MemoSection from './MemoSection.svelte';
import { MEMO_TEXT } from '../memo/memoText';
import { LICENSES_TEXT } from './licensesText';
import { WIPE_TEXT } from './wipeText';

export interface SettingsSection {
  /** 고유한 영어 낱말(시험·`aria` id에 쓴다). */
  id: string;
  /** 구역 제목(화면 글). */
  title: string;
  component: Component;
}

export const SETTINGS_SECTIONS: SettingsSection[] = [
  { id: 'look', title: LOOK_TEXT.title, component: LookSection },
  { id: 'key', title: KEY_TEXT.title, component: KeySection },
  { id: 'model', title: MODEL_TEXT.title, component: ModelSection },
  { id: 'words', title: WORDS_TEXT.title, component: WordsSection },
  { id: 'memo', title: MEMO_TEXT.commandName, component: MemoSection },
  { id: 'update', title: UPDATE_TEXT.title, component: UpdateSection },
  { id: 'defaults', title: DEFAULTS_TEXT.title, component: DefaultsSection },
  { id: 'storage', title: STORAGE_TEXT.title, component: StorageSection },
  { id: 'wipe', title: WIPE_TEXT.title, component: WipeSection },
  { id: 'licenses', title: LICENSES_TEXT.title, component: LicensesSection },
];

export const SETTINGS_TEXT = {
  title: '설정',
  empty: '아직 설정할 것이 없습니다.',
  close: '설정 닫기',
} as const;
