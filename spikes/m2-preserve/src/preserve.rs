//! M2 시제품: HWP 원본 보존 저장 층.
//!
//! 입력: 원본 O(파일 바이트), 기준 R0'(원본을 rhwp가 raw 재사용 없이 직렬화한 것, 열 때 한 번 만든다),
//! 편집본 R1(편집 뒤 `export_hwp_native`). 출력: O의 CFB를 그대로 두고 DocInfo·BodyText/Section* 스트림만
//! 다시 짜 넣은 파일.
//!
//! 보존 단위(unit) = 압축을 푼 레코드 스트림에서 level 0 레코드 하나와 그 뒤 level>0 레코드 묶음.
//! 본문에서는 최상위 문단 하나(PARA_HEADER level 0 + 딸린 PARA_TEXT·CTRL·표 칸 문단 전부)다.
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Write};

pub const TAG_PARA_HEADER: u16 = 66;
pub const TAG_PARA_LINE_SEG: u16 = 69;
pub const TAG_DOCUMENT_PROPERTIES: u16 = 16;

#[derive(Clone, Copy, Debug)]
pub struct Rec {
    pub tag: u16,
    pub level: u16,
    pub start: usize,
    pub body: usize,
    pub end: usize,
}

pub fn parse_recs(b: &[u8]) -> Option<Vec<Rec>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if i + 4 > b.len() {
            return None;
        }
        let start = i;
        let h = u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        i += 4;
        let tag = (h & 0x3ff) as u16;
        let level = ((h >> 10) & 0x3ff) as u16;
        let mut size = (h >> 20) as usize;
        if size == 0xfff {
            if i + 4 > b.len() {
                return None;
            }
            size = u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
            i += 4;
        }
        if i + size > b.len() {
            return None;
        }
        out.push(Rec { tag, level, start, body: i, end: i + size });
        i += size;
    }
    Some(out)
}

/// level 0 레코드마다 새 단위. (시작, 끝, 첫 레코드 태그)
pub fn units(recs: &[Rec]) -> Vec<(usize, usize, u16)> {
    let mut out: Vec<(usize, usize, u16)> = Vec::new();
    for r in recs {
        if r.level == 0 || out.is_empty() {
            out.push((r.start, r.end, r.tag));
        } else {
            out.last_mut().unwrap().1 = r.end;
        }
    }
    out
}

pub fn inflate(b: &[u8]) -> Option<Vec<u8>> {
    let mut d = flate2::read::DeflateDecoder::new(b);
    let mut v = Vec::new();
    d.read_to_end(&mut v).ok()?;
    Some(v)
}

pub fn deflate(b: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    e.write_all(b).unwrap();
    e.finish().unwrap()
}

pub fn cfb_streams(bytes: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut out = BTreeMap::new();
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let paths: Vec<std::path::PathBuf> = c.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
    for p in paths {
        let mut s = c.open_stream(&p).map_err(|e| e.to_string())?;
        let mut v = Vec::new();
        s.read_to_end(&mut v).map_err(|e| e.to_string())?;
        out.insert(p.to_string_lossy().to_string(), v);
    }
    Ok(out)
}

pub fn compressed(streams: &BTreeMap<String, Vec<u8>>) -> bool {
    streams.get("/FileHeader").map(|h| h.len() > 36 && h[36] & 1 == 1).unwrap_or(false)
}

pub fn is_record_stream(name: &str) -> bool {
    name == "/DocInfo" || name.starts_with("/BodyText/Section")
}

/// 풀린 레코드 스트림(압축이면 풀어서).
pub fn plain(streams: &BTreeMap<String, Vec<u8>>, name: &str, comp: bool) -> Option<Vec<u8>> {
    let raw = streams.get(name)?;
    if comp { inflate(raw) } else { Some(raw.clone()) }
}

/// a, b 단위 열(해시 대신 바이트 비교)의 최장 공통 부분열 짝. 앞뒤 공통 부분을 먼저 잘라 가운데만 DP.
/// 반환: b의 각 원소에 대해 짝지은 a 순번(Some) 또는 None.
pub fn align<T: PartialEq>(a: &[T], b: &[T], max_cells: usize) -> Option<Vec<Option<usize>>> {
    let mut pre = 0;
    while pre < a.len() && pre < b.len() && a[pre] == b[pre] {
        pre += 1;
    }
    let mut suf = 0;
    while suf < a.len() - pre && suf < b.len() - pre && a[a.len() - 1 - suf] == b[b.len() - 1 - suf] {
        suf += 1;
    }
    let am = &a[pre..a.len() - suf];
    let bm = &b[pre..b.len() - suf];
    let mut res: Vec<Option<usize>> = vec![None; b.len()];
    for i in 0..pre {
        res[i] = Some(i);
    }
    for k in 0..suf {
        res[b.len() - 1 - k] = Some(a.len() - 1 - k);
    }
    if !am.is_empty() && !bm.is_empty() {
        if am.len().saturating_mul(bm.len()) > max_cells {
            return None;
        }
        let (n, m) = (am.len(), bm.len());
        let mut dp = vec![0u32; (n + 1) * (m + 1)];
        for i in (0..n).rev() {
            for j in (0..m).rev() {
                dp[i * (m + 1) + j] = if am[i] == bm[j] {
                    dp[(i + 1) * (m + 1) + j + 1] + 1
                } else {
                    dp[(i + 1) * (m + 1) + j].max(dp[i * (m + 1) + j + 1])
                };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < n && j < m {
            if am[i] == bm[j] {
                res[pre + j] = Some(pre + i);
                i += 1;
                j += 1;
            } else if dp[(i + 1) * (m + 1) + j] >= dp[i * (m + 1) + j + 1] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    Some(res)
}

/// 단위마다 어디서 가져올지.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    Orig(usize),
    New(usize),
}

#[derive(Default, Debug, Clone)]
pub struct MergeStats {
    pub units_out: usize,
    pub from_orig: usize,
    pub from_new: usize,
    /// R1이 R0'와 다른데 '건드리지 않은' 단위(세 벌 비교가 R1을 쓰게 되는 부작용 단위).
    pub spill: usize,
    /// 부작용 단위 중 PARA_LINE_SEG 레코드만 다른 것.
    pub spill_lineseg_only: usize,
}

pub struct Inputs<'a> {
    pub o: &'a BTreeMap<String, Vec<u8>>,
    pub r0p: &'a BTreeMap<String, Vec<u8>>,
    pub r1: &'a BTreeMap<String, Vec<u8>>,
}

/// 구역 하나의 단위 선택 방식.
pub enum Strategy<'a> {
    /// (나) 세 벌 비교: R0'↔R1 정렬, 같으면 O.
    ThreeWay,
    /// (가) 편집 추적: R1 문단 순번 → 원본 문단 순번(None=고침/새 문단). 구역별.
    Tracked(&'a BTreeMap<usize, Vec<Option<usize>>>),
    /// (다) 추적 + 줄 배치 갱신: 안 고친 문단은 O를 쓰되, R1이 R0'와 줄 배치(PARA_LINE_SEG와
    /// PARA_HEADER의 줄 수)만 다르면 그 레코드만 R1에서 가져온다.
    Hybrid(&'a BTreeMap<usize, Vec<Option<usize>>>),
}

/// a와 b가 같은 레코드 열이고 다른 곳이 PARA_LINE_SEG, PARA_HEADER의 줄 수(16..18)뿐인가.
pub fn layout_only_diff(a: &[u8], b: &[u8]) -> bool {
    let (Some(ra), Some(rb)) = (parse_recs(a), parse_recs(b)) else { return false };
    if ra.len() != rb.len() || a == b {
        return false;
    }
    ra.iter().zip(rb.iter()).all(|(x, y)| {
        let (pa, pb) = (&a[x.body..x.end], &b[y.body..y.end]);
        x.tag == y.tag
            && x.level == y.level
            && (pa == pb
                || x.tag == TAG_PARA_LINE_SEG
                || (x.tag == TAG_PARA_HEADER && pa.len() == pb.len() && pa.len() >= 18 && pa[..16] == pb[..16] && pa[18..] == pb[18..]))
    })
}

/// O 단위에 R1 단위의 줄 배치 레코드를 끼운다. O와 R1의 레코드 배치가 같아야 한다.
pub fn graft_layout(o: &[u8], r1: &[u8]) -> Option<Vec<u8>> {
    let (ro, r1r) = (parse_recs(o)?, parse_recs(r1)?);
    if ro.len() != r1r.len() || ro.iter().zip(r1r.iter()).any(|(x, y)| x.tag != y.tag || x.level != y.level) {
        return None;
    }
    let mut out = Vec::with_capacity(o.len());
    for (x, y) in ro.iter().zip(r1r.iter()) {
        if x.tag == TAG_PARA_LINE_SEG {
            out.extend_from_slice(&r1[y.start..y.end]);
        } else if x.tag == TAG_PARA_HEADER && o[x.body..x.end].len() >= 18 && o[x.body..x.end].len() == r1[y.body..y.end].len() {
            out.extend_from_slice(&o[x.start..x.body + 16]);
            out.extend_from_slice(&r1[y.body + 16..y.body + 18]);
            out.extend_from_slice(&o[x.body + 18..x.end]);
        } else {
            out.extend_from_slice(&o[x.start..x.end]);
        }
    }
    Some(out)
}

fn section_index(name: &str) -> Option<usize> {
    name.strip_prefix("/BodyText/Section")?.parse().ok()
}

/// 레코드 단위가 PARA_LINE_SEG만 다른지.
fn lineseg_only_diff(a: &[u8], b: &[u8]) -> bool {
    let (Some(ra), Some(rb)) = (parse_recs(a), parse_recs(b)) else { return false };
    if ra.len() != rb.len() {
        return false;
    }
    let mut any = false;
    for (x, y) in ra.iter().zip(rb.iter()) {
        if a[x.start..x.end] != b[y.start..y.end] {
            if x.tag != TAG_PARA_LINE_SEG || y.tag != TAG_PARA_LINE_SEG {
                return false;
            }
            any = true;
        }
    }
    any
}

/// 구역 스트림 합치기. Err = 이 방식으로는 못 함(이유).
pub fn merge_section(
    name: &str,
    o: &[u8],
    r0p: &[u8],
    r1: &[u8],
    strat: &Strategy,
    st: &mut MergeStats,
) -> Result<Vec<u8>, String> {
    let ro = parse_recs(o).ok_or("O 레코드 해석 실패")?;
    let r0r = parse_recs(r0p).ok_or("R0' 레코드 해석 실패")?;
    let r1r = parse_recs(r1).ok_or("R1 레코드 해석 실패")?;
    let uo = units(&ro);
    let u0 = units(&r0r);
    let u1 = units(&r1r);
    let so: Vec<&[u8]> = uo.iter().map(|u| &o[u.0..u.1]).collect();
    let s0: Vec<&[u8]> = u0.iter().map(|u| &r0p[u.0..u.1]).collect();
    let s1: Vec<&[u8]> = u1.iter().map(|u| &r1[u.0..u.1]).collect();
    let picks: Vec<Pick> = match strat {
        Strategy::ThreeWay => {
            if so.len() != s0.len() {
                return Err(format!("O/R0' 단위 수 다름 {}≠{}", so.len(), s0.len()));
            }
            let al = align(&s0, &s1, 50_000_000).ok_or("정렬 표가 너무 큼")?;
            al.iter().enumerate().map(|(k, m)| match m { Some(j) => Pick::Orig(*j), None => Pick::New(k) }).collect()
        }
        Strategy::Tracked(map) | Strategy::Hybrid(map) => {
            let sec = section_index(name).ok_or("구역 이름")?;
            let Some(origin) = map.get(&sec) else {
                // 이 구역은 건드리지 않음 → 원본 그대로.
                return Ok(o.to_vec());
            };
            // 문단 단위는 앞에서부터 origin과 1:1, 문단이 아닌 꼬리 단위는 끝에서부터 O와 1:1.
            let n1p = u1.iter().filter(|u| u.2 == TAG_PARA_HEADER).count();
            let nop = uo.iter().filter(|u| u.2 == TAG_PARA_HEADER).count();
            if n1p != origin.len() {
                return Err(format!("R1 문단 수 {}≠편집 뒤 문단 수 {}", n1p, origin.len()));
            }
            let tail1 = u1.len() - n1p;
            let tailo = uo.len() - nop;
            if tail1 != tailo || u1[..n1p].iter().any(|u| u.2 != TAG_PARA_HEADER) || uo[..nop].iter().any(|u| u.2 != TAG_PARA_HEADER) {
                return Err("문단 아닌 단위 배치가 다름".into());
            }
            let mut v: Vec<Pick> = origin.iter().enumerate().map(|(k, m)| match m { Some(p) => Pick::Orig(*p), None => Pick::New(k) }).collect();
            for t in 0..tail1 {
                v.push(Pick::Orig(nop + t));
            }
            v
        }
    };
    // 부작용 집계: R0'와 R1을 정렬해 같지 않은데 추적상 '안 고친' 단위 수는 ThreeWay에서만 의미가 있다.
    let hybrid = matches!(strat, Strategy::Hybrid(_));
    let mut out = Vec::with_capacity(r1.len());
    for (k, p) in picks.iter().enumerate() {
        match p {
            Pick::Orig(j) => {
                let o_unit = so.get(*j).ok_or("원본 단위 범위 밖")?;
                let grafted = if hybrid && k < s1.len() && *j < s0.len() && s1[k] != s0[*j] && layout_only_diff(s0[*j], s1[k]) {
                    graft_layout(o_unit, s1[k])
                } else {
                    None
                };
                match grafted {
                    Some(g) => {
                        out.extend_from_slice(&g);
                        st.spill_lineseg_only += 1;
                    }
                    None => out.extend_from_slice(o_unit),
                }
                st.from_orig += 1;
            }
            Pick::New(_) => {
                out.extend_from_slice(s1[k]);
                st.from_new += 1;
            }
        }
    }
    st.units_out += picks.len();
    Ok(out)
}

/// 부작용 단위 세기: 추적 지도(고친 문단 표시)를 기준으로, 안 고친 문단인데 R1 단위가 R0' 단위와 다른 수.
pub fn count_spill(r0p: &[u8], r1: &[u8], origin: &[Option<usize>], st: &mut MergeStats) {
    let (Some(a), Some(b)) = (parse_recs(r0p), parse_recs(r1)) else { return };
    let ua: Vec<_> = units(&a).into_iter().filter(|u| u.2 == TAG_PARA_HEADER).collect();
    let ub: Vec<_> = units(&b).into_iter().filter(|u| u.2 == TAG_PARA_HEADER).collect();
    if ub.len() != origin.len() {
        return;
    }
    for (k, m) in origin.iter().enumerate() {
        if let Some(p) = m {
            if let Some(x) = ua.get(*p) {
                let xa = &r0p[x.0..x.1];
                let xb = &r1[ub[k].0..ub[k].1];
                if xa != xb {
                    st.spill += 1;
                    if lineseg_only_diff(xa, xb) {
                        st.spill_lineseg_only += 1;
                    }
                }
            }
        }
    }
}

/// DocInfo: R1이 O와 문서 속성(태그 16)만 다르면 O 그대로. 아니면 R0'↔R1 레코드 정렬로 같은 레코드는 O, 나머지 R1.
pub fn merge_docinfo(o: &[u8], r0p: &[u8], r1: &[u8]) -> Result<(Vec<u8>, &'static str), String> {
    let ro = parse_recs(o).ok_or("O DocInfo 해석 실패")?;
    let r1r = parse_recs(r1).ok_or("R1 DocInfo 해석 실패")?;
    if ro.len() == r1r.len()
        && ro.iter().zip(r1r.iter()).all(|(a, b)| o[a.start..a.end] == r1[b.start..b.end] || (a.tag == TAG_DOCUMENT_PROPERTIES && b.tag == a.tag))
    {
        return Ok((o.to_vec(), "원본"));
    }
    let r0r = parse_recs(r0p).ok_or("R0' DocInfo 해석 실패")?;
    let so: Vec<&[u8]> = ro.iter().map(|r| &o[r.start..r.end]).collect();
    let s0: Vec<&[u8]> = r0r.iter().map(|r| &r0p[r.start..r.end]).collect();
    let s1: Vec<&[u8]> = r1r.iter().map(|r| &r1[r.start..r.end]).collect();
    if so.len() != s0.len() {
        // 원본과 rhwp 재직렬화가 레코드 수부터 다르면 R1 것을 그대로 쓴다(새 항목이 필요한 경우).
        return Ok((r1.to_vec(), "R1 통째"));
    }
    let al = align(&s0, &s1, 50_000_000).ok_or("DocInfo 정렬 실패")?;
    let mut out = Vec::new();
    // 문서 속성(태그 16, 커서 위치)은 언제나 원본 것을 쓴다.
    let o_props = ro.iter().position(|r| r.tag == TAG_DOCUMENT_PROPERTIES);
    for (k, m) in al.iter().enumerate() {
        match (m, o_props) {
            (Some(j), _) => out.extend_from_slice(so[*j]),
            (None, Some(op)) if r1r[k].tag == TAG_DOCUMENT_PROPERTIES => out.extend_from_slice(so[op]),
            (None, _) => out.extend_from_slice(s1[k]),
        }
    }
    if out == o {
        return Ok((out, "원본(병합 결과)"));
    }
    Ok((out, "세 벌 병합"))
}

pub struct SaveOut {
    pub bytes: Vec<u8>,
    pub docinfo_mode: &'static str,
    pub dropped_streams: Vec<String>,
    pub added_streams: Vec<String>,
    pub stats: MergeStats,
}

/// O의 CFB를 열어 DocInfo·고친 구역 스트림만 바꿔 쓴다. R1에만 있는 /BinData/* 는 더하고, 그 밖의 R1 전용 스트림은 뺀다.
pub fn preserve_save(o_bytes: &[u8], inp: &Inputs, strat: &Strategy) -> Result<SaveOut, String> {
    let comp_o = compressed(inp.o);
    let comp_0 = compressed(inp.r0p);
    let comp_1 = compressed(inp.r1);
    let mut stats = MergeStats::default();
    let mut replace: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    let mut docinfo_mode = "원본";
    for name in inp.o.keys().filter(|n| is_record_stream(n)) {
        let o = plain(inp.o, name, comp_o).ok_or(format!("{name} O 풀기 실패"))?;
        let r1 = plain(inp.r1, name, comp_1).ok_or(format!("{name} R1에 없음"))?;
        if o == r1 {
            continue;
        }
        let r0p = plain(inp.r0p, name, comp_0).ok_or(format!("{name} R0'에 없음"))?;
        let merged = if name == "/DocInfo" {
            let (m, mode) = merge_docinfo(&o, &r0p, &r1)?;
            docinfo_mode = mode;
            m
        } else {
            merge_section(name, &o, &r0p, &r1, strat, &mut stats)?
        };
        if merged != o {
            replace.insert(name.clone(), merged);
        }
    }
    // R1에는 있고 O에는 없는 구역 스트림(구역 추가)은 지원하지 않는다.
    for n in inp.r1.keys() {
        if n.starts_with("/BodyText/") && !inp.o.contains_key(n) {
            return Err(format!("새 구역 스트림 {n}"));
        }
    }
    let mut c = cfb::CompoundFile::open(Cursor::new(o_bytes.to_vec())).map_err(|e| e.to_string())?;
    for (name, plainb) in &replace {
        let data = if comp_o { deflate(plainb) } else { plainb.clone() };
        let mut s = c.create_stream(name).map_err(|e| e.to_string())?;
        s.write_all(&data).map_err(|e| e.to_string())?;
    }
    let mut dropped = Vec::new();
    let mut added = Vec::new();
    for (n, v) in inp.r1.iter() {
        if inp.o.contains_key(n) {
            continue;
        }
        if n.starts_with("/BinData/") {
            if !c.exists("/BinData") {
                c.create_storage("/BinData").map_err(|e| e.to_string())?;
            }
            let mut s = c.create_stream(n).map_err(|e| e.to_string())?;
            s.write_all(v).map_err(|e| e.to_string())?;
            added.push(n.clone());
        } else {
            dropped.push(n.clone());
        }
    }
    c.flush().map_err(|e| e.to_string())?;
    let bytes = c.into_inner().into_inner();
    Ok(SaveOut { bytes, docinfo_mode, dropped_streams: dropped, added_streams: added, stats })
}
