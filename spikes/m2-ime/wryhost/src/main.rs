//! (나) 앱과 같은 wry 0.58.2 + tao 0.38.0으로 만든 최소 창.
//!
//! 사용: ime-wryhost URL LOGFILE
//! 환경 변수
//!   PREEDIT=keep|on|off  wry가 끈 조합 미리보기를 그대로 둘지(keep, 기본), 다시 켤지(on), 다시 끌지(off)
//!   OWNIM=1              WebKit의 입력기 연결을 떼고, 창에 GtkIMMulticontext를 직접 붙여
//!                        preedit-changed / commit 을 window.__ownIme({...}) 로 페이지에 넘긴다.
//! 페이지의 window.ipc.postMessage(줄)는 LOGFILE에 적는다.
//! 페이지가 "CARET x y w h" 를 보내면 (OWNIM일 때) 입력기 커서 자리로 설정한다.
use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use gtk::prelude::*;
use tao::{
  dpi::LogicalSize,
  event::{Event, WindowEvent},
  event_loop::{ControlFlow, EventLoopBuilder},
  platform::unix::WindowExtUnix,
  window::WindowBuilder,
};
use webkit2gtk::{InputMethodContextExt, WebViewExt};
use wry::{WebViewBuilder, WebViewBuilderExtUnix, WebViewExtUnix};

fn now_ms() -> u128 {
  SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis()
}
fn js_str(s: &str) -> String {
  let mut o = String::from("\"");
  for c in s.chars() {
    match c {
      '"' => o.push_str("\\\""),
      '\\' => o.push_str("\\\\"),
      '\n' => o.push_str("\\n"),
      c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
      c => o.push(c),
    }
  }
  o.push('"');
  o
}

#[derive(Debug)]
enum UserEv {
  Caret(i32, i32, i32, i32),
  Reset,
}

fn main() {
  let args: Vec<String> = std::env::args().collect();
  let url = args.get(1).expect("URL").clone();
  let log = Arc::new(Mutex::new(File::create(args.get(2).expect("LOGFILE")).unwrap()));
  let preedit = std::env::var("PREEDIT").unwrap_or_else(|_| "keep".into());
  let own_im = std::env::var("OWNIM").map(|v| v == "1").unwrap_or(false);
  let w = |l: &Arc<Mutex<File>>, s: String| {
    let mut f = l.lock().unwrap();
    let _ = writeln!(f, "{}", s);
    let _ = f.flush();
  };

  let event_loop = EventLoopBuilder::<UserEv>::with_user_event().build();
  let proxy = event_loop.create_proxy();
  let window = WindowBuilder::new()
    .with_title("ime-bench-wry")
    .with_inner_size(LogicalSize::new(800.0, 600.0))
    .build(&event_loop)
    .unwrap();

  let log_ipc = log.clone();
  let vbox = window.default_vbox().unwrap();
  // file:// 주소는 wry IPC가 http::Uri로 못 읽어 메시지를 버린다(webkitgtk/mod.rs:737-744).
  // 앱(tauri://localhost)처럼 사용자 정의 프로토콜로 bench 디렉터리를 내준다: bench://localhost/ime.html?...
  let root = std::env::var("BENCH_ROOT").unwrap_or_else(|_| ".".into());
  let webview = WebViewBuilder::new()
    .with_custom_protocol("bench".into(), move |_id, req| {
      let path = req.uri().path().trim_start_matches('/').to_string();
      let body = std::fs::read(format!("{}/{}", root, path)).unwrap_or_default();
      wry::http::Response::builder()
        .header("Content-Type", "text/html; charset=utf-8")
        .body(std::borrow::Cow::Owned(body))
        .unwrap()
    })
    .with_url(&url)
    .with_ipc_handler(move |req| {
      let body = req.body();
      if body == "RESET" {
        let _ = proxy.send_event(UserEv::Reset);
        return;
      }
      if let Some(rest) = body.strip_prefix("CARET ") {
        let v: Vec<i32> = rest.split(' ').filter_map(|x| x.parse::<f64>().ok().map(|f| f as i32)).collect();
        if v.len() == 4 {
          let _ = proxy.send_event(UserEv::Caret(v[0], v[1], v[2], v[3]));
        }
        return;
      }
      let mut f = log_ipc.lock().unwrap();
      let _ = writeln!(f, "{}", body);
      let _ = f.flush();
    })
    .build_gtk(vbox)
    .unwrap();
  let wk = webview.webview();
  let webview = Rc::new(webview);

  // wry가 build 안에서 set_enable_preedit(false)를 이미 불렀다 (webkitgtk/mod.rs:433-436).
  let imc = wk.input_method_context();
  w(&log, format!(
    "{{\"host\":\"wry-0.58.2\",\"imc\":{},\"preedit_arg\":\"{}\",\"ownim\":{}}}",
    js_str(&format!("{:?}", imc.as_ref().map(|c| c.type_().name()))), preedit, own_im
  ));
  if let Some(imc) = &imc {
    match preedit.as_str() {
      "on" => imc.set_enable_preedit(true),
      "off" => imc.set_enable_preedit(false),
      _ => {}
    }
    let l1 = log.clone();
    imc.connect_preedit_changed(move |c| {
      // 바인딩이 get_preedit을 감싸지 않아 ffi로 직접 부른다.
      let (t, cur) = unsafe {
        use gtk::glib::translate::ToGlibPtr;
        let mut text: *mut std::os::raw::c_char = std::ptr::null_mut();
        let mut cur: u32 = 0;
        webkit2gtk::ffi::webkit_input_method_context_get_preedit(c.to_glib_none().0, &mut text, std::ptr::null_mut(), &mut cur);
        let t = if text.is_null() { String::new() } else { std::ffi::CStr::from_ptr(text).to_string_lossy().into_owned() };
        if !text.is_null() { gtk::glib::ffi::g_free(text as *mut _); }
        (t, cur)
      };
      let mut f = l1.lock().unwrap();
      let _ = writeln!(f, "{{\"host_sig\":\"preedit-changed\",\"w\":{},\"preedit\":{},\"cursor\":{}}}", now_ms(), js_str(&t), cur);
    });
    let l2 = log.clone();
    imc.connect_committed(move |_, s| {
      let mut f = l2.lock().unwrap();
      let _ = writeln!(f, "{{\"host_sig\":\"committed\",\"w\":{},\"text\":{}}}", now_ms(), js_str(s));
    });
  }

  let own: Rc<RefCell<Option<gtk::IMMulticontext>>> = Rc::new(RefCell::new(None));
  if own_im {
    // WebKit의 입력기 연결을 뗀다: 웹뷰는 글쇠를 입력기 없이 DOM keydown으로만 받는다.
    wk.set_input_method_context(None::<&webkit2gtk::InputMethodContext>);
    let gw = window.gtk_window().clone();
    let im = gtk::IMMulticontext::new();
    im.set_client_window(gw.window().as_ref());
    im.set_use_preedit(true);
    let (wv1, l1) = (webview.clone(), log.clone());
    im.connect_preedit_start(move |_| {
      let _ = writeln!(l1.lock().unwrap(), "{{\"host_sig\":\"own-preedit-start\",\"w\":{}}}", now_ms());
      let _ = wv1.evaluate_script("window.__ownIme&&__ownIme({type:'start'})");
    });
    let (wv2, l2) = (webview.clone(), log.clone());
    im.connect_preedit_changed(move |c| {
      let (text, _attrs, cur) = c.preedit_string();
      let _ = writeln!(l2.lock().unwrap(), "{{\"host_sig\":\"own-preedit-changed\",\"w\":{},\"preedit\":{},\"cursor\":{}}}", now_ms(), js_str(&text), cur);
      let _ = wv2.evaluate_script(&format!("window.__ownIme&&__ownIme({{type:'preedit',text:{},cursor:{}}})", js_str(&text), cur));
    });
    let (wv3, l3) = (webview.clone(), log.clone());
    im.connect_preedit_end(move |_| {
      let _ = writeln!(l3.lock().unwrap(), "{{\"host_sig\":\"own-preedit-end\",\"w\":{}}}", now_ms());
      let _ = wv3.evaluate_script("window.__ownIme&&__ownIme({type:'end'})");
    });
    let (wv4, l4) = (webview.clone(), log.clone());
    im.connect_commit(move |_, s| {
      let _ = writeln!(l4.lock().unwrap(), "{{\"host_sig\":\"own-commit\",\"w\":{},\"text\":{}}}", now_ms(), js_str(s));
      let _ = wv4.evaluate_script(&format!("window.__ownIme&&__ownIme({{type:'commit',text:{}}})", js_str(s)));
    });
    // 입력기가 주변 글을 물어보면 비어 있다고 답한다 (한글 입력기는 거의 쓰지 않는다).
    im.connect_retrieve_surrounding(|c| {
      c.set_surrounding("", 0);
      true
    });
    let im_k = im.clone();
    gw.connect_key_press_event(move |_, ev| {
      if im_k.filter_keypress(ev) { glib_stop() } else { glib_proceed() }
    });
    let im_r = im.clone();
    gw.connect_key_release_event(move |_, ev| {
      if im_r.filter_keypress(ev) { glib_stop() } else { glib_proceed() }
    });
    let im_fi = im.clone();
    gw.connect_focus_in_event(move |_, _| { im_fi.focus_in(); glib_proceed() });
    let im_fo = im.clone();
    gw.connect_focus_out_event(move |_, _| { im_fo.focus_out(); glib_proceed() });
    im.focus_in();
    *own.borrow_mut() = Some(im);
  }

  let own2 = own.clone();
  event_loop.run(move |event, _, control_flow| {
    *control_flow = ControlFlow::Wait;
    match event {
      Event::UserEvent(UserEv::Caret(x, y, cw, ch)) => {
        if let Some(im) = own2.borrow().as_ref() {
          im.set_cursor_location(&gtk::gdk::Rectangle::new(x, y, cw.max(1), ch.max(1)));
        }
      }
      Event::UserEvent(UserEv::Reset) => {
        // 화면부가 커서를 옮길 때(마우스 누름 등) 조합을 확정시킨다. ibus-hangul은 reset에서 조합 글자를 commit으로 내보낸다.
        // im.reset()은 ibus-hangul에서 조합 글자를 버렸다(시험 결과). focus_out은 확정한다.
        if let Some(im) = own2.borrow().as_ref() {
          if std::env::var("RESET_MODE").as_deref() == Ok("reset") {
            im.reset();
          } else {
            im.focus_out();
            im.focus_in();
          }
        }
      }
      Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
      _ => {}
    }
  });
}

fn glib_stop() -> gtk::glib::Propagation { gtk::glib::Propagation::Stop }
fn glib_proceed() -> gtk::glib::Propagation { gtk::glib::Propagation::Proceed }
