// 페이지에 오는 입력 사건을 차례대로 적는다(probe.m이 문서 시작에 넣는다).
(() => {
  const q = (v) => (v === null || v === undefined ? '-' : JSON.stringify(v));
  const say = (t) => window.webkit.messageHandlers.probe.postMessage(t);
  const field = (e) => (e.target instanceof HTMLTextAreaElement ? ` 칸=${q(e.target.value)} ${e.target.selectionStart}~${e.target.selectionEnd}` : ` <${e.target?.nodeName ?? ''}>`);
  for (const t of ['keydown', 'beforeinput', 'input', 'compositionstart', 'compositionupdate', 'compositionend', 'focusin', 'focusout']) {
    window.addEventListener(t, (e) => {
      const more = t === 'keydown' ? ` ${e.key} ${e.code} ${e.keyCode}` : t.startsWith('focus') ? '' : ` ${e.inputType ?? ''} ${q(e.data)}`;
      say(`${t}${more}${e.isComposing ? ' 조합' : ''}${field(e)}`);
    }, true);
  }
})();
