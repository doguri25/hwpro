// Chromium(Playwright)에서 같은 ime.html을 띄우고 CDP Input.imeSetComposition / Input.insertText로 조합을 흉내 낸다.
// 사용: node chromium_ime.js OUTDIR
const { chromium } = require('playwright');
const fs = require('fs');
const path = require('path');
const out = process.argv[2] || 'chromium-out';
fs.mkdirSync(out, { recursive: true });
const page_url = 'file://' + path.join(__dirname, 'ime.html');

// 두벌식 "한글 " 을 IME가 내는 순서로 흉내: 조합 갱신(ㅎ,하,한) → 'r' 입력 때 '한' 확정 + 'ㄱ' 조합 시작 → ...
async function scenario(cdp, page, log) {
  const set = (t) => cdp.send('Input.imeSetComposition', { text: t, selectionStart: t.length, selectionEnd: t.length });
  const commit = (t) => cdp.send('Input.insertText', { text: t });
  const mark = (s) => log.push({ step: s, w: Date.now() });
  mark('S1_hangeul');
  await set('ㅎ'); await set('하'); await set('한');
  await commit('한');
  await set('ㄱ'); await set('그'); await set('글');
  await commit('글');
  await page.keyboard.press('Space');
  mark('S2_bs_in_comp');
  await set('ㅎ'); await set('하'); await set('한'); await commit('한'); await set('ㄱ');
  await set(''); // 조합 중 Backspace로 'ㄱ'이 지워져 조합이 끝나는 것을 흉내 (빈 조합)
  await page.keyboard.press('Backspace');
  mark('S3_enter_in_comp');
  await set('ㅎ'); await set('하'); await commit('하'); await page.keyboard.press('Enter');
  mark('S4_blur_in_comp');
  await set('ㅎ'); await set('하');
  await page.mouse.click(100, 145); // 'other' 칸
  await page.waitForTimeout(100);
  mark('S5_keyboard_type_hangul');
  await page.focus(new URL(page.url()).searchParams.get('mode') === 'ce' ? '#ce' : '#ta');
  await page.keyboard.type('한글'); // Playwright는 한글을 keydown 없이 insertText로 넣는다
  mark('S6_ctrl_keys');
  await set('하'); await page.keyboard.press('Control+b'); await page.waitForTimeout(50);
  mark('done');
}

(async () => {
  const browser = await chromium.launch();
  const results = {};
  for (const q of ['mode=ta', 'mode=ce', 'mode=ta&clear=input']) {
    const page = await browser.newPage();
    const log = [];
    await page.exposeFunction('__benchLog', (line) => log.push(JSON.parse(line)));
    await page.goto(page_url + '?' + q);
    await page.waitForTimeout(200);
    await page.click(q.includes('ce') ? '#ce' : '#ta');
    const cdp = await page.context().newCDPSession(page);
    await scenario(cdp, page, log);
    await page.waitForTimeout(200);
    log.sort((a, b) => (a.w || 0) - (b.w || 0));
    results[q] = log;
    const d = path.join(out, q.replace(/[=&]/g, '_')); fs.mkdirSync(d, { recursive: true }); const f = path.join(d, 'events.jsonl');
    fs.writeFileSync(f, log.map((x) => JSON.stringify(x)).join('\n') + '\n');
    console.log('wrote', f, log.length);
    await page.close();
  }
  await browser.close();
})();
