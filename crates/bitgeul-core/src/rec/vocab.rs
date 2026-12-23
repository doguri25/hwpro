//! 낱말 목록(R3b): 자주 나오는 기관·사람·사업 이름. 다음 받아 적기가 인식기의 첫 지시문으로 쓴다(`stt::Hear::words`).
//!
//! - `<데이터 폴더>/words.json` 하나(0600, 원자적 쓰기). 모두 제거: `wipe::DATA_ENTRIES`.
//! - 사람 이름일 수 있으므로 기록·`Debug`·오류에 싣지 않고, AI 요약에도 보내지 않는다. 이 목록을 읽는 곳은 받아 적기를
//!   시작하는 곳과 설정 화면에 주는 명령뿐이다.
//! - 한도를 넘으면 조용히 자르지 않고 `BAD_ARGS`다. 지시문에 다 담기지 않는 것은 뒤에 넣은 말부터 담는다(`stt::whisper`).

use std::path::Path;

use serde::{Deserialize, Serialize};

use super::store;
use crate::fsio;
use crate::protocol::ErrorCode;

/// 데이터 폴더 바로 아래의 파일 이름.
pub const FILE_NAME: &str = "words.json";
/// 낱말 수 한도.
pub const MAX_WORDS: usize = 200;
/// 낱말 하나의 길이 한도(글자 수).
pub const MAX_CHARS: usize = 40;

const VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    words: Vec<String>,
}

/// 낱말들(넣은 차례). 없거나 읽히지 않으면 빈 목록: 받아 적기를 막을 까닭이 아니다.
pub fn load(data_dir: &Path) -> Vec<String> {
    let saved = std::fs::read(data_dir.join(FILE_NAME)).ok().and_then(|b| serde_json::from_slice::<Saved>(&b).ok());
    saved.and_then(|s| tidy(&s.words).ok()).unwrap_or_default()
}

/// 목록을 통째로 바꾼다. 빈칸을 다듬고 빈 줄과 겹친 낱말을 뺀 것을 돌려준다. 한도를 넘으면 `BAD_ARGS`(쓰지 않는다).
pub fn save(data_dir: &Path, words: &[String]) -> Result<Vec<String>, ErrorCode> {
    let words = tidy(words)?;
    let saved = Saved { version: VERSION, words };
    let bytes = serde_json::to_vec_pretty(&saved).map_err(|_| ErrorCode::WriteFailed)?;
    fsio::ensure_private_dir(data_dir)?;
    store::write_private(&data_dir.join(FILE_NAME), &bytes)?;
    Ok(saved.words)
}

fn tidy(words: &[String]) -> Result<Vec<String>, ErrorCode> {
    let mut out: Vec<String> = Vec::new();
    for w in words {
        let w = super::one_line(w);
        if w.chars().count() > MAX_CHARS {
            return Err(ErrorCode::BadArgs);
        }
        if !w.is_empty() && !out.contains(&w) {
            out.push(w);
        }
    }
    if out.len() > MAX_WORDS {
        return Err(ErrorCode::BadArgs);
    }
    Ok(out)
}
