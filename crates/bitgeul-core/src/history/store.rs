//! 지난 모습 저장소: `<데이터 폴더>/history/<문서 번호>/`의 `versions.jsonl`과 `packs/<n>.pack`.
//!
//! - 모습 하나 = `versions.jsonl` 한 줄. `segs`(`[묶음, 자리, 길이]` 열)를 차례로 이으면 그 저장본이다.
//!   묶음 0은 받은 원본 `original`, 묶음 n은 모습 n이 새로 만든 조각을 차례로 이은 `packs/<n>.pack`.
//! - 줄은 세 가지: 원본 줄(`n:0`, 원본의 조각 표), 모습 줄, 묶음만 줄(솎아 낸 모습의 묶음을 남은 모습이 쓸 때).
//! - 디스크에서 읽은 줄·묶음은 믿지 않는다: 깨진 줄은 건너뛰고, 넘치는 수는 그 모습만 읽을 수 없게 하며,
//!   이은 바이트의 SHA-256이 줄과 같을 때만 읽기에 성공한다.
//!
//! 저장소 함수는 잠그지 않는다. 부르는 쪽이 `super::doc_guard(번호)`를 쥐고 부른다(세션 잠금 밖에서).

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::chunk::chunk_bounds;
use super::prune::{needs_prune, plan_keep, PruneReport};
use crate::archive::{hex, valid_id, ArchiveId};
use crate::fsio;
use crate::protocol::{ErrorCode, HistorySource};

/// 줄 형식 판.
const LINE_VERSION: u32 = 1;
/// `versions.jsonl`을 읽는 한도. 줄은 솎아 내기로 200 안팎이라 이보다 크면 무언가 잘못됐다.
pub const MAX_JSONL_BYTES: u64 = 64 * 1024 * 1024;

/// 저장본의 한 구간: 묶음 `pack`의 `offset`부터 `len` 바이트.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Seg {
    pub pack: u32,
    pub offset: u64,
    pub len: u64,
}

/// 덧붙이기 결과.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appended {
    /// 모습 `n`을 남겼다.
    Added { n: u32 },
    /// 마지막 모습(없으면 받은 원본)과 바이트가 같아 남기지 않았다.
    Same,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LineKind {
    /// `n:0` — 받은 원본(묶음 0)의 조각 표. 목록에 나오지 않는다.
    Original,
    /// 지난 모습 하나.
    Version { at_ms: u64, sources: Vec<HistorySource>, segs: Vec<Seg> },
    /// 솎아 낸 모습의 묶음을 남은 모습이 아직 쓸 때 남기는 줄. 목록에 나오지 않는다.
    PackOnly,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VersionLine {
    pub n: u32,
    pub sha256: [u8; 32],
    pub size: u64,
    /// 묶음 n에 든 조각의 `[해시, 길이]` 차례(자리는 앞 길이 합).
    pub new: Vec<([u8; 32], u64)>,
    pub kind: LineKind,
}

/// 줄의 디스크 모양. 필드 차례가 곧 키 차례다(바꾸지 않는다).
#[derive(Serialize, Deserialize)]
struct RawLine {
    v: u32,
    n: u32,
    #[serde(rename = "atMs", default, skip_serializing_if = "Option::is_none")]
    at_ms: Option<u64>,
    sha256: String,
    size: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sources: Option<Vec<HistorySource>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    segs: Option<Vec<(u32, u64, u64)>>,
    new: Vec<(String, u64)>,
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    let b = s.as_bytes();
    if b.len() != 64 {
        return None;
    }
    let nib = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = (nib(*b.get(2 * i)?)? << 4) | nib(*b.get(2 * i + 1)?)?;
    }
    Some(out)
}

fn sha256_of(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

impl VersionLine {
    fn encode(&self) -> Vec<u8> {
        let (at_ms, sources, segs) = match &self.kind {
            LineKind::Version { at_ms, sources, segs } => (
                Some(*at_ms),
                Some(sources.clone()),
                Some(segs.iter().map(|s| (s.pack, s.offset, s.len)).collect()),
            ),
            LineKind::Original | LineKind::PackOnly => (None, None, None),
        };
        let raw = RawLine {
            v: LINE_VERSION,
            n: self.n,
            at_ms,
            sha256: hex(&self.sha256),
            size: self.size,
            sources,
            segs,
            new: self.new.iter().map(|(h, l)| (hex(h), *l)).collect(),
        };
        // 숫자·16진 글자·출처 이름뿐이라 직렬화는 실패하지 않는다.
        let mut out = serde_json::to_vec(&raw).unwrap_or_default();
        out.push(b'\n');
        out
    }

    fn decode(line: &[u8]) -> Option<VersionLine> {
        let raw: RawLine = serde_json::from_slice(line).ok()?;
        if raw.v != LINE_VERSION {
            return None;
        }
        let sha256 = unhex32(&raw.sha256)?;
        let new = raw.new.iter().map(|(h, l)| Some((unhex32(h)?, *l))).collect::<Option<Vec<_>>>()?;
        let kind = match (raw.at_ms, raw.segs) {
            (Some(at_ms), Some(segs)) if raw.n > 0 => {
                let mut sources = raw.sources.unwrap_or_default();
                sources.sort();
                sources.dedup();
                LineKind::Version {
                    at_ms,
                    sources,
                    segs: segs.into_iter().map(|(pack, offset, len)| Seg { pack, offset, len }).collect(),
                }
            }
            (None, None) if raw.sources.is_none() => {
                if raw.n == 0 {
                    LineKind::Original
                } else {
                    LineKind::PackOnly
                }
            }
            _ => return None,
        };
        Some(VersionLine { n: raw.n, sha256, size: raw.size, new, kind })
    }

    fn segs(&self) -> &[Seg] {
        match &self.kind {
            LineKind::Version { segs, .. } => segs,
            _ => &[],
        }
    }

    /// `new` 길이의 합. 넘치면 `None`.
    fn new_total(&self) -> Option<u64> {
        self.new.iter().try_fold(0u64, |acc, (_, l)| acc.checked_add(*l))
    }
}

/// 겹침 색인: 조각 해시 → (묶음, 자리, 길이).
type DedupIndex = HashMap<[u8; 32], Seg>;

/// 새로 나눈 저장본: 구간, 새 조각 표(`VersionLine::new`), 새 묶음 바이트.
struct Split {
    segs: Vec<Seg>,
    new: Vec<([u8; 32], u64)>,
    pack: Vec<u8>,
}

/// 지난 모습 저장소. 상태가 없어 여러 개를 만들어도 된다(색인은 덧붙일 때마다 줄에서 다시 만든다).
pub struct HistoryStore {
    /// `<데이터 폴더>/history`
    root: PathBuf,
}

impl HistoryStore {
    pub fn new(data_dir: &Path) -> HistoryStore {
        HistoryStore { root: data_dir.join("history") }
    }

    fn doc_dir(&self, id: &ArchiveId) -> Result<PathBuf, ErrorCode> {
        if valid_id(id) {
            Ok(self.root.join(id))
        } else {
            Err(ErrorCode::BadArgs)
        }
    }

    fn jsonl_path(dir: &Path) -> PathBuf {
        dir.join("versions.jsonl")
    }

    fn pack_path(dir: &Path, pack: u32) -> PathBuf {
        if pack == 0 {
            dir.join("original")
        } else {
            dir.join("packs").join(format!("{pack}.pack"))
        }
    }

    /// 보통 파일이면 그 길이.
    fn plain_len(path: &Path) -> Option<u64> {
        std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| m.len())
    }

    /// 줄을 모두 읽는다. 없으면 빈 열. 한도를 넘거나 읽지 못하면 오류(덧붙이기·거두기가 멈춘다).
    fn load(&self, dir: &Path) -> Result<Vec<VersionLine>, ErrorCode> {
        let path = Self::jsonl_path(dir);
        let meta = match std::fs::metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err(ErrorCode::HistoryUnreadable),
        };
        if !meta.is_file() || meta.len() > MAX_JSONL_BYTES {
            return Err(ErrorCode::HistoryUnreadable);
        }
        let mut bytes = Vec::new();
        File::open(&path)
            .and_then(|f| f.take(MAX_JSONL_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|_| ErrorCode::HistoryUnreadable)?;
        if bytes.len() as u64 > MAX_JSONL_BYTES {
            return Err(ErrorCode::HistoryUnreadable);
        }
        Ok(parse_lines(&bytes))
    }

    /// 세 가지 줄 모두(파일 차례). 없거나 읽을 수 없으면 빈 열.
    pub fn lines(&self, id: &ArchiveId) -> Vec<VersionLine> {
        self.doc_dir(id).and_then(|d| self.load(&d)).unwrap_or_default()
    }

    /// 모습 줄만(목록·기록 수용).
    pub fn versions(&self, id: &ArchiveId) -> Vec<VersionLine> {
        self.lines(id).into_iter().filter(|l| matches!(l.kind, LineKind::Version { .. })).collect()
    }

    /// 기록 부채에 놓일 모습 수: 받은 원본(있으면 1) + 모습 줄 수.
    pub fn count(&self, id: &ArchiveId, has_original: bool) -> u32 {
        let n = u32::try_from(self.versions(id).len()).unwrap_or(u32::MAX);
        n.saturating_add(has_original as u32)
    }

    /// 저장본 하나를 모습으로 남긴다. 쓰는 차례: (원본 줄이 없으면 원본 줄) → 새 조각이 있으면
    /// `packs/<n>.pack`(원자적 쓰기) → 모습 줄 덧붙이기. 부르는 쪽이 `doc_guard`를 쥔다.
    /// 줄은 끝의 `\n`까지 있어야 쓰인 것이다: `\n` 없는 꼬리(온전한 JSON이어도)는 읽을 때 없는 것으로
    /// 보고(다음 번호도 그 꼬리를 세지 않는다), 덧붙일 때 `fsio::append_line`이 잘라 낸다. 그래서 꼬리의
    /// 번호와 묶음을 새 모습이 다시 써도 같은 번호 줄이 둘이 되지 않는다.
    pub fn append(
        &self,
        id: &ArchiveId,
        bytes: &[u8],
        sha: &[u8; 32],
        at_ms: u64,
        sources: &[HistorySource],
    ) -> Result<Appended, ErrorCode> {
        let dir = self.doc_dir(id)?;
        let mut lines = self.load(&dir)?;
        let orig_path = Self::pack_path(&dir, 0);
        let orig_len = Self::plain_len(&orig_path);

        // 원본 줄: 있고 크기가 지금 original과 맞으면 믿는다. 아니면 original을 나눠 새로 쓴다.
        let orig_line_ok = match (lines.first(), orig_len) {
            (Some(l), Some(len)) if l.kind == LineKind::Original => {
                l.size == len && l.new_total() == Some(len)
            }
            _ => false,
        };
        let fresh_orig = match orig_len {
            Some(len) if !orig_line_ok => {
                if len > fsio::MAX_FILE_BYTES {
                    return Err(ErrorCode::HistoryUnreadable);
                }
                Some(original_line(&fsio::read_plain(&orig_path)?))
            }
            _ => None,
        };

        // 같으면 남기지 않는다: 마지막 모습 줄(없으면 original)의 해시.
        let last_sha = match lines.iter().rev().find(|l| matches!(l.kind, LineKind::Version { .. })) {
            Some(l) => Some(l.sha256),
            None => match (&fresh_orig, lines.first()) {
                (Some(o), _) => Some(o.sha256),
                (None, Some(l)) if orig_line_ok && l.kind == LineKind::Original => Some(l.sha256),
                _ => None,
            },
        };
        if last_sha.as_ref() == Some(sha) {
            return Ok(Appended::Same);
        }

        let n = match lines.iter().map(|l| l.n).max() {
            Some(m) => m.checked_add(1).ok_or(ErrorCode::WriteFailed)?,
            None => 1,
        };

        fsio::ensure_private_dir(&dir)?;
        let jsonl = Self::jsonl_path(&dir);
        if let Some(o) = fresh_orig {
            let others: Vec<VersionLine> = lines.drain(..).filter(|l| l.kind != LineKind::Original).collect();
            if others.is_empty() {
                fsio::append_line(&jsonl, &o.encode())?;
                lines = vec![o];
            } else {
                // 원본 줄은 맨 앞이어야 한다. 이미 다른 줄이 있으면 통째로 고쳐 쓴다.
                lines = std::iter::once(o).chain(others).collect();
                self.write_lines(&dir, &lines)?;
            }
        }

        let index = self.dedup_index(&dir, &lines);
        let Split { segs, new, pack } = split_into_segs(bytes, n, &index);
        if !new.is_empty() {
            let packs = dir.join("packs");
            fsio::ensure_private_dir(&packs)?;
            fsio::write_atomic(&Self::pack_path(&dir, n), &pack)?;
        }
        let mut sources = sources.to_vec();
        sources.sort();
        sources.dedup();
        let line = VersionLine {
            n,
            sha256: *sha,
            size: bytes.len() as u64,
            new,
            kind: LineKind::Version { at_ms, sources, segs },
        };
        fsio::append_line(&jsonl, &line.encode())?;
        Ok(Appended::Added { n })
    }

    /// 줄들의 `new`로 겹침 색인을 만든다. 묶음 파일이 없거나 `new` 합보다 짧으면 그 줄은 넣지 않는다.
    fn dedup_index(&self, dir: &Path, lines: &[VersionLine]) -> DedupIndex {
        let mut index = DedupIndex::new();
        for l in lines {
            let Some(total) = l.new_total() else { continue };
            if l.new.is_empty() || Self::plain_len(&Self::pack_path(dir, l.n)).is_none_or(|len| len < total) {
                continue;
            }
            let mut offset = 0u64;
            for (h, len) in &l.new {
                index.entry(*h).or_insert(Seg { pack: l.n, offset, len: *len });
                offset += len; // 합이 넘치지 않음을 위에서 봤다.
            }
        }
        index
    }

    /// 모습 바이트. `0` → `original`. 없는 모습 `BadArgs`, 묶음 없음·짧음·해시 다름 `HistoryUnreadable`.
    pub fn read(&self, id: &ArchiveId, version: u32) -> Result<Vec<u8>, ErrorCode> {
        let dir = self.doc_dir(id)?;
        if version == 0 {
            let path = Self::pack_path(&dir, 0);
            return match Self::plain_len(&path) {
                None => Err(ErrorCode::BadArgs),
                Some(len) if len > fsio::MAX_FILE_BYTES => Err(ErrorCode::HistoryUnreadable),
                Some(_) => fsio::read_plain(&path).map_err(|_| ErrorCode::HistoryUnreadable),
            };
        }
        let lines = self.load(&dir).map_err(|_| ErrorCode::HistoryUnreadable)?;
        let line = lines
            .into_iter()
            .find(|l| l.n == version && matches!(l.kind, LineKind::Version { .. }))
            .ok_or(ErrorCode::BadArgs)?;
        let out = read_segs(&dir, &line).ok_or(ErrorCode::HistoryUnreadable)?;
        if sha256_of(&out) != line.sha256 {
            return Err(ErrorCode::HistoryUnreadable);
        }
        Ok(out)
    }

    /// 모습 줄의 `segs`가 가리키는 묶음이 모두 있고 끝까지 닿는가(해시는 읽을 때 본다).
    /// 원본 줄은 `original`이, 묶음만 줄은 제 묶음이 `new` 합만큼 있는가.
    pub fn packs_present(&self, id: &ArchiveId, line: &VersionLine) -> bool {
        let Ok(dir) = self.doc_dir(id) else { return false };
        match &line.kind {
            LineKind::Version { segs, .. } => segs_fit(&dir, segs, line.size),
            LineKind::Original => Self::plain_len(&Self::pack_path(&dir, 0)) == Some(line.size),
            LineKind::PackOnly => match (line.new_total(), Self::plain_len(&Self::pack_path(&dir, line.n))) {
                (Some(total), Some(len)) => len >= total,
                _ => false,
            },
        }
    }

    /// `versions.jsonl`을 `keep` 줄들로 고쳐 쓴다(원자적 쓰기, 0600). 부르는 쪽이 `doc_guard`를 쥔다.
    pub fn rewrite(&self, id: &ArchiveId, keep: &[VersionLine]) -> Result<(), ErrorCode> {
        let dir = self.doc_dir(id)?;
        fsio::ensure_private_dir(&dir)?;
        self.write_lines(&dir, keep)
    }

    fn write_lines(&self, dir: &Path, lines: &[VersionLine]) -> Result<(), ErrorCode> {
        let path = Self::jsonl_path(dir);
        // 원자적 쓰기는 대상의 권한을 따른다. 처음이면 0600 빈 파일을 먼저 만들어 둔다.
        if Self::plain_len(&path).is_none() {
            let mut opts = std::fs::OpenOptions::new();
            opts.write(true).create(true).truncate(false);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            opts.open(&path).map_err(|_| ErrorCode::WriteFailed)?;
        }
        let bytes: Vec<u8> = lines.iter().flat_map(|l| l.encode()).collect();
        fsio::write_atomic(&path, &bytes)
    }

    /// 솎아 낸다: 모습 줄 가운데 `plan_keep`이 남기지 않은 줄을 뺀다. 빠진 줄의 묶음을 남은 모습이 아직
    /// 쓰면 그 줄은 "묶음만" 줄로 줄여 남기고(목록·기록 수에는 없고 겹침 색인에는 있다), 아니면 줄을 뺀다.
    /// 줄이 줄었으면 `versions.jsonl`을 고쳐 쓰고, 이어서 `collect_packs`로 안 쓰는 묶음을 지운다.
    /// 받은 원본(`original`과 그 줄)은 건드리지 않는다. 모습 줄이 `KEEP_MAX`를 넘지 않고 가장 오래된 줄도
    /// `KEEP_DAYS` 안이면 아무것도 하지 않는다. 부르는 쪽이 `doc_guard`를 쥔다.
    pub fn prune(&self, id: &ArchiveId, now_ms: u64) -> Result<PruneReport, ErrorCode> {
        let dir = self.doc_dir(id)?;
        let lines = self.load(&dir)?;
        let versions: Vec<VersionLine> =
            lines.iter().filter(|l| matches!(l.kind, LineKind::Version { .. })).cloned().collect();
        if !needs_prune(&versions, now_ms) {
            return Ok(PruneReport::default());
        }
        let keep: HashSet<u32> = plan_keep(&versions, now_ms).into_iter().collect();
        let used: HashSet<u32> =
            versions.iter().filter(|l| keep.contains(&l.n)).flat_map(|l| l.segs().iter().map(|s| s.pack)).collect();
        let mut removed_lines = 0u32;
        let mut out: Vec<VersionLine> = Vec::with_capacity(lines.len());
        for l in lines {
            match l.kind {
                LineKind::Version { .. } if keep.contains(&l.n) => out.push(l),
                LineKind::Version { .. } => {
                    removed_lines += 1;
                    if used.contains(&l.n) && !l.new.is_empty() {
                        out.push(VersionLine { kind: LineKind::PackOnly, ..l });
                    }
                }
                // 원본 줄과 이미 있던 묶음만 줄은 그대로(안 쓰게 된 묶음만 줄은 `collect_packs`가 뺀다).
                LineKind::Original | LineKind::PackOnly => out.push(l),
            }
        }
        if removed_lines > 0 {
            self.write_lines(&dir, &out)?;
        }
        let removed_packs = self.collect_packs(id)?;
        Ok(PruneReport { removed_lines, removed_packs })
    }

    /// 어느 모습 줄의 `segs`도 가리키지 않는 묶음(`<n>.pack` 이름의 보통 파일만)을 지운다. 그런 n의
    /// 묶음만 줄도 뺀다. 지운 묶음 수. 줄을 읽을 수 없으면 아무것도 지우지 않고 오류.
    pub fn collect_packs(&self, id: &ArchiveId) -> Result<u32, ErrorCode> {
        let dir = self.doc_dir(id)?;
        let lines = self.load(&dir)?;
        let used: HashSet<u32> = lines.iter().flat_map(|l| l.segs().iter().map(|s| s.pack)).collect();
        let mut removed = 0u32;
        let packs = dir.join("packs");
        if let Ok(rd) = std::fs::read_dir(&packs) {
            for entry in rd.flatten() {
                let name = entry.file_name();
                let Some(name) = name.to_str() else { continue };
                let Some(n) = pack_number(name) else { continue };
                if used.contains(&n) || !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
                    continue;
                }
                if std::fs::remove_file(entry.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        let unused_pack_only = |l: &VersionLine| l.kind == LineKind::PackOnly && !used.contains(&l.n);
        if lines.iter().any(unused_pack_only) {
            let keep: Vec<VersionLine> = lines.into_iter().filter(|l| !unused_pack_only(l)).collect();
            self.write_lines(&dir, &keep)?;
        }
        Ok(removed)
    }
}

/// `"<n>.pack"`(앞에 0 없음, n ≥ 1)이면 n.
fn pack_number(name: &str) -> Option<u32> {
    let digits = name.strip_suffix(".pack")?;
    let n: u32 = digits.parse().ok()?;
    (n > 0 && digits.bytes().all(|b| b.is_ascii_digit()) && n.to_string() == digits).then_some(n)
}

/// 바이트를 줄 단위로 읽는다. `\n`으로 끝나지 않는 마지막 조각(쓰다 꺼짐)은 온전한 JSON이어도 버린다. 읽히지 않거나
/// `n`이 앞 줄보다 크지 않은 줄은 건너뛴다(로그 한 줄). 원본 줄은 맨 앞에서만 받는다.
fn parse_lines(bytes: &[u8]) -> Vec<VersionLine> {
    let mut out: Vec<VersionLine> = Vec::new();
    let mut pieces: Vec<&[u8]> = bytes.split(|&b| b == b'\n').collect();
    // split의 마지막 조각은 마지막 `\n` 뒤(온전하면 빈 조각, 아니면 반 줄)라 늘 버린다.
    pieces.pop();
    for (i, piece) in pieces.into_iter().enumerate() {
        if piece.iter().all(|b| b.is_ascii_whitespace()) {
            continue;
        }
        match VersionLine::decode(piece) {
            Some(l) if out.last().is_none_or(|p| l.n > p.n) => out.push(l),
            _ => eprintln!("빛글: 지난 모습 기록의 {}번째 줄을 읽지 못해 건너뜀", i + 1),
        }
    }
    out
}

fn original_line(orig: &[u8]) -> VersionLine {
    let new = chunk_bounds(orig).into_iter().map(|r| (sha256_of(&orig[r.clone()]), r.len() as u64)).collect();
    VersionLine { n: 0, sha256: sha256_of(orig), size: orig.len() as u64, new, kind: LineKind::Original }
}

/// 저장본을 조각으로 나눠 색인에 있는 조각은 그 자리를, 없는 조각은 새 묶음 `n`에 잇대며 구간을 만든다.
/// 같은 묶음에서 잇닿은 구간은 합친다. (구간, 새 조각 표, 새 묶음 바이트)
fn split_into_segs(bytes: &[u8], n: u32, index: &DedupIndex) -> Split {
    let mut segs: Vec<Seg> = Vec::new();
    let mut new: Vec<([u8; 32], u64)> = Vec::new();
    let mut pack: Vec<u8> = Vec::new();
    let mut mine: HashMap<[u8; 32], Seg> = HashMap::new();
    for r in chunk_bounds(bytes) {
        let piece = &bytes[r.clone()];
        let h = sha256_of(piece);
        let len = piece.len() as u64;
        let found = index.get(&h).or_else(|| mine.get(&h)).filter(|s| s.len == len).copied();
        let seg = match found {
            Some(s) => s,
            None => {
                let s = Seg { pack: n, offset: pack.len() as u64, len };
                pack.extend_from_slice(piece);
                new.push((h, len));
                mine.insert(h, s);
                s
            }
        };
        match segs.last_mut() {
            Some(last) if last.pack == seg.pack && last.offset.checked_add(last.len) == Some(seg.offset) => {
                last.len += seg.len;
            }
            _ => segs.push(seg),
        }
    }
    Split { segs, new, pack }
}

/// 구간이 모두 묶음 안에 들고 길이 합이 `size`인가.
fn segs_fit(dir: &Path, segs: &[Seg], size: u64) -> bool {
    let mut lens: HashMap<u32, Option<u64>> = HashMap::new();
    let mut total = 0u64;
    for s in segs {
        let Some(end) = s.offset.checked_add(s.len) else { return false };
        let Some(t) = total.checked_add(s.len) else { return false };
        total = t;
        let len = *lens.entry(s.pack).or_insert_with(|| HistoryStore::plain_len(&HistoryStore::pack_path(dir, s.pack)));
        if len.is_none_or(|l| l < end) {
            return false;
        }
    }
    total == size
}

/// 구간대로 읽어 잇는다. 크기가 한도를 넘거나 구간이 맞지 않거나 묶음이 짧으면 `None`.
fn read_segs(dir: &Path, line: &VersionLine) -> Option<Vec<u8>> {
    let segs = line.segs();
    if line.size > fsio::MAX_FILE_BYTES || !segs_fit(dir, segs, line.size) {
        return None;
    }
    let mut out = vec![0u8; usize::try_from(line.size).ok()?];
    let mut files: HashMap<u32, File> = HashMap::new();
    let mut at = 0usize;
    for s in segs {
        let len = usize::try_from(s.len).ok()?;
        let dst = out.get_mut(at..at.checked_add(len)?)?;
        let f = match files.entry(s.pack) {
            std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(File::open(HistoryStore::pack_path(dir, s.pack)).ok()?)
            }
        };
        f.seek(SeekFrom::Start(s.offset)).ok()?;
        f.read_exact(dst).ok()?;
        at += len;
    }
    (at == out.len()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_names() {
        assert_eq!(pack_number("1.pack"), Some(1));
        assert_eq!(pack_number("4294967295.pack"), Some(u32::MAX));
        for bad in ["0.pack", "01.pack", "+1.pack", "1.pack.tmp", "a.pack", ".pack", "4294967296.pack", "1"] {
            assert_eq!(pack_number(bad), None, "{bad}");
        }
    }

    #[test]
    fn line_round_trips_with_fixed_key_order() {
        let l = VersionLine {
            n: 3,
            sha256: [0xab; 32],
            size: 10,
            new: vec![([1; 32], 4)],
            kind: LineKind::Version {
                at_ms: 7,
                sources: vec![HistorySource::Typed, HistorySource::Replace],
                segs: vec![Seg { pack: 0, offset: 0, len: 6 }, Seg { pack: 3, offset: 0, len: 4 }],
            },
        };
        let text = String::from_utf8(l.encode()).unwrap();
        assert!(text.starts_with("{\"v\":1,\"n\":3,\"atMs\":7,\"sha256\":\"abab"), "{text}");
        assert!(text.contains("\"size\":10,\"sources\":[\"typed\",\"replace\"],\"segs\":[[0,0,6],[3,0,4]],\"new\":[[\"0101"));
        assert!(text.ends_with("]]}\n"));
        let back = VersionLine::decode(text.trim_end().as_bytes()).unwrap();
        // 읽을 때 출처는 정렬된다(규약: 정렬·중복 없음).
        match &back.kind {
            LineKind::Version { sources, .. } => assert_eq!(sources, &vec![HistorySource::Typed, HistorySource::Replace]),
            _ => panic!(),
        }
        let only = VersionLine { kind: LineKind::PackOnly, ..l.clone() };
        let text = String::from_utf8(only.encode()).unwrap();
        assert_eq!(text, format!("{{\"v\":1,\"n\":3,\"sha256\":\"{}\",\"size\":10,\"new\":[[\"{}\",4]]}}\n", "ab".repeat(32), "01".repeat(32)));
        assert_eq!(VersionLine::decode(text.trim_end().as_bytes()).unwrap(), only);
    }

    #[test]
    fn decode_rejects_mixed_shapes() {
        let h = "0".repeat(64);
        for bad in [
            format!("{{\"v\":1,\"n\":1,\"atMs\":1,\"sha256\":\"{h}\",\"size\":0,\"new\":[]}}"), // segs 없음
            format!("{{\"v\":1,\"n\":1,\"sha256\":\"{h}\",\"size\":0,\"segs\":[],\"new\":[]}}"), // atMs 없음
            format!("{{\"v\":1,\"n\":0,\"atMs\":1,\"sha256\":\"{h}\",\"size\":0,\"segs\":[],\"new\":[]}}"), // 0번 모습 줄
            format!("{{\"v\":1,\"n\":1,\"sha256\":\"{}\",\"size\":0,\"new\":[]}}", "A".repeat(64)), // 대문자
            format!("{{\"v\":1,\"n\":1,\"sha256\":\"{h}\",\"size\":0,\"new\":[[\"zz\",1]]}}"),
        ] {
            assert!(VersionLine::decode(bad.as_bytes()).is_none(), "{bad}");
        }
    }

    #[test]
    fn parse_drops_torn_tail_and_out_of_order() {
        let mk = |n: u32| VersionLine { n, sha256: [0; 32], size: 0, new: vec![], kind: LineKind::PackOnly }.encode();
        let mut b = Vec::new();
        b.extend(mk(2));
        b.extend(mk(1));
        b.extend(mk(5));
        b.extend_from_slice(b"{\"v\":1,\"n\":6");
        let ns: Vec<u32> = parse_lines(&b).iter().map(|l| l.n).collect();
        assert_eq!(ns, vec![2, 5]);
        assert!(parse_lines(b"").is_empty());
        assert!(parse_lines(b"\xff\xfe\n\n").is_empty());
    }
}
