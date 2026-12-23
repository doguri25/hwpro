// 페이지에 오는 입력 사건을 차례대로 적는다(probe.m이 문서 시작에 넣는다).
(() => {
  const q = (v) => (v === null || v === undefined ? '-' : JSON.stringify(v));
  const say = (t) => window.webkit.messageHandlers.probe.postMessage(t);
  const field = (e) => (e.target instanceof HTMLTextAreaElement ? ` 칸=${q(e.target.value)} ${e.target.selectionStart}~${e.target.selectionEnd}` : ` <${e.target?.nodeName ?? ''}>`);
  for (const t of ['keydown', 'beforeinput', 'input', 'compositionstart', 'compositionupdate', 'compositionend', 'focusin', 'focusout', 'contextmenu', 'pointerdown']) {
    window.addEventListener(t, (e) => {
      const more = t === 'keydown' ? ` ${e.altKey ? '⌥' : ''}${e.metaKey ? '⌘' : ''}${e.key} ${e.code} ${e.keyCode}` : !('data' in e) ? '' : ` ${e.inputType ?? ''} ${q(e.data)}`;
      say(`${t}${more}${e.isComposing ? ' 조합' : ''}${field(e)}`);
    }, true);
  }
  if (!location.protocol.startsWith('http')) return;
  // 앱의 진짜 화면: 새 문서를 만들고, 끝에 종이의 글을 읽는다.
  let asked = false;
  window.begin = () => {
    const make = [...document.querySelectorAll('button')].find((b) => (b.getAttribute('aria-label') ?? b.textContent ?? '').trim() === '새 문서');
    if (!asked && make) {
      asked = true;
      make.click();
    }
    return !!document.querySelector('.scroller .slot svg') && document.activeElement?.getAttribute('aria-label') === '문서 편집';
  };
  window.report = () => `종이=${q([...document.querySelectorAll('.scroller .slot[data-page="0"] svg text')].map((t) => t.textContent).join(''))} 미리=${q(document.querySelector('.overlay .preview')?.textContent)} 초점=<${document.activeElement?.nodeName}>`;
})();
