//! 녹음 보관(첫 바퀴 E1): `<데이터 폴더>/recordings/<recId>/{audio.wav, meta.json}`.
//! 뒤 과제가 같은 폴더에 `transcript.json`(E2)·`summary.json`(E3)을 둔다.
//!
//! - 폴더는 0700, 파일은 0600(유닉스). 링크를 따라가지 않는다(소리 파일은 `O_NOFOLLOW`·`create_new`).
//! - `meta.json`에는 **경로를 쓰지 않는다.** 문서와는 문서 번호(`ArchiveId`, 받은 원본 해시 앞 32자)로만 잇는다.
//!   새 문서처럼 번호가 아직 없으면 `null`(그 녹음은 문서 목록 `rec_list`에 나오지 않는다 — 첫 바퀴 한계).
//! - 메타·전사·요약은 `fsio::write_atomic`(임시 파일 → fsync → 바꿔 넣기). 문서 파일에는 아무것도 넣지 않는다.

use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::archive::ArchiveId;
use crate::fsio;
use crate::protocol::ErrorCode;

/// 데이터 폴더 바로 아래 녹음 폴더 이름(모두 제거 `wipe::DATA_ENTRIES`의 `recordings`).
pub const DIR_NAME: &str = "recordings";
pub const AUDIO_FILE: &str = "audio.wav";
pub const META_FILE: &str = "meta.json";
/// 전사(E2가 쓴다). 글이 한 줄이라도 있으면 `hasTranscript`.
pub const TRANSCRIPT_FILE: &str = "transcript.json";
/// 요약(E3가 쓴다).
pub const SUMMARY_FILE: &str = "summary.json";

/// 녹음 번호: `<시작 ms>-<순번>`(숫자와 `-` 하나). 경로 조각으로 안전한지 `valid_rec_id`로 본다.
pub type RecId = String;

/// `meta.json`. 경로 없음.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecMeta {
    pub version: u32,
    pub rec_id: RecId,
    /// 문서 번호. 아직 모르는 문서(새 문서)면 `None`.
    pub archive_id: Option<ArchiveId>,
    pub started_at_ms: u64,
    /// 녹음 길이(ms, 쓴 표본 수로 셈). 녹음 중에는 0.
    pub ms: u64,
    pub sample_rate: u32,
    /// 멈춤까지 마쳤는가. 녹음 중 앱이 꺼지면 false로 남는다(되살리기는 두 번째 바퀴).
    pub finished: bool,
}

/// 녹음 폴더의 뿌리.
pub fn root(data_dir: &Path) -> PathBuf {
    data_dir.join(DIR_NAME)
}

/// 녹음 번호가 경로 조각으로 안전한가: `<숫자 1~20자>-<숫자 1~6자>`.
pub fn valid_rec_id(id: &str) -> bool {
    let Some((a, b)) = id.split_once('-') else { return false };
    let digits = |s: &str, max: usize| !s.is_empty() && s.len() <= max && s.bytes().all(|c| c.is_ascii_digit());
    digits(a, 20) && digits(b, 6)
}

/// 녹음 한 건의 폴더(번호가 이상하면 `None`).
pub fn rec_dir(data_dir: &Path, id: &str) -> Option<PathBuf> {
    valid_rec_id(id).then(|| root(data_dir).join(id))
}

/// 새 녹음 폴더를 0700으로 만들고 번호를 돌려준다. 같은 ms에 이미 있으면 순번을 올린다.
pub fn create_rec_dir(data_dir: &Path, now_ms: u64) -> Result<(RecId, PathBuf), ErrorCode> {
    let base = root(data_dir);
    fsio::ensure_private_dir(&base)?;
    for n in 0..1000u32 {
        let id = format!("{now_ms}-{n}");
        let dir = base.join(&id);
        let mut b = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            b.mode(0o700);
        }
        match b.create(&dir) {
            Ok(()) => return Ok((id, dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(_) => return Err(ErrorCode::WriteFailed),
        }
    }
    Err(ErrorCode::WriteFailed)
}

/// 새 파일을 0600으로 연다(이미 있거나 링크면 실패).
fn create_private(path: &Path) -> Result<File, ErrorCode> {
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600).custom_flags(libc::O_NOFOLLOW);
    }
    opts.open(path).map_err(|_| ErrorCode::WriteFailed)
}

/// 16kHz 한 채널 16비트 WAV 쓰개를 새 파일로 연다.
pub fn create_wav(dir: &Path, sample_rate: u32) -> Result<hound::WavWriter<BufWriter<File>>, ErrorCode> {
    let file = create_private(&dir.join(AUDIO_FILE))?;
    let spec = hound::WavSpec { channels: 1, sample_rate, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    hound::WavWriter::new(BufWriter::new(file), spec).map_err(|_| ErrorCode::WriteFailed)
}

/// 녹음 폴더 안 작은 파일(메타·전사·요약)을 원자적으로 쓴다. 처음 쓰면 0600 빈 파일을 먼저 두어
/// `write_atomic`이 그 권한을 따르게 한다.
pub fn write_private(path: &Path, bytes: &[u8]) -> Result<(), ErrorCode> {
    if std::fs::symlink_metadata(path).is_err() {
        drop(create_private(path)?);
    }
    fsio::write_atomic(path, bytes)
}

pub fn write_meta(dir: &Path, meta: &RecMeta) -> Result<(), ErrorCode> {
    let bytes = serde_json::to_vec_pretty(meta).map_err(|_| ErrorCode::WriteFailed)?;
    write_private(&dir.join(META_FILE), &bytes)
}

pub fn read_meta(dir: &Path) -> Option<RecMeta> {
    let bytes = std::fs::read(dir.join(META_FILE)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// 받아 적은 글이 있는가. 전사 스레드(E2)는 말이 없던 녹음에도 줄이 빈 `transcript.json`을 쓰므로 내용을 본다
/// (화면은 이 값으로 "요약하기"를 보인다).
pub fn has_transcript(dir: &Path) -> bool {
    let Ok(bytes) = std::fs::read(dir.join(TRANSCRIPT_FILE)) else { return false };
    serde_json::from_slice::<super::Transcript>(&bytes).is_ok_and(|t| t.lines.iter().any(|l| !l.text.trim().is_empty()))
}

/// 이 문서 번호에 이어진 녹음들(번호 차례 = 시작 차례). 메타를 읽지 못하는 폴더는 건너뛴다.
pub fn list(data_dir: &Path, archive: &str) -> Vec<(RecMeta, bool)> {
    let Ok(rd) = std::fs::read_dir(root(data_dir)) else { return Vec::new() };
    let mut out: Vec<(RecMeta, bool)> = rd
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let dir = rec_dir(data_dir, &name)?;
            let meta = read_meta(&dir)?;
            (meta.rec_id == name && meta.archive_id.as_deref() == Some(archive)).then(|| {
                let t = has_transcript(&dir);
                (meta, t)
            })
        })
        .collect();
    out.sort_by_key(|(m, _)| (m.started_at_ms, m.rec_id.clone()));
    out
}

/// 다 쓴 소리 파일을 디스크까지 내린다(멈춘 뒤 한 번).
pub fn sync_audio(dir: &Path) {
    if let Ok(f) = File::open(dir.join(AUDIO_FILE)) {
        let _ = f.sync_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rec_id_shape() {
        assert!(valid_rec_id("1734500000000-0"));
        assert!(valid_rec_id("1-12"));
        for bad in ["", "-", "1-", "-1", "1-2-3", "../x", "1-a", "a-1", "1/2-3", "1-1234567"] {
            assert!(!valid_rec_id(bad), "{bad}");
        }
    }
}
