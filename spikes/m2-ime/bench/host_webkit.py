#!/usr/bin/python3.12
"""(가) WebKitGTK 4.1만 쓰는 최소 호스트.

사용: host_webkit.py URL LOGFILE [--preedit default|off|on]
  --preedit off  : wry 0.58.2와 같게 webkit_input_method_context_set_enable_preedit(FALSE)
  --preedit on   : 명시적으로 TRUE
  default        : 아무것도 안 함 (WebKitGTK 기본값)
페이지의 benchSend()가 보낸 JSON 줄을 LOGFILE에 적는다.
"""
import sys, argparse
import gi
gi.require_version('Gtk', '3.0'); gi.require_version('WebKit2', '4.1')
from gi.repository import Gtk, WebKit2, GLib

ap = argparse.ArgumentParser()
ap.add_argument('url'); ap.add_argument('log')
ap.add_argument('--preedit', default='default', choices=['default', 'off', 'on'])
a = ap.parse_args()
logf = open(a.log, 'w', buffering=1)

ucm = WebKit2.UserContentManager()
ucm.register_script_message_handler('log')
def on_msg(_m, res):
    try:
        s = res.get_js_value().to_string()
    except Exception:
        s = res.to_string() if hasattr(res, 'to_string') else str(res)
    logf.write(s + '\n')
ucm.connect('script-message-received::log', on_msg)

wv = WebKit2.WebView.new_with_user_content_manager(ucm)
imc = wv.get_input_method_context()
logf.write('{"host":"webkit-py","webkit":"%d.%d.%d","imc":"%s","preedit_arg":"%s"}\n' % (
    WebKit2.get_major_version(), WebKit2.get_minor_version(), WebKit2.get_micro_version(),
    type(imc).__name__ if imc else None, a.preedit))
if imc is not None and a.preedit != 'default':
    imc.set_enable_preedit(a.preedit == 'on')
if imc is not None:
    # WebKit 쪽 입력기 문맥이 받는 조합 신호도 기록한다
    imc.connect('preedit-changed', lambda c: logf.write('{"host_sig":"preedit-changed","w":%d,"preedit":%s,"cursor":%d}\n' % (GLib.get_real_time()//1000, __import__('json').dumps(c.get_preedit()[0]), c.get_preedit()[2])))
    imc.connect('committed', lambda c, s: logf.write('{"host_sig":"committed","w":%d,"text":%s}\n' % (GLib.get_real_time()//1000, __import__('json').dumps(s))))

win = Gtk.Window(title='ime-bench-webkit')
win.set_default_size(800, 600)
win.add(wv)
win.connect('destroy', Gtk.main_quit)
wv.load_uri(a.url)
win.show_all()
Gtk.main()
