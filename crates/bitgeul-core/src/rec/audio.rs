//! 소리 조각 읽기(두 번째 바퀴 H1): `rec_audio { recId, fromMs, ms }` → 16kHz 한 채널 16비트 WAV 조각.
//!
//! 화면이 받아 적은 줄을 눌러 그때부터 들을 때 쓴다. 파일을 통째로 읽지 않는다: 머리만 읽고 `hound`의 `seek`로
//! 필요한 자리까지 건너뛰어 그 조각만 읽는다(두 시간짜리 파일에서도 읽는 양은 조각 하나다).
//! 우리가 쓴 소리는 늘 16kHz 한 채널이지만, 다른 빠르기·채널이면 [`Resampler`]로 바꿔 돌려준다.
//!
//! - 경로는 받지 않는다. 폴더는 부르는 쪽이 `store::rec_dir`(번호 꼴 검사)로 구해 넘긴다.
//! - 소리를 어디에도 옮겨 적지 않는다(임시 파일·로그 없음). 답의 `wav`는 base64로 메모리에만 있다.
//! - 쓰는 중인 녹음인지는 부르는 쪽이 `Recorder::is_capturing`으로 막는다(머리의 길이가 아직 덜 찼다).

use std::fs::File;
use std::io::{BufReader, Cursor, Read as _, Seek as _, SeekFrom};
use std::path::Path;

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use super::resample::{to_i16, Resampler};
use super::store::AUDIO_FILE;
use super::SAMPLE_RATE;
use crate::protocol::ErrorCode;

/// 한 번에 줄 수 있는 길이(ms)의 위·아래 한도.
pub const CHUNK_MIN_MS: u64 = 1;
pub const CHUNK_MAX_MS: u64 = 30_000;

/// `rec_audio`의 답. `wav`는 16kHz 한 채널 16비트 WAV(base64)이고, `ms`는 실제로 담긴 길이다
/// (파일 끝을 넘으면 있는 만큼, `fromMs`가 끝을 넘으면 0).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioChunk {
    pub wav: String,
    pub from_ms: u64,
    pub ms: u64,
    pub total_ms: u64,
}

/// 소리 파일을 연다(유닉스에서는 링크를 따라가지 않는다).
fn open_audio(dir: &Path) -> Result<File, ErrorCode> {
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.custom_flags(libc::O_NOFOLLOW);
    }
    opts.open(dir.join(AUDIO_FILE)).map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => ErrorCode::NotFound,
        _ => ErrorCode::ReadFailed,
    })
}

/// 우리가 쓴 소리 파일의 표본을 자리로 읽는다(전사 스레드). 쓰고 있는 파일이어도 된다: 머리의 길이는 보지 않으므로,
/// 어디까지 읽어도 되는지는 부르는 쪽이 안다(`transcribe::Tape`).
pub(super) struct Pcm {
    file: File,
    /// 표본이 시작하는 곳(바이트).
    data_at: u64,
    bytes: Vec<u8>,
}

impl Pcm {
    /// (읽개, 머리에 적힌 표본 수). 우리가 쓴 모양(16kHz 한 채널 16비트)이 아니면 `READ_FAILED`.
    pub fn open(dir: &Path) -> Result<(Self, u64), ErrorCode> {
        let reader = hound::WavReader::new(BufReader::new(open_audio(dir)?)).map_err(|_| ErrorCode::ReadFailed)?;
        let spec = reader.spec();
        if (spec.sample_rate, spec.channels, spec.bits_per_sample, spec.sample_format) != (SAMPLE_RATE, 1, 16, hound::SampleFormat::Int) {
            return Err(ErrorCode::ReadFailed);
        }
        let frames = reader.duration() as u64;
        let mut inner = reader.into_inner();
        let data_at = inner.stream_position().map_err(|_| ErrorCode::ReadFailed)?;
        Ok((Pcm { file: inner.into_inner(), data_at, bytes: Vec::new() }, frames))
    }

    /// `at`번째 표본부터 `n`개를 `out`에 담는다(앞에 있던 것은 비운다).
    pub fn read(&mut self, at: u64, n: usize, out: &mut Vec<f32>) -> Result<(), ErrorCode> {
        self.bytes.resize(n * 2, 0);
        self.file
            .seek(SeekFrom::Start(self.data_at + at * 2))
            .and_then(|_| self.file.read_exact(&mut self.bytes))
            .map_err(|_| ErrorCode::ReadFailed)?;
        out.clear();
        out.extend(self.bytes.as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32768.0));
        Ok(())
    }
}

/// 16kHz 한 채널 16비트 WAV 바이트(표본이 없으면 머리만).
fn wav_bytes(samples: &[i16]) -> Result<Vec<u8>, ErrorCode> {
    let spec = hound::WavSpec { channels: 1, sample_rate: SAMPLE_RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut cur = Cursor::new(Vec::with_capacity(44 + samples.len() * 2));
    let mut w = hound::WavWriter::new(&mut cur, spec).map_err(|_| ErrorCode::ReadFailed)?;
    for s in samples {
        w.write_sample(*s).map_err(|_| ErrorCode::ReadFailed)?;
    }
    w.finalize().map_err(|_| ErrorCode::ReadFailed)?;
    Ok(cur.into_inner())
}

fn chunk(from_ms: u64, total_ms: u64, samples: &[i16]) -> Result<AudioChunk, ErrorCode> {
    Ok(AudioChunk {
        wav: STANDARD.encode(wav_bytes(samples)?),
        from_ms,
        ms: samples.len() as u64 * 1000 / SAMPLE_RATE as u64,
        total_ms,
    })
}

/// `dir/audio.wav`의 `from_ms`부터 `ms`(1~30000으로 자른다)만큼을 16kHz 한 채널 조각으로 읽는다.
pub fn read_chunk(dir: &Path, from_ms: u64, ms: u64) -> Result<AudioChunk, ErrorCode> {
    let ms = ms.clamp(CHUNK_MIN_MS, CHUNK_MAX_MS);
    let mut reader = hound::WavReader::new(BufReader::new(open_audio(dir)?)).map_err(|_| ErrorCode::ReadFailed)?;
    let spec = reader.spec();
    if spec.sample_format != hound::SampleFormat::Int || spec.bits_per_sample != 16 || spec.channels == 0 || spec.sample_rate == 0 {
        return Err(ErrorCode::ReadFailed);
    }
    let (rate, ch) = (spec.sample_rate as u64, spec.channels as usize);
    let total_frames = reader.duration() as u64;
    let total_ms = total_frames * 1000 / rate;
    let start = from_ms.saturating_mul(rate) / 1000;
    if start >= total_frames {
        return chunk(from_ms, total_ms, &[]);
    }
    let want = (ms * rate).div_ceil(1000).min(total_frames - start);
    reader.seek(start as u32).map_err(|_| ErrorCode::ReadFailed)?;

    let out_max = (ms * SAMPLE_RATE as u64 / 1000) as usize;
    let mut out: Vec<i16> = Vec::with_capacity(out_max);
    let mut it = reader.samples::<i16>();
    let mut failed = false;
    if spec.sample_rate == SAMPLE_RATE && ch == 1 {
        // 우리가 쓴 모양: 그대로 옮긴다.
        for s in it.by_ref().take(want as usize) {
            match s {
                Ok(v) => out.push(v),
                Err(_) => {
                    failed = true;
                    break;
                }
            }
        }
    } else {
        // 다른 빠르기·채널: 한 번에 조금씩 읽어 바꾼다.
        let mut rs = Resampler::new(SAMPLE_RATE);
        let (mut left, mut block, mut mono) = (want as usize * ch, Vec::<f32>::with_capacity(4096 * ch), Vec::<f32>::new());
        while left > 0 && !failed {
            block.clear();
            for s in it.by_ref().take(left.min(4096 * ch)) {
                match s {
                    Ok(v) => block.push(v as f32 / 32768.0),
                    Err(_) => {
                        failed = true;
                        break;
                    }
                }
            }
            if block.is_empty() {
                break;
            }
            left -= block.len();
            mono.clear();
            let whole = block.len() / ch * ch; // 채널 묶음이 온전한 만큼만
            rs.push(&block[..whole], spec.sample_rate, spec.channels, &mut mono);
            out.extend(mono.iter().map(|x| to_i16(*x)));
        }
        out.truncate(out_max);
    }
    if out.is_empty() && failed {
        return Err(ErrorCode::ReadFailed);
    }
    chunk(from_ms, total_ms, &out)
}
