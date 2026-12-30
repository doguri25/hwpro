//! 마크다운(.md·.markdown). rhwp가 다루지 않으므로 핵심부의 작은 모듈이 맡는다.
//! 원칙은 "고치지 않은 곳은 받은 바이트 그대로"다(기술문서 "마크다운 처리").
//! 첫 바퀴: 원문 지도(`map`, C1), 줄 안 모양(`inline`, W3), 고친 조각만 바꿔 끼우는 쓰기와 검증(`write`, C3). 세션 연결은 `session::source`.

pub mod inline;
pub mod map;
pub mod pic;
pub mod table;
pub mod write;

pub(crate) use inline::{has_title, link_address, link_tail, same as same_text, CHECKS};
pub use inline::{Mark, Rich};
pub use map::{Block, Eol, Frag, FragKind, LinkSpan, SourceMap, Span, MAX_MD_BYTES};
pub use pic::Pic;
pub(crate) use table::columns;
pub(crate) use write::{writable, writable_cell};
pub use table::{Align, Cell, Grid, GridRow, Table};
pub use write::{escape, verify, write, write_checked, Keep, MdEdits, NewFrag, VerifyFail};
