//! HWP5(CFB) 보존 병합(계획서 "저장 설계" 3, 조사 2.3 채택안).
//!
//! 출력은 O의 CFB를 열어 DocInfo와 바뀐 `/BodyText/SectionN`만 갈아 쓴 것이다(O의 압축 플래그대로).
//! R1에만 있는 스트림은 `/BinData/*`만 더하고 나머지(`/RhwpLineSegTags` 등)는 뺀다. O의 DocInfo가 가리키지 않던 `/BinData/*`를 새 그림이
//! 이름으로 쓰면 그 바이트로 갈아 쓴다(`unit_check`의 `bins_ok`가 따로 본다). O에 이미 있는
//! `/RhwpLineSegTags`는 갈아 쓴 구역의 해시를 끝에 덧붙인다(`merge` 안 주석). O에 그 표지가 없는 구역(한/글이 쓴
//! 구역)에 그림(개체)을 품은 R1 단위를 쓸 때는 rhwp가 계산한 최상위 줄 배치(bit 31)를 뺀다(`Base::strip_synth`). 고친
//! 머리말·꼬리말 안의 문단에도 같은 규칙을 쓴다(`strip_head_line_seg`).
//!
//! "없던 줄" 규칙(`new_lines`, `PreserveOptions::drop_new_lines`가 켤 때만): 그런 구역에서, 받은 파일에 줄 배치가 없던 문단(다른
//! 프로그램이 만든 문서)을 고쳐 쓰면 rhwp가 스스로 잰 줄(bit 31)이 새로 생긴다. 다시 열 때 한/글이 적은 줄로 읽혀, 나머지 문단을 스스로
//! 재는 문서의 쪽이 갈릴 수 있다. 그 줄을 빼면 받은 파일처럼 여는 프로그램이 잰다. 저장은 먼저 예전대로 줄을 두고, 다시 연 쪽 수가 화면과
//! 다를 때만 뺀 것을 쓴다(`SaveSnapshot::merged`): 저장되던 문서의 바이트는 바뀌지 않는다.
//! 지운 그림의 자리(`bin_slots`): R1에서 당겨진 그림 번호를 받은 번호로 되돌린 뒤에 합치고, 지운 그림의 바이트는 저장본에 남기지 않는다.
//! 갈아 쓸 스트림도 더할 스트림도 없으면 O 바이트를 그대로 돌려준다.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::ops::Range;

use sha2::{Digest, Sha256};

use super::records::{
    align, cfb_streams, clear_line_seg_bit31, compressed, deflate, ext_payloads, graft_layout, has_gso_control, has_line_seg_bit31,
    header_attr, parse_recs, plain, section_names, self_laid, split_tail, strip_head_line_seg, strip_line_seg, unit_hash, units, Rec, Unit,
    LINE_COUNT_AT, TAG_CTRL_HEADER, TAG_DOCUMENT_PROPERTIES, TAG_LIST_HEADER, TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT, TAG_TABLE,
};
use super::bin_slots::{vacated, Slots, BLANK};
use super::locks::{open_heads, open_notes, root_lock};
use super::note_num::{self, HwpNotes, NoteGates};
use super::page_def::{self, PageVals};
use super::tree::{hwp_tree, Node};
use super::memo_tail;
use super::new_memo::Highest;
use super::{
    inner_hwp, CaptureOptions, Captured, InnerUnit, ModelShape, ParaShape, EditedLineSeg, LayoutPolicy, MergeReport, PreserveBase, PreserveError, PreserveOptions,
    Tail, UnitAt, UnitHash, UnitLock,
};
use crate::engine::journal::EditJournal;

/// FileHeader 속성: 암호(bit 1), 배포용(bit 2). 둘 다 보존 병합 대상이 아니다.
const ATTR_PASSWORD: u32 = 1 << 1;
const ATTR_DISTRIBUTION: u32 = 1 << 2;
/// DocInfo 태그(`records`에 없는 것).
const TAG_ID_MAPPINGS: u16 = 17;
const TAG_BIN_DATA: u16 = 18;
const TAG_FACE_NAME: u16 = 19;
const TAG_BORDER_FILL: u16 = 20;
const TAG_CHAR_SHAPE: u16 = 21;
const TAG_TAB_DEF: u16 = 22;
const TAG_PARA_SHAPE: u16 = 25;
/// DocInfo에서 끝에 덧붙기를 받는 태그: 글꼴·글자 모양·문단 모양(M3d), 테두리·배경(M3e), 탭(차례). hwpx `HEADER_APPEND`와
/// 같은 뜻이다. 그림 묶음(BIN_DATA) 무리는 따로 맞춘다(`merge_docinfo`).
const DOCINFO_APPEND: &[u16] = &[TAG_FACE_NAME, TAG_BORDER_FILL, TAG_CHAR_SHAPE, TAG_TAB_DEF, TAG_PARA_SHAPE];
/// 그림 묶음 무리 맞추기 표의 상한(u32 칸 수).
const BIN_ALIGN_MAX_CELLS: usize = 4_000_000;
/// ID_MAPPINGS 몸의 u32 자리: 묶음, 글꼴 7칸(1..8), 테두리·배경, 글자 모양, 탭, 문단 모양.
const IDM_BIN: usize = 0;
const IDM_FONTS: usize = 1;
const IDM_BORDER: usize = 8;
const IDM_CHAR: usize = 9;
const IDM_TAB: usize = 10;
const IDM_PARA: usize = 13;
/// FACE_NAME 언어를 ID_MAPPINGS로 가를 수 없을 때의 언어 칸(덧붙기를 받지 않는다).
const LANG_UNKNOWN: u8 = u8::MAX;
/// PARA_HEADER 몸에서 문단 스타일 id(u8) 자리.
const PARA_STYLE_AT: usize = 10;

fn perr(s: impl Into<String>) -> PreserveError {
    PreserveError::Parse(s.into())
}

/// 열 때 검사(`preserve::precheck`). 스트림을 풀지 않는다: 디렉터리와 FileHeader만 읽는다.
pub(crate) fn precheck(orig: &[u8]) -> Result<(), PreserveError> {
    let mut c = cfb::CompoundFile::open(Cursor::new(orig)).map_err(|e| perr(format!("CFB 열기: {e}")))?;
    let mut fh = Vec::new();
    c.open_stream("/FileHeader")
        .map_err(|e| perr(format!("FileHeader 열기: {e}")))?
        .take(256)
        .read_to_end(&mut fh)
        .map_err(|e| perr(format!("FileHeader 읽기: {e}")))?;
    let a = fh.get(36..40).ok_or_else(|| perr("FileHeader가 짧음"))?;
    let attr = u32::from_le_bytes([a[0], a[1], a[2], a[3]]);
    let view_text = c.read_storage("/ViewText").is_ok_and(|mut e| e.any(|x| x.is_stream()));
    if attr & (ATTR_PASSWORD | ATTR_DISTRIBUTION) != 0 || view_text {
        return Err(PreserveError::Unsupported);
    }
    if !c.is_stream("/DocInfo") || !c.is_stream("/BodyText/Section0") {
        return Err(perr("DocInfo나 BodyText/Section0이 없음"));
    }
    Ok(())
}

/// O·R0' 바이트 → 기준(구역마다 R0' 단위 해시, 풀린 R0' DocInfo, O 단위마다 잠김, 문단 단위 수).
/// 잠김: O 단위와 R0' 단위가 전체 해시로도, 줄 배치를 뺀 해시로도 다르다(rhwp가 그 단위를 충실히 다시 쓰지 못함).
/// 그런 문단 단위는 `opt.inner`이고 `model`(R0'를 만든 모형의 모양)이 있으면 단위 안 지도를 만들어 본다
/// (`inner_lock`, 열 칸 문단이 있으면 `Inner`). 지도를 못 만들면 그 단위만 잠김이다.
pub(crate) fn capture(
    orig: &[u8],
    r0: &[u8],
    model: Option<&ModelShape>,
    opt: CaptureOptions,
) -> Result<Captured, PreserveError> {
    let s = cfb_streams(r0)?;
    let comp = compressed(&s)?;
    let docinfo = plain(&s, "/DocInfo", comp)?;
    parse_recs(&docinfo)?;
    let o = cfb_streams(orig)?;
    let comp_o = header_attr(&o)? & 1 == 1;
    let names = section_names(&s)?;
    let o_names = section_names(&o)?;
    if names.len() != o_names.len() {
        return Err(perr(format!("구역 수: O {}, R0' {}", o_names.len(), names.len())));
    }
    let tags = line_seg_tags(&o);
    let mut out = Captured {
        sections: Vec::new(),
        docinfo_r0: docinfo,
        locks: Vec::new(),
        paras: Vec::new(),
        pages: Vec::new(),
        notes: Vec::new(),
        highest: Highest::default(),
        tails: Vec::new(),
    };
    for (k, (name, o_name)) in names.iter().zip(&o_names).enumerate() {
        let whole = plain(&s, name, comp)?;
        let (b, tail) = split_tail(&whole)?;
        let ur = units(&parse_recs(b)?);
        let hashes = ur.iter().map(|u| unit_hash(&b[u.start..u.end])).collect::<Result<Vec<_>, _>>()?;
        let whole_o = plain(&o, o_name, comp_o)?;
        let (ob, tail_o) = split_tail(&whole_o)?;
        out.tails.push(Tail { r0: Sha256::digest(tail).into(), kept: tail == tail_o });
        memo_tail::see(&mut out.highest, &whole_o)?;
        let uo = units(&parse_recs(ob)?);
        if uo.len() != ur.len() {
            return Err(PreserveError::UnitCount { section: k as u32 });
        }
        let paras = leading_paragraphs(&uo, k as u32)?;
        if leading_paragraphs(&ur, k as u32)? != paras {
            return Err(PreserveError::UnitCount { section: k as u32 });
        }
        let mut locks = Vec::with_capacity(uo.len());
        for (i, ((u, v), h)) in uo.iter().zip(&ur).zip(&hashes).enumerate() {
            let (ou, ru) = (&ob[u.start..u.end], &b[v.start..v.end]);
            let ho = unit_hash(ou)?;
            if ho.full == h.full || ho.masked == h.masked {
                locks.push(UnitLock::Open);
                continue;
            }
            // 문단 단위만 모형 문단과 짝이 있다(뒤쪽 문단 아닌 단위는 늘 잠김). 구역 끝 목록은 단위에 들지 않는다(`split_tail`).
            let shape = model.filter(|_| opt.inner && i < paras).and_then(|m| m.sections.get(k)?.get(i));
            locks.push(shape.and_then(|m| inner_lock(ou, ru, m, opt)).unwrap_or(UnitLock::Locked));
        }
        let pairs: Vec<(&[u8], &[u8], bool)> = uo
            .iter()
            .zip(&ur)
            .zip(&locks)
            .take(paras)
            .map(|((u, v), l)| (&ob[u.start..u.end], &b[v.start..v.end], matches!(l, UnitLock::Open)))
            .collect();
        let tagged = tags.contains(&Sha256::digest(&whole_o).into());
        out.pages.push(page_def::hwp_gate(&pairs, !tagged));
        out.notes.push(note_num::gates::<HwpNotes>(uo.iter().zip(&ur).map(|(u, v)| (&ob[u.start..u.end], &b[v.start..v.end]))));
        out.sections.push(hashes);
        out.locks.push(locks);
        out.paras.push(paras);
    }
    Ok(out)
}

/// O 단위 `o`와 R0' 단위 `r`(풀린 레코드 바이트)의 단위 안 지도. 두 나무를 세울 수 없거나 모양이 다르거나
/// 열린 글이 없으면 `None`. 자기 부분·하위 나무 비교는 줄 배치를 가린다(`masked`).
fn inner_lock(o: &[u8], r: &[u8], model: &ParaShape, opt: CaptureOptions) -> Option<UnitLock> {
    let (to, tb) = (hwp_tree(o)?, hwp_tree(r)?);
    let mut eq = |x: &Node, y: &Node| {
        let own = |n: &Node, u: &[u8]| -> Option<Vec<MaskedRec>> {
            let mut v = Vec::new();
            for rg in n.own() {
                v.extend(masked(u.get(rg.clone())?)?);
            }
            // ③: 글(`text`) 비교에서만 확장 컨트롤 글자의 덧붙은 값을 가린다(`whole`은 가리지 않는다).
            if opt.ext_payload {
                mask_ext_payloads(&mut v)?;
            }
            Some(v)
        };
        let text = matches!((own(x, o), own(y, r)), (Some(a), Some(b)) if a == b);
        let whole = text
            && matches!((o.get(x.span()).and_then(masked), r.get(y.span()).and_then(masked)), (Some(a), Some(b)) if a == b);
        (text, whole)
    };
    let mut root = root_lock(&to, &tb, model, opt, &mut eq)?;
    let kinds = |n: &Node| match n.label.as_str() {
        "head" => vec![true],
        "foot" => vec![false],
        _ => Vec::new(),
    };
    let same = |x: &Node, y: &Node| {
        matches!((o.get(x.span()), r.get(y.span())), (Some(a), Some(b)) if inner_hwp::same_but_numbers(a, b))
    };
    let heads = open_heads(&to, &tb, model, kinds, same);
    let same = |x: &Node, y: &Node| {
        matches!((o.get(x.span()).and_then(masked), r.get(y.span()).and_then(masked)), (Some(a), Some(b)) if a == b)
    };
    open_notes(&mut root, &to, &tb, model, |n| usize::from(n.label == "fn  "), same);
    Some(UnitLock::Inner(Box::new(InnerUnit { r0: r.into(), root, heads, ends: Vec::new() })))
}

/// 레코드 하나의 (태그, level, 줄 배치를 가린 몸).
pub(crate) type MaskedRec = (u16, u16, Vec<u8>);

/// 가린 레코드 열에서 PARA_TEXT 몸의 확장 컨트롤 글자 덧붙은 값(`records::ext_payloads`)을 0으로 본다(③).
/// PARA_TEXT 몸을 풀지 못하면(홀수 길이, 잘린 8단위) `None`.
pub(crate) fn mask_ext_payloads(v: &mut [MaskedRec]) -> Option<()> {
    for (_, _, body) in v.iter_mut().filter(|(t, _, _)| *t == TAG_PARA_TEXT) {
        for (_, r) in ext_payloads(body)? {
            body.get_mut(r)?.fill(0);
        }
    }
    Some(())
}

/// 레코드 열을 줄 배치를 가려 읽는다: PARA_LINE_SEG는 빼고 PARA_HEADER 몸 16..18(줄 수)은 0으로 본다
/// (`unit_hash`의 masked와 같은 가림). 레코드를 못 풀면 `None`.
fn masked(b: &[u8]) -> Option<Vec<MaskedRec>> {
    let recs = parse_recs(b).ok()?;
    Some(
        recs.iter()
            .filter(|x| x.tag != TAG_PARA_LINE_SEG)
            .map(|x| {
                let mut body = b[x.body..x.end].to_vec();
                if x.tag == TAG_PARA_HEADER && body.len() >= 18 {
                    body[16] = 0;
                    body[17] = 0;
                }
                (x.tag, x.level, body)
            })
            .collect(),
    )
}

pub(crate) fn merge(
    base: &PreserveBase,
    r1: &[u8],
    journal: &EditJournal,
    opt: &PreserveOptions,
) -> Result<(Vec<u8>, MergeReport), PreserveError> {
    let o = cfb_streams(&base.orig)?;
    let r = cfb_streams(r1)?;
    let attr_o = header_attr(&o)?;
    // 본문이 `/ViewText`에 있는 문서(배포용 비트가 없어도 rhwp는 그쪽을 읽는다)는 BodyText를 고쳐도 소용없다.
    if attr_o & (ATTR_PASSWORD | ATTR_DISTRIBUTION) != 0 || o.keys().any(|n| n.starts_with("/ViewText/")) {
        return Err(PreserveError::Unsupported);
    }
    let comp_o = attr_o & 1 == 1;
    let comp_r = compressed(&r)?;

    // 새 구역 스트림(구역 더하기)은 하지 않는다.
    if r.keys().any(|n| n.starts_with("/BodyText/") && !o.contains_key(n)) {
        return Err(PreserveError::NewSection);
    }
    let o_sections = section_names(&o)?;
    if o_sections.len() != base.sections.len() {
        return Err(perr(format!("원본 구역 {}개, 기준 구역 {}개", o_sections.len(), base.sections.len())));
    }
    if let Some(missing) = o_sections.iter().find(|n| !r.contains_key(*n)) {
        return Err(perr(format!("R1에 {missing}가 없음")));
    }

    let mut report = MergeReport::default();
    let mut replace: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    // 압축하지 않고 그대로 갈아 쓸 스트림(rhwp 줄 배치 표지).
    let mut raw_replace: Vec<(&str, Vec<u8>)> = Vec::new();

    let o_di = plain(&o, "/DocInfo", comp_o)?;
    let mut r_di = plain(&r, "/DocInfo", comp_r)?;
    // R1이 받은 문서 정보를 그대로 썼으면 번호도 그대로다(끝에 채움이 붙어 풀지 못하는 것도 있다).
    let slots = if r_di == o_di { None } else { Slots::of(&base.docinfo_r0, &r_di)? };
    if let Some(s) = &slots {
        r_di = s.info(&base.docinfo_r0, &r_di)?;
    }
    let (di, appended) = merge_docinfo(&o_di, &base.docinfo_r0, &r_di)?;
    report.docinfo_original = di == o_di;
    report.header_appended = appended;
    if !report.docinfo_original {
        replace.insert("/DocInfo".to_string(), di);
    }

    let (o_tags, r_tags) = (line_seg_tags(&o), line_seg_tags(&r));
    // 받은 구역들과 저장본의 구역들.
    let (mut was, mut now): (Vec<Vec<u8>>, Vec<Vec<u8>>) = (Vec::new(), Vec::new());
    let mut new_tags: Vec<[u8; 32]> = Vec::new();
    for (k, name) in o_sections.iter().enumerate() {
        let ob = plain(&o, name, comp_o)?;
        let mut rb = plain(&r, name, comp_r)?;
        if ob == rb {
            now.push(ob.clone());
            was.push(ob);
            continue;
        }
        let digest = |b: &[u8]| -> [u8; 32] { Sha256::digest(b).into() };
        let (o_auth, r_auth) = (o_tags.contains(&digest(&ob)), r_tags.contains(&digest(&rb)));
        if let Some(s) = &slots {
            rb = s.body(&rb)?;
        }
        let ((o_body, o_tail), (r_body, r_tail)) = (split_tail(&ob)?, split_tail(&rb)?);
        let mut merged = merge_section(
            k as u32,
            o_body,
            Base {
                hashes: &base.sections[k],
                locks: base.locks.get(k).map(Vec::as_slice).unwrap_or(&[]),
                ext: base.options.ext_payload,
                strip_synth: r_auth && !o_auth,
                page: base.pages.get(k).and_then(|g| g.vals),
                notes: base.notes.get(k),
            },
            r_body,
            journal,
            opt,
            &mut report,
        )?;
        // 구역 끝 목록(메모의 글과 바탕쪽)은 마지막 문단과 따로 합친다(`memo_tail`).
        let tail = base.tails.get(k).ok_or(PreserveError::UnitCount { section: k as u32 })?;
        if digest(r_tail) == tail.r0 {
            merged.extend_from_slice(o_tail);
        } else {
            let locked = PreserveError::Locked { section: k as u32 };
            // rhwp는 문서의 메모를 모두 마지막 구역에 쓴다.
            if !tail.kept || k + 1 != o_sections.len() {
                return Err(locked);
            }
            let numbers = |s: &BTreeMap<String, Vec<u8>>, comp: bool| {
                let all = o_sections.iter().map(|n| plain(s, n, comp)).collect::<Result<Vec<_>, _>>()?;
                memo_tail::memo_numbers(all.iter().map(Vec::as_slice))
            };
            let both = memo_tail::merge(o_tail, r_tail, &numbers(&o, comp_o)?, &numbers(&r, comp_r)?, |n| journal.memo_edited(n))?;
            merged.extend(both.ok_or(locked)?);
        }
        if merged != ob {
            // O 구역과 R1 구역이 둘 다 rhwp 표지로 인증되면(둘 다 bit 31 = rhwp 합성 줄) 병합 구역도 그 뜻이다.
            if o_auth && r_auth {
                new_tags.push(digest(&merged));
            }
            replace.insert(name.clone(), merged.clone());
        }
        now.push(merged);
        was.push(ob);
    }
    // rhwp 줄 배치 표지(`/RhwpLineSegTags`, rhwp `model/line_seg_tags.rs`): rhwp는 구역 레코드 바이트의 해시가
    // 이 스트림에 있을 때만 줄 배치 tag bit 31을 자기 합성 줄 표지로 읽고, 없으면 한/글 저장 줄로 읽어 쪽 나누기가
    // 달라진다(rhwp parser/body_text.rs 494–501). O가 이미 이 스트림으로 구역을 인증하던 문서(rhwp가 만든 문서)면
    // 갈아 쓴 구역의 해시를 O 스트림 끝에 덧붙인다(O 바이트는 앞에 그대로). O에 없던 스트림은 만들지 않는다
    // (한/글이 만든 구역의 bit 31은 한/글 속성이라 구역째 rhwp 뜻으로 바꿀 수 없다).
    if let Some(tags) = o.get(LINE_SEG_TAGS).filter(|_| !new_tags.is_empty()) {
        let mut out = tags.clone();
        for d in &new_tags {
            if !o_tags.contains(d) {
                out.extend_from_slice(d);
            }
        }
        if out.len() <= LINE_SEG_TAGS_MAX && out != *tags {
            raw_replace.push((LINE_SEG_TAGS, out));
        }
    }

    // 그림 묶음의 이름은 대소문자를 가리지 않는다. 그림을 지우고 저장하면 그 스트림은 가리키는 기록 없이 남고, 다시 연 rhwp는 새 그림에 같은 번호를 준다.
    // 그런 주인 없는 스트림만 새 바이트로 갈아 쓴다. O가 가리키는 스트림은 이름이 같아도 받은 그대로 둔다.
    let owners = (!report.docinfo_original).then(|| bin_streams(&o_di).zip(bin_streams(replace.get("/DocInfo")?))).flatten();
    let taken_over = |n: &str| owners.as_ref().is_some_and(|(was, now)| !was.contains(&n.to_uppercase()) && now.contains(&n.to_uppercase()));
    let mut added: Vec<(&String, &Vec<u8>)> = Vec::new();
    for (n, v) in &r {
        if !n.starts_with("/BinData/") {
            if !o.contains_key(n) {
                report.dropped_streams.push(n.clone());
            }
            continue;
        }
        match o.iter().find(|(had, _)| had.eq_ignore_ascii_case(n)) {
            Some((_, was)) if was == v || !taken_over(n) => {}
            _ => added.push((n, v)),
        }
    }
    report.added_items = added.iter().map(|(n, _)| (*n).clone()).collect();
    if replace.is_empty() && added.is_empty() {
        return Ok((base.orig.to_vec(), report));
    }
    // 문서 이력에 든 앞 판의 글은 읽지 않는다. 이력이 있으면 그림을 비우지 않는다.
    let gone = if o.keys().any(|n| n.starts_with("/DocHistory")) {
        Vec::new()
    } else {
        vacated((&o_di, &was), (replace.get("/DocInfo").unwrap_or(&o_di), &now))
    };

    let io = |e: std::io::Error| perr(format!("CFB 쓰기: {e}"));
    let mut c = cfb::CompoundFile::open(Cursor::new(base.orig.to_vec())).map_err(io)?;
    // 갈아 쓰거나 없앨 스트림은 먼저 0으로 덮는다. 그러지 않으면 지운 글과 그림의 바이트가 파일의 빈 자리에 남는다.
    for (name, was) in &o {
        if replace.contains_key(name) || raw_replace.iter().any(|(n, _)| n == name) || added.iter().any(|(n, _)| n.eq_ignore_ascii_case(name)) || gone.iter().any(|v| v.name.eq_ignore_ascii_case(name)) {
            c.open_stream(name).map_err(io)?.write_all(&vec![0; was.len()]).map_err(io)?;
        }
    }
    let put = |c: &mut cfb::CompoundFile<Cursor<Vec<u8>>>, name: &str, data: &[u8]| c.create_stream(name).and_then(|mut s| s.write_all(data)).map_err(io);
    for (name, body) in &replace {
        put(&mut c, name, &if comp_o { deflate(body) } else { body.clone() })?;
    }
    for (name, data) in &raw_replace {
        put(&mut c, name, data)?;
    }
    for v in gone {
        let Some(name) = o.keys().find(|n| n.eq_ignore_ascii_case(&v.name)) else { continue };
        match v.slot {
            Some(how) => put(&mut c, name, &if how == 1 || how == 0 && comp_o { deflate(BLANK) } else { BLANK.to_vec() })?,
            None => c.remove_stream(name).map_err(io)?,
        }
    }
    for (name, data) in added {
        if !c.exists("/BinData") {
            c.create_storage("/BinData").map_err(io)?;
        }
        put(&mut c, name, data)?;
    }
    c.flush().map_err(io)?;
    Ok((c.into_inner().into_inner(), report))
}

/// DocInfo의 그림 묶음 기록(문서 안에 든 것)이 가리키는 스트림 이름들(대문자로). 풀지 못하면 `None`.
fn bin_streams(di: &[u8]) -> Option<HashSet<String>> {
    let recs = parse_recs(di).ok()?;
    let mut out = HashSet::new();
    for r in recs.iter().filter(|r| r.tag == TAG_BIN_DATA) {
        let units: Vec<u16> = di[r.body..r.end].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
        // 속성의 아래 네 비트: 1 그림, 2 OLE. 그 밖은 바깥 파일을 잇는 것이라 스트림이 없다.
        let [attr, id, len, ext @ ..] = &units[..] else { continue };
        if matches!(attr & 0xf, 1 | 2) {
            out.insert(format!("/BinData/BIN{id:04X}.{}", String::from_utf16_lossy(ext.get(..usize::from(*len))?)).to_uppercase());
        }
    }
    Some(out)
}

/// rhwp 줄 배치 표지 스트림 이름·머리·상한(rhwp `model/line_seg_tags.rs`의 `HWP_STREAM`·`MAGIC`·`MAX_BYTES`).
const LINE_SEG_TAGS: &str = "/RhwpLineSegTags";
const LINE_SEG_TAGS_MAGIC: &[u8] = b"RHWPLT01";
const LINE_SEG_TAGS_MAX: usize = 64 * 1024;

/// 표지 스트림이 인증하는 구역 해시들. 없거나 형식이 틀리거나 상한(`LINE_SEG_TAGS_MAX`)을 넘으면 빈 열(rhwp
/// `authenticates_section`과 같다: 상한을 넘은 스트림은 어떤 구역도 인증하지 않는다).
fn line_seg_tags(s: &BTreeMap<String, Vec<u8>>) -> Vec<[u8; 32]> {
    let Some(body) = s
        .get(LINE_SEG_TAGS)
        .filter(|b| b.len() <= LINE_SEG_TAGS_MAX)
        .and_then(|b| b.strip_prefix(LINE_SEG_TAGS_MAGIC))
    else {
        return Vec::new();
    };
    if body.len() % 32 != 0 {
        return Vec::new();
    }
    body.as_chunks::<32>().0.to_vec()
}

/// 앞쪽 문단 단위 수. 문단 단위(PARA_HEADER로 시작)는 모두 앞에 몰려 있어야 한다.
fn leading_paragraphs(us: &[Unit], section: u32) -> Result<usize, PreserveError> {
    let n = us.iter().take_while(|u| u.tag == TAG_PARA_HEADER).count();
    if us[n..].iter().any(|u| u.tag == TAG_PARA_HEADER) {
        return Err(PreserveError::UnitCount { section });
    }
    Ok(n)
}

/// 구역 하나의 기준: R0' 단위 해시와 O 단위 잠금.
struct Base<'a> {
    hashes: &'a [UnitHash],
    locks: &'a [UnitLock],
    /// ③ 기준이 덧붙은 값을 가려 글을 열었다(`CaptureOptions::ext_payload`). 단위 안 병합이 덧붙은 값을 되심는다.
    ext: bool,
    /// O 구역은 rhwp 표지로 인증되지 않고(한/글 줄로 읽힘) R1 구역은 인증된다. 그러면 R1 단위의 rhwp 합성 줄(bit 31)이
    /// 병합본에서 한/글 저장 줄로 읽혀 R1과 다르게 조판되므로(rhwp parser/body_text.rs 494–501), 그 단위의 최상위
    /// 줄 배치를 빼서(`EditedLineSeg::Strip`과 같은 표현) rhwp가 다시 재게 한다. `EditedLineSeg::Keep`일 때만, 그리고
    /// 개체(`gso `)를 품은 단위만: 한/글이 줄 배치 없는 문단을 어떻게 읽는지 확인 전이라 글만 고친 문단은 그대로 둔다.
    strip_synth: bool,
    /// R0'의 용지 값(`page_def`). 읽지 못했으면 `None`: 용지가 바뀐 것을 알 수 없으므로 예전 규칙만 쓴다.
    page: Option<PageVals>,
    /// R0'의 각주·미주 번호(`note_num`).
    notes: Option<&'a NoteGates>,
}

/// 구역 스트림 하나 병합. 편집 지도가 `None`(손대지 않은 구역)이면 항등 지도로 본다.
/// 잠긴 O 단위를 R1 단위로 바꾸거나 빼야 하면 `Locked`(이중 안전).
fn merge_section(
    section: u32,
    o: &[u8],
    base: Base<'_>,
    r: &[u8],
    journal: &EditJournal,
    opt: &PreserveOptions,
    report: &mut MergeReport,
) -> Result<Vec<u8>, PreserveError> {
    let h0 = base.hashes;
    let uo = units(&parse_recs(o)?);
    let ur = units(&parse_recs(r)?);
    if uo.len() != h0.len() || base.locks.len() != uo.len() {
        // O와 R0'의 단위 수가 다르면 짝을 지을 수 없다.
        return Err(PreserveError::UnitCount { section });
    }
    let nop = leading_paragraphs(&uo, section)?;
    let nrp = leading_paragraphs(&ur, section)?;
    let identity: Vec<Option<u32>>;
    let map = match journal.section(section) {
        Some(m) => m,
        None => {
            identity = (0..nop as u32).map(Some).collect();
            &identity
        }
    };
    if map.len() != nrp || ur.len() - nrp != uo.len() - nop {
        return Err(PreserveError::UnitCount { section });
    }
    let mut last: Option<u32> = None;
    for o_idx in map.iter().flatten() {
        if *o_idx as usize >= nop {
            return Err(PreserveError::UnitCount { section });
        }
        if last.is_some_and(|l| l >= *o_idx) {
            return Err(perr(format!("구역 {section} 편집 지도의 원본 번호가 늘어나지 않음")));
        }
        last = Some(*o_idx);
    }

    let slice = |b: &'_ [u8], u: &Unit| -> Vec<u8> { b[u.start..u.end].to_vec() };
    let layout = super::untouched_layout(section, journal, opt);
    // 본문 폭이 바뀐(또는 바뀌었다가 돌아온) 구역인가(`page_def`): 원본에서 온 단위의 줄 배치를 R1에 맞춘다.
    let r_page = ur.first().and_then(|u| page_def::hwp_vals(&r[u.start..u.end]));
    let wide = journal.refolded(section)
        || matches!((base.page, r_page), (Some(b), Some(v)) if b.body_width() != v.body_width());
    // 각주나 미주를 넣거나 지워 다시 매긴 번호의 종류들(`note_num`).
    let misfit = |why| PreserveError::InnerConflict { section, why };
    let renoted = note_num::renoted(journal, section, base.notes).map_err(misfit)?;
    let mut used = vec![false; uo.len()];
    // 받은 본문의 최상위 문단에 줄 배치가 하나도 없는가("없던 줄").
    let bare = base.strip_synth && !parse_recs(o)?.iter().any(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1);
    let mut out = Vec::with_capacity(r.len().max(o.len()));
    // 문단 단위는 지도대로, 문단 아닌 꼬리 단위는 같은 순번의 O 단위와 짝짓는다.
    let tail = (0..ur.len() - nrp).map(|t| (nrp + t, Some((nop + t) as u32)));
    let pairs = map.iter().copied().enumerate().chain(tail);
    for (i, o_idx) in pairs {
        let mut r_unit = slice(r, &ur[i]);
        // R1의 번호를 R0' 것으로 되돌려 놓고 고른 뒤, 고른 조각에 R1의 번호를 심는다.
        let mut numbers = None;
        if let Some((back, v)) = o_idx.and_then(|oi| note_num::all_back::<HwpNotes>(&r_unit, base.notes, &renoted, oi)) {
            (r_unit, numbers) = (back, Some(v));
        }
        // 원본에서 온 조각이면 `from_o`.
        let mut from_o = true;
        let mut picked = match o_idx {
            Some(oi) => {
                let oi = oi as usize;
                let o_unit = slice(o, &uo[oi]);
                let h = unit_hash(&r_unit)?;
                if h.full == h0[oi].full {
                    report.kept += 1;
                    o_unit
                } else if h.masked == h0[oi].masked {
                    match (layout, graft_layout(&o_unit, &r_unit)) {
                        (LayoutPolicy::Graft, Some(g)) => {
                            report.grafted += 1;
                            g
                        }
                        // 이식할 수 없으면(레코드 배치가 다름) 원본 줄 배치를 둔다. 글은 같다.
                        _ => {
                            report.kept += 1;
                            o_unit
                        }
                    }
                } else if let Some(p) = base.page.and_then(|b| page_def::hwp_plant(&o_unit, &b, &h0[oi], &r_unit)) {
                    // 바뀐 것이 용지 값뿐이다: 잠긴 단위라도 원본에 값만 심는다.
                    report.planted += 1;
                    match layout {
                        LayoutPolicy::Graft => graft_layout(&p, &r_unit).unwrap_or(p),
                        LayoutPolicy::KeepOriginal => p,
                    }
                } else {
                    if base.strip_synth {
                        r_unit = strip_head_line_seg(&r_unit)?;
                    }
                    match &base.locks[oi] {
                        UnitLock::Open => {
                            report.rewritten += 1;
                            from_o = false;
                            let how = if opt.restyled_lineseg != EditedLineSeg::Keep && top_made(&r_unit)? && restyled(&o_unit, &r_unit)? {
                                report.restyled += 1;
                                opt.restyled_lineseg
                            } else {
                                rewrite_how(&r_unit, base.strip_synth, opt)?
                            };
                            edited(&r_unit, how)?
                        }
                        UnitLock::Locked => return Err(PreserveError::Locked { section }),
                        UnitLock::Inner(inner) => {
                            let at = UnitAt { section, para: oi as u32, journal };
                            let merged = inner_hwp::merge_unit_with(&o_unit, inner, &r_unit, at, opt, base.ext, wide)?;
                            report.inner += 1;
                            merged
                        }
                    }
                }
            }
            None => {
                report.rewritten += 1;
                from_o = false;
                edited(&r_unit, rewrite_how(&r_unit, base.strip_synth, opt)?)?
            }
        };
        if wide && i < nrp {
            if from_o {
                match page_def::hwp_relayout(&picked, &r_unit, base.strip_synth) {
                    Some(p) => {
                        report.relaid += u32::from(p != picked);
                        picked = p;
                    }
                    // 통째로 열린 단위는 R1과 뜻이 같으므로 R1을 쓴다.
                    None if o_idx.is_some_and(|oi| matches!(base.locks[oi as usize], UnitLock::Open)) => {
                        report.rewritten += 1;
                        from_o = false;
                        picked = edited(&r_unit, opt.edited_lineseg)?;
                    }
                    None => return Err(PreserveError::InnerConflict { section, why: "줄 배치" }),
                }
            }
            if !from_o && base.strip_synth && has_line_seg_bit31(&picked)? {
                picked = strip_line_seg(&picked)?;
            }
        }
        if base.strip_synth {
            let lines = new_lines(o_idx.map(|oi| &o[uo[oi as usize].start..uo[oi as usize].end]), bare, &picked)?;
            report.new_lines += lines.len() as u32;
            if opt.drop_new_lines {
                picked = without_lines(picked, &lines);
            }
        }
        if let Some(v) = numbers {
            let p = note_num::plant::<HwpNotes>(picked.clone(), &v).map_err(misfit)?;
            report.renumbered += u32::from(from_o && p != picked);
            picked = p;
        }
        if let (true, Some(oi)) = (from_o, o_idx) {
            used[oi as usize] = true;
        }
        out.extend_from_slice(&picked);
    }
    // 출력에 그대로(또는 줄 배치만 바꿔) 들지 않은 잠긴 O 단위가 있으면 거절한다.
    if used.iter().zip(base.locks).any(|(u, l)| !u && !matches!(l, UnitLock::Open)) {
        return Err(PreserveError::Locked { section });
    }
    Ok(out)
}

/// "없던 줄"(모듈 주석): `x`에서 받은 파일에 줄 배치가 없던 문단에 생긴 rhwp가 스스로 잰 줄마다 (문단 머리의 줄 수 자리, 줄 배치 레코드).
/// O 단위에 줄 배치가 하나도 없으면 안쪽 문단까지 모두, 최상위 문단에만 없으면 최상위 문단만 본다(줄 배치가 섞여 있는 안쪽 문단은 어느
/// 것이 받은 줄인지 가르지 못한다). 새 문단(`o` 없음)은 O 본문의 최상위 문단에 줄 배치가 하나도 없을 때(`bare`) 최상위 문단만 본다.
fn new_lines(o: Option<&[u8]>, bare: bool, x: &[u8]) -> Result<Vec<(usize, Range<usize>)>, PreserveError> {
    let (top, all) = match o {
        Some(o) => {
            let segs: Vec<u16> = parse_recs(o)?.iter().filter(|r| r.tag == TAG_PARA_LINE_SEG).map(|r| r.level).collect();
            (!segs.contains(&1), segs.is_empty())
        }
        None => (bare, false),
    };
    let mut out = Vec::new();
    let mut heads: Vec<Rec> = Vec::new();
    for r in parse_recs(x)? {
        if r.tag == TAG_PARA_HEADER && r.end - r.body >= LINE_COUNT_AT.end {
            heads.push(r);
        } else if r.tag == TAG_PARA_LINE_SEG && (all || top && r.level == 1) && self_laid(&x[r.body..r.end]) {
            let head = heads.iter().rev().find(|h| h.level + 1 == r.level);
            out.extend(head.map(|h| (h.body + LINE_COUNT_AT.start, r.start..r.end)));
        }
    }
    Ok(out)
}

/// `new_lines`가 찾은 줄을 뺀 단위.
fn without_lines(mut x: Vec<u8>, lines: &[(usize, Range<usize>)]) -> Vec<u8> {
    for (at, _) in lines {
        x[*at..*at + LINE_COUNT_AT.len()].fill(0);
    }
    for (_, seg) in lines.iter().rev() {
        x.drain(seg.clone());
    }
    x
}

/// R1 단위를 쓸 때 줄 배치를 어떻게 둘지(`Base::strip_synth`).
fn rewrite_how(unit: &[u8], strip_synth: bool, opt: &PreserveOptions) -> Result<EditedLineSeg, PreserveError> {
    Ok(match opt.edited_lineseg {
        EditedLineSeg::Keep if strip_synth && has_gso_control(unit)? && has_line_seg_bit31(unit)? => EditedLineSeg::Strip,
        how => how,
    })
}

fn edited(unit: &[u8], how: EditedLineSeg) -> Result<Vec<u8>, PreserveError> {
    match how {
        EditedLineSeg::Keep => Ok(unit.to_vec()),
        EditedLineSeg::Strip => strip_line_seg(unit),
        EditedLineSeg::ClearBit31 => clear_line_seg_bit31(unit),
    }
}

/// 두 레코드 열이 문서 속성(태그 16) 몸 말고는 같은가.
fn same_but_props(a: &[u8], ra: &[Rec], b: &[u8], rb: &[Rec]) -> bool {
    ra.len() == rb.len()
        && ra.iter().zip(rb).all(|(x, y)| {
            a[x.start..x.end] == b[y.start..y.end] || (x.tag == TAG_DOCUMENT_PROPERTIES && y.tag == x.tag)
        })
}

/// 문단의 스타일 id(몸이 짧으면 `None`)와, 각주·미주·머리말·꼬리말·그리기 개체 안의 문단인가.
type ParaStyle = (Option<u8>, bool);

/// 단위 안 PARA_HEADER들의 스타일(최상위 먼저, 그다음 칸·글상자 등 안쪽 문단, 문서 차례).
fn para_styles(unit: &[u8]) -> Result<Vec<ParaStyle>, PreserveError> {
    let mut out = Vec::new();
    // 글에 스타일을 입히지 못하는 컨트롤: 각주, 미주, 머리말, 꼬리말, 그리기 개체. 그 안의 표도 함께 센다.
    let closed = |body: &[u8]| [b"  nf", b"  ne", b"daeh", b"toof", b" osg"].iter().any(|id| body.starts_with(*id));
    // 지금 들어가 있는 그런 컨트롤의 level.
    let mut within = None;
    for r in &parse_recs(unit)? {
        within = within.filter(|n| r.level > *n);
        let body = unit.get(r.body..r.end).unwrap_or_default();
        if r.tag == TAG_CTRL_HEADER && within.is_none() && closed(body) {
            within = Some(r.level);
        } else if r.tag == TAG_PARA_HEADER {
            out.push((body.get(PARA_STYLE_AT).copied(), within.is_some()));
        }
    }
    Ok(out)
}

/// 안쪽 문단이 든 자리들: 문단 목록마다 level, 표마다 level과 줄 수·칸 수(TABLE 몸 4..8). 문서 차례.
fn holders(unit: &[u8]) -> Result<Vec<(u16, Vec<u8>)>, PreserveError> {
    let of = |r: &Rec| match r.tag {
        TAG_LIST_HEADER => Some((r.level, Vec::new())),
        TAG_TABLE => Some((r.level, unit[r.body..r.end].iter().skip(4).take(4).copied().collect())),
        _ => None,
    };
    Ok(parse_recs(unit)?.iter().filter_map(of).collect())
}

/// O 단위와 R1 단위의 문단 스타일이 다른가(M3d, 계획 "저장 모형" hwp 2). 최상위 문단 스타일이 다르면 참이고,
/// 안쪽 문단 수가 같으면 그 스타일 열이 하나라도 다를 때도 참이다. 안쪽 문단 수가 다르면(칸 나누기·합치기)
/// 짝을 지을 수 없으므로 최상위만 본다. 안쪽만 바뀌었으면 최상위 문단의 줄까지 달라졌을 때만 참이다. 각주·미주·머리말·꼬리말·글상자 안의 문단은 세지 않는다: 스타일을 입힐 수는 없고, 스타일이 다른
/// 두 문단을 합쳤다 나누면 스타일이 달라지지만 빼는 줄 배치는 최상위 문단의 것뿐이고 그 문단은 그대로다. 표의 칸은 센다.
pub(crate) fn restyled(o_unit: &[u8], r_unit: &[u8]) -> Result<bool, PreserveError> {
    let (a, b) = (para_styles(o_unit)?, para_styles(r_unit)?);
    // 문단 수가 같아도 든 자리가 다르면(칸을 지우고 글상자나 캡션을 넣음) 짝이 아니다.
    let paired = a.len() == b.len() && a.iter().zip(&b).all(|(x, y)| x.1 == y.1) && holders(o_unit)? == holders(r_unit)?;
    let differs = |(x, y): (&ParaStyle, &ParaStyle)| !x.1 && x.0 != y.0;
    if a.first() != b.first() {
        return Ok(true);
    }
    // 칸 안 스타일만 바뀌고 표가 든 문단의 줄이 받은 그대로면 뺄 까닭이 없다. 빼면 화면과 다르게 쪽이 나뉜다.
    Ok(paired && a.iter().zip(&b).any(differs) && top_lines(o_unit)? != top_lines(r_unit)?)
}

/// 최상위 문단에 스스로 잰 줄(bit 31)이 있는가.
fn top_made(unit: &[u8]) -> Result<bool, PreserveError> {
    Ok(parse_recs(unit)?.iter().any(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1 && self_laid(&unit[r.body..r.end])))
}

/// 최상위 문단의 줄 배치 몸들. 스스로 잰 줄의 표지(bit 31)는 빼고 본다: 받은 줄로 읽은 문서에서는 지워져 있다.
fn top_lines(unit: &[u8]) -> Result<Vec<u8>, PreserveError> {
    let unit = clear_line_seg_bit31(unit)?;
    Ok(parse_recs(&unit)?.iter().filter(|r| r.tag == TAG_PARA_LINE_SEG && r.level == 1).flat_map(|r| &unit[r.start..r.end]).copied().collect())
}

/// 레코드 하나의 무리 열쇠: (태그, 언어 칸, level). FACE_NAME만 언어 칸이 있고(그 스트림의 ID_MAPPINGS 글꼴 수로
/// 가른다, 못 가르면 `LANG_UNKNOWN`) 나머지는 0.
type GroupKey = (u16, u8, u16);

fn group_keys(b: &[u8], recs: &[Rec]) -> Vec<GroupKey> {
    let langs = face_langs(b, recs);
    let mut face = 0usize;
    recs.iter()
        .map(|r| {
            let lang = if r.tag == TAG_FACE_NAME {
                face += 1;
                langs.as_ref().and_then(|l| l.get(face - 1).copied()).unwrap_or(LANG_UNKNOWN)
            } else {
                0
            };
            (r.tag, lang, r.level)
        })
        .collect()
}

/// ID_MAPPINGS 몸의 u32 열.
fn idm_counts(b: &[u8], recs: &[Rec]) -> Option<Vec<usize>> {
    let r = recs.iter().find(|r| r.tag == TAG_ID_MAPPINGS)?;
    let body = b.get(r.body..r.end)?;
    Some(body.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c) as usize).collect())
}

/// FACE_NAME 레코드마다(차례대로) 언어 칸. ID_MAPPINGS 글꼴 수의 합이 FACE_NAME 수와 다르면 `None`.
fn face_langs(b: &[u8], recs: &[Rec]) -> Option<Vec<u8>> {
    let idm = idm_counts(b, recs)?;
    let counts = idm.get(IDM_FONTS..IDM_FONTS + 7)?;
    let faces = recs.iter().filter(|r| r.tag == TAG_FACE_NAME).count();
    if counts.iter().sum::<usize>() != faces {
        return None;
    }
    Some(counts.iter().enumerate().flat_map(|(l, n)| std::iter::repeat_n(l as u8, *n)).collect())
}

/// 덧붙인 모양 표와 수(`MergeReport::header_appended`).
type Appended = Vec<(String, u32)>;

/// 표 이름(`MergeReport::header_appended`, hwpx와 같은 이름).
fn appended_name(k: GroupKey) -> Option<String> {
    const LANGS: [&str; 7] = ["HANGUL", "LATIN", "HANJA", "JAPANESE", "OTHER", "SYMBOL", "USER"];
    match k.0 {
        TAG_CHAR_SHAPE => Some("charPr".into()),
        TAG_PARA_SHAPE => Some("paraPr".into()),
        TAG_BORDER_FILL => Some("borderFill".into()),
        TAG_TAB_DEF => Some("tabPr".into()),
        TAG_FACE_NAME => LANGS.get(k.1 as usize).map(|l| format!("font#{l}")),
        _ => None,
    }
}

/// R0'의 레코드마다 짝이 되는 O 레코드의 순번. 차례까지 같으면 제자리끼리다. rhwp는 ID_MAPPINGS 아래를 태그 차례로 모아 다시 쓰므로, 그 아래의
/// 차례만 다르면 같은 태그의 몇째인지로 짝짓고 짝끼리 바이트가 같아야 한다. 그 밖은 `None`.
fn placed((o, ro): (&[u8], &[Rec]), (r0, r0r): (&[u8], &[Rec])) -> Option<Vec<usize>> {
    let same = |a: &Rec, b: &Rec| a.tag == b.tag && a.level == b.level;
    if ro.len() != r0r.len() {
        return None;
    }
    if ro.iter().zip(r0r).all(|(a, b)| same(a, b)) {
        return Some((0..ro.len()).collect());
    }
    let start = r0r.iter().position(|r| r.tag == TAG_ID_MAPPINGS)? + 1;
    let end = start + r0r[start..].iter().take_while(|r| r.level == 1).count();
    let mut used = vec![false; ro.len()];
    (0..ro.len())
        .map(|i| {
            let b = &r0r[i];
            let k = if (start..end).contains(&i) {
                (start..end).find(|k| !used[*k] && same(&ro[*k], b)).filter(|k| o[ro[*k].start..ro[*k].end] == r0[b.start..b.end])?
            } else {
                Some(i).filter(|k| same(&ro[*k], b))?
            };
            used[k] = true;
            Some(k)
        })
        .collect()
}

/// 레코드 `rec`의 몸.
fn body_of(rec: &[u8]) -> Option<&[u8]> {
    match parse_recs(rec).ok()?.as_slice() {
        [r] => rec.get(r.body..r.end),
        _ => None,
    }
}

/// ID_MAPPINGS 레코드 `o`에서 R0'와 R1이 다른 수만 그 차이만큼 바꾼 것. 받은 파일의 길이(옛 판은 짧다)와 다른 수는 그대로다.
fn counted(o: &[u8], r0: &[u8], r1: &[u8]) -> Option<Vec<u8>> {
    let words = |rec: &[u8]| Some(body_of(rec)?.as_chunks::<4>().0.iter().map(|c| u32::from_le_bytes(*c)).collect::<Vec<_>>());
    let (r0, r1) = (words(r0)?, words(r1)?);
    let mut out = o.to_vec();
    let head = o.len() - body_of(o)?.len();
    let of = |v: &[u32], i: usize| v.get(i).copied().unwrap_or(0);
    for i in (0..r0.len().max(r1.len())).filter(|i| of(&r0, *i) != of(&r1, *i)) {
        let at = out.get_mut(head + i * 4..head + i * 4 + 4)?.first_chunk_mut::<4>()?;
        *at = u32::from_le_bytes(*at).checked_add(of(&r1, i))?.checked_sub(of(&r0, i))?.to_le_bytes();
    }
    Some(out)
}

/// DocInfo: R1이 O나 R0'와 문서 속성(태그 16)만 다르면 O 그대로(R0'와 먼저 견준다. 끝에 레코드가 아닌 채움이 붙은 O는 한/글도 rhwp도
/// 열지만 여기서는 풀지 못하므로, 모양이 바뀌지 않았으면 풀지 않고 둔다). 아니면 R1이 R0'에 **덧붙기만** 했어야 한다(M3d):
/// R0' 레코드를 차례로 걸으며 R1 레코드를 견준다.
/// - 같은 무리·같은 바이트면 그 자리 O 레코드. 태그 16은 늘 O 것.
/// - 아니면 R1에만 있는 레코드다. 허용 태그(`DOCINFO_APPEND`)이고, R0'의 같은 무리(FACE_NAME은 언어마다)를 다 지난
///   자리이고, 바로 앞 R1 레코드가 같은 무리(무리 끝에 이어 붙음)이거나 R0'에 그 무리가 없고 태그 차례 자리여야 한다.
/// - 그림 묶음(BIN_DATA) 무리는 무리 안에서 맞춘다: 같은 레코드는 O, 다른 레코드는 R1. R1에서 빠진 자리는 먼저 되돌려 놓았다(`bin_slots`).
/// - ID_MAPPINGS는 O의 것에서 R0'와 R1이 다른 수만큼만 바꾼다(`counted`).
/// - 끝에 R0' 레코드가 모두 쓰였어야 하고, 출력 ID_MAPPINGS의 묶음·글꼴·글자 모양·문단 모양 수가 레코드 수와 맞아야 한다. 탭은 덧붙었을 때만
///   본다: 받은 파일의 탭 수가 어긋나도 예전처럼 받는다.
///
/// O의 레코드 차례가 rhwp와 다르면(받은 파일의 글머리표가 스타일 뒤에 있는 것 따위) `placed`가 짝을 짓고, 출력은 O의 차례를 지킨다.
/// 어기면 `HeaderChanged`. O와 R0'의 레코드를 짝지을 수 없어도 `HeaderChanged`.
/// 돌려주는 둘째 값은 덧붙인 모양 표와 수(`MergeReport::header_appended`, 표 이름 차례).
fn merge_docinfo(o: &[u8], r0: &[u8], r1: &[u8]) -> Result<(Vec<u8>, Appended), PreserveError> {
    // rhwp는 문서 정보를 건드리지 않은 고침이면 받은 바이트를 그대로 쓴다(끝의 채움까지). 바이트가 같으면 풀어 볼 것이 없다.
    if r1 == o {
        return Ok((o.to_vec(), Vec::new()));
    }
    let rr = parse_recs(r1)?;
    let r0r = parse_recs(r0)?;
    // R1이 O나 R0'(기준)와 태그 16만 다르면 DocInfo는 바뀌지 않은 것이다 → O 그대로.
    // (O와 R0'의 레코드 순서·level이 달라도 이 경우는 맞출 필요가 없다.)
    if same_but_props(r0, &r0r, r1, &rr) {
        return Ok((o.to_vec(), Vec::new()));
    }
    let ro = parse_recs(o)?;
    if same_but_props(o, &ro, r1, &rr) {
        return Ok((o.to_vec(), Vec::new()));
    }
    let from = placed((o, &ro), (r0, &r0r)).ok_or(PreserveError::HeaderChanged)?;
    let so: Vec<&[u8]> = from.iter().map(|k| &o[ro[*k].start..ro[*k].end]).collect();
    let s0: Vec<&[u8]> = r0r.iter().map(|x| &r0[x.start..x.end]).collect();
    let s1: Vec<&[u8]> = rr.iter().map(|x| &r1[x.start..x.end]).collect();
    let (k0, k1) = (group_keys(r0, &r0r), group_keys(r1, &rr));
    let order = |k: &GroupKey| (k.0, k.1);
    let mut appended: BTreeMap<String, u32> = BTreeMap::new();
    // (O에서 놓일 자리, 레코드). 덧붙은 것은 바로 앞 레코드를 따라간다.
    let mut out: Vec<(usize, Cow<'_, [u8]>)> = Vec::with_capacity(s1.len());
    let mut i = 0usize;
    let mut k = 0usize;
    while let Some(key) = k1.get(k) {
        if key.0 == TAG_BIN_DATA || k0.get(i).is_some_and(|x| x.0 == TAG_BIN_DATA) {
            let bins = |v: &[GroupKey]| v.iter().take_while(|x| x.0 == TAG_BIN_DATA).count();
            let (i_end, k_end) = (i + bins(&k0[i..]), k + bins(&k1[k..]));
            let al = align(&s0[i..i_end], &s1[k..k_end], BIN_ALIGN_MAX_CELLS).ok_or(PreserveError::HeaderChanged)?;
            for (j, m) in al.iter().enumerate() {
                out.push(match m {
                    Some(x) => (from[i + x], so[i + x].into()),
                    None => (out.last().map_or(0, |l| l.0), s1[k + j].into()),
                });
            }
            (i, k) = (i_end, k_end);
            continue;
        }
        if k0.get(i) == Some(key) {
            let kept: Option<Cow<'_, [u8]>> = match key.0 {
                _ if s1[k] == s0[i] => Some(so[i].into()),
                TAG_DOCUMENT_PROPERTIES => Some(so[i].into()),
                TAG_ID_MAPPINGS => Some(counted(so[i], s0[i], s1[k]).ok_or(PreserveError::HeaderChanged)?.into()),
                _ => None,
            };
            if let Some(rec) = kept {
                out.push((from[i], rec));
                i += 1;
                k += 1;
                continue;
            }
        }
        // R1에만 있는 레코드: 무리 끝에 덧붙었는가.
        let tail = DOCINFO_APPEND.contains(&key.0)
            && key.1 != LANG_UNKNOWN
            && !k0[i..].contains(key)
            && match k.checked_sub(1).map(|p| k1[p]) {
                Some(prev) if prev == *key => true,
                prev => {
                    !k0.contains(key)
                        && prev.is_some_and(|p| order(&p) < order(key))
                        && k0.get(i).is_none_or(|n| order(key) < order(n))
                }
            };
        if !tail {
            return Err(PreserveError::HeaderChanged);
        }
        if let Some(name) = appended_name(*key) {
            *appended.entry(name).or_default() += 1;
        }
        out.push((out.last().map_or(0, |l| l.0), s1[k].into()));
        k += 1;
    }
    if i != s0.len() {
        return Err(PreserveError::HeaderChanged);
    }
    out.sort_by_key(|(at, _)| *at);
    let out = out.into_iter().fold(Vec::with_capacity(r1.len().max(o.len())), |mut v, (_, rec)| {
        v.extend_from_slice(&rec);
        v
    });
    // 출력의 ID_MAPPINGS 수가 레코드 수와 맞는가(덧붙인 무리들).
    let rx = parse_recs(&out)?;
    let idm = idm_counts(&out, &rx).ok_or(PreserveError::HeaderChanged)?;
    let count = |t: u16| rx.iter().filter(|r| r.tag == t).count();
    let fonts: Option<usize> = idm.get(IDM_FONTS..IDM_FONTS + 7).map(|c| c.iter().sum());
    let ok = idm.get(IDM_BIN) == Some(&count(TAG_BIN_DATA))
        && fonts == Some(count(TAG_FACE_NAME))
        && idm.get(IDM_BORDER) == Some(&count(TAG_BORDER_FILL))
        && idm.get(IDM_CHAR) == Some(&count(TAG_CHAR_SHAPE))
        && idm.get(IDM_PARA) == Some(&count(TAG_PARA_SHAPE))
        && (!appended.contains_key("tabPr") || idm.get(IDM_TAB) == Some(&count(TAG_TAB_DEF)));
    if !ok {
        return Err(PreserveError::HeaderChanged);
    }
    Ok((out, appended.into_iter().collect()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preserve::records::{TAG_CTRL_HEADER, TAG_PARA_TEXT};

    fn rec(tag: u16, level: u16, body: &[u8]) -> Vec<u8> {
        let h = u32::from(tag) | (u32::from(level) << 10) | ((body.len() as u32) << 20);
        let mut v = h.to_le_bytes().to_vec();
        v.extend_from_slice(body);
        v
    }

    /// 가짜 문단 단위: 머리(줄 수 1), 글, 최상위 줄 배치 한 줄(`bit31`이면 tag bit 31), `gso`면 그림 개체 컨트롤 머리.
    fn unit(gso: bool, bit31: bool) -> Vec<u8> {
        let mut head = [0u8; 22];
        head[16] = 1;
        let mut u = rec(TAG_PARA_HEADER, 0, &head);
        u.extend(rec(TAG_PARA_TEXT, 1, &[0x41, 0, 0x0d, 0]));
        let mut seg = [0u8; 36];
        if bit31 {
            seg[35] = 0x80;
        }
        u.extend(rec(TAG_PARA_LINE_SEG, 1, &seg));
        if gso {
            let mut ctrl = b" osg".to_vec();
            ctrl.extend([0u8; 40]);
            u.extend(rec(TAG_CTRL_HEADER, 1, &ctrl));
        }
        u
    }

    /// 표지 없는 구역(`strip_synth`)에서 R1 단위의 rhwp 합성 줄은 개체(`gso `)를 품은 단위만 뺀다. bit 31 줄이 있어도
    /// 개체가 없으면 줄 배치를 그대로 둔다(한/글이 줄 배치 없는 문단을 어떻게 읽는지 확인 전).
    #[test]
    fn strip_synth_needs_object_and_bit31() {
        let opt = PreserveOptions::default();
        let how = |gso, bit31, strip| rewrite_how(&unit(gso, bit31), strip, &opt).unwrap();
        assert_eq!(how(true, true, true), EditedLineSeg::Strip, "개체 + bit 31 → 뺀다");
        assert_eq!(how(false, true, true), EditedLineSeg::Keep, "개체 없음 → 그대로");
        assert_eq!(how(true, false, true), EditedLineSeg::Keep, "bit 31 없음 → 그대로");
        assert_eq!(how(true, true, false), EditedLineSeg::Keep, "표지 있는 구역 → 그대로");
        // 고친 단위 바이트: 개체 없는 단위는 R1 그대로, 개체 단위는 최상위 줄 배치가 빠지고 줄 수 0.
        let plain = unit(false, true);
        assert_eq!(edited(&plain, how(false, true, true)).unwrap(), plain);
        let stripped = edited(&unit(true, true), how(true, true, true)).unwrap();
        let recs = parse_recs(&stripped).unwrap();
        assert!(!recs.iter().any(|r| r.tag == TAG_PARA_LINE_SEG), "줄 배치가 빠짐");
        assert_eq!(stripped.get(4 + 16..4 + 18), Some(&[0u8, 0][..]), "줄 수 0");
        // 명시한 선택지(한컴 꾸러미)는 조건과 상관없이 그대로 따른다.
        let clear = PreserveOptions { edited_lineseg: EditedLineSeg::ClearBit31, ..opt };
        assert_eq!(rewrite_how(&unit(false, true), true, &clear).unwrap(), EditedLineSeg::ClearBit31);
    }

    /// 표지 스트림이 rhwp 상한(64KiB)을 넘으면 어떤 구역도 인증하지 않는다(rhwp는 그런 스트림을 읽지 않는다).
    #[test]
    fn line_seg_tags_respect_max_bytes() {
        let tags = |n: usize| {
            let mut v = LINE_SEG_TAGS_MAGIC.to_vec();
            for k in 0..n {
                v.extend([k as u8; 32]);
            }
            BTreeMap::from([(LINE_SEG_TAGS.to_string(), v)])
        };
        let fit = (LINE_SEG_TAGS_MAX - LINE_SEG_TAGS_MAGIC.len()) / 32;
        assert_eq!(line_seg_tags(&tags(fit)).len(), fit);
        assert!(line_seg_tags(&tags(fit + 1)).is_empty(), "상한을 넘은 스트림");
        assert!(line_seg_tags(&BTreeMap::new()).is_empty());
    }
}
