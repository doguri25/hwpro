//! ODT(OpenDocument Text, `.odt`). rhwp가 다루지 않으므로 핵심부의 작은 모듈이 맡는다(기술문서 "ODT 처리").
//! 원칙은 마크다운과 같이 "고치지 않은 곳은 받은 바이트 그대로"다. 첫 바퀴 F1은 읽기와 원문 지도(`read`),
//! F2는 쓰기·검증(`write`), 세션 연결(F3)은 다른 과제가 잇는다. XML은 바이트 범위를 지키는 손으로 쓴 훑개(`scan`)로 읽는다.
//! O1은 문단 더하기·빼기·나누기·합치기(`blocks`)와 빈 새 문서(`blank`), O2는 세션의 문단들을 고침으로 옮기기(`divide`)다.
//! 표 칸(`table`)은 칸마다 제 안쪽만 덮는 지도를 지녀, 본문과 같은 쓰기·검증·나누기가 칸 안에서도 돈다.

mod blank;
mod blocks;
mod divide;
mod ink;
mod links;
mod look;
mod object;
pub mod read;
pub mod scan;
mod lists;
mod reshape;
mod weave;
mod seen;
mod table;
pub mod write;

pub use blank::new_doc;
pub use blocks::{Model, OdtEdits, Regroup};
pub use crate::engine::lists::{ListSpot, FRESH};
pub(crate) use divide::{divide, models, Frame, Para, Rank, Run};
pub(crate) use ink::untouched;
pub(crate) use look::{sides, ASIAN};
pub use ink::{Ink, Inks, Seat};
pub use read::{
    ContentEntry, Frag, FragKind, OdtMap, OuterSpan, Span, CONTENT_XML, MANIFEST_XML, MAX_CONTENT_BYTES,
    MAX_MANIFEST_BYTES, MAX_PLAIN_BYTES, MAX_SPACE_RUN, MAX_ZIP_ENTRIES, MIMETYPE, ODT_MIME,
};
pub use scan::MAX_XML_DEPTH;
pub use object::{NewFile, NewPicture, Object, Picture};
pub use reshape::{ShapeCell, TableShape};
pub use seen::Seen;
pub use table::{GridCell, OdtCell, OdtTable};
pub(crate) use blocks::{plain_ok, weaves};
pub(crate) use read::STANDARD;
pub use write::{can_edit, can_write, save, verify, write, SaveError, VerifyMismatch};
