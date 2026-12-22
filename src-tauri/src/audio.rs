//! 마이크 소리 공급자(첫 바퀴 E1). 핵심부의 `rec::AudioSource`를 cpal로 채운다.
//!
//! cpal 스트림은 플랫폼에 따라 만든 스레드 밖으로 옮길 수 없다. 그래서 녹음마다 스레드 하나를 띄워
//! 그 스레드가 장치를 열고 스트림을 쥔 채 멈춤 신호를 기다린다. 스트림은 그 스레드에서 떨어뜨린다.
//! 장치가 없거나 열지 못하면 모두 `NO_MIC`, 맥이 마이크를 막아 두었으면 `MIC_DENIED`(열기 앞서 `mic`이 묻는다).
//! 소리 콜백은 받은 표본을 f32로 바꾸는 미리 잡은 버퍼 하나만 쓰고 핵심부 `sink`로 넘긴다(파일 쓰기 없음).
//! 장치 이름·소리 내용은 기록하지 않는다.

use std::sync::mpsc;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use bitgeul_core::protocol::ErrorCode;
use bitgeul_core::rec::{AudioOpener, AudioSink, AudioSource};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample};

/// 장치를 여는 데 기다리는 한도.
const OPEN_WAIT: Duration = Duration::from_secs(60);

/// 기본 입력 장치(마이크) 공급자.
#[derive(Default)]
pub struct CpalSource {
    stop: Option<mpsc::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl CpalSource {
    /// 녹음마다 마이크 권한을 보고(필요하면 묻고) 새 `CpalSource`를 만드는 공급자 자리(`CoreConfig::recorder`에 넣는다).
    pub fn opener() -> AudioOpener {
        Arc::new(|| {
            crate::mic::allow()?;
            Ok(Box::new(CpalSource::default()) as Box<dyn AudioSource>)
        })
    }
}

/// 장치 형식 `T`의 표본을 f32로 바꿔 `sink`로 넘기는 입력 스트림을 만든다.
fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    mut sink: AudioSink,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + Send + 'static,
    f32: FromSample<T>,
{
    let (rate, ch) = (config.sample_rate, config.channels);
    let mut buf: Vec<f32> = Vec::with_capacity(8192);
    device.build_input_stream::<T, _, _>(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            buf.clear();
            buf.extend(data.iter().map(|&s| s.to_sample::<f32>()));
            sink(&buf, rate, ch);
        },
        // 스트림 오류(끊김·장치 바뀜)는 녹음을 멈추지 않는다. 받은 만큼은 이미 핵심부에 있다.
        |_err| {},
        None,
    )
}

/// 기본 입력 장치를 열어 스트림을 시작한다. 모든 실패는 `NO_MIC`.
fn open(sink: AudioSink) -> Result<cpal::Stream, ErrorCode> {
    let host = cpal::default_host();
    let device = host.default_input_device().ok_or(ErrorCode::NoMic)?;
    let supported = device.default_input_config().map_err(|_| ErrorCode::NoMic)?;
    let config = supported.config();
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build::<f32>(&device, config, sink),
        SampleFormat::I16 => build::<i16>(&device, config, sink),
        SampleFormat::I32 => build::<i32>(&device, config, sink),
        SampleFormat::U16 => build::<u16>(&device, config, sink),
        SampleFormat::U8 => build::<u8>(&device, config, sink),
        SampleFormat::I8 => build::<i8>(&device, config, sink),
        SampleFormat::F64 => build::<f64>(&device, config, sink),
        _ => return Err(ErrorCode::NoMic),
    }
    .map_err(|_| ErrorCode::NoMic)?;
    stream.play().map_err(|_| ErrorCode::NoMic)?;
    Ok(stream)
}

impl AudioSource for CpalSource {
    fn start(&mut self, sink: AudioSink) -> Result<(), ErrorCode> {
        if self.thread.is_some() {
            return Err(ErrorCode::NoMic);
        }
        let (ready_tx, ready_rx) = mpsc::channel::<Result<(), ErrorCode>>();
        let (stop_tx, stop_rx) = mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("bitgeul-mic".into())
            .spawn(move || match open(sink) {
                Ok(stream) => {
                    let _ = ready_tx.send(Ok(()));
                    // 멈춤 신호(또는 보내는 쪽이 사라짐)까지 스트림을 쥐고 있다가 이 스레드에서 떨어뜨린다.
                    let _ = stop_rx.recv();
                    drop(stream);
                }
                Err(e) => {
                    let _ = ready_tx.send(Err(e));
                }
            })
            .map_err(|_| ErrorCode::NoMic)?;
        match ready_rx.recv_timeout(OPEN_WAIT) {
            Ok(Ok(())) => {
                self.stop = Some(stop_tx);
                self.thread = Some(thread);
                Ok(())
            }
            Ok(Err(e)) => {
                let _ = thread.join();
                Err(e)
            }
            Err(_) => {
                // 열기가 끝나지 않았다. 멈춤 통로를 떨어뜨려 열리더라도 곧 닫히게 하고 기다리지 않는다.
                drop(stop_tx);
                Err(ErrorCode::NoMic)
            }
        }
    }

    fn stop(&mut self) {
        drop(self.stop.take());
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for CpalSource {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 이 기계처럼 소리 장치가 없으면 `NO_MIC`(장치가 있는 컴퓨터에서는 열리므로 그때는 멈추기만 본다).
    #[test]
    fn no_device_is_no_mic() {
        let mut src = CpalSource::default();
        match src.start(Box::new(|_, _, _| {})) {
            Err(e) => assert_eq!(e, ErrorCode::NoMic),
            Ok(()) => src.stop(),
        }
    }
}
