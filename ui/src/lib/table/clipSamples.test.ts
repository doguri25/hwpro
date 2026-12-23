// 다른 프로그램이 클립보드에 싣는 흔한 꼴(글 + HTML)과 바라는 칸을 한곳에 모은다. 새 꼴을 만나면 여기에 한 줄 더한다.
// 한 가지 규칙만 보는 시험은 cellClip.test.ts에 있다. 꼴은 공개 소스와 알려진 바를 따라 줄여 적었고, 그 프로그램들에서 직접 복사해
// 온 것은 아니다.
import { expect, test } from 'vitest';
import { readClip } from './cellClip';

const wrap = (body: string, head = '') => `<html><head><meta charset="utf-8">${head}</head><body>\r\n<!--StartFragment-->${body}<!--EndFragment-->\r\n</body></html>`;

// ---- 프로그램마다의 HTML ----
/** 엑셀: 칸은 xl 클래스, 끝에 칸 폭만 적은 숨은 줄. */
const excel = (rows: string) =>
  wrap(
    `<table border=0 cellpadding=0 cellspacing=0 width=144 style='border-collapse:collapse;width:108pt'>\r\n <col width=72 span=2 style='width:54pt'>\r\n${rows} <![if supportMisalignedColumns]>\r\n <tr height=0 style='display:none'>\r\n  <td width=72 style='width:54pt'></td>\r\n  <td width=72 style='width:54pt'></td>\r\n </tr>\r\n <![endif]>\r\n</table>`,
    '<style><!--table\r\n\t{mso-displayed-decimal-separator:"\\.";}\r\ntd\r\n\t{white-space:nowrap;}--></style>',
  );
/** 구글 시트: 여러 칸은 google-sheets-html-origin 안의 표, 칸 하나는 표가 아니라 span. */
const sheets = (rows: string) =>
  `<meta charset='utf-8'><google-sheets-html-origin><style type="text/css"><!--td {border: 1px solid #cccccc;}br {mso-data-placement:same-cell;}--></style><table xmlns="http://www.w3.org/1999/xhtml" cellspacing="0" cellpadding="0" dir="ltr" border="1" data-sheets-root="1" data-sheets-baot="1"><colgroup><col width="100"/><col width="100"/></colgroup><tbody>${rows}</tbody></table></google-sheets-html-origin>`;
const sheetsOne = (inner: string) => `<meta charset='utf-8'><style type="text/css"><!--td {border: 1px solid #cccccc;}br {mso-data-placement:same-cell;}--></style><span style="font-size:10pt;font-family:Arial;" data-sheets-root="1">${inner}</span>`;
/** 리브레오피스 칼크. */
const calc = (rows: string) =>
  `<!DOCTYPE html>\n<html>\n<head>\n\t<meta http-equiv="content-type" content="text/html; charset=utf-8"/>\n\t<title></title>\n\t<style type="text/css">\n\t\tbody,div,table,thead,tbody,tfoot,tr,th,td,p { font-family:"Liberation Sans"; font-size:x-small }\n\t</style>\n</head>\n<body>\n<table cellspacing="0" border="0">\n\t<colgroup span="2" width="85"></colgroup>\n${rows}</table>\n</body>\n</html>\n`;
/** 워드: 칸마다 MsoNormal 문단. */
const p = (t: string) => `<p class=MsoNormal align=left style='margin-bottom:0cm'><span lang=EN-US>${t}<o:p></o:p></span></p>`;
const word = (rows: string) => wrap(`<table class=MsoTableGrid border=1 cellspacing=0 cellpadding=0 style='border-collapse:collapse;border:none'>\r\n${rows}</table>\r\n\r\n<p class=MsoNormal><span lang=EN-US><o:p>&nbsp;</o:p></span></p>`);
/** 한컴오피스 한글: 칸마다 HStyle0 문단. */
const hp = (t: string) => `<P CLASS=HStyle0 STYLE='line-height:100%;'><SPAN STYLE='font-family:"함초롬바탕";line-height:100%'>${t}</SPAN></P>`;
const hangul = (rows: string) => `<HTML>\r\n<HEAD>\r\n<STYLE type="text/css">\r\n<!--\r\np.HStyle0 {font-size:10.0pt;}\r\n-->\r\n</STYLE>\r\n</HEAD>\r\n<BODY>\r\n<!--StartFragment-->\r\n<TABLE border="1" cellspacing="0" cellpadding="0" style='border-collapse:collapse;border:none;'>\r\n${rows}</TABLE>\r\n<!--EndFragment-->\r\n</BODY>\r\n</HTML>`;
const hd = (t: string, span = '') => `\t<TD${span} valign="middle" style='width:85px;height:26px;'>\r\n\t${hp(t)}\r\n\t</TD>\r\n`;
/** 브라우저: 고른 곳을 style을 붙여 싣는다. */
const web = (rows: string) => `<meta charset='utf-8'><table style="border-collapse: collapse; color: rgb(17, 17, 17);"><tbody>${rows}</tbody></table>`;

/** 바라는 것: 칸 묶음이면 줄마다의 칸, 묶음이 아니면 붙일 글. */
type Sample = [program: string, what: string, text: string, html: string, want: string[][] | string];
const SAMPLES: Sample[] = [
  ['엑셀', '여러 칸(빈칸이 섞임)', '품목\t수량\r\n연필\t\r\n', excel(` <tr height=22>\r\n  <td height=22 class=xl65>품목</td>\r\n  <td class=xl65>수량</td>\r\n </tr>\r\n <tr height=22>\r\n  <td class=xl65>연필</td>\r\n  <td class=xl65></td>\r\n </tr>\r\n`), [['품목', '수량'], ['연필', '']]],
  ['엑셀', '칸 안 줄바꿈과 큰따옴표', '"목표\n""과제"""\t비고\r\n1\t2\r\n', excel(` <tr>\r\n  <td class=xl66>목표<br>\r\n    &quot;과제&quot;</td>\r\n  <td>비고</td>\r\n </tr>\r\n <tr>\r\n  <td align=right>1</td>\r\n  <td align=right>2</td>\r\n </tr>\r\n`), [['목표\n"과제"', '비고'], ['1', '2']]],
  ['엑셀', '합친 칸', '합계\t\r\n1\t2\r\n', excel(' <tr>\r\n  <td colspan=2 class=xl65>합계</td>\r\n </tr>\r\n <tr>\r\n  <td>1</td>\r\n  <td>2</td>\r\n </tr>\r\n'), [['합계', ''], ['1', '2']]],
  ['엑셀', '칸 하나', '값\r\n', excel(' <tr>\r\n  <td height=22>값</td>\r\n </tr>\r\n'), '값'],
  ['엑셀', '줄바꿈이 든 칸 하나', '"목표\n과제"\r\n', excel(' <tr>\r\n  <td height=44>목표<br>\r\n    과제</td>\r\n </tr>\r\n'), '목표\n과제'],
  ['엑셀', '한 열(HTML 없이 글만)', '10\r\n20\r\n', '', '10\n20\n'],

  ['구글 시트', '여러 칸(칸 안 줄바꿈)', '"목표\n과제"\t비고\n1\t2', sheets('<tr style="height:21px;"><td style="padding:2px 3px;">목표<br/>과제</td><td>비고</td></tr><tr><td style="text-align:right;">1</td><td>2</td></tr>'), [['목표\n과제', '비고'], ['1', '2']]],
  ['구글 시트', '합친 칸', '합계\t\n1\t2', sheets('<tr><td rowspan="1" colspan="2">합계</td></tr><tr><td>1</td><td>2</td></tr>'), [['합계', ''], ['1', '2']]],
  ['구글 시트', '칸 하나', '값', sheetsOne('값'), '값'],
  ['구글 시트', '줄바꿈이 든 칸 하나', '"목표\n과제"', sheetsOne('목표<br/>과제'), '목표\n과제'],
  ['구글 시트', '줄바꿈과 큰따옴표가 든 칸 하나', '"그는 ""가자""\n했다"', sheetsOne('그는 &quot;가자&quot;<br/>했다'), '그는 "가자"\n했다'],

  ['리브레오피스', '여러 칸', '품목\t수량\n연필\t3\n', calc('\t<tr>\n\t\t<td height="17" align="left">품목</td>\n\t\t<td align="left">수량</td>\n\t</tr>\n\t<tr>\n\t\t<td height="17" align="left">연필</td>\n\t\t<td align="right" sdval="3" sdnum="1042;">3</td>\n\t</tr>\n'), [['품목', '수량'], ['연필', '3']]],
  ['리브레오피스', '칸 안 줄바꿈(글에는 빈칸으로 온다)', '목표 과제\t비고\n1\t2\n', calc('\t<tr>\n\t\t<td height="33" align="left">목표<br>과제</td>\n\t\t<td align="left">비고</td>\n\t</tr>\n\t<tr>\n\t\t<td align="right">1</td>\n\t\t<td align="right">2</td>\n\t</tr>\n'), [['목표\n과제', '비고'], ['1', '2']]],
  ['리브레오피스', '칸 하나', '값', calc('\t<tr>\n\t\t<td height="17" align="left">값</td>\n\t</tr>\n'), '값'],

  ['워드', '여러 칸', '품목\t수량\r\n연필\t3\r\n', word(`<tr><td width=300 valign=top>${p('품목')}</td><td width=300 valign=top>${p('수량')}</td></tr><tr><td>${p('연필')}</td><td>${p('3')}</td></tr>`), [['품목', '수량'], ['연필', '3']]],
  ['워드', '문단이 둘인 칸과 빈칸', '목표\r\n과제\t비고\r\n1\t\r\n', word(`<tr><td>${p('목표')}\r\n${p('과제')}</td><td>${p('비고')}</td></tr><tr><td>${p('1')}</td><td>${p('&nbsp;')}</td></tr>`), [['목표\n과제', '비고'], ['1', '']]],
  ['워드', '합친 칸과 칸 폭 줄', '제목\t비고\r\n1\t2\t3\r\n', word(`<tr><td colspan=2>${p('제목')}</td><td>${p('비고')}</td></tr><tr><td>${p('1')}</td><td>${p('2')}</td><td>${p('3')}</td></tr><![if !supportMisalignedColumns]><tr height=0><td width=80 style='border:none'></td><td width=80 style='border:none'></td><td width=80 style='border:none'></td></tr><![endif]>`), [['제목', '', '비고'], ['1', '2', '3']]],
  ['워드', '번호 목록(표가 아니다)', '1.\t목적\r\n2.\t범위\r\n', wrap(`${p('1.<span>&nbsp;&nbsp;</span>목적')}${p('2.<span>&nbsp;&nbsp;</span>범위')}`), '1.\t목적\n2.\t범위\n'],

  ['웹', '여느 표', '품목\t수량\n연필\t3', web('<tr><th style="text-align: left;">품목</th><th>수량</th></tr><tr><td>연필</td><td>3</td></tr>'), [['품목', '수량'], ['연필', '3']]],
  ['웹', '빈 첫 칸과 줄을 합친 칸', '1월\t2월\n매출\t10\t20\n30\t40', web('<tr><th></th><th>1월</th><th>2월</th></tr><tr><td rowspan="2">매출</td><td>10</td><td>20</td></tr><tr><td>30</td><td>40</td></tr>'), [['', '1월', '2월'], ['매출', '10', '20'], ['', '30', '40']]],
  ['웹', '칸 안의 문단', '목표\n\n과제\t비고', web('<tr><td><p>목표</p><p>과제</p></td><td>비고</td></tr>'), [['목표\n과제', '비고']]],
  ['웹', 'flex 상자 안의 span(값이 붙지 않는다)', '12\n34\t서울', web('<tr><td><div style="display: flex; gap: 4px;"><span>12</span><span>34</span></div></td><td>서울</td></tr>'), [['12\n34', '서울']]],
  ['웹', '이름 옆의 작은 이름표(inline-flex div)', '이름\t상태\n홍길동 신규\t재직\n비고\n둘\t없음', web('<tr><th>이름</th><th>상태</th></tr><tr><td>홍길동 <div style="display: inline-flex; padding: 2px;">신규</div></td><td>재직</td></tr><tr><td>비고<br>둘</td><td>없음</td></tr>'), [['이름', '상태'], ['홍길동 신규', '재직'], ['비고\n둘', '없음']]],
  ['웹', '이름 옆의 작은 이름표(파이어폭스: style이 없어 글만 바르다)', '홍길동 신규\t재직', '<table><tbody><tr><td>홍길동 <div class="tag">신규</div></td><td>재직</td></tr></tbody></table>', [['홍길동 신규', '재직']]],
  ['웹', '표와 글이 섞인 곳', '머리\n1\t2', `<meta charset='utf-8'><p>머리</p>${web('<tr><td>1</td><td>2</td></tr>')}`, '머리\n1\t2'],
  ['웹', '큰따옴표로 묶은 여러 줄 글(칸이 아니다)', '"여러분, 반갑습니다.\n시작하겠습니다."', '<meta charset=\'utf-8\'><p>"여러분, 반갑습니다.<br>시작하겠습니다."</p>', '"여러분, 반갑습니다.\n시작하겠습니다."'],

  ['한컴', '여러 칸(글은 칸마다 한 줄)', '품목\r\n수량\r\n연필\r\n3\r\n', hangul(`<TR>\r\n${hd('품목')}${hd('수량')}</TR>\r\n<TR>\r\n${hd('연필')}${hd('3')}</TR>\r\n`), [['품목', '수량'], ['연필', '3']]],
  ['한컴', '합친 칸과 빈칸', '제목\r\n1\r\n\r\n', hangul(`<TR>\r\n${hd('제목', ' colspan="2"')}</TR>\r\n<TR>\r\n${hd('1')}${hd('&nbsp;')}</TR>\r\n`), [['제목', ''], ['1', '']]],

  ['메모장', '탭으로 나눈 글', '1\t2\r\n3\t4', '', [['1', '2'], ['3', '4']]],
  ['메모장', '들여쓴 여느 글', '첫 줄\n\t들여쓴 줄', '', '첫 줄\n\t들여쓴 줄'],
];

for (const [program, what, text, html, want] of SAMPLES) {
  test(`${program}: ${what}`, () => {
    const got = readClip({ text, html }, null);
    if (typeof want === 'string') expect(got).toEqual({ text: want, block: null });
    else expect(got.block).toEqual(want);
  });
}
