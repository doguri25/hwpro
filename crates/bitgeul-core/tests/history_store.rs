//! M3g T2: 지난 모습 저장소(조각 나눔·묶음 파일·`versions.jsonl`). 시험은 `tempfile` 폴더만 쓴다.
//! `cargo test -p bitgeul-core --all-features --test history_store`
#![cfg(feature = "testkit")]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use bitgeul_core::archive::{archive_id, Archive, ArchiveId};
use bitgeul_core::fsio::append_line;
use bitgeul_core::history::store::{Appended, HistoryStore, LineKind, Seg, VersionLine};
use bitgeul_core::history::prune::{PruneReport, DAY_MS, KEEP_MAX};
use bitgeul_core::history::{doc_guard, try_doc_guard};
use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::protocol::HistorySource::{Replace, Typed};
use sha2::{Digest, Sha256};

struct Env {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    s: HistoryStore,
}

fn store() -> Env {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().to_path_buf();
    let s = HistoryStore::new(&data);
    Env { _tmp: tmp, data, s }
}

impl Env {
    fn doc_dir(&self, id: &ArchiveId) -> PathBuf {
        self.data.join("history").join(id)
    }
    fn jsonl(&self, id: &ArchiveId) -> PathBuf {
        self.doc_dir(id).join("versions.jsonl")
    }
    fn pack(&self, id: &ArchiveId, n: u32) -> PathBuf {
        self.doc_dir(id).join("packs").join(format!("{n}.pack"))
    }
    fn keep_original(&self, id: &ArchiveId, bytes: &[u8]) {
        Archive::new(self.data.clone()).keep_original(id, bytes).unwrap();
    }
    fn add(&self, id: &ArchiveId, bytes: &[u8], at: u64) -> Appended {
        let _g = doc_guard(id);
        self.s.append(id, bytes, &sha(bytes), at, &[Typed]).unwrap()
    }
}

fn sha(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn id_of(bytes: &[u8]) -> ArchiveId {
    archive_id(&sha(bytes))
}

fn noise(len: usize, seed: u64) -> Vec<u8> {
    let mut x: u64 = seed | 1;
    (0..len)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x >> 24) as u8
        })
        .collect()
}

/// 약 300KB의 문서 바이트. `k`가 다르면 가운데 몇 바이트만 다르다.
fn big_doc(k: u8) -> Vec<u8> {
    let mut b = noise(300_000, 0xabcdef);
    b[150_000] = k;
    b[150_001] = k.wrapping_mul(7);
    b
}

fn file_len(p: &Path) -> u64 {
    fs::metadata(p).unwrap().len()
}

fn version_numbers(s: &HistoryStore, id: &ArchiveId) -> Vec<u32> {
    s.versions(id).iter().map(|l| l.n).collect()
}

fn segs_of(l: &VersionLine) -> &[Seg] {
    match &l.kind {
        LineKind::Version { segs, .. } => segs,
        _ => panic!("모습 줄이 아니다"),
    }
}

#[test]
fn append_then_read_round_trips() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    let v1 = big_doc(1);
    assert_eq!(e.add(&id, &v1, 1000), Appended::Added { n: 1 });
    assert_eq!(e.s.read(&id, 1).unwrap(), v1);
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
    assert_eq!(e.s.count(&id, true), 2);
    assert_eq!(e.s.count(&id, false), 1);
    let l = &e.s.versions(&id)[0];
    assert_eq!(l.sha256, sha(&v1));
    assert_eq!(l.size, v1.len() as u64);
    match &l.kind {
        LineKind::Version { at_ms, sources, .. } => {
            assert_eq!(*at_ms, 1000);
            assert_eq!(sources, &vec![Typed]);
        }
        _ => panic!("모습 줄이 아니다"),
    }
}

#[test]
fn first_append_writes_original_line_once() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    let lines = e.s.lines(&id);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].n, 0);
    assert_eq!(lines[0].kind, LineKind::Original);
    assert_eq!(lines[0].sha256, sha(&orig));
    assert_eq!(lines[0].new.iter().map(|x| x.1).sum::<u64>(), orig.len() as u64);
    e.add(&id, &big_doc(2), 2);
    let lines = e.s.lines(&id);
    assert_eq!(lines.len(), 3);
    assert_eq!(lines.iter().filter(|l| l.kind == LineKind::Original).count(), 1);
    // 줄 모양: 키 차례 고정, 줄 끝 \n.
    let text = fs::read_to_string(e.jsonl(&id)).unwrap();
    assert!(text.ends_with('\n'));
    let mut it = text.lines();
    assert!(it.next().unwrap().starts_with("{\"v\":1,\"n\":0,\"sha256\":\""));
    let v1 = it.next().unwrap();
    assert!(v1.starts_with("{\"v\":1,\"n\":1,\"atMs\":1,\"sha256\":\""), "{v1}");
    assert!(v1.contains("\"sources\":[\"typed\"],\"segs\":[["));
}

#[test]
fn small_edit_writes_small_pack_and_merged_segs() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    let v1 = big_doc(1);
    e.add(&id, &v1, 1);
    let pack1 = file_len(&e.pack(&id, 1));
    assert!(pack1 * 5 < orig.len() as u64, "묶음 1 크기 {pack1}");
    let l1 = e.s.versions(&id)[0].clone();
    assert!(segs_of(&l1).len() <= 3, "{:?}", segs_of(&l1));
    // 원본으로 되돌린 바이트: 앞 조각만 쓰니 묶음이 없다.
    assert_eq!(e.add(&id, &orig, 2), Appended::Added { n: 2 });
    assert!(!e.pack(&id, 2).exists());
    let l2 = e.s.versions(&id)[1].clone();
    assert!(l2.new.is_empty());
    assert_eq!(segs_of(&l2).len(), 1);
    assert_eq!(e.s.read(&id, 2).unwrap(), orig);
    // v1과 같은 바이트(마지막과 다르니 남긴다) → 묶음 1만 쓴다.
    assert_eq!(e.add(&id, &v1, 3), Appended::Added { n: 3 });
    assert!(!e.pack(&id, 3).exists());
    assert_eq!(e.s.read(&id, 3).unwrap(), v1);
}

#[test]
fn same_hash_as_last_is_not_appended() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    // 받은 원본과 같은 바이트는 남기지 않는다(원본 줄도 쓰지 않는다).
    assert_eq!(e.add(&id, &orig, 1), Appended::Same);
    assert!(e.s.lines(&id).is_empty());
    let v1 = big_doc(1);
    assert_eq!(e.add(&id, &v1, 2), Appended::Added { n: 1 });
    assert_eq!(e.add(&id, &v1, 3), Appended::Same);
    assert_eq!(e.s.versions(&id).len(), 1);
}

#[test]
fn numbers_only_grow() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    for k in 1..=3 {
        e.add(&id, &big_doc(k), k as u64);
    }
    let keep: Vec<VersionLine> = e.s.lines(&id).into_iter().filter(|l| l.n != 2).collect();
    {
        let _g = doc_guard(&id);
        e.s.rewrite(&id, &keep).unwrap();
    }
    assert_eq!(version_numbers(&e.s, &id), vec![1, 3]);
    assert_eq!(e.add(&id, &big_doc(9), 9), Appended::Added { n: 4 });
    assert_eq!(version_numbers(&e.s, &id), vec![1, 3, 4]);
    assert_eq!(e.s.read(&id, 2), Err(ErrorCode::BadArgs));
    for n in [1, 3, 4] {
        assert!(e.s.read(&id, n).is_ok(), "{n}");
    }
}

#[test]
fn torn_last_line_is_dropped() {
    let e = store();
    let id = id_of(b"torn");
    e.add(&id, &big_doc(1), 1);
    e.add(&id, &big_doc(2), 2);
    assert_eq!(e.s.lines(&id).len(), 2);
    fs::OpenOptions::new().append(true).open(e.jsonl(&id)).unwrap().write_all(b"{\"v\":1,\"n\":3,").unwrap();
    assert_eq!(e.s.lines(&id).len(), 2);
    assert_eq!(e.s.read(&id, 3), Err(ErrorCode::BadArgs));
    assert_eq!(e.s.read(&id, 2).unwrap(), big_doc(2));
}

#[test]
fn append_after_torn_line_starts_new_line() {
    let e = store();
    let id = id_of(b"torn2");
    e.add(&id, &big_doc(1), 1);
    e.add(&id, &big_doc(2), 2);
    fs::OpenOptions::new().append(true).open(e.jsonl(&id)).unwrap().write_all(b"{\"v\":1,\"n\":3,").unwrap();
    assert_eq!(e.add(&id, &big_doc(3), 3), Appended::Added { n: 3 });
    assert_eq!(version_numbers(&e.s, &id), vec![1, 2, 3]);
    assert_eq!(e.s.read(&id, 3).unwrap(), big_doc(3));
    // 반 줄은 잘려 나가고 남지 않는다.
    let text = fs::read_to_string(e.jsonl(&id)).unwrap();
    assert!(!text.contains("{\"v\":1,\"n\":3,\n"));
    assert!(text.ends_with('\n'));
    assert_eq!(text.matches("\"n\":3,").count(), 1);
}

#[test]
fn bad_middle_line_is_skipped() {
    let e = store();
    let id = id_of(b"mid");
    for k in 1..=3 {
        e.add(&id, &big_doc(k), k as u64);
    }
    let text = fs::read_to_string(e.jsonl(&id)).unwrap();
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    lines[1] = "{\"v\":1,\"n\":2,\"sha256\":\"없음\"}".into();
    fs::write(e.jsonl(&id), lines.join("\n") + "\n").unwrap();
    assert_eq!(version_numbers(&e.s, &id), vec![1, 3]);
    assert_eq!(e.s.read(&id, 2), Err(ErrorCode::BadArgs));
    assert_eq!(e.s.read(&id, 3).unwrap(), big_doc(3));
    // 다른 판·차례가 뒤바뀐 줄·뜻 없는 줄도 건너뛴다.
    let mut text = fs::read_to_string(e.jsonl(&id)).unwrap();
    let line1 = text.lines().next().unwrap().to_owned();
    text.push_str(&line1.replacen("\"v\":1", "\"v\":2", 1).replacen("\"n\":1", "\"n\":7", 1));
    text.push('\n');
    text.push_str(&line1); // n=1 < 3: 차례가 뒤바뀜
    text.push('\n');
    text.push_str("[1,2,3]\n\n   \nnull\n");
    fs::write(e.jsonl(&id), text).unwrap();
    assert_eq!(version_numbers(&e.s, &id), vec![1, 3]);
    assert_eq!(e.add(&id, &big_doc(4), 4), Appended::Added { n: 4 });
    assert_eq!(e.s.read(&id, 4).unwrap(), big_doc(4));
}

#[test]
fn missing_pack_marks_only_its_users() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    let v1 = big_doc(1);
    let v2 = big_doc(2);
    e.add(&id, &v1, 1);
    e.add(&id, &v2, 2);
    e.add(&id, &v1, 3); // 묶음 1만 쓴다
    let mut v3 = v2.clone(); // 묶음 2의 조각을 쓰고 새 조각도 있다
    v3.extend_from_slice(&noise(5000, 77));
    e.add(&id, &v3, 4);
    assert!(segs_of(&e.s.versions(&id)[3]).iter().any(|s| s.pack == 2));
    fs::remove_file(e.pack(&id, 2)).unwrap();
    let vs = e.s.versions(&id);
    let present: Vec<bool> = vs.iter().map(|l| e.s.packs_present(&id, l)).collect();
    assert_eq!(present, vec![true, false, true, false]);
    assert_eq!(e.s.read(&id, 2), Err(ErrorCode::HistoryUnreadable));
    assert_eq!(e.s.read(&id, 4), Err(ErrorCode::HistoryUnreadable));
    assert_eq!(e.s.read(&id, 1).unwrap(), v1);
    assert_eq!(e.s.read(&id, 3).unwrap(), v1);
    assert_eq!(e.s.count(&id, true), 5);
    // 사라진 묶음의 조각은 다시 쓰지 않고 새 묶음에 담는다.
    let mut v5 = v2.clone();
    v5.push(9);
    assert_eq!(e.add(&id, &v5, 5), Appended::Added { n: 5 });
    assert_eq!(e.s.read(&id, 5).unwrap(), v5);
}

#[test]
fn short_pack_is_unreadable() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    let p = e.pack(&id, 1);
    let len = file_len(&p);
    fs::OpenOptions::new().write(true).open(&p).unwrap().set_len(len - 1).unwrap();
    assert!(!e.s.packs_present(&id, &e.s.versions(&id)[0]));
    assert_eq!(e.s.read(&id, 1), Err(ErrorCode::HistoryUnreadable));
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
}

#[test]
fn altered_pack_fails_sha() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    let p = e.pack(&id, 1);
    let mut b = fs::read(&p).unwrap();
    b[0] ^= 0xff;
    fs::write(&p, b).unwrap();
    assert!(e.s.packs_present(&id, &e.s.versions(&id)[0])); // 길이는 맞다
    assert_eq!(e.s.read(&id, 1), Err(ErrorCode::HistoryUnreadable));
}

#[test]
fn orphan_pack_is_ignored_then_overwritten_or_collected() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    e.add(&id, &big_doc(2), 2);
    // 묶음은 썼는데 줄을 쓰기 전에 꺼진 모습 3.
    fs::write(e.pack(&id, 3), b"half written pack").unwrap();
    assert_eq!(version_numbers(&e.s, &id), vec![1, 2]);
    assert_eq!(e.s.read(&id, 3), Err(ErrorCode::BadArgs));
    // 고아 묶음은 거둔다. 쓰이는 묶음은 남는다. 이름이 다른 파일은 건드리지 않는다.
    fs::write(e.doc_dir(&id).join("packs").join("note.txt"), b"x").unwrap();
    fs::write(e.doc_dir(&id).join("packs").join("03.pack"), b"x").unwrap();
    {
        let _g = doc_guard(&id);
        assert_eq!(e.s.collect_packs(&id).unwrap(), 1);
    }
    assert!(!e.pack(&id, 3).exists());
    assert!(e.pack(&id, 1).exists() && e.pack(&id, 2).exists());
    assert!(e.doc_dir(&id).join("packs").join("note.txt").exists());
    assert!(e.doc_dir(&id).join("packs").join("03.pack").exists());
    // 다시 꺼진 흉내 → 다음 덧붙이기가 n=3을 다시 쓰며 덮는다.
    fs::write(e.pack(&id, 3), b"half written pack").unwrap();
    let v3 = big_doc(3);
    assert_eq!(e.add(&id, &v3, 3), Appended::Added { n: 3 });
    assert_eq!(e.s.read(&id, 3).unwrap(), v3);
    for n in [1, 2] {
        assert_eq!(e.s.read(&id, n).unwrap(), big_doc(n as u8));
    }
}

#[test]
fn collect_drops_unused_pack_only_lines() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    e.add(&id, &big_doc(2), 2);
    // 모습 1을 묶음만 줄로 줄인다(아무도 그 묶음을 쓰지 않는다) → 거둘 때 줄도 빠진다.
    let keep: Vec<VersionLine> = e
        .s
        .lines(&id)
        .into_iter()
        .map(|mut l| {
            if l.n == 1 {
                l.kind = LineKind::PackOnly;
            }
            l
        })
        .collect();
    let _g = doc_guard(&id);
    e.s.rewrite(&id, &keep).unwrap();
    assert_eq!(e.s.lines(&id).iter().filter(|l| l.kind == LineKind::PackOnly).count(), 1);
    assert_eq!(version_numbers(&e.s, &id), vec![2]);
    assert_eq!(e.s.collect_packs(&id).unwrap(), 1);
    assert!(!e.pack(&id, 1).exists());
    assert!(e.s.lines(&id).iter().all(|l| l.kind != LineKind::PackOnly));
    assert_eq!(e.s.read(&id, 2).unwrap(), big_doc(2));
}

#[test]
fn dedup_index_is_rebuilt_from_new_lists() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    let mut v1 = big_doc(1);
    v1.extend_from_slice(&noise(200_000, 5)); // 원본에 없는 큰 꼬리 → 묶음 1이 크다
    e.add(&id, &v1, 1);
    assert!(file_len(&e.pack(&id, 1)) > 150_000);
    // 관리자를 새로(메모리 없음) 만들어도 앞 묶음의 조각을 다시 쓰지 않는다.
    let fresh = HistoryStore::new(&e.data);
    let mut v2 = v1.clone();
    v2[10] ^= 1;
    {
        let _g = doc_guard(&id);
        assert_eq!(fresh.append(&id, &v2, &sha(&v2), 2, &[Replace]).unwrap(), Appended::Added { n: 2 });
    }
    assert!(file_len(&e.pack(&id, 2)) < 70_000, "묶음 2 크기 {}", file_len(&e.pack(&id, 2)));
    assert_eq!(fresh.read(&id, 2).unwrap(), v2);
    assert!(segs_of(&fresh.versions(&id)[1]).iter().any(|s| s.pack == 1));
}

#[test]
fn bad_id_is_bad_args() {
    let e = store();
    let bad: ArchiveId = "../x".into();
    assert_eq!(e.s.append(&bad, b"abc", &sha(b"abc"), 1, &[Typed]), Err(ErrorCode::BadArgs));
    assert_eq!(e.s.read(&bad, 0), Err(ErrorCode::BadArgs));
    assert_eq!(e.s.read(&bad, 1), Err(ErrorCode::BadArgs));
    assert_eq!(e.s.rewrite(&bad, &[]), Err(ErrorCode::BadArgs));
    assert_eq!(e.s.collect_packs(&bad), Err(ErrorCode::BadArgs));
    assert!(e.s.lines(&bad).is_empty());
    assert_eq!(e.s.count(&bad, false), 0);
    assert!(!e.data.join("history").exists());
    assert!(!e.data.join("x").exists());
}

#[test]
fn unknown_version_is_bad_args() {
    let e = store();
    let id = id_of(b"none");
    assert_eq!(e.s.read(&id, 0), Err(ErrorCode::BadArgs)); // 받은 원본 없음
    assert_eq!(e.s.read(&id, 1), Err(ErrorCode::BadArgs));
    assert!(e.s.versions(&id).is_empty());
    assert_eq!(e.s.collect_packs(&id).unwrap(), 0);
}

/// 바깥에서 바뀐 줄의 터무니없는 수·넘치는 자리·없는 묶음 번호: 패닉도 큰 할당도 없이 그 모습만 읽을 수 없다.
#[test]
fn hostile_lines_do_not_panic_or_allocate() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    let base = fs::read_to_string(e.jsonl(&id)).unwrap();
    let h = "0".repeat(64);
    let max = u64::MAX;
    let hostile = [
        // 크기가 터무니없다(미리 잡으면 메모리가 터진다).
        format!("{{\"v\":1,\"n\":2,\"atMs\":1,\"sha256\":\"{h}\",\"size\":{max},\"sources\":[],\"segs\":[[0,0,{max}]],\"new\":[]}}"),
        // 자리 + 길이가 넘친다.
        format!("{{\"v\":1,\"n\":3,\"atMs\":1,\"sha256\":\"{h}\",\"size\":10,\"sources\":[],\"segs\":[[0,{max},10]],\"new\":[]}}"),
        // 구간 합이 크기와 다르다.
        format!("{{\"v\":1,\"n\":4,\"atMs\":1,\"sha256\":\"{h}\",\"size\":10,\"sources\":[],\"segs\":[[0,0,5],[0,0,{max}]],\"new\":[]}}"),
        // 없는 묶음 번호.
        format!("{{\"v\":1,\"n\":5,\"atMs\":1,\"sha256\":\"{h}\",\"size\":10,\"sources\":[],\"segs\":[[4000000000,0,10]],\"new\":[]}}"),
        // new 길이가 넘친다(색인에 들이지 않는다).
        format!("{{\"v\":1,\"n\":6,\"sha256\":\"{h}\",\"size\":10,\"new\":[[\"{h}\",{max}],[\"{h}\",{max}]]}}"),
        // 번호가 u32 끝: 다음 덧붙이기는 번호를 낼 수 없다.
        format!("{{\"v\":1,\"n\":4294967295,\"atMs\":1,\"sha256\":\"{h}\",\"size\":0,\"sources\":[],\"segs\":[],\"new\":[]}}"),
        // u32를 넘는 번호·음수·모르는 출처는 읽히지 않는 줄.
        format!("{{\"v\":1,\"n\":4294967296,\"atMs\":1,\"sha256\":\"{h}\",\"size\":0,\"sources\":[],\"segs\":[],\"new\":[]}}"),
        format!("{{\"v\":1,\"n\":-1,\"atMs\":1,\"sha256\":\"{h}\",\"size\":0,\"sources\":[],\"segs\":[],\"new\":[]}}"),
        format!("{{\"v\":1,\"n\":7,\"atMs\":1,\"sha256\":\"{h}\",\"size\":0,\"sources\":[\"x\"],\"segs\":[],\"new\":[]}}"),
    ];
    fs::write(e.jsonl(&id), base + &hostile.join("\n") + "\n").unwrap();
    assert_eq!(version_numbers(&e.s, &id), vec![1, 2, 3, 4, 5, u32::MAX]);
    for n in [2, 3, 4, 5] {
        assert_eq!(e.s.read(&id, n), Err(ErrorCode::HistoryUnreadable), "{n}");
    }
    let vs = e.s.versions(&id);
    assert_eq!(vs.iter().map(|l| e.s.packs_present(&id, l)).collect::<Vec<_>>(), vec![true, false, false, false, false, true]);
    // 크기 0·해시 다름 → 읽을 수 없음.
    assert_eq!(e.s.read(&id, u32::MAX), Err(ErrorCode::HistoryUnreadable));
    assert_eq!(e.s.read(&id, 1).unwrap(), big_doc(1));
    let _g = doc_guard(&id);
    assert!(e.s.append(&id, &big_doc(9), &sha(&big_doc(9)), 9, &[Typed]).is_err());
    assert_eq!(e.s.read(&id, 1).unwrap(), big_doc(1));
}

#[test]
fn huge_jsonl_is_not_loaded() {
    let e = store();
    let id = id_of(b"huge");
    e.add(&id, &big_doc(1), 1);
    // 성긴 파일로 한도를 넘긴다(디스크를 쓰지 않는다).
    let f = fs::OpenOptions::new().write(true).open(e.jsonl(&id)).unwrap();
    f.set_len(1 << 30).unwrap();
    drop(f);
    assert!(e.s.lines(&id).is_empty());
    let _g = doc_guard(&id);
    assert!(e.s.append(&id, &big_doc(2), &sha(&big_doc(2)), 2, &[Typed]).is_err());
    assert!(e.s.collect_packs(&id).is_err());
    assert!(e.pack(&id, 1).exists());
}

#[test]
fn missing_original_line_is_put_first() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    // 받은 원본 없이 모습 둘 → 나중에 원본이 생기면 원본 줄은 맨 앞에 끼운다.
    e.add(&id, &big_doc(1), 1);
    e.add(&id, &big_doc(2), 2);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(3), 3);
    let ns: Vec<u32> = e.s.lines(&id).iter().map(|l| l.n).collect();
    assert_eq!(ns, vec![0, 1, 2, 3]);
    assert_eq!(e.s.lines(&id)[0].kind, LineKind::Original);
    for n in 0..=3 {
        assert_eq!(e.s.read(&id, n).unwrap(), big_doc(n as u8));
    }
}

#[cfg(unix)]
#[test]
fn folders_are_private_and_jsonl_is_0600() {
    use std::os::unix::fs::PermissionsExt;
    let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o7777;
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    assert_eq!(mode(&e.doc_dir(&id)), 0o700);
    assert_eq!(mode(&e.doc_dir(&id).join("packs")), 0o700);
    assert_eq!(mode(&e.jsonl(&id)), 0o600);
    let keep = e.s.lines(&id);
    let _g = doc_guard(&id);
    e.s.rewrite(&id, &keep).unwrap();
    assert_eq!(mode(&e.jsonl(&id)), 0o600);
    // 처음부터 고쳐 쓰는 경우도 0600.
    let other = id_of(b"other");
    e.s.rewrite(&other, &keep).unwrap();
    assert_eq!(mode(&e.jsonl(&other)), 0o600);
    assert_eq!(mode(&e.doc_dir(&other)), 0o700);
}

#[test]
fn append_line_fsyncs_and_adds_newline() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("a.jsonl");
    append_line(&p, b"{\"a\":1}").unwrap();
    append_line(&p, b"{\"a\":2}\n").unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"{\"a\":1}\n{\"a\":2}\n");
    // 끝이 \n이 아니면(쓰다 꺼짐) 그 꼬리를 잘라 낸 뒤 붙인다(줄은 끝의 \n까지 있어야 쓰인 것).
    fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"{\"a\":").unwrap();
    append_line(&p, b"{\"a\":3}").unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"{\"a\":1}\n{\"a\":2}\n{\"a\":3}\n");
    // 온전한 JSON이어도 \n이 없으면 꼬리다.
    fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"{\"a\":4}").unwrap();
    append_line(&p, b"{\"a\":5}").unwrap();
    assert_eq!(fs::read(&p).unwrap(), b"{\"a\":1}\n{\"a\":2}\n{\"a\":3}\n{\"a\":5}\n");
    // \n이 하나도 없으면 통째로 꼬리다. 4096바이트보다 긴 꼬리도 끝까지 찾는다.
    let t = tmp.path().join("t.jsonl");
    fs::write(&t, vec![b'z'; 10_000]).unwrap();
    append_line(&t, b"y").unwrap();
    assert_eq!(fs::read(&t).unwrap(), b"y\n");
    let mut long = b"a\n".to_vec();
    long.extend(vec![b'z'; 9_000]);
    fs::write(&t, &long).unwrap();
    append_line(&t, b"y").unwrap();
    assert_eq!(fs::read(&t).unwrap(), b"a\ny\n");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // 빈 파일에는 줄바꿈을 먼저 넣지 않는다.
    let q = tmp.path().join("b.jsonl");
    fs::write(&q, b"").unwrap();
    append_line(&q, b"x").unwrap();
    assert_eq!(fs::read(&q).unwrap(), b"x\n");
    // 폴더가 없으면 쓰기 실패.
    assert_eq!(append_line(&tmp.path().join("없음").join("c"), b"x"), Err(ErrorCode::WriteFailed));
}

#[test]
fn guard_is_per_id() {
    let a = id_of(b"a");
    let b = id_of(b"b");
    let ga = doc_guard(&a);
    assert!(try_doc_guard(&a).is_none());
    let gb = try_doc_guard(&b).expect("다른 번호는 막지 않는다");
    drop(ga);
    assert!(try_doc_guard(&a).is_some());
    // 다른 스레드도 같은 번호를 기다린다.
    let b2 = b.clone();
    let h = std::thread::spawn(move || {
        let _g = doc_guard(&b2);
    });
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(!h.is_finished());
    drop(gb);
    h.join().unwrap();
}

#[test]
fn concurrent_appends_keep_lines_whole() {
    let e = std::sync::Arc::new(store());
    let id = id_of(b"two");
    let hs: Vec<_> = (0..2u8)
        .map(|t| {
            let e = e.clone();
            let id = id.clone();
            std::thread::spawn(move || {
                for k in 0..10u8 {
                    let mut b = big_doc(t * 50 + k);
                    b.push(t);
                    e.add(&id, &b, k as u64);
                }
            })
        })
        .collect();
    for h in hs {
        h.join().unwrap();
    }
    let ns = version_numbers(&e.s, &id);
    assert_eq!(ns, (1..=20).collect::<Vec<u32>>());
    for n in ns {
        assert!(e.s.read(&id, n).is_ok());
    }
}

// ---- M3g T4: 솎아 내기 ----

/// 시험 "지금"(밀리초). 날 경계에서 떨어진 한낮.
const NOW: u64 = (20_000 * DAY_MS) + DAY_MS / 2;
/// NOW보다 40일 앞 날의 한낮.
const OLD: u64 = NOW - 40 * DAY_MS;

impl Env {
    fn prune(&self, id: &ArchiveId, now: u64) -> PruneReport {
        let _g = doc_guard(id);
        self.s.prune(id, now).unwrap()
    }
    /// 어느 모습 줄의 `segs`가 가리키는 묶음 번호들.
    fn used_packs(&self, id: &ArchiveId) -> std::collections::BTreeSet<u32> {
        self.s
            .lines(id)
            .iter()
            .flat_map(|l| match &l.kind {
                LineKind::Version { segs, .. } => segs.iter().map(|s| s.pack).collect::<Vec<_>>(),
                _ => Vec::new(),
            })
            .collect()
    }
    /// `packs/`에 있는 묶음 번호들.
    fn pack_files(&self, id: &ArchiveId) -> std::collections::BTreeSet<u32> {
        match fs::read_dir(self.doc_dir(id).join("packs")) {
            Ok(rd) => rd
                .flatten()
                .filter_map(|e| e.file_name().to_str()?.strip_suffix(".pack")?.parse().ok())
                .collect(),
            Err(_) => Default::default(),
        }
    }
    fn assert_all_readable(&self, id: &ArchiveId) {
        for l in self.s.versions(id) {
            assert!(self.s.read(id, l.n).is_ok(), "모습 {}을 읽지 못함", l.n);
        }
    }
}

#[test]
fn prune_rewrites_and_collects_unused_packs() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    for k in 1..=10u8 {
        e.add(&id, &big_doc(k), OLD + k as u64);
    }
    for k in 11..=13u8 {
        e.add(&id, &big_doc(k), NOW - (14 - k as u64) * 1000);
    }
    assert_eq!(e.pack_files(&id).len(), 13);
    let r = e.prune(&id, NOW);
    assert_eq!(r, PruneReport { removed_lines: 9, removed_packs: 9 });
    assert_eq!(version_numbers(&e.s, &id), vec![10, 11, 12, 13]);
    assert_eq!(e.s.count(&id, true), 5);
    e.assert_all_readable(&id);
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
    // 아무도 안 쓰는 묶음 파일이 없다.
    assert_eq!(e.pack_files(&id), e.used_packs(&id).into_iter().filter(|p| *p != 0).collect());
    // 할 일이 없으면 아무것도 하지 않는다.
    assert_eq!(e.prune(&id, NOW), PruneReport::default());
}

#[test]
fn pruned_version_pack_kept_as_pack_only_line() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    // 1~4는 모두 새 조각, 5는 2와 같은 바이트라 조각을 묶음 2에서 가져온다(새 묶음 없음).
    for (k, doc) in [1u8, 2, 3, 4, 2].into_iter().enumerate() {
        e.add(&id, &big_doc(doc), OLD + k as u64);
    }
    e.add(&id, &big_doc(9), NOW);
    assert!(e.used_packs(&id).contains(&2));
    assert!(!e.pack(&id, 5).exists());
    let r = e.prune(&id, NOW);
    assert_eq!(r.removed_lines, 4);
    assert_eq!(version_numbers(&e.s, &id), vec![5, 6]);
    let lines = e.s.lines(&id);
    let only: Vec<u32> = lines.iter().filter(|l| l.kind == LineKind::PackOnly).map(|l| l.n).collect();
    assert_eq!(only, vec![2]);
    // 목록·기록 수에는 없고, 묶음 파일은 남고, 뒤 모습은 읽힌다.
    assert_eq!(e.s.count(&id, true), 3);
    assert!(e.pack(&id, 2).exists());
    for gone in [1, 3, 4] {
        assert!(!e.pack(&id, gone).exists());
    }
    assert_eq!(e.s.read(&id, 5).unwrap(), big_doc(2));
    e.assert_all_readable(&id);
    // 줄 차례: 원본 줄이 맨 앞, 이어서 n 오름차순.
    assert_eq!(lines.iter().map(|l| l.n).collect::<Vec<_>>(), vec![0, 2, 5, 6]);
    // 묶음만 줄의 조각은 이어 덧붙일 때 겹침 색인에 그대로 들어간다(새 묶음이 안 생긴다).
    e.add(&id, &big_doc(2), NOW + 1000);
    assert!(!e.pack(&id, 7).exists(), "묶음 2의 조각을 다시 써야 한다");
    // 쓰는 모습(5·7)이 남는 한 묶음 2와 그 묶음만 줄은 산다. 6은 같은 날 마지막이 아니라 빠진다.
    let later = NOW + 100 * DAY_MS;
    e.add(&id, &big_doc(8), later);
    e.prune(&id, later);
    assert_eq!(version_numbers(&e.s, &id), vec![5, 7, 8]);
    assert!(e.pack(&id, 2).exists());
    assert_eq!(e.s.lines(&id).iter().filter(|l| l.kind == LineKind::PackOnly).count(), 1);
    e.assert_all_readable(&id);
}

#[test]
fn prune_never_touches_original() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    for k in 1..=6u8 {
        e.add(&id, &big_doc(k), OLD + k as u64);
    }
    e.add(&id, &big_doc(7), NOW);
    let before = e.s.lines(&id).into_iter().next().unwrap();
    assert_eq!(before.kind, LineKind::Original);
    let orig_path = e.doc_dir(&id).join("original");
    let meta_before = fs::metadata(&orig_path).unwrap().modified().unwrap();
    e.prune(&id, NOW);
    assert_eq!(e.s.lines(&id).into_iter().next().unwrap(), before);
    assert_eq!(fs::read(&orig_path).unwrap(), orig);
    assert_eq!(fs::metadata(&orig_path).unwrap().modified().unwrap(), meta_before);
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
    // 줄이 모두 오래돼도(날마다 마지막 하나) 가장 최근 줄은 남고 원본도 그대로.
    e.prune(&id, NOW + 1000 * DAY_MS);
    assert_eq!(version_numbers(&e.s, &id), vec![6, 7]);
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
}

#[test]
fn prune_caps_at_keep_max_and_keeps_latest() {
    let e = store();
    let id = id_of(b"cap");
    // 하루에 260줄(오늘): 최근 200줄만 남는다. 조각은 겹치게 5가지 문서를 돌린다.
    let docs: Vec<Vec<u8>> = (1..=5u8).map(big_doc).collect();
    for k in 0..(KEEP_MAX + 60) {
        e.add(&id, &docs[k % 5], NOW - 1000 + k as u64);
    }
    let r = e.prune(&id, NOW);
    assert_eq!(r.removed_lines, 60);
    let ns = version_numbers(&e.s, &id);
    assert_eq!(ns.len(), KEEP_MAX);
    assert_eq!(ns.last(), Some(&((KEEP_MAX + 60) as u32)));
    e.assert_all_readable(&id);
    // 다음 번호는 계속 이어진다.
    e.add(&id, &big_doc(77), NOW);
    assert_eq!(version_numbers(&e.s, &id).last(), Some(&((KEEP_MAX + 61) as u32)));
}

#[test]
fn prune_and_append_interleave_keep_all_kept_readable() {
    let e = std::sync::Arc::new(store());
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    let appender = {
        let (e, id) = (e.clone(), id.clone());
        std::thread::spawn(move || {
            for k in 0..50u64 {
                // 조각이 겹치도록 5가지 문서를 돌린다(이웃은 서로 다르다).
                e.add(&id, &big_doc(1 + (k % 5) as u8), OLD + k);
            }
        })
    };
    let pruner = {
        let (e, id) = (e.clone(), id.clone());
        std::thread::spawn(move || {
            for k in 0..50u64 {
                // 시계를 밀며 솎아 낸다.
                e.prune(&id, NOW + k * 1000);
            }
        })
    };
    appender.join().unwrap();
    pruner.join().unwrap();
    e.prune(&id, NOW + 60_000);
    e.assert_all_readable(&id);
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
    // 마지막 모습은 늘 남는다.
    assert_eq!(version_numbers(&e.s, &id).last(), Some(&50));
    // 고아 묶음이 없다: 남은 모습이 쓰는 것뿐.
    let used: std::collections::BTreeSet<u32> = e.used_packs(&id).into_iter().filter(|p| *p != 0).collect();
    assert_eq!(e.pack_files(&id), used);
    // 거둘 것이 남지 않았다.
    let _g = doc_guard(&id);
    assert_eq!(e.s.collect_packs(&id).unwrap(), 0);
}

#[test]
fn prune_leaves_orphan_pack_alone_until_needed_and_then_collects_it() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), OLD);
    e.add(&id, &big_doc(2), OLD + 1);
    e.add(&id, &big_doc(3), NOW);
    // 줄 없는 묶음(쓰다 꺼짐)을 만든다.
    fs::write(e.pack(&id, 9), b"orphan").unwrap();
    let r = e.prune(&id, NOW);
    assert_eq!(r.removed_lines, 1);
    assert_eq!(r.removed_packs, 2); // 묶음 1과 고아 9
    assert!(!e.pack(&id, 9).exists());
    e.assert_all_readable(&id);
}

#[test]
fn prune_on_missing_history_is_noop() {
    let e = store();
    let id = id_of(b"none");
    assert_eq!(e.prune(&id, NOW), PruneReport::default());
    assert!(e.prune_bad_id().is_err());
}

impl Env {
    fn prune_bad_id(&self) -> Result<PruneReport, ErrorCode> {
        let bad: ArchiveId = "../x".into();
        self.s.prune(&bad, NOW)
    }
}

// ── 줄바꿈 없이 끊긴 꼬리: "줄은 끝의 `\n`까지 디스크에 있어야 쓰인 것이다" ──

impl Env {
    /// 파일 끝 `k`바이트를 잘라 낸다(쓰다 꺼짐 흉내).
    fn chop(&self, id: &ArchiveId, k: u64) {
        let p = self.jsonl(id);
        let len = file_len(&p);
        fs::OpenOptions::new().write(true).open(&p).unwrap().set_len(len.saturating_sub(k)).unwrap();
    }
    fn jsonl_bytes(&self, id: &ArchiveId) -> Vec<u8> {
        fs::read(self.jsonl(id)).unwrap()
    }
    /// 파일 안 모든 줄(꼬리 포함)의 `"n":` 값. 중복을 보려고 쓴다.
    fn raw_ns(&self, id: &ArchiveId) -> Vec<u32> {
        self.jsonl_bytes(id)
            .split(|&b| b == b'\n')
            .filter_map(|l| serde_json::from_slice::<serde_json::Value>(l).ok())
            .filter_map(|v| v.get("n")?.as_u64())
            .map(|n| n as u32)
            .collect()
    }
}

#[test]
fn whole_json_without_newline_is_not_written() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    e.add(&id, &big_doc(2), 2);
    assert_eq!(e.add(&id, &big_doc(3), 3), Appended::Added { n: 3 });
    assert!(e.pack(&id, 3).exists());
    // 모습 3 줄의 끝 `\n`만 못 쓰고 꺼졌다.
    e.chop(&id, 1);
    assert_ne!(e.jsonl_bytes(&id).last(), Some(&b'\n'));
    assert_eq!(version_numbers(&e.s, &id), vec![1, 2]);
    assert_eq!(e.s.lines(&id).len(), 3); // 원본 줄 + 1, 2
    assert_eq!(e.s.count(&id, true), 3);
    assert_eq!(e.s.read(&id, 3), Err(ErrorCode::BadArgs));

    // 다음 덧붙이기: 꼬리는 잘려 나가고 새 모습이 번호 3을 정확히 하나 갖는다.
    let fresh = big_doc(9);
    assert_eq!(e.add(&id, &fresh, 4), Appended::Added { n: 3 });
    assert_eq!(e.raw_ns(&id).iter().filter(|&&n| n == 3).count(), 1);
    assert_eq!(version_numbers(&e.s, &id), vec![1, 2, 3]);
    assert_eq!(e.s.read(&id, 3).unwrap(), fresh);
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
    assert_eq!(e.s.read(&id, 1).unwrap(), big_doc(1));
    assert_eq!(e.s.read(&id, 2).unwrap(), big_doc(2));
    assert_eq!(e.jsonl_bytes(&id).last(), Some(&b'\n'));
    // 그 뒤로도 번호가 이어진다.
    assert_eq!(e.add(&id, &big_doc(4), 5), Appended::Added { n: 4 });
    assert_eq!(e.s.read(&id, 3).unwrap(), fresh);
}

#[test]
fn torn_json_tail_is_cut_without_leaving_garbage() {
    let e = store();
    let id = id_of(b"torn3");
    e.add(&id, &big_doc(1), 1);
    e.add(&id, &big_doc(2), 2);
    let before = e.jsonl_bytes(&id);
    fs::OpenOptions::new().append(true).open(e.jsonl(&id)).unwrap().write_all(b"{\"v\":1,\"n\":3,").unwrap();
    assert_eq!(e.add(&id, &big_doc(3), 3), Appended::Added { n: 3 });
    let after = e.jsonl_bytes(&id);
    assert!(after.starts_with(&before));
    // 덧붙인 것은 온전한 한 줄뿐이다.
    let rest = &after[before.len()..];
    assert_eq!(rest.iter().filter(|&&b| b == b'\n').count(), 1);
    assert!(rest.starts_with(b"{\"v\":1,\"n\":3,\"atMs\":3"));
    assert_eq!(e.s.read(&id, 3).unwrap(), big_doc(3));
}

#[test]
fn tail_only_file_is_empty_history_and_next_append_writes_original_first() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    e.add(&id, &big_doc(1), 1);
    // 첫 줄(원본 줄)을 쓰다 꺼진 것처럼: `\n`이 하나도 없는 꼬리만 남긴다.
    let first_nl = e.jsonl_bytes(&id).iter().position(|&b| b == b'\n').unwrap() as u64;
    let len = file_len(&e.jsonl(&id));
    e.chop(&id, len - first_nl);
    assert!(!e.jsonl_bytes(&id).contains(&b'\n'));
    assert!(e.s.lines(&id).is_empty());
    assert_eq!(e.s.count(&id, true), 1);
    // 다음 덧붙이기는 원본 줄부터 온전히 쓴다.
    assert_eq!(e.add(&id, &big_doc(2), 2), Appended::Added { n: 1 });
    let lines = e.s.lines(&id);
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].kind, LineKind::Original);
    assert_eq!(e.raw_ns(&id), vec![0, 1]);
    assert_eq!(e.s.read(&id, 1).unwrap(), big_doc(2));
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
    assert_eq!(e.jsonl_bytes(&id).last(), Some(&b'\n'));
}

#[test]
fn prune_with_tail_keeps_all_readable() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    for k in 0..(KEEP_MAX as u64 + 5) {
        e.add(&id, &big_doc(1 + (k % 7) as u8), OLD + k * 1000);
    }
    let last = *version_numbers(&e.s, &id).last().unwrap();
    // 마지막 줄의 `\n`만 빠졌다.
    e.chop(&id, 1);
    assert_eq!(version_numbers(&e.s, &id).last(), Some(&(last - 1)));
    let r = e.prune(&id, NOW);
    assert!(r.removed_lines > 0);
    e.assert_all_readable(&id);
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
    // 고쳐 쓴 파일에는 꼬리가 없다.
    assert_eq!(e.jsonl_bytes(&id).last(), Some(&b'\n'));
    assert!(!e.raw_ns(&id).contains(&last));
    // 이어서 덧붙여도 모두 읽힌다.
    let fresh = big_doc(200);
    let Appended::Added { n } = e.add(&id, &fresh, NOW) else { panic!("덧붙지 않음") };
    assert_eq!(e.s.read(&id, n).unwrap(), fresh);
    e.assert_all_readable(&id);
}

#[test]
fn prune_without_rewrite_leaves_tail_harmless() {
    // 솎을 것이 없을 때(`write_lines`를 부르지 않음)도 꼬리는 무시되고 다음 덧붙이기가 자른다.
    let e = store();
    let id = id_of(b"tailprune");
    e.add(&id, &big_doc(1), NOW - 1000);
    e.add(&id, &big_doc(2), NOW - 500);
    e.chop(&id, 1);
    e.prune(&id, NOW);
    assert_eq!(version_numbers(&e.s, &id), vec![1]);
    e.assert_all_readable(&id);
    assert_eq!(e.add(&id, &big_doc(3), NOW), Appended::Added { n: 2 });
    assert_eq!(e.raw_ns(&id), vec![1, 2]);
    assert_eq!(e.s.read(&id, 2).unwrap(), big_doc(3));
}

#[test]
fn repeated_crashes_never_duplicate_or_lose_bytes() {
    let e = store();
    let orig = big_doc(0);
    let id = id_of(&orig);
    e.keep_original(&id, &orig);
    let mut written: std::collections::HashMap<u32, Vec<u8>> = std::collections::HashMap::new();
    let mut rng: u64 = 0x5eed;
    for k in 0..24u64 {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        let doc = big_doc((k as u8).wrapping_mul(13).wrapping_add(1));
        if let Appended::Added { n } = e.add(&id, &doc, 1 + k) {
            written.insert(n, doc);
        }
        // 꺼짐 흉내: 셋 중 하나는 `\n`만, 셋 중 하나는 여러 바이트(JSON 덜 끝남), 나머지는 그대로.
        match rng % 3 {
            0 => e.chop(&id, 1),
            1 => e.chop(&id, 2 + rng % 40),
            _ => {}
        }
        let ns: Vec<u32> = e.s.lines(&id).iter().map(|l| l.n).collect();
        let mut sorted = ns.clone();
        sorted.dedup();
        assert_eq!(ns, sorted, "읽은 줄 번호가 겹친다");
    }
    // 덧붙이기 한 번 더(꼬리 정리).
    let last_doc = big_doc(250);
    let Appended::Added { n } = e.add(&id, &last_doc, 100) else { panic!("덧붙지 않음") };
    written.insert(n, last_doc);
    let raw = e.raw_ns(&id);
    let mut uniq = raw.clone();
    uniq.sort();
    uniq.dedup();
    assert_eq!(raw.len(), uniq.len(), "파일 안 줄 번호가 겹친다: {raw:?}");
    assert_eq!(e.jsonl_bytes(&id).last(), Some(&b'\n'));
    let versions = e.s.versions(&id);
    assert!(!versions.is_empty());
    for l in versions {
        assert_eq!(e.s.read(&id, l.n).as_ref(), Ok(written.get(&l.n).unwrap()), "모습 {}", l.n);
    }
    assert_eq!(e.s.read(&id, 0).unwrap(), orig);
}

#[cfg(unix)]
#[test]
fn append_line_refuses_symlink() {
    let tmp = tempfile::tempdir().unwrap();
    let target = tmp.path().join("target.txt");
    fs::write(&target, b"keep").unwrap();
    let link = tmp.path().join("versions.jsonl");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    assert_eq!(append_line(&link, b"x"), Err(ErrorCode::WriteFailed));
    assert_eq!(fs::read(&target).unwrap(), b"keep");
    // 저장소로도: versions.jsonl이 링크면 덧붙이기가 실패하고 가리키는 파일은 그대로다.
    let e = store();
    let id = id_of(b"link");
    fs::create_dir_all(e.doc_dir(&id)).unwrap();
    let other = e.data.join("other.jsonl");
    fs::write(&other, b"other").unwrap();
    std::os::unix::fs::symlink(&other, e.jsonl(&id)).unwrap();
    let _g = doc_guard(&id);
    assert!(e.s.append(&id, &big_doc(1), &sha(&big_doc(1)), 1, &[Typed]).is_err());
    assert_eq!(fs::read(&other).unwrap(), b"other");
}
