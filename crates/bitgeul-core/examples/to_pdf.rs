//! 문서를 열어 PDF로 내보낸다. 화면과 같은 배치를 다른 프로그램의 것과 눈으로 견줄 때 쓴다.
//! `cargo run -p bitgeul-core --example to_pdf -- <문서> <만들 PDF>`

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use bitgeul_core::config::CoreConfig;
use bitgeul_core::session::DocManager;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [from, to] = args.as_slice() else { panic!("쓰는 법: to_pdf <문서> <만들 PDF>") };
    let data = std::env::temp_dir().join(format!("bitgeul-to-pdf-{}", std::process::id()));
    let m = DocManager::with_config(Arc::new(CoreConfig::new(data)));
    let s = m.open_path(Path::new(from));
    let s = m.wait_settled(&s.doc_id, Duration::from_secs(120)).expect("열기");
    println!("{:?}", s.status);
    println!("{:?}", m.export_pdf_to(&s.doc_id, Path::new(to), None).expect("내보내기"));
}
