// 견본 자료: 시안에 있는 글 그대로. 문서를 여는 기능이 생기기 전까지 껍데기를 채운다.
import type { PillDoc } from '../lib/chrome/DocPills.svelte';
import type { Glyph } from '../lib/stage/Stage.svelte';

export const demoDocs: PillDoc[] = [
  { id: 'd1', name: '방과후학교 운영 계획 제출 안내.hwp', status: '방금 저장했습니다', detail: '1쪽 · 방금 저장했습니다' },
  { id: 'd2', name: '강좌 편성표.hwpx', status: '녹음 중', activity: 'rec', detail: '2쪽 · 녹음 중 03:12' },
  { id: 'd3', name: '운영 협의회 메모.md', detail: '1쪽 · 어제 고침' },
];

/** 공문 한 쪽을 흉내 낸 종이 내용. 480px 폭 기준의 절대 위치 HTML. */
export const gongmunHtml = `
<div class="gm">
  <div class="org">가람교육지원청</div>
  <div class="meta" style="top: calc(94 * var(--u))"><span class="k">수신</span><span>새솔초등학교장</span></div>
  <div class="meta" style="top: calc(119 * var(--u))"><span class="k">(경유)</span></div>
  <div class="meta bold" style="top: calc(144 * var(--u))"><span class="k">제목</span><span>방과후학교 운영 계획 제출 안내</span></div>
  <div class="title-rule"></div>
  <div class="body" style="top: calc(185 * var(--u))">
    <p>1. 관련: 가람교육지원청 초등교육과-1234(2026. 11. 20.)</p>
    <p>2. 2027학년도 방과후학교 운영 계획을 아래와 같이 제출하여 주시기 바랍니다.</p>
    <p class="ind">가. 제출 기한: 2026. 12. 18.(금)</p>
    <p class="ind">나. 제출 방법: 업무관리시스템 공문 회신</p>
    <p class="ind">다. 제출 서류: 운영 계획서 1부, 강좌 편성표 1부</p>
    <p>3. 기한 내 제출이 어려운 경우 사전에 담당 부서로 알려 주시기 바랍니다.</p>
    <div class="att" style="margin-top: calc(14 * var(--u)); line-height: 1"><span class="k">붙임</span><div><p>1. 방과후학교 운영 계획서 서식 1부.</p><p class="i">2. 강좌 편성표 서식 1부.&nbsp; 끝.</p></div></div>
  </div>
  <div class="sign">가람교육지원청교육장</div>
  <div class="foot-rule"></div>
  <div class="foot" style="top: calc(594 * var(--u))"><span>기안 <b>주무관</b></span><span style="margin-left: calc(24 * var(--u))">검토 <b>장학사</b></span><span style="margin-left: calc(24 * var(--u))">결재 <b>초등교육과장</b></span></div>
  <div class="foot" style="top: calc(615 * var(--u))"><span>시행 <b>초등교육과-1301 (2026. 12. 1.)</b></span><span style="margin-left: calc(6 * var(--u))">접수</span></div>
  <div class="foot" style="top: calc(636 * var(--u))"><span>우 00000 <b>가람시 새솔로 100</b></span><span>전화 000-000-0000</span><span>공개 구분 <b>공개</b></span></div>
</div>`;

/** 종이 옆에 바뀐 곳 표시를 놓을 위치(480px 폭 기준). */
export const demoMarks = [233, 308];

export const demoHistory = ['10분 전', '1시간 전', '어제'];

export const docGlyphs: Glyph[] = [
  { text: '방과후학교', size: 205, left: -105, top: -110, vertical: true, lineHeight: 172 },
  { text: '1/3', size: 246, right: 36, bottom: -2 },
];
export const emptyGlyphs: Glyph[] = [{ text: '빛글', size: 430, left: -32, top: 575, vertical: true, lineHeight: 270 }];
