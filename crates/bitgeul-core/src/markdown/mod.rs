//! 마크다운(.md·.markdown). rhwp가 다루지 않으므로 핵심부의 작은 모듈이 맡는다.
//! 원칙은 "고치지 않은 곳은 받은 바이트 그대로"다(기술문서 "마크다운 처리").
//! 첫 바퀴 C1은 원문 지도(`map`)까지다. 저장·문서 짓기는 다른 과제가 잇는다.

pub mod map;

pub use map::{Block, Eol, Frag, FragKind, SourceMap, Span, MAX_MD_BYTES};
