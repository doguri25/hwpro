//! 표기 검사(K1)를 표본 문서로 잰다: `cargo run -p bitgeul-core --features testkit --example check_corpus -- <폴더> [--show]`
//!
//! 폴더 아래의 hwp·hwpx를 조판 없이 읽어 규칙마다 찾은 수와 확실한(`sure`) 수, 걸린 시간을 낸다. 글이 같은 문서는
//! 한 번만 센다. 내는 것은 수뿐이고 문서는 순번으로만 가리킨다. `--show`는 잘못 짚은 것을 눈으로 가릴 때만 쓴다
//! (찾은 곳과 그 앞뒤 글을 찍는다. 남의 문서 글이므로 어디에도 옮기지 않는다).

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use bitgeul_core::check::Finding;
use bitgeul_core::engine::check_document_for_test;
use bitgeul_core::session::WORKER_STACK_BYTES;

fn files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for path in entries.flatten().map(|e| e.path()) {
        if path.is_dir() {
            files(&path, out);
        } else if path.extension().is_some_and(|e| e == "hwp" || e == "hwpx") {
            out.push(path);
        }
    }
}

type Seen = (Vec<String>, Vec<Finding>, Duration);

/// 문서 하나를 제 스레드에서 읽는다(깊은 재귀와 읽기 패닉을 그 문서에 가둔다).
fn read(path: PathBuf) -> Option<Seen> {
    std::thread::Builder::new()
        .stack_size(WORKER_STACK_BYTES)
        .spawn(move || {
            let bytes = std::fs::read(path).ok()?;
            let doc = rhwp::parser::parse_document(&bytes).ok()?;
            Some(check_document_for_test(&doc))
        })
        .ok()?
        .join()
        .ok()?
}

fn main() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut args = std::env::args().skip(1);
    let Some(dir) = args.next() else {
        eprintln!("사용법: check_corpus <폴더> [--show]");
        std::process::exit(2);
    };
    let show = args.any(|a| a == "--show");
    let mut paths = Vec::new();
    files(Path::new(&dir), &mut paths);
    paths.sort();

    let (mut docs, mut failed, mut same, mut paras) = (0u32, 0u32, 0u32, 0usize);
    let mut slowest = (Duration::ZERO, 0usize);
    // 규칙 → (찾은 수, 확실한 수, 알리기만 한 수, 문서 수)
    let mut counts: BTreeMap<String, [u32; 4]> = BTreeMap::new();
    let mut texts = HashSet::new();
    for (n, path) in paths.into_iter().enumerate() {
        let Some((lines, found, took)) = read(path) else {
            failed += 1;
            continue;
        };
        if !texts.insert(lines.join("\n")) {
            same += 1;
            continue;
        }
        docs += 1;
        paras += lines.len();
        slowest = slowest.max((took, lines.len()));
        let mut rules = HashSet::new();
        for f in &found {
            let name = format!("{:?}", f.rule);
            let c = counts.entry(name.clone()).or_default();
            c[0] += 1;
            c[1] += u32::from(f.sure);
            c[2] += u32::from(f.fix.is_none());
            c[3] += u32::from(rules.insert(name.clone()));
            if show {
                let line: Vec<char> = lines[f.para].chars().collect();
                let (a, b) = (f.range.start as usize, f.range.end as usize);
                let part = |s: usize, e: usize| line[s..e].iter().collect::<String>().replace(['\n', '\t'], "⇥");
                let (before, after) = (part(a.saturating_sub(24), a), part(b, line.len().min(b + 24)));
                let mark = if f.sure { "!" } else { "?" };
                println!("{n}\t{name}{mark}\t{before}⟦{}→{}⟧{after}", part(a, b), f.fix.as_deref().unwrap_or("·"));
            }
        }
    }
    println!("문서 {docs}개(같은 글 {same}개, 못 읽음 {failed}개), 문단 {paras}개");
    println!("가장 오래 걸린 문서: 문단 {}개 {:.1}ms", slowest.1, slowest.0.as_secs_f64() * 1000.0);
    for (rule, [all, sure, told, docs]) in counts {
        println!("{rule}: 찾음 {all}, 확실 {sure}, 알리기만 {told}, 문서 {docs}개");
    }
}
