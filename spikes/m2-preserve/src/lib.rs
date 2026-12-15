//! 확인용 보조 함수. 각 src/bin/*.rs 가 질문 하나씩을 증명한다.
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

/// 디렉터리 아래 .hwp / .hwpx 파일을 모은다.
pub fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().map(|n| n == ".git" || n == "target" || n == "node_modules").unwrap_or(false) {
                continue;
            }
            collect(&p, out);
        } else if let Some(ext) = p.extension().and_then(|s| s.to_str()) {
            let ext = ext.to_ascii_lowercase();
            if ext == "hwp" || ext == "hwpx" {
                out.push(p);
            }
        }
    }
}

/// 현재 프로세스 RSS (KiB), /proc 기반 (Linux 전용 측정용).
pub fn rss_kib() -> u64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for l in s.lines() {
        if let Some(v) = l.strip_prefix("VmRSS:") {
            return v.trim().trim_end_matches("kB").trim().parse().unwrap_or(0);
        }
    }
    0
}

pub fn sha(b: &[u8]) -> String {
    let h = Sha256::digest(b);
    h.iter().take(6).map(|x| format!("{x:02x}")).collect()
}

/// HWP(CFB) 의 모든 스트림을 (경로 → 원시 바이트) 로 읽는다.
pub fn cfb_streams(bytes: &[u8]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut c = cfb::CompoundFile::open(Cursor::new(bytes.to_vec())).expect("cfb open");
    let paths: Vec<PathBuf> = c.walk().filter(|e| e.is_stream()).map(|e| e.path().to_path_buf()).collect();
    for p in paths {
        let mut s = c.open_stream(&p).unwrap();
        let mut v = Vec::new();
        s.read_to_end(&mut v).unwrap();
        out.insert(p.to_string_lossy().to_string(), v);
    }
    out
}

/// HWP FileHeader 의 압축 플래그.
pub fn hwp_compressed(streams: &BTreeMap<String, Vec<u8>>) -> bool {
    streams.get("/FileHeader").map(|h| h.len() > 36 && h[36] & 1 == 1).unwrap_or(false)
}

/// raw deflate 풀기 (HWP 본문 스트림).
pub fn inflate(b: &[u8]) -> Option<Vec<u8>> {
    let mut d = flate2::read::DeflateDecoder::new(b);
    let mut v = Vec::new();
    d.read_to_end(&mut v).ok()?;
    Some(v)
}

/// HWP 레코드 열: (tag, level, payload)
pub fn records(b: &[u8]) -> Vec<(u16, u16, Vec<u8>)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= b.len() {
        let h = u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        i += 4;
        let tag = (h & 0x3ff) as u16;
        let level = ((h >> 10) & 0x3ff) as u16;
        let mut size = (h >> 20) as usize;
        if size == 0xfff {
            if i + 4 > b.len() { break; }
            size = u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
            i += 4;
        }
        let end = (i + size).min(b.len());
        out.push((tag, level, b[i..end].to_vec()));
        i = end;
    }
    out
}

/// 문단 단위로 레코드를 묶는다 (level 0 의 PARA_HEADER=66 기준).
pub fn paragraphs(recs: &[(u16, u16, Vec<u8>)]) -> Vec<Vec<u8>> {
    let mut paras: Vec<Vec<u8>> = Vec::new();
    for (tag, level, p) in recs {
        if *tag == 66 && *level == 0 {
            paras.push(Vec::new());
        }
        if let Some(last) = paras.last_mut() {
            last.extend_from_slice(&tag.to_le_bytes());
            last.extend_from_slice(&level.to_le_bytes());
            last.extend_from_slice(p);
        }
    }
    paras
}

/// HWPX(zip) 항목: 이름 → (압축 방식, 압축된 크기, crc, 풀린 바이트)
pub fn zip_entries(bytes: &[u8]) -> Vec<(String, String, u64, u32, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(bytes.to_vec())).expect("zip");
    let mut out = Vec::new();
    for i in 0..z.len() {
        let mut f = z.by_index(i).unwrap();
        let name = f.name().map(|c| c.to_string()).unwrap_or_default();
        let m = format!("{:?}", f.compression());
        let cs = f.compressed_size();
        let crc = f.crc32();
        let mut v = Vec::new();
        f.read_to_end(&mut v).unwrap();
        out.push((name, m, cs, crc, v));
    }
    out
}
pub mod preserve;
