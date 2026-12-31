//! hwpx 묶음의 단위 검사: 머리와 구역 말고는 받은 그대로인가. 병합(`bin_items`)을 부르지 않고 받은 파일과 병합본만 보고 다시 판단한다.
//!
//! - 받은 파일의 다른 파일은 모두 병합본에 내용 그대로 있다. 다만 지운 그림의 파일은 없을 수 있다: 그 파일을 적은 항목이 있고, 그 항목
//!   모두를 받은 XML의 그림이 썼으며, 병합본의 어느 XML에도 그 id인 속성 값이나 그 경로가 든 속성 값이 없고, 병합본의 목록에도 그 항목이 없을 때다.
//! - 목록(`content.hpf`)은 받은 항목 가운데 빠진 파일의 것이 모두 빠지고 나머지는 차례와 바이트까지 그대로다. 새 항목은 id가 받은 목록에 없다. 항목
//!   밖은 빈칸 말고는 그대로다.

use std::collections::HashMap;
use std::io::{Cursor, Read};

use zip::ZipArchive;

use super::hwpx::{attr_spans, local, scan_tags, TagKind, CONTENT_HPF};
use super::VerifyFailure;

/// 묶음의 파일들: 이름(앞의 `./`와 `/`를 뗀 것), 압축된 바이트.
type Files = Vec<(String, Vec<u8>)>;

fn short(n: &str) -> String {
    n.trim_start_matches("./").trim_start_matches('/').to_string()
}

/// `a`의 `i`째 파일과 `b`의 `k`째 파일이 풀면 같은가(압축된 바이트가 다를 때 본다).
fn same_inside(a: &[u8], b: &[u8], i: usize, k: usize) -> Option<bool> {
    let read = |b: &[u8], i: usize| {
        let mut v = Vec::new();
        ZipArchive::new(Cursor::new(b)).ok()?.by_index(i).ok()?.read_to_end(&mut v).ok()?;
        Some(v)
    };
    Some(read(a, i)? == read(b, k)?)
}

fn files(b: &[u8]) -> Option<Files> {
    let mut z = ZipArchive::new(Cursor::new(b)).ok()?;
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index_raw(i).ok()?;
            let mut v = Vec::new();
            f.read_to_end(&mut v).ok()?;
            let name = short(&f.name().ok()?);
            Some((name, v))
        })
        .collect()
}

/// 묶음의 XML들. `BinData` 아래의 것은 그림일 뿐이다.
fn texts(b: &[u8]) -> Option<HashMap<String, String>> {
    let mut z = ZipArchive::new(Cursor::new(b)).ok()?;
    let mut out = HashMap::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).ok()?;
        let name = short(&f.name().ok()?);
        let kind = name.to_lowercase();
        if [".xml", ".hpf", ".rdf"].iter().any(|e| kind.ends_with(e)) && !name.starts_with("BinData/") {
            let mut v = String::new();
            f.read_to_string(&mut v).ok()?;
            out.insert(name, v);
        }
    }
    Some(out)
}

/// XML 하나의 여는 태그마다 (이름, 속성들).
type Tags<'x> = Vec<(&'x str, Vec<(&'x str, &'x str)>)>;

fn tags(x: &str) -> Option<Tags<'_>> {
    let all = scan_tags(x).ok()?;
    Some(all.iter().filter(|t| t.kind != TagKind::Close).map(|t| (local(t.name(x)), attr_spans(x, t).into_iter().map(|(n, v)| (&x[n], &x[v])).collect())).collect())
}

/// 목록의 항목마다 (id, 경로, 원문), 그리고 항목을 뺀 나머지 글(빈칸 없이).
type List = (Vec<(String, String, String)>, String);

fn list(hpf: &str) -> Option<List> {
    let (mut items, mut rest, mut at) = (Vec::new(), String::new(), 0);
    for t in scan_tags(hpf).ok()?.iter().filter(|t| local(t.name(hpf)) == "item") {
        rest.push_str(hpf.get(at..t.start)?);
        at = t.end;
        if t.kind != TagKind::Close {
            let of = |k: &str| attr_spans(hpf, t).into_iter().find(|(n, _)| &hpf[n.clone()] == k).map(|(_, v)| hpf[v].to_string()).unwrap_or_default();
            items.push((of("id"), short(&of("href")), hpf[t.start..t.end].to_string()));
        }
    }
    rest.push_str(hpf.get(at..)?);
    rest.retain(|c| !c.is_whitespace());
    Some((items, rest))
}

/// 받은 파일 `o`와 병합본 `x`. `edited`는 따로 보는 머리와 구역의 이름이다. `Pictures`의 순번은 묶음의 몇째 파일인가다.
pub(super) fn check_pack(o: &[u8], x: &[u8], edited: &[&str]) -> Result<(), VerifyFailure> {
    let broken = VerifyFailure::Structure { section: 0, unit: 0 };
    let (was, now) = (files(o).ok_or(broken)?, files(x).ok_or(broken)?);
    let find = |v: &Files, n: &str| v.iter().position(|(m, _)| m == n);
    let mut gone = Vec::new();
    for (index, (name, bytes)) in was.iter().enumerate() {
        if name == CONTENT_HPF || edited.iter().any(|e| short(e) == *name) {
            continue;
        }
        match find(&now, name) {
            Some(k) if now[k].1 == *bytes || same_inside(o, x, index, k) == Some(true) => {}
            Some(_) => return Err(VerifyFailure::Pictures { index }),
            None => gone.push((index, name.as_str())),
        }
    }
    let hpf = find(&was, CONTENT_HPF).ok_or(broken)?;
    if gone.is_empty() && find(&now, CONTENT_HPF).is_some_and(|k| now[k].1 == was[hpf].1) {
        return Ok(());
    }
    let (had, has) = (texts(o).ok_or(broken)?, texts(x).ok_or(broken)?);
    let lists = |t: &HashMap<String, String>| list(t.get(CONTENT_HPF)?);
    let ((had_items, had_rest), (has_items, has_rest)) = (lists(&had).ok_or(broken)?, lists(&has).ok_or(broken)?);
    if !gone.is_empty() {
        let all = |t: &'_ HashMap<String, String>| t.values().map(|x| tags(x).map(|v| v.into_iter().map(|(n, a)| (n.to_string(), a.into_iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>())).collect::<Vec<_>>())).collect::<Option<Vec<_>>>();
        let (had, has) = (all(&had).ok_or(broken)?.concat(), all(&has).ok_or(broken)?.concat());
        for (index, path) in &gone {
            let ids: Vec<&str> = had_items.iter().filter(|i| i.1 == *path).map(|i| i.0.as_str()).collect();
            let drawn = |id: &str| had.iter().any(|(n, a)| n == "img" && a.iter().any(|(k, v)| k == "binaryItemIDRef" && v == id));
            let held = has.iter().any(|(_, a)| a.iter().any(|(_, v)| ids.contains(&v.as_str()) || v.contains(path)));
            if ids.is_empty() || !ids.iter().all(|id| drawn(id)) || held {
                return Err(VerifyFailure::Pictures { index: *index });
            }
        }
    }
    let kept = had_items.iter().filter(|i| !gone.iter().any(|(_, path)| i.1 == *path));
    let old = has_items.iter().filter(|i| had_items.iter().any(|h| h.0 == i.0));
    if had_rest == has_rest && kept.eq(old) { Ok(()) } else { Err(VerifyFailure::Pictures { index: hpf }) }
}
