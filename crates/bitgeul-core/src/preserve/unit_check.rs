//! 병합본의 단위 검사 `verify_units`(M3a T8).
//!
//! 병합(`merge`)과 따로, 잠금 지도의 `text`·`whole`을 보지 않고 O·R0'·R1·병합본 바이트와 편집 지도만 보고 다시 판단한다
//! (지도가 틀려도 독립). 다시 짠 구역(병합본 구역 ≠ O 구역)만 본다. 병합본 단위 i ↔ R1 단위 i ↔ 원본 o = 구역 지도[i]
//! (문단 아닌 hwp 꼬리 단위는 같은 순번끼리):
//! - 병합본 단위 수 ≠ R1 단위 수, 지도 길이가 맞지 않음 → `Structure`.
//! - o가 Locked → 병합본 단위 = O 단위. o가 Open이거나 새 단위 → 병합본 단위 = O 또는 R1. 아니면 `Outside`.
//! - o가 Inner → 병합본 단위 = O면 받는다. 아니면 **구조**(병합본 나무가 서고 모양 = R1 나무 모양, hwp는 모든 목록 머리
//!   문단 수 = 그 목록 문단 수이고 레코드 level이 0에서 시작해 한 번에 1보다 크게 오르지 않음. 어기면 `Structure`)와
//!   **밖**(네 나무를 편집 지도로 함께 걷는다, 어기면 `Outside`).
//! - 출력에 들지 않은(구역 지도에 없는) Locked·Inner 원본 단위 → `Outside`. hwpx는 구역 머리·꼬리 원문도 O여야 한다.
//!
//! 머리(hwpx의 `Contents/header.xml`, hwp의 `/DocInfo`)는 O의 것에 바꾼 모양만 표 끝에 덧붙인 것이어야 한다(`unit_header`, `unit_info`, 어기면
//! `Header`).
//!
//! 밖 규칙(마디 하나): 병합본 하위 나무 = O 하위 나무면 받는다. 문단 마디는 O = R0' 하위 나무째일 때 병합본 = R1 하위
//! 나무도 받는다(나눈·합친 문단, 통째). 그 밖은 네 마디의 자식 모양이 같아야 하고, 자기 부분이 O와 같거나(허용 필드·
//! 줄 배치 말고) O = R0'인 자기 부분에서 R1과 같아야 하며(고친 마디), 자식으로 내려간다. 칸 목록은 편집 지도로 짝짓고
//! (새 문단은 병합본 = R1), 지도에 없는 원본 문단은 O = R0' 하위 나무째여야 한다. 짝 없는 컨트롤·캡션·짝 없는 목록은
//! 병합본 = O여야 한다. 다만 정해 둔 종류의 컨트롤(`Trees::plain`: 구역 정의, 단 정의, 머리말, 꼬리말, 각주, 쪽 번호 위치,
//! 감추기, 새 번호. 두 번째 바퀴 N3)은 O = R0' 하위 나무째일 때 병합본 = R1 하위 나무도 받는다. 이렇게 받은 것 안에서도 R1이 R0'와
//! 줄 배치까지 같은 마디(고치지 않은 문단과 칸)는 병합본이 O와 바이트까지 같아야 한다(14절. 본문 폭이 바뀐 구역은 병합이 줄
//! 배치를 다시 맞추므로 보지 않는다). 문단 수가 달라진 목록은 앞에서 이어 같은 것과 뒤에서 이어 같은 것만 본다.
//!
//! 머리말·꼬리말 안의 개체(14절, hwpx만): 그림 같은 개체 때문에 O ≠ R0'인 머리말·꼬리말은 개체를 도려낸 넷이 앞 문단의 규칙을 모두
//! 지키고, 도려낸 개체의 수가 넷 다 같으며, 저마다 병합본 = O(바이트까지)이고 R1 = R0'(줄 배치까지)일 때 받는다.
//!
//! 미주의 글(글자리 넓히기 18절, hwpx만): 미주 하나만 든 `ctrl`에서 문단 안의 컨트롤을 모두 도려내면 O = R0'인 것을 받는다. 도려낸
//! 컨트롤은 병합본 = O(바이트까지)이고 R1 = R0'(줄 배치까지), 첫 문단 앞과 마지막 문단 뒤(번호와 모양)도 그렇다. R1이 R0'와 글까지
//! 같은 문단(앞과 뒤에서 이어 짝지은 것)은 줄 배치만 빼고 병합본 = O 바이트이고, 줄 배치는 R1이 옮겼을 때만 R1 것이다. 나머지
//! 문단은 병합본 = R1이다. 문단이 쓰는 모양 번호는 O의 그 미주에 있던 것뿐이어야 한다(`note_ok`. 병합의 셈을 부르지 않는다).
//!
//! 글상자(글자리 넓히기): 짝지은 그리기 개체 마디는 표와 다르게 본다. 도형의 자기 부분은 가림 없이 병합본 = O(바이트)이고 R1 =
//! R0'여야 하며, 글상자 목록 머리도 문단 수만 빼고 그렇다(`Trees::frame_kept`). O = R0'라도 R1의 것을 받지 않는다. 문단들은 칸 문단과
//! 똑같이 편집 지도로 짝지어 걷는다.
//!
//! 머리말·꼬리말의 자동 번호(두 번째 바퀴 N5-2, hwp만): 그 안 `atno`의 번호 값 두 바이트를 비우면 O = R0'이고 병합본 = R1인
//! 머리말·꼬리말도 받는다. 다만 원본에 있던 번호의 값 = 원본의 값, 그 밖(새로 넣은 번호)의 값 = R1의 값이어야 한다. 원본에
//! 있던 번호란 R1의 번호 레코드가 R0'의 것과 바이트까지 같은 것이고, 똑같이 생긴 것끼리 원본의 값이 다르거나 R1에 더 많으면
//! 가릴 수 없으므로 받지 않는다. 이 셈도 이 파일에 따로 있다(병합의 `plant_numbers`를 부르지 않는다).
//!
//! 용지 값 심기(두 번째 바퀴 N3): 단위의 잠금과 상관없이, 병합본의 용지 값(폭, 높이, 방향, 여백 일곱, 제본) = R1의 것이고, 용지
//! 값을 비우면 병합본 = O이며, R1의 용지 값을 O 것으로 바꾼 단위의 해시(줄 배치 가림) = 기준의 R0' 해시면 받는다. 단위 안의
//! 구역 정의 마디도 같다(R0' 바이트가 있으므로 O 값 = R0' 값, 용지 값을 비우면 R0' = R1로 본다). 값을 읽고 비우는 코드는 이
//! 파일에 따로 있다(병합의 `page_def`를 부르지 않는다).
//!
//! 비운 누름틀: 누름틀 컨트롤에서 "고쳤음" 비트(15) 하나가 1에서 0으로 바뀐 것만 받는다. 병합본은 O에서, R1은 R0'에서 그 비트만
//! 내린 것이고, 병합본에서 그 틀의 글이 명령에 적힌 안내문과 같아야 한다(값이 남은 틀은 받지 않는다). 읽는 코드는 이 파일에 따로
//! 있다(병합의 `slot_bit`을 부르지 않는다). 채운 누름틀은 거울이다: 그 비트 하나가 0에서 1로 바뀐 것만 받고, 병합본에서 그 틀에 글이 있어야
//! 한다. O에 표지가 적혀 있지 않으면(hwpx) 병합본은 O 그대로여야 한다.
//!
//! 각주 번호(두 번째 바퀴 N6 ②): 편집 지도가 번호를 다시 매겼다고 적은 구역에서만, 단위의 번호 칸(각주의 번호, 그 각주 글 안 각주
//! 번호 필드의 값) 수가 O·R0'·R1·병합본에서 같으면 병합본의 번호를 O 것으로, R1의 번호를 R0' 것으로 되돌려 놓고 위의 검사를
//! 그대로 한다(그러므로 번호 말고 다른 바이트가 달라지면 예전처럼 거절한다). 번호의 값은 병합본에서 따로 센다:
//! 그런 구역과 거기서 이어 세는 뒤 구역들에서, 각주를 문서 차례로 만나며 그 구역의 매기는 방식(이어서, 구역마다, 쪽마다)과 시작
//! 번호, 새 번호 컨트롤로 센 값이 파일의 값과 같고, 안의 값도 그 각주의 번호와 같아야 한다. 쪽마다 새로 세는 구역은 쪽을 알 수
//! 없으므로 앞 번호의 다음이거나 1이어야 한다. 칸을 찾고 세는 코드는 이 파일에 따로 있다(병합의 `note_num`을 부르지 않는다. R0'의
//! 번호만 기준에서 읽는다).
//!
//! 미주 번호(19절): 각주와 똑같이 보되 따로 센다. 번호를 되돌려 놓는 것은 다시 매겼다고 적은 종류의 칸뿐이므로, 미주만 넣은 구역에서 각주
//! 번호가 달라지거나 그 거꾸로면 거절한다.
//!
//! 새 필드(hwpx만): 병합본의 필드를 받은 파일·R1의 것과 문서째 견준다(`check_fields`). 메모가 아닌 새 필드(링크, 누름틀)는 ① 번호를 받은 파일의
//! 어느 필드도 쓰지 않으며 병합본에 하나뿐이고 ② 끝 표지가 같은 단위의 같은 글 목록에서 시작 뒤에 하나뿐이며 ③ 안에 인자뿐이고 ④ R1의 같은
//! 필드와 토큰이 같아야 한다.
//!
//! 메모(hwpx만): 새 메모는 ① 그
//! 번호를 받은 파일의 어느 필드도 쓰지 않으며 병합본에 하나뿐이고 ② 끝 표지가 같은 문단에서 시작 뒤에 하나뿐이며 ③ 메모 번호가 명령의 것과
//! 같고 다른 메모와 겹치지 않고 ④ 메모 글이 글 문단뿐이며 ⑤ R1의 같은 메모와 토큰이 같아야 한다. R1의 새 메모는 모두 병합본에 있어야 하고,
//! 받은 메모는 R1에서도 없어졌을 때만 없어질 수 있다(번호가 u32가 아닌 메모를 받은 문서에서는 이것을 다시 연 뒤의 견줌이 본다). 읽는
//! 코드는 이 파일에 따로 있다(병합의 `new_memo`를 부르지 않는다).
//!
//! hwp의 메모(`hwp_memos_ok`): 메모의 글은 마지막 구역의 끝 목록에 모여 있어 문단 단위에 들지 않는다. ① 목록의 바탕쪽과, 마지막이 아닌 구역의 끝
//! 목록은 원본과 바이트까지 같다. ② 메모의 글은 원본의 것이거나 R1의 것이고, R1의 것이면 글 문단뿐이며 병합본에 하나뿐이고, 새 메모거나
//! 편집 지도가 고쳤다고 적은 메모다. ③ 새 메모의 번호와 필드 번호는 받은 파일이 쓰지 않은 것이고, 그 필드는 하나이며 같은 문단에서 메모의
//! 끝 표지(그 번호를 적은 것)로 닫힌다. 받은 파일에서 번호가 겹치는 메모의 글은 원본의 것뿐이고, 없어진 필드의 수만큼만 빠진다. ④ 원본의 글이 없어지면 그 메모의 필드도 R1과 병합본에 없다. ⑤ 남은 메모의 필드에는 글이 있다.
//! ⑥ R1의 새 메모는 모두 병합본에 있다. 읽는 코드는 이 파일에 따로 있다(병합의 `memo_tail`을 부르지 않는다).
//!
//! 필드의 차례(hwpx만, `check_order`): 받은 파일에서 번호가 하나뿐이고 한 문단에서 시작이 끝보다 앞이던 필드(링크, 누름틀, 메모)는
//! 병합본에서도 시작과 끝이 하나씩이고 시작이 앞이다. 통째로 없어지는 것은 된다. 받은 파일부터 겹치거나 뒤집힌 필드는 보지 않는다.
//!
//! 이름공간(hwpx만, `names_ok`): 토큰열은 접두어와 선언을 보지 않으므로 따로 본다. 원본에 없던 선언은 `hc`(그림과 도형의 안쪽 요소) 하나만, 원본의
//! 뿌리에 그 접두어도 주소도 없을 때, 원본에 없던 개체의 여는 태그에만 받는다. 병합본의 접두어는 모두 선언된 것이어야 한다(원본부터 선언이 없던
//! 접두어는 보지 않는다).
//!
//! 줄 배치(두 번째 바퀴 N3): O와 병합본의 본문 폭(용지 값에서 따로 셈)이 다르거나 편집 지도가 다시 접었다고 적은 구역에서는,
//! 최상위 문단과 그 문단에 바로 달린 각주 문단마다 병합본의 줄 배치 = R1의 줄 배치여야 한다(없는 것까지. O에 없던 줄 배치는
//! 병합본에도 없어도 되고, hwp의 R1에서 온 단위는 병합이 줄 배치를 뺄 수 있다). 다만 hwp에서 rhwp가 스스로 잰 줄(비트 31)은
//! 병합본의 그 구역이 `/RhwpLineSegTags`로 인증됐을 때만 남을 수 있고, 아니면 빠져야 한다. hwpx는 원본에서 온 단위의 그 밖
//! 줄 배치(표 칸 따위)와, 본문 폭이 그대로인 구역의 모든 줄 배치가 없어지지 않았는지도 본다(요소 수가 O와 같거나 R1과 통째로
//! 같다).
//!
//! 없던 줄(hwp만, `verify_bare_units`): 줄을 뺀 병합본(`PreserveOptions::drop_new_lines`)에서는, 구역이 표지로 인증되지 않았는데 R1
//! 구역은 인증된 것이면(R1의 비트 31 = rhwp가 스스로 잰 줄), O에 줄 배치가 없던 문단에 스스로 잰 줄이 남아서는 안 된다(어기면
//! `Outside`). O 단위에 줄 배치가 하나도 없으면 단위의 모든 문단을, 최상위 문단에만 없으면 그 문단만 본다. O 본문의 최상위 문단에 줄
//! 배치가 하나도 없으면 새 최상위 문단도 그렇다. 이 셈도 이 파일에 따로 있다(병합의 `new_lines`를 부르지 않는다).
//!
//! 그 밖에서 "같다"는 줄 배치를 가린다(hwp: PARA_LINE_SEG를 빼고 PARA_HEADER 몸 16..18을 0으로. hwpx: 정규화 토큰열이라 접두어·
//! 문단 `id`·`linesegarray`·같은 묶음 경계를 보지 않는다). 허용 필드는 계획 "허용 필드 표"의 것: hwp 표 CTRL_HEADER 몸
//! 20..24, 목록 머리 LIST_HEADER 몸 0..2·20..24, hwpx 표 자기 부분의 `sz@height`·`cellSz@height`. 값이 맞는지는 보지
//! 않는다(문단 수는 구조 검사가 본다). hwpx에서 R1 쪽과 견줄 때는 묶음 항목 참조 값(`binaryItemIDRef`·`idRef`)을 보지
//! 않는다: 병합은 R1 조각을 `Fixer`로 O 항목 id로 바꿔 쓰는데, 이 검사는 `Fixer`를 다시 만들지 않는다(접두어는 토큰열이
//! 이미 보지 않는다).
//!
//! ③ 확장 컨트롤 덧붙은 값(기준이 `CaptureOptions::ext_payload`로 만들어졌을 때, hwp만): 문단 마디의 자기 부분이 O ≠ R0'이지만
//! PARA_TEXT 덧붙은 값을 가리면 O = R0'인 마디(③이 실제로 쓰인 마디)에서만, 병합본 자기 부분 = R1(덧붙은 값 가림)이고
//! 병합본 덧붙은 값(코드와 바이트) = O 것이면 받는다. 탭만은 늘거나 줄 수 있고 값을 따로 본다(`payloads_ok`, `inner_hwp`의 "새 탭"과
//! "비운 너비").
//! 덧붙은 값을 가린 비교는 그 밖 어디에도 쓰지 않는다.
//!
//! 바깥 바이트를 읽으므로 패닉하지 않는다(색인 대신 `get`. 그래도 안에서 난 패닉은 `Structure{0, 0}`).

use std::borrow::Borrow;
use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;
use std::ops::Range;

use sha2::{Digest, Sha256};
use zip::ZipArchive;

use super::hwpx::{
    self, attr_spans, local, norm_tokens, para_prefix, read_text, root_namespaces, scan_tags, section_paths, tok_eq,
    top_units, Tag, TagKind, Tok,
};
use super::inner_hwpx::{drop_run_seams, own_toks};
use super::locks::{CellLock, InnerUnit, ParaLock, TableLock, UnitAt};
use super::note_num::NoteGates;
use super::records::{
    cfb_streams, compressed, glyphs, header_attr, parse_recs, plain, section_names, settled, split_tail, unit_hash, units, Glyph, RIGHT_TAB,
    TAB, TAG_CTRL_HEADER, TAG_LIST_HEADER, TAG_PAGE_DEF, TAG_PARA_HEADER, TAG_PARA_LINE_SEG, TAG_PARA_TEXT,
};
use super::hwp::mask_ext_payloads;
use super::tree::{hwp_tree, hwpx_tree, same_shape, Kind, Node};
use super::unit_header::{header_ok, refs_ok};
use super::unit_pack::check_pack;
use super::unit_info::{emptied_ok, info_ok, Shift, Uses};
use super::verify::{open_core, section_pages};
use super::{BaseFormat, PreserveBase, UnitHash, UnitLock, VerifyFailure};
use crate::engine::journal::{EditJournal, ListKey, NoteKind};
use crate::protocol::CellStep;

/// 파일을 풀지 못함(병합본·R1·O). 구역을 모르므로 0.
const BROKEN: VerifyFailure = VerifyFailure::Structure { section: 0, unit: 0 };

/// 병합본의 단위 검사(파일을 쓰기 전에 부른다). `unit`은 R1(=병합본) 단위 순번.
pub fn verify_units(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    check_units(base, merged, r1, journal, false)
}

/// `verify_units`에, 뺀다고 한 줄이 남지 않았는지를 더한 것(모듈 주석 "없던 줄").
pub fn verify_bare_units(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    check_units(base, merged, r1, journal, true)
}

fn check_units(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
    dropped: bool,
) -> Result<(), VerifyFailure> {
    if merged == &base.orig[..] {
        return Ok(());
    }
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match base.format {
        BaseFormat::Hwp => hwp_sections(base, merged, r1, journal, dropped),
        BaseFormat::Hwpx => hwpx_sections(base, merged, r1, journal),
    }))
    .unwrap_or(Err(BROKEN))
}

/// "받은 그대로" 규칙(`verify_with`): 병합본 `merged`에서 받은 그대로인 구역들. 구역의 바이트가 받은 파일과 같고, 그 구역의 쪽 수(`pages`)도
/// 받은 파일을 열었을 때와 같고, R1의 단위가 줄 배치를 가리면 R0'와 같다. 병합이 고침을 놓쳐 원본을 돌려준 구역이면 R1에 그 고침이 있어
/// 거짓이다. 읽지 못하거나 구역 수가 다르면 비었다.
pub(crate) fn received_sections(base: &PreserveBase, merged: &[u8], r1: &[u8], pages: &[u32]) -> Vec<bool> {
    let undone = |k: usize, body: &[u8]| {
        let was = &base.sections[k];
        let (body, tail) = match base.format {
            BaseFormat::Hwp => split_tail(body).unwrap_or((body, &[])),
            BaseFormat::Hwpx => (body, &[][..]),
        };
        if base.tails.get(k).is_some_and(|t| t.r0 != <[u8; 32]>::from(Sha256::digest(tail))) {
            return false;
        }
        hashes(base.format, body).is_some_and(|now| now.len() == was.len() && now.iter().zip(was).all(|(n, w)| n.masked == w.masked))
    };
    let all = || {
        let [o, x, r] = [&base.orig[..], merged, r1].map(|file| bodies(base.format, file));
        let (o, x, r) = (o?, x?, r?);
        let was = if merged == &base.orig[..] { pages.to_vec() } else { section_pages(&open_core(&base.orig).ok()?) };
        let n = base.sections.len();
        if [o.len(), x.len(), r.len(), was.len(), pages.len()] != [n; 5] {
            return None;
        }
        Some((0..n).map(|k| x[k] == o[k] && pages[k] == was[k] && undone(k, &r[k])).collect())
    };
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(all)).ok().flatten().unwrap_or_default()
}

/// 구역마다의 바이트(hwp는 푼 레코드, hwpx는 XML).
pub(super) fn bodies(format: BaseFormat, file: &[u8]) -> Option<Vec<Vec<u8>>> {
    match format {
        BaseFormat::Hwp => {
            let s = cfb_streams(file).ok()?;
            let (comp, names) = (compressed(&s).ok()?, section_names(&s).ok()?);
            names.iter().map(|name| plain(&s, name, comp).ok()).collect()
        }
        BaseFormat::Hwpx => {
            let mut z = open_zip(file).ok()?;
            section_paths(file).ok()?.iter().map(|path| read_text(&mut z, path).ok().map(String::into_bytes)).collect()
        }
    }
}

/// 구역 하나의 단위마다의 해시.
fn hashes(format: BaseFormat, body: &[u8]) -> Option<Vec<UnitHash>> {
    match format {
        BaseFormat::Hwp => units(&parse_recs(body).ok()?).iter().map(|u| unit_hash(body.get(u.start..u.end)?).ok()).collect(),
        BaseFormat::Hwpx => {
            let x = std::str::from_utf8(body).ok()?;
            let pfx = para_prefix(&root_namespaces(x).ok()?).ok()?;
            top_units(x, &pfx).ok()?.into_iter().map(|u| hwpx::unit_hash(x.get(u)?, &pfx).ok()).collect()
        }
    }
}

// ---- 구역 하나: 단위 짝 ----

/// 형식마다 단위 하나를 견주는 도구.
trait Units {
    type Buf: ?Sized + ToOwned;
    /// 단위 둘이 줄 배치를 가려 같은가. `r1`이면 한쪽이 R1 단위다.
    fn eq(&self, a: &Self::Buf, b: &Self::Buf, r1: bool) -> bool;
    /// `Inner` 단위(병합본 ≠ O): 구조가 틀리면 `Err`, 밖이 O와 다르면 `Ok(false)`.
    /// `wide`는 본문 폭이 바뀐 구역인가.
    fn inner(&self, o: &Self::Buf, inner: &InnerUnit, r: &Self::Buf, x: &Self::Buf, at: UnitAt<'_>, wide: bool)
        -> Result<bool, ()>;
    /// 용지 값만 심은 단위인가. `h0`은 R0' 단위의 해시.
    fn planted(&self, o: &Self::Buf, r: &Self::Buf, x: &Self::Buf, h0: &UnitHash) -> bool;
    /// 용지 정의에서 셈한 본문 폭. 용지 정의가 하나가 아니거나 읽지 못하면 `None`.
    fn body_width(&self, u: &Self::Buf) -> Option<i64>;
    /// 줄 배치가 맞는가. `o`는 원본에서 온(O와 같거나 용지 값만 심은) 단위일 때만, `wide`는 본문 폭이 바뀐 구역인가.
    fn layout_ok(&self, o: Option<&Self::Buf>, r: &Self::Buf, x: &Self::Buf, wide: bool) -> bool;
    /// 줄을 뺀 병합본인데 줄 배치가 없던 문단에 rhwp가 스스로 잰 줄이 남지 않았는가(모듈 주석 "없던 줄"). `o`는 짝이 되는 원본 단위(새 단위면
    /// 없다). 표지가 있는 형식(hwp)에만 있다.
    fn no_new_lines(&self, _o: Option<&Self::Buf>, _x: &Self::Buf) -> bool {
        true
    }
    /// 각주(미주) 번호 칸의 값들(문서 차례). 읽지 못하면 `None`.
    fn numbers(&self, kind: NoteKind, u: &Self::Buf) -> Option<Vec<u32>>;
    /// 각주(미주) 번호 칸의 값을 `v`로 바꾼 것. 칸 수가 다르면 `None`.
    fn renumber(&self, kind: NoteKind, u: &Self::Buf, v: &[u32]) -> Option<<Self::Buf as ToOwned>::Owned>;
}

/// 구역 하나의 단위 조각들. `nop`·`nrp`는 O·R1의 앞쪽 문단 단위 수(hwpx는 모두).
struct Sec<'a, B: ?Sized> {
    /// R0' 단위마다 각주·미주 번호 칸의 값(기준에 적힌 것).
    was: Option<&'a NoteGates>,
    o: Vec<&'a B>,
    x: Vec<&'a B>,
    r: Vec<&'a B>,
    nop: usize,
    nrp: usize,
}

/// 번호를 되돌린 (R1, 병합본) 단위.
type Pair<U> = (<<U as Units>::Buf as ToOwned>::Owned, <<U as Units>::Buf as ToOwned>::Owned);

fn check_section<U: Units>(
    u: &U,
    section: u32,
    s: &Sec<'_, U::Buf>,
    (hashes, locks): (&[UnitHash], &[UnitLock]),
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    let n32 = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
    let st = |unit: usize| VerifyFailure::Structure { section, unit: n32(unit) };
    let out = |unit: usize| VerifyFailure::Outside { section, unit: n32(unit) };
    if s.x.len() != s.r.len() {
        return Err(st(s.x.len().min(s.r.len())));
    }
    let identity: Vec<Option<u32>>;
    let map = match journal.section(section) {
        Some(m) => m,
        None => {
            identity = (0..n32(s.nop)).map(Some).collect();
            &identity
        }
    };
    let tails = (s.r.len().checked_sub(s.nrp), s.o.len().checked_sub(s.nop));
    let (Some(tr), Some(to)) = tails else { return Err(st(0)) };
    if map.len() != s.nrp || tr != to {
        return Err(st(map.len().min(s.nrp)));
    }
    let pairs = map.iter().copied().chain((0..tr).map(|t| Some(n32(s.nop + t))));
    let width = |v: &[&U::Buf]| v.first().and_then(|b| u.body_width(b));
    let wide = journal.refolded(section) || matches!((width(&s.o), width(&s.x)), (Some(a), Some(b)) if a != b);
    let renoted = NOTES.into_iter().filter(|k| journal.renoted(section, *k)).collect::<Vec<_>>();
    let mut used = vec![false; s.o.len()];
    for (i, m) in pairs.enumerate() {
        let (Some(x), Some(r)) = (s.x.get(i), s.r.get(i)) else { return Err(st(i)) };
        // 원본에서 온 단위면 그 O 단위(줄 배치 검사에 쓴다).
        let mut kept: Option<&U::Buf> = None;
        // 다시 매긴 종류의 번호를 되돌린 (R1, 병합본). 번호가 없거나 칸 수가 다르거나 번호를 다시 매긴 구역이 아니면 없다.
        let mut back = None;
        let ok = match m {
            None => u.eq(x, r, true),
            Some(oi) => {
                let oi = oi as usize;
                let (Some(o), Some(seen)) = (s.o.get(oi), used.get_mut(oi)) else { return Err(st(i)) };
                *seen = true;
                for &kind in &renoted {
                    let Some(v) = u.numbers(kind, o).filter(|v| !v.is_empty()) else { continue };
                    let (r, x) = back.as_ref().map_or((*r, *x), |(r, x): &Pair<U>| (r.borrow(), x.borrow()));
                    let was = s.was.and_then(|g| g.of(kind).was.get(oi));
                    back = was.and_then(|w| u.renumber(kind, r, w)).zip(u.renumber(kind, x, &v)).or(back);
                }
                let (full_r, full_x) = (r, x);
                let (r, x) = back.as_ref().map_or((*r, *x), |(r, x)| (r.borrow(), x.borrow()));
                if u.eq(x, o, false) || hashes.get(oi).is_some_and(|h0| u.planted(o, r, x, h0)) {
                    kept = Some(o);
                    true
                } else {
                    match locks.get(oi).unwrap_or(&UnitLock::Locked) {
                        UnitLock::Open => u.eq(full_x, full_r, true),
                        UnitLock::Locked => false,
                        UnitLock::Inner(inner) => {
                            let at = UnitAt { section, para: n32(oi), journal };
                            u.inner(o, inner, r, x, at, wide).map_err(|()| st(i))?
                        }
                    }
                }
            }
        };
        let x = back.as_ref().map_or(*x, |(_, x)| x.borrow());
        let from = m.and_then(|oi| s.o.get(oi as usize).copied());
        if !ok || (i < s.nrp && !(u.layout_ok(kept, r, x, wide) && u.no_new_lines(from, x))) {
            return Err(out(i));
        }
    }
    // 출력에 들지 않은 잠긴·단위 안 원본 단위(그 자리 = 그 뒤 원본이 처음 나오는 병합본 단위).
    for (oi, seen) in used.iter().enumerate() {
        if !seen && !matches!(locks.get(oi), Some(UnitLock::Open)) {
            let at = map.iter().position(|m| m.is_some_and(|p| p as usize > oi)).unwrap_or(s.nrp);
            return Err(out(at));
        }
    }
    Ok(())
}

// ---- 각주·미주 번호 세기 ----

const NOTES: [NoteKind; 2] = [NoteKind::Foot, NoteKind::End];

/// 번호를 매기는 방식.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Numbering {
    #[default]
    Continue,
    Section,
    Page,
}

/// 번호를 셀 때 만나는 것.
enum Mark {
    /// 각주(미주)의 번호와 그 글 안 번호 필드의 값들.
    Note(u32, Vec<u32>),
    /// 그 종류의 새 번호 컨트롤.
    Restart(u32),
}

/// 병합본 구역 하나의 한 종류 번호들.
#[derive(Default)]
struct Counted {
    how: Numbering,
    start: u32,
    marks: Vec<Mark>,
}

impl Counted {
    fn inner(&mut self, v: u32) {
        if let Some(Mark::Note(_, inner)) = self.marks.last_mut() {
            inner.push(v);
        }
    }
}

/// 번호를 다시 매긴 구역과 거기서 이어 세는 뒤 구역의 번호가 센 값과 같은가. `first`는 문서의 그 종류 시작 번호.
fn check_numbers(kind: NoteKind, all: &[Counted], first: u32, journal: &EditJournal) -> Result<(), VerifyFailure> {
    let mut last = first.max(1) - 1;
    let mut follows = false;
    for (section, c) in (0u32..).zip(all) {
        follows = journal.renoted(section, kind) || (follows && c.how == Numbering::Continue);
        let mut next = match c.how {
            Numbering::Continue => last + 1,
            Numbering::Section => c.start.max(1),
            Numbering::Page => 1,
        };
        for m in &c.marks {
            match m {
                Mark::Restart(n) => next = (*n).max(1),
                Mark::Note(n, inner) => {
                    let right = *n == next || (c.how == Numbering::Page && *n == 1);
                    if follows && !(right && inner.iter().all(|v| v == n)) {
                        return Err(VerifyFailure::Outside { section, unit: 0 });
                    }
                    (last, next) = (*n, n.saturating_add(1));
                }
            }
        }
    }
    Ok(())
}

// ---- 단위 안: 네 나무 함께 걷기 ----

/// 네 나무의 바이트 가운데 어느 것인가.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Who {
    O,
    B,
    R,
    X,
}

/// 형식마다 마디를 견주는 도구(줄 배치를 가림).
trait Trees {
    /// 자기 부분이 같은가. `fields`면 그 마디의 허용 필드도 가린다.
    fn own_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who, fields: bool) -> bool;
    /// 하위 나무째 같은가.
    fn span_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who) -> bool;
    /// 하위 나무째 바꿔도 되는 종류의 컨트롤인가(그림·표·글상자·필드·미주는 아니다).
    fn plain(&self, n: &Node, w: Who) -> bool;
    /// 용지 값만 심은 구역 정의 마디인가: 용지 값은 O = R0'·병합본 = R1, 용지 값을 비우면 O = 병합본·R0' = R1.
    fn page_ok(&self, n: Four<'_>) -> bool;
    /// 자동 번호의 번호 값만 원본 것을 지킨 머리말·꼬리말 마디인가: 번호 값을 비우면 O = R0'·병합본 = R1, 원본에 있던 번호의 값
    /// = O, 그 밖 = R1. 번호를 다시 매기는 형식(hwp)에만 있다.
    fn numbers_ok(&self, _n: Four<'_>) -> bool {
        false
    }
    /// R1의 하위 나무가 R0'와 줄 배치까지 같은가(고치지 않은 마디). `own`이면 자기 부분만 본다.
    fn untouched(&self, b: &Node, r: &Node, own: bool) -> bool;
    /// 병합본의 하위 나무가 O와 바이트까지 같은가. `own`이면 자기 부분만 본다.
    fn exact(&self, x: &Node, o: &Node, own: bool) -> bool;
    /// 개체를 도려낸 머리말·꼬리말 마디가 규칙을 지키고 개체는 원본 그대로인가. 개체를 다르게 쓰는 형식(hwpx)에만 있다.
    fn objects_ok(&self, _n: Four<'_>, _at: UnitAt<'_>, _wide: bool) -> bool {
        false
    }
    /// 글 문단만 고친 미주 마디인가: 번호·모양·컨트롤은 원본 바이트이고 글은 R1이다. 수식을 다르게 쓰는 형식(hwpx)에만 있다.
    fn note_ok(&self, _n: Four<'_>) -> bool {
        false
    }
    /// 그리기 개체나 그 글상자 목록 머리의 자기 부분: 병합본 = O가 바이트까지 같고(줄 배치도 가리지 않는다) R1 = R0'인가. 목록이면
    /// 문단 수를 적은 곳과 문단 사이 조각의 수는 보지 않는다.
    fn frame_kept(&self, n: Four<'_>) -> bool;
    /// 비운 누름틀인가: 병합본 = O에서, R1 = R0'에서 "고쳤음" 비트(15)만 1에서 0으로 내린 것이고, 병합본에서 그 틀의 글이 명령에 적힌
    /// 안내문이다. `p`는 이 컨트롤을 든 문단.
    fn emptied_ok(&self, p: Four<'_>, n: Four<'_>) -> bool;
    /// 채운 누름틀인가: 병합본 = O에서, R1 = R0'에서 "고쳤음" 비트(15)만 0에서 1로 세운 것이고, 병합본에서 그 틀에 글이 있다. O에 표지가
    /// 적혀 있지 않으면(hwpx) 병합본은 O 그대로다.
    fn filled_ok(&self, p: Four<'_>, n: Four<'_>) -> bool;
    /// ③ 문단 자기 부분: O ≠ R0'이고 덧붙은 값을 가리면 O = R0', 병합본 = R1(덧붙은 값 가림), 병합본 덧붙은 값 = O.
    fn ext_own_ok(&self, _n: Four<'_>) -> bool {
        false
    }
}

/// 같은 자리의 네 마디.
#[derive(Clone, Copy)]
struct Four<'n> {
    o: &'n Node,
    b: &'n Node,
    r: &'n Node,
    x: &'n Node,
}

impl<'n> Four<'n> {
    /// 네 마디의 바로 아래 자식 수·종류·라벨·캡션 표시가 같은가.
    fn same_kids(&self) -> bool {
        let same = |p: &Node, q: &Node| {
            p.children().count() == q.children().count()
                && p.children().zip(q.children()).all(|(a, b)| a.kind == b.kind && a.label == b.label && a.caption == b.caption)
        };
        same(self.o, self.b) && same(self.b, self.r) && same(self.r, self.x)
    }

    fn kids(&self) -> impl Iterator<Item = Four<'n>> {
        self.o
            .children()
            .zip(self.b.children())
            .zip(self.r.children().zip(self.x.children()))
            .map(|((o, b), (r, x))| Four { o, b, r, x })
    }
}

struct Walk<'a, T> {
    t: &'a T,
    at: UnitAt<'a>,
    /// ③(기준의 `ext_payload`): 문단 자기 부분에 `Trees::ext_own_ok`도 받는다.
    ext: bool,
    /// 본문 폭이 바뀐 구역(줄 배치를 다시 맞춘다).
    wide: bool,
}

impl<T: Trees> Walk<'_, T> {
    /// 병합본 하위 나무 = O 하위 나무.
    fn same_o(&self, n: Four<'_>) -> bool {
        self.t.span_eq(n.x, Who::X, n.o, Who::O)
    }

    /// 자기 부분: O와 같거나(허용 필드 가림), O = R0'이고 R1과 같다.
    fn own_ok(&self, n: Four<'_>, fields: bool) -> bool {
        self.t.own_eq(n.x, Who::X, n.o, Who::O, fields)
            || (self.t.own_eq(n.o, Who::O, n.b, Who::B, false) && self.t.own_eq(n.x, Who::X, n.r, Who::R, false))
    }

    /// 문단 마디. `lock`은 이 문단의 지도(짝지은 표의 나무 순번을 찾는다), `path`는 이 문단까지의 원본 칸 길.
    fn para(&self, n: Four<'_>, lock: Option<&ParaLock>, path: &[CellStep]) -> bool {
        if self.same_o(n) {
            return true;
        }
        // 통째(나눈·합친 문단 포함): O = R0'이면 R1 하위 나무.
        if self.t.span_eq(n.o, Who::O, n.b, Who::B) && self.t.span_eq(n.x, Who::X, n.r, Who::R) {
            return true;
        }
        if !n.same_kids() || !(self.own_ok(n, false) || (self.ext && self.t.ext_own_ok(n))) {
            return false;
        }
        n.kids().enumerate().all(|(t, c)| {
            let table = lock.and_then(|l| {
                l.controls
                    .iter()
                    .enumerate()
                    .find_map(|(k, tl)| tl.as_ref().filter(|tl| tl.tree as usize == t).map(|tl| (k, tl)))
            });
            match table {
                Some((k, tl)) => self.table(c, k, tl, path),
                None => {
                    self.same_o(c)
                        || self.t.page_ok(c)
                        || self.t.emptied_ok(n, c)
                        || self.t.filled_ok(n, c)
                        || ((self.plain(c) || self.t.numbers_ok(c)) && self.kept(c))
                        || self.t.objects_ok(c, self.at, self.wide)
                        || self.t.note_ok(c)
                }
            }
        })
    }

    /// 짝지은 표가 아닌 컨트롤: 네 마디가 모두 정해 둔 종류이고 O = R0'이며 병합본 = R1(모두 하위 나무째).
    fn plain(&self, n: Four<'_>) -> bool {
        [(n.o, Who::O), (n.b, Who::B), (n.r, Who::R), (n.x, Who::X)].iter().all(|(c, w)| self.t.plain(c, *w))
            && self.t.span_eq(n.o, Who::O, n.b, Who::B)
            && self.t.span_eq(n.x, Who::X, n.r, Who::R)
    }

    /// 하위 나무째 받은 컨트롤 안: 고치지 않은 마디가 원본 바이트 그대로인가.
    fn kept(&self, n: Four<'_>) -> bool {
        if self.wide {
            return true;
        }
        if self.t.untouched(n.b, n.r, false) {
            return self.t.exact(n.x, n.o, false);
        }
        if n.same_kids() {
            return n.kids().all(|c| self.kept(c)) && (!self.t.untouched(n.b, n.r, true) || self.t.exact(n.x, n.o, true));
        }
        let kids = |n: &'_ Node| n.children().cloned().collect::<Vec<Node>>();
        let (o, b, r, x) = (kids(n.o), kids(n.b), kids(n.r), kids(n.x));
        if n.r.kind != Kind::List || o.len() != b.len() || r.len() != x.len() {
            return true;
        }
        let front = b.iter().zip(&r).take_while(|(b, r)| self.t.untouched(b, r, false)).count();
        let back = b.iter().rev().zip(r.iter().rev()).take(b.len().min(r.len()) - front);
        let back = back.take_while(|(b, r)| self.t.untouched(b, r, false)).count();
        o.iter().zip(&x).take(front).chain(o.iter().rev().zip(x.iter().rev()).take(back)).all(|(o, x)| self.t.exact(x, o, false))
    }

    /// 짝지은 표나 그리기 개체 마디. `control`은 모형 컨트롤 순번.
    fn table(&self, n: Four<'_>, control: usize, tl: &TableLock, path: &[CellStep]) -> bool {
        if self.same_o(n) {
            return true;
        }
        // 네 마디 가운데 하나라도 표가 아니면 표의 느슨한 규칙(허용 필드, R1 것 받기)을 쓰지 않는다.
        let drawing = ![n.o, n.b, n.r, n.x].iter().all(|m| m.is_table());
        if !n.same_kids() || !(if drawing { self.t.frame_kept(n) } else { self.own_ok(n, true) }) {
            return false;
        }
        let Ok(control) = u32::try_from(control) else { return false };
        n.kids().enumerate().all(|(li, l)| {
            let cell = (!l.b.caption).then(|| tl.cells.iter().enumerate().find(|(_, c)| c.tree as usize == li)).flatten();
            match cell {
                Some((k, cl)) => {
                    let Ok(cell) = u32::try_from(k) else { return false };
                    let key = ListKey { section: self.at.section, para: self.at.para, outer: path.to_vec(), control, cell };
                    self.list(l, &key, cl, drawing)
                }
                None => self.same_o(l),
            }
        })
    }

    /// 짝지은 칸 목록 마디. `drawing`이면 글상자의 목록이다.
    fn list(&self, n: Four<'_>, key: &ListKey, cell: &CellLock, drawing: bool) -> bool {
        if self.same_o(n) {
            return true;
        }
        if !(if drawing { self.t.frame_kept(n) } else { self.own_ok(n, true) }) {
            return false;
        }
        let (oc, bc): (Vec<&Node>, Vec<&Node>) = (n.o.children().collect(), n.b.children().collect());
        let (rc, xc): (Vec<&Node>, Vec<&Node>) = (n.r.children().collect(), n.x.children().collect());
        if oc.len() != bc.len() || rc.len() != xc.len() || [&oc, &bc, &rc, &xc].iter().any(|v| v.iter().any(|p| p.kind != Kind::Para)) {
            return false;
        }
        let (Ok(n0), Ok(n1)) = (u32::try_from(bc.len()), u32::try_from(rc.len())) else { return false };
        let Some(map) = self.at.journal.list_map(key, n0, n1) else { return false };
        let mut used = vec![false; bc.len()];
        for (i, m) in map.iter().enumerate() {
            let (Some(r), Some(x)) = (rc.get(i), xc.get(i)) else { return false };
            let ok = match m {
                Some(oi) => {
                    let j = *oi as usize;
                    let (Some(o), Some(b), Some(seen)) = (oc.get(j), bc.get(j), used.get_mut(j)) else { return false };
                    *seen = true;
                    let mut p = key.outer.clone();
                    p.push(CellStep { control: key.control, cell: key.cell, para: *oi });
                    self.para(Four { o, b, r, x }, cell.paras.get(j), &p)
                }
                None => self.t.span_eq(x, Who::X, r, Who::R),
            };
            if !ok {
                return false;
            }
        }
        // 합치기·지우기로 사라진 원본 문단은 O = R0'여야 한다.
        used.iter().zip(oc.iter().zip(&bc)).all(|(seen, (o, b))| *seen || self.t.span_eq(o, Who::O, b, Who::B))
    }
}

/// 단위 범위들의 조각. 범위가 밖이면 `None`.
fn cut<'b>(b: &'b [u8], us: &[Range<usize>]) -> Option<Vec<&'b [u8]>> {
    us.iter().map(|u| b.get(u.clone())).collect()
}

fn cut_str<'b>(x: &'b str, us: &[Range<usize>]) -> Option<Vec<&'b str>> {
    us.iter().map(|u| x.get(u.clone())).collect()
}

// ---- hwp ----

/// 레코드 하나의 (태그, level, 가린 몸).
type MaskedRec = (u16, u16, Vec<u8>);

/// 목록 머리의 허용 필드(문단 수, 칸 높이).
const LIST_FIELDS: [(u16, Range<usize>); 2] = [(TAG_LIST_HEADER, 0..2), (TAG_LIST_HEADER, 20..24)];
/// 표 컨트롤 머리의 허용 필드(높이).
const TABLE_FIELDS: [(u16, Range<usize>); 1] = [(TAG_CTRL_HEADER, 20..24)];

/// 하위 나무째 바꿔도 되는 컨트롤 id(파일에 적힌 바이트 차례): secd, cold, head, foot, fn, pgnp, pghd, nwno.
const PLAIN_IDS: [&[u8; 4]; 8] = [b"dces", b"dloc", b"daeh", b"toof", b"  nf", b"pngp", b"dhgp", b"onwn"];

/// 그 가운데 번호 값을 가려 견주는 것: head, foot. 그 안 자동 번호의 id: atno.
const HEAD_FOOT_IDS: [&[u8]; 2] = [b"daeh", b"toof"];
const NUMBER_ID: &[u8] = b"onta";

/// 레코드 열을 줄 배치를 가려 읽는다: PARA_LINE_SEG는 빼고 PARA_HEADER 몸 16..18(줄 수)은 0으로 본다.
fn hwp_masked(b: &[u8]) -> Option<Vec<MaskedRec>> {
    let recs = parse_recs(b).ok()?;
    let mut out = Vec::with_capacity(recs.len());
    for x in recs.iter().filter(|x| x.tag != TAG_PARA_LINE_SEG) {
        let mut body = b.get(x.body..x.end)?.to_vec();
        if x.tag == TAG_PARA_HEADER {
            if let Some(lc) = body.get_mut(16..18) {
                lc.fill(0);
            }
        }
        out.push((x.tag, x.level, body));
    }
    Some(out)
}

/// 마디 자기 레코드들(줄 배치 가림). `fields`면 마디 첫 레코드(목록 머리·표 컨트롤 머리)의 허용 필드도 0으로 본다.
fn hwp_own(buf: &[u8], n: &Node, fields: bool) -> Option<Vec<MaskedRec>> {
    let mut out = Vec::new();
    for r in n.own() {
        out.extend(hwp_masked(buf.get(r.clone())?)?);
    }
    let allowed: &[(u16, Range<usize>)] = match (fields, n.kind) {
        (false, _) => &[],
        (true, Kind::List) => &LIST_FIELDS,
        (true, _) if n.is_table() => &TABLE_FIELDS,
        _ => &[],
    };
    if let Some(first) = out.first_mut() {
        for (tag, at) in allowed {
            if first.0 == *tag {
                if let Some(s) = first.2.get_mut(at.clone()) {
                    s.fill(0);
                }
            }
        }
    }
    Some(out)
}

fn hwp_eq(a: &[u8], b: &[u8]) -> bool {
    matches!((hwp_masked(a), hwp_masked(b)), (Some(p), Some(q)) if p == q)
}

/// 가려 읽은 레코드 열에서 자동 번호의 몸들(번호 값까지)을 떼어 내고 번호 값(몸 8..10)을 비운다.
fn take_numbers(recs: &mut [MaskedRec]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for (tag, _, body) in recs {
        if *tag == TAG_CTRL_HEADER && body.starts_with(NUMBER_ID) && body.len() >= 10 {
            out.push(body.clone());
            body[8..10].fill(0);
        }
    }
    out
}

/// 용지 정의의 값: 폭부터 제본 여백까지 아홉 값의 바이트와, 속성의 아래 세 비트(방향, 제본).
type HwpPage = ([u8; 36], u8);

/// 하나뿐인 PAGE_DEF 레코드 몸의 시작. 없거나 여럿이거나 짧으면 `None`.
fn hwp_page_at(u: &[u8]) -> Option<usize> {
    let recs = parse_recs(u).ok()?;
    let at: Vec<_> = recs.iter().filter(|r| r.tag == TAG_PAGE_DEF).collect();
    match at[..] {
        [r] if r.end >= r.body + 40 => Some(r.body),
        _ => None,
    }
}

fn hwp_page(u: &[u8]) -> Option<HwpPage> {
    let b = u.get(hwp_page_at(u)?..)?;
    Some((b.get(..36)?.try_into().ok()?, b.get(36)? & 7))
}

/// 용지 값을 `p`로 바꾼 것.
fn hwp_with_page(u: &[u8], p: &HwpPage) -> Option<Vec<u8>> {
    let at = hwp_page_at(u)?;
    let mut v = u.to_vec();
    v.get_mut(at..at + 36)?.copy_from_slice(&p.0);
    let attr = v.get_mut(at + 36)?;
    *attr = (*attr & !7) | p.1;
    Some(v)
}

/// 용지 값을 비우면 같은가.
fn hwp_eq_but_page(a: &[u8], b: &[u8]) -> bool {
    let blank = |u: &[u8]| hwp_with_page(u, &([0; 36], 0));
    matches!((blank(a), blank(b)), (Some(p), Some(q)) if hwp_eq(&p, &q))
}

/// 본문 폭을 따라 다시 접히는 문단(최상위 문단, 그 문단에 바로 달린 각주의 문단들)마다 줄 배치 레코드 바이트. 레코드 level로
/// 가른다: 최상위 문단의 것은 level 1, 각주(level 1 컨트롤 `fn  `)의 문단 머리는 level 2, 그 줄 배치는 level 3이다.
fn hwp_body_segs(u: &[u8]) -> Option<Vec<Vec<u8>>> {
    let recs = parse_recs(u).ok()?;
    let mut out = vec![Vec::new()];
    let mut note = false;
    for r in &recs {
        match (r.tag, r.level) {
            (TAG_CTRL_HEADER, 1) => note = u.get(r.body..r.end)?.starts_with(b"  nf"),
            (TAG_PARA_HEADER, 2) if note => out.push(Vec::new()),
            (TAG_PARA_LINE_SEG, 1) => out.first_mut()?.extend_from_slice(u.get(r.start..r.end)?),
            (TAG_PARA_LINE_SEG, 3) if note => out.last_mut()?.extend_from_slice(u.get(r.start..r.end)?),
            _ => {}
        }
    }
    Some(out)
}

/// 새 번호 컨트롤의 id(파일에 적힌 바이트 차례): nwno. 번호 필드는 `NUMBER_ID`.
const RESTART_ID: &[u8] = b"onwn";
/// 각주·미주 모양 레코드. 구역 정의의 첫째가 각주 것, 둘째가 미주 것이다.
const TAG_NOTE_SHAPE: u16 = 74;

/// 종류마다 (컨트롤의 id: fn이나 en, 번호 필드와 새 번호의 종류: 속성의 아래 네 비트, 모양 레코드의 몇째).
fn hwp_note(kind: NoteKind) -> (&'static [u8], u8, usize) {
    match kind {
        NoteKind::Foot => (b"  nf", 1, 0),
        NoteKind::End => (b"  ne", 2, 1),
    }
}

fn le16(b: &[u8], at: usize) -> Option<u32> {
    b.get(at..at + 2).map(|v| u32::from(u16::from_le_bytes([v[0], v[1]])))
}

/// 레코드 열의 각주(미주) 번호: 만난 차례의 번호들과, 칸마다 (머리의 번호인가, 자리). 머리의 번호는 몸 4..8, 안의 번호는 몸 8..10이다.
fn hwp_numbers(kind: NoteKind, u: &[u8]) -> Option<(Counted, Vec<(bool, usize)>)> {
    let (mut out, mut at, mut inside) = (Counted::default(), Vec::new(), u16::MAX);
    let (id, own, nth) = hwp_note(kind);
    let mut shapes = 0;
    for r in parse_recs(u).ok()? {
        if r.level <= inside {
            inside = u16::MAX;
        }
        let body = u.get(r.body..r.end)?;
        if r.tag == TAG_NOTE_SHAPE {
            shapes += 1;
            if shapes == nth + 1 {
                out.how = match (body.get(1)? >> 2) & 3 {
                    1 => Numbering::Section,
                    2 => Numbering::Page,
                    _ => Numbering::Continue,
                };
                out.start = le16(body, 10)?;
            }
        }
        if r.tag != TAG_CTRL_HEADER {
            continue;
        }
        let of_note = body.get(4).is_some_and(|k| k & 15 == own);
        if body.starts_with(id) {
            inside = r.level;
            out.marks.push(Mark::Note(le16(body, 4)? | le16(body, 6)? << 16, Vec::new()));
            at.push((true, r.body + 4));
        } else if body.starts_with(NUMBER_ID) && of_note && inside != u16::MAX {
            out.inner(le16(body, 8)?);
            at.push((false, r.body + 8));
        } else if body.starts_with(RESTART_ID) && of_note {
            out.marks.push(Mark::Restart(le16(body, 8)?));
        }
    }
    Some((out, at))
}

/// 만난 차례의 번호 칸 값들.
fn flat(c: &Counted) -> Vec<u32> {
    let mut out = Vec::new();
    for m in &c.marks {
        if let Mark::Note(n, inner) = m {
            out.push(*n);
            out.extend(inner);
        }
    }
    out
}

/// 줄 배치 레코드들(머리째 이은 바이트) 가운데 rhwp가 스스로 쟀다는 비트 31(한 줄 36바이트의 끝 u32)이 선 줄이 있는가.
fn hwp_self_laid(segs: &[u8]) -> bool {
    let Ok(recs) = parse_recs(segs) else { return false };
    recs.iter().filter_map(|r| segs.get(r.body..r.end)).any(|b| b.as_chunks::<36>().0.iter().any(|l| l[35] >= 0x80))
}

/// `/RhwpLineSegTags`가 구역 바이트를 인증하는가(머리 8바이트 뒤로 SHA-256이 이어진다. rhwp는 64KiB를 넘는 스트림을 보지 않는다).
fn hwp_tagged(s: &BTreeMap<String, Vec<u8>>, section: &[u8]) -> bool {
    let own: [u8; 32] = Sha256::digest(section).into();
    s.get("/RhwpLineSegTags").filter(|b| b.len() <= 64 * 1024 && b.len() % 32 == 8).is_some_and(|b| {
        b.starts_with(b"RHWPLT01") && b.get(8..).unwrap_or(&[]).as_chunks::<32>().0.contains(&own)
    })
}

/// 단위의 문단마다(문서 차례, 맨 앞이 최상위) (줄 배치가 있는가, 그 줄에 rhwp가 스스로 잰 것이 있는가). 줄 배치는 바로 앞에 나온 한 층
/// 위의 문단 머리의 것이다.
fn hwp_lines(u: &[u8]) -> Option<Vec<(bool, bool)>> {
    let (mut out, mut levels) = (Vec::new(), Vec::new());
    for r in parse_recs(u).ok()? {
        if r.tag == TAG_PARA_HEADER {
            out.push((false, false));
            levels.push(r.level);
        } else if r.tag == TAG_PARA_LINE_SEG {
            let p: &mut (bool, bool) = out.get_mut(levels.iter().rposition(|l| l + 1 == r.level)?)?;
            *p = (true, p.1 || hwp_self_laid(u.get(r.start..r.end)?));
        }
    }
    Some(out)
}

struct HwpUnits {
    /// 병합본의 이 구역이 rhwp 줄 배치 표지로 인증됐다(스스로 잰 줄의 비트 31이 뜻을 지닌다).
    tagged: bool,
    /// 줄을 뺀 병합본이고 R1 구역만 인증됐다(R1에서 온 비트 31이 병합본에서는 한/글의 것으로 읽힌다).
    lost: bool,
    /// O 본문의 최상위 문단에 줄 배치가 하나도 없다.
    bare: bool,
    /// ③ 기준이 덧붙은 값을 가려 글을 열었다.
    ext: bool,
}

impl Units for HwpUnits {
    type Buf = [u8];

    fn numbers(&self, kind: NoteKind, u: &[u8]) -> Option<Vec<u32>> {
        hwp_numbers(kind, u).map(|(c, _)| flat(&c))
    }

    fn renumber(&self, kind: NoteKind, u: &[u8], v: &[u32]) -> Option<Vec<u8>> {
        let (_, at) = hwp_numbers(kind, u)?;
        let mut out = u.to_vec();
        for ((head, at), v) in at.iter().zip(v) {
            let len = if *head { 4 } else { 2 };
            out.get_mut(*at..at + len)?.copy_from_slice(&v.to_le_bytes()[..len]);
        }
        (at.len() == v.len()).then_some(out)
    }

    fn eq(&self, a: &[u8], b: &[u8], _r1: bool) -> bool {
        hwp_eq(a, b)
    }

    fn inner(&self, o: &[u8], inner: &InnerUnit, r: &[u8], x: &[u8], at: UnitAt<'_>, wide: bool) -> Result<bool, ()> {
        // 구조: level 열이 0에서 시작해 한 번에 1보다 크게 오르지 않고(`hwp_tree`가 본다), 나무 모양 = R1, 목록 머리 문단 수.
        let first = parse_recs(x).map_err(drop)?.first().map(|r| r.level);
        let (Some(0), Some(xt), Some(rt)) = (first, hwp_tree(x), hwp_tree(r)) else { return Err(()) };
        if !same_shape(&xt, &rt) || !list_counts_ok(x, &xt) {
            return Err(());
        }
        let b: &[u8] = &inner.r0;
        let (Some(ot), Some(bt)) = (hwp_tree(o), hwp_tree(b)) else { return Ok(false) };
        let t = HwpTrees { bufs: [o, b, r, x] };
        Ok(Walk { t: &t, at, ext: self.ext, wide }.para(Four { o: &ot, b: &bt, r: &rt, x: &xt }, Some(&inner.root), &[]))
    }

    fn planted(&self, o: &[u8], r: &[u8], x: &[u8], h0: &UnitHash) -> bool {
        let (Some(po), Some(pr), Some(px)) = (hwp_page(o), hwp_page(r), hwp_page(x)) else { return false };
        let back = hwp_with_page(r, &po).and_then(|b| unit_hash(&b).ok());
        px == pr && hwp_eq_but_page(x, o) && back.is_some_and(|h| h.masked == h0.masked)
    }

    fn body_width(&self, u: &[u8]) -> Option<i64> {
        let (v, bits) = hwp_page(u)?;
        let n = |i: usize| v.get(i * 4..i * 4 + 4).map(|b| i64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])));
        // 폭, 높이, 왼쪽, 오른쪽, 위, 아래, 머리말, 꼬리말, 제본 여백 차례.
        Some(n(usize::from(bits & 1))? - n(2)? - n(3)? - n(8)?)
    }

    fn layout_ok(&self, o: Option<&[u8]>, r: &[u8], x: &[u8], wide: bool) -> bool {
        if !wide {
            return true;
        }
        let (Some(sr), Some(sx)) = (hwp_body_segs(r), hwp_body_segs(x)) else { return false };
        let so = o.map(hwp_body_segs);
        sx.len() == sr.len()
            && sx.iter().zip(&sr).enumerate().all(|(i, (a, b))| {
                // 스스로 잰 줄은 인증된 구역에만 남고, 인증되지 않은 구역에서는 빠진다.
                let loose = !self.tagged && hwp_self_laid(b);
                (a == b && !loose)
                    || (a.is_empty()
                        && match &so {
                            // R1에서 온 단위: 병합이 줄 배치를 뺐을 수 있다(다시 열 때 잰다).
                            None => true,
                            Some(so) => loose || so.as_ref().and_then(|v| v.get(i)).is_some_and(Vec::is_empty),
                        })
            })
    }

    fn no_new_lines(&self, o: Option<&[u8]>, x: &[u8]) -> bool {
        !self.lost || hwp_no_new_lines(o, x, self.bare).unwrap_or(false)
    }
}

/// `HwpUnits::no_new_lines`의 셈. 읽지 못하면 `None`.
fn hwp_no_new_lines(o: Option<&[u8]>, x: &[u8], bare: bool) -> Option<bool> {
    let (top, all) = match o {
        Some(o) => {
            let o = hwp_lines(o)?;
            (o.first().is_some_and(|p| !p.0), !o.iter().any(|p| p.0))
        }
        None => (bare, false),
    };
    Some(!hwp_lines(x)?.iter().enumerate().any(|(i, p)| p.1 && (all || top && i == 0)))
}

/// 모든 목록 머리(LIST_HEADER) 몸 0..2(u16) = 그 목록 문단 수.
fn list_counts_ok(buf: &[u8], n: &Node) -> bool {
    if n.kind == Kind::List {
        if let Some(first) = n.own().next() {
            let Some(rec) = buf.get(first.clone()).and_then(|b| parse_recs(b).ok()).and_then(|v| v.first().copied())
            else {
                return false;
            };
            if rec.tag == TAG_LIST_HEADER {
                let at = first.start + rec.body;
                match buf.get(at..at + 2) {
                    Some(c) if usize::from(u16::from_le_bytes([c[0], c[1]])) == n.children().count() => {}
                    _ => return false,
                }
            }
        }
    }
    n.children().all(|c| list_counts_ok(buf, c))
}

/// 명령이 `text`를 안내문으로 적고 있는가: 길이를 앞세운 꼴이거나, 평문 명령의 첫 항목이다.
fn says_guide(command: &str, text: &str) -> bool {
    let sized = format!("Direction:wstring:{}:{text}", text.encode_utf16().count());
    !text.trim().is_empty()
        && if command.starts_with("Clickhere:") {
            command.contains(&format!("{sized} ")) || command.ends_with(&sized)
        } else {
            command.starts_with(&format!("{text};"))
        }
}

/// 누름틀 마디 → (비트 15를 내린 바이트, 명령). 누름틀이 아니거나 비트가 서 있지 않으면 `None`.
fn hwp_emptied(u: &[u8]) -> Option<(Vec<u8>, String)> {
    let r = parse_recs(u).ok()?.first().copied().filter(|r| r.tag == TAG_CTRL_HEADER)?;
    let b = u.get(r.body..r.end)?;
    let v = hwp_flagged(u, true)?;
    let words: Vec<u16> = b.get(11..)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let command = words.get(..usize::try_from(le16(b, 9)?).ok()?)?;
    Some((v, String::from_utf16(command).ok()?))
}

/// 비트 15가 `was`인 누름틀 마디에서 그 비트를 뒤집은 바이트. 누름틀이 아니거나 비트가 `was`가 아니면 `None`.
fn hwp_flagged(u: &[u8], was: bool) -> Option<Vec<u8>> {
    let r = parse_recs(u).ok()?.first().copied().filter(|r| r.tag == TAG_CTRL_HEADER)?;
    let b = u.get(r.body..r.end)?;
    let flags = u32::from_le_bytes(b.get(4..8)?.try_into().ok()?);
    if !b.starts_with(b"klc%") || (flags >> 15 & 1 == 1) != was {
        return None;
    }
    let mut v = u.to_vec();
    v.get_mut(r.body + 4..r.body + 8)?.copy_from_slice(&(flags ^ (1 << 15)).to_le_bytes());
    Some(v)
}

/// 문단 글의 `nth`째 누름틀에 글이 있는가: 시작 표지와 끝 표지 사이에 무엇이 있고, 그것이 모두 글자와 탭과 줄 바꿈이다.
fn hwp_slot_filled(text: &[u8], nth: usize) -> bool {
    let words: Vec<u16> = text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let is_click = |i: usize| words.get(i + 1..i + 3).is_some_and(|w| w[0].to_le_bytes() == *b"kl" && w[1].to_le_bytes() == *b"c%");
    let (mut i, mut seen, mut from) = (0, 0, None);
    while let Some(&w) = words.get(i) {
        match (from, w) {
            (Some(a), 4) => return i > a,
            (Some(_), 9) => i += 8,
            (Some(_), 0..=8 | 11..=23) => return false,
            (None, 3) if is_click(i) => {
                from = (seen == nth).then_some(i + 8);
                (i, seen) = (i + 8, seen + 1);
            }
            (None, 1..=9 | 11 | 12 | 14..=23) => i += 8,
            _ => i += 1,
        }
    }
    false
}

/// 문단 글에서 `nth`째 누름틀의 시작 표지와 끝 표지 사이의 글. 표지마다 여덟 칸이고 둘째·셋째 칸이 컨트롤 id다.
fn hwp_slot_text(text: &[u8], nth: usize) -> Option<String> {
    let words: Vec<u16> = text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    let (mut i, mut seen, mut from) = (0, 0, None);
    while let Some(&w) = words.get(i) {
        match (from, w) {
            (Some(a), 4) => return String::from_utf16(words.get(a..i)?).ok(),
            (Some(_), 0..=31) => return None,
            (None, 3) => {
                let click = [u16::from_le_bytes(*b"kl"), u16::from_le_bytes(*b"c%")];
                if words.get(i + 1..i + 3)? == click {
                    from = (seen == nth).then_some(i + 8);
                    seen += 1;
                }
                i += 8;
            }
            (None, 1..=9 | 11 | 12 | 14..=23) => i += 8,
            _ => i += 1,
        }
    }
    None
}

struct HwpTrees<'a> {
    /// O, B, R, X 차례.
    bufs: [&'a [u8]; 4],
}

impl HwpTrees<'_> {
    fn buf(&self, w: Who) -> &[u8] {
        self.bufs[w as usize]
    }

    /// 하위 나무의 바이트. `own`이면 자기 레코드들만 이은 것.
    fn bytes(&self, n: &Node, w: Who, own: bool) -> Option<Vec<u8>> {
        if !own {
            return self.buf(w).get(n.span()).map(<[u8]>::to_vec);
        }
        n.own().map(|r| self.buf(w).get(r.clone())).collect::<Option<Vec<_>>>().map(|v| v.concat())
    }
}

impl Trees for HwpTrees<'_> {
    fn untouched(&self, b: &Node, r: &Node, own: bool) -> bool {
        matches!((self.bytes(b, Who::B, own), self.bytes(r, Who::R, own)), (Some(p), Some(q)) if p == q)
    }

    fn exact(&self, x: &Node, o: &Node, own: bool) -> bool {
        matches!((self.bytes(x, Who::X, own), self.bytes(o, Who::O, own)), (Some(p), Some(q)) if p == q)
    }

    fn own_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who, fields: bool) -> bool {
        matches!((hwp_own(self.buf(wa), a, fields), hwp_own(self.buf(wb), b, fields)), (Some(p), Some(q)) if p == q)
    }

    fn span_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who) -> bool {
        match (self.buf(wa).get(a.span()), self.buf(wb).get(b.span())) {
            (Some(p), Some(q)) => hwp_eq(p, q),
            _ => false,
        }
    }

    fn plain(&self, n: &Node, w: Who) -> bool {
        // 라벨이 아니라 CTRL_HEADER 몸의 컨트롤 id(LE)를 직접 본다.
        let Some(rec) = n.own().next().and_then(|r| self.buf(w).get(r.clone())) else { return false };
        let Some(h) = parse_recs(rec).ok().and_then(|v| v.first().copied()) else { return false };
        let id = rec.get(h.body..h.end).and_then(|b| b.get(..4));
        h.tag == TAG_CTRL_HEADER && id.is_some_and(|id| PLAIN_IDS.iter().any(|p| p.as_slice() == id))
    }

    fn frame_kept(&self, n: Four<'_>) -> bool {
        // 자기 조각의 바이트들. 목록이면 머리 레코드의 문단 수(몸 앞 두 바이트)를 비운다(그 값은 `list_counts_ok`가 본다).
        let own = |a: &Node, w: Who| -> Option<Vec<Vec<u8>>> {
            let mut v: Vec<Vec<u8>> = a.own().map(|r| self.buf(w).get(r.clone()).map(<[u8]>::to_vec)).collect::<Option<_>>()?;
            if let Some(head) = v.first_mut().filter(|_| a.kind == Kind::List) {
                let rec = parse_recs(head).ok()?.first().copied().filter(|r| r.tag == TAG_LIST_HEADER)?;
                head.get_mut(rec.body..rec.body + 2)?.fill(0);
            }
            Some(v)
        };
        let same = |a: &Node, wa: Who, b: &Node, wb: Who| matches!((own(a, wa), own(b, wb)), (Some(p), Some(q)) if p == q);
        same(n.x, Who::X, n.o, Who::O) && same(n.r, Who::R, n.b, Who::B)
    }

    fn page_ok(&self, n: Four<'_>) -> bool {
        let get = |a: &Node, w: Who| self.buf(w).get(a.span());
        let (Some(o), Some(b), Some(r), Some(x)) = (get(n.o, Who::O), get(n.b, Who::B), get(n.r, Who::R), get(n.x, Who::X))
        else {
            return false;
        };
        let same = |p: &[u8], q: &[u8]| matches!((hwp_page(p), hwp_page(q)), (Some(a), Some(b)) if a == b);
        same(o, b) && same(x, r) && hwp_eq_but_page(o, x) && hwp_eq_but_page(b, r)
    }

    fn emptied_ok(&self, p: Four<'_>, n: Four<'_>) -> bool {
        let get = |a: &Node, w: Who| self.buf(w).get(a.span());
        let (Some(o), Some(b), Some(r), Some(x)) = (get(n.o, Who::O), get(n.b, Who::B), get(n.r, Who::R), get(n.x, Who::X))
        else {
            return false;
        };
        let (Some((o, command)), Some((b, _))) = (hwp_emptied(o), hwp_emptied(b)) else { return false };
        let nth = p.x.children().take_while(|c| c.span() != n.x.span()).filter(|c| c.label == "%clk").count();
        let texts: Vec<MaskedRec> = hwp_own(self.buf(Who::X), p.x, false).unwrap_or_default();
        let mut texts = texts.iter().filter(|r| r.0 == TAG_PARA_TEXT);
        let (Some(text), None) = (texts.next(), texts.next()) else { return false };
        x == o && r == b && hwp_slot_text(&text.2, nth).is_some_and(|t| says_guide(&command, &t))
    }

    fn filled_ok(&self, p: Four<'_>, n: Four<'_>) -> bool {
        let raised = |a: &Node, w: Who| self.buf(w).get(a.span()).and_then(|u| hwp_flagged(u, false));
        let (Some(o), Some(b)) = (raised(n.o, Who::O), raised(n.b, Who::B)) else { return false };
        let is = |a: &Node, w: Who, u: &[u8]| self.buf(w).get(a.span()) == Some(u);
        let nth = p.x.children().take_while(|c| c.span() != n.x.span()).filter(|c| c.label == "%clk").count();
        let texts: Vec<MaskedRec> = hwp_own(self.buf(Who::X), p.x, false).unwrap_or_default();
        let texts: Vec<_> = texts.iter().filter(|r| r.0 == TAG_PARA_TEXT).collect();
        is(n.x, Who::X, &o) && is(n.r, Who::R, &b) && texts.len() == 1 && hwp_slot_filled(&texts[0].2, nth)
    }

    fn numbers_ok(&self, n: Four<'_>) -> bool {
        let four = [(n.o, Who::O), (n.b, Who::B), (n.r, Who::R), (n.x, Who::X)];
        let Some([mut o, mut b, mut r, mut x]) = four
            .into_iter()
            .map(|(c, w)| hwp_masked(self.buf(w).get(c.span())?))
            .collect::<Option<Vec<_>>>()
            .and_then(|v| <[Vec<MaskedRec>; 4]>::try_from(v).ok())
        else {
            return false;
        };
        // 네 마디가 모두 같은 종류(머리말이나 꼬리말)인가.
        let head = |v: &[MaskedRec], id: &[u8]| v.first().is_some_and(|(t, _, b)| *t == TAG_CTRL_HEADER && b.starts_with(id));
        if !HEAD_FOOT_IDS.iter().any(|id| [&o, &b, &r, &x].into_iter().all(|v| head(v, id))) {
            return false;
        }
        let [no, nb, nr, nx] = [&mut o, &mut b, &mut r, &mut x].map(|v| take_numbers(v));
        if o != b || r != x || no.len() != nb.len() || nr.len() != nx.len() {
            return false;
        }
        nr.iter().zip(&nx).all(|(r, x)| {
            // R0'에서 이 번호와 똑같이 생긴 것들의 원본 값.
            let was: Vec<&[u8]> = nb.iter().zip(&no).filter(|(b, _)| *b == r).map(|(_, o)| &o[8..10]).collect();
            match was.first() {
                None => x[8..10] == r[8..10],
                Some(v) => {
                    was.iter().all(|w| w == v) && nr.iter().filter(|q| *q == r).count() <= was.len() && x[8..10] == **v
                }
            }
        })
    }

    fn ext_own_ok(&self, n: Four<'_>) -> bool {
        let own = |a: &Node, w: Who| hwp_own(self.buf(w), a, false);
        let (Some(o), Some(b), Some(r), Some(x)) = (own(n.o, Who::O), own(n.b, Who::B), own(n.r, Who::R), own(n.x, Who::X))
        else {
            return false;
        };
        if o == b {
            // ③이 쓰인 마디가 아니다(그 마디는 `own_ok`가 본다).
            return false;
        }
        let same_pay = matches!((own_glyphs(&o), own_glyphs(&r), own_glyphs(&x)), (Some(o), Some(r), Some(x)) if payloads_ok(&o, &r, &x));
        let masked = |mut v: Vec<MaskedRec>| mask_ext_payloads(&mut v).map(|()| v);
        same_pay
            && matches!((masked(o), masked(b)), (Some(p), Some(q)) if p == q)
            && matches!((masked(x), masked(r)), (Some(p), Some(q)) if p == q)
    }
}

/// 문단 자기 부분의 PARA_TEXT를 차례로 이은 글자들.
fn own_glyphs(v: &[MaskedRec]) -> Option<Vec<Glyph<'_>>> {
    let bodies = v.iter().filter(|(t, _, _)| *t == TAG_PARA_TEXT);
    bodies.map(|(_, _, b)| glyphs(b)).collect::<Option<Vec<_>>>().map(|v| v.concat())
}

/// ③ 병합본의 덧붙은 값: 탭이 아닌 것은 코드와 값의 열이 O 것 그대로다. 탭("새 탭")은 R1의 값이 받은 탭의 값이면 그것이고, 아니면 앞뒤
/// 글로 짝이 정해지는 받은 탭의 값, 짝이 없으면 빈 값이다. 글이 R1과 같은지는 부르는 쪽이 본다. R1에서 너비만 빈 받은 오른쪽 탭("비운
/// 너비")은 R1의 값 그대로다. 글이 O와 같은 문단에서는 같은 자리의 받은 탭의 값이다(그 탭이 너비 말고 다르면 역시 R1의 값).
fn payloads_ok<'a>(o: &[Glyph<'a>], r: &[Glyph<'a>], x: &[Glyph<'a>]) -> bool {
    let wide = |v: &[Glyph<'a>], tab: bool| v.iter().copied().filter(|g| g.1.is_some() && (g.0 == TAB) == tab).collect::<Vec<_>>();
    let codes = |v: &[Glyph]| v.iter().map(|g| g.0).collect::<Vec<_>>();
    let blank = |g: &Glyph| g.1.is_none_or(|v| v.iter().all(|b| *b == 0));
    let had = wide(o, true);
    let undone = codes(o) == codes(x);
    // "비운 너비": 너비(앞 네 바이트)를 빼고 같은 오른쪽 탭인가.
    let narrow = |r: &Glyph| matches!(r.1, Some([0, 0, 0, 0, _, RIGHT_TAB, ..]));
    let alike = |o: &Glyph, r: &Glyph| o.0 == TAB && matches!((o.1, r.1), (Some([_, _, _, _, p @ ..]), Some([_, _, _, _, q @ ..])) if p == q);
    let tab_ok = |i: usize, x: &Glyph, r: &Glyph, pair: Option<usize>| match pair.and_then(|j| o.get(j)) {
        _ if narrow(r) && had.iter().any(|h| alike(h, r)) => match o.get(i) {
            Some(o) if undone && alike(o, r) => x == o,
            _ => x == r,
        },
        _ if !blank(r) && had.contains(r) => x == r,
        Some(o) => x == o,
        None => blank(x),
    };
    wide(x, false) == wide(o, false)
        && codes(x) == codes(r)
        && x.iter().zip(r).zip(settled(&codes(o), &codes(x))).enumerate().all(|(i, ((x, r), pair))| x.0 != TAB || tab_ok(i, x, r, pair))
}

/// 번호를 다시 매긴 구역이 하나라도 있는 종류들.
fn renoted_kinds(base: &PreserveBase, journal: &EditJournal) -> Vec<NoteKind> {
    NOTES.into_iter().filter(|kind| (0u32..).zip(&base.sections).any(|(k, _)| journal.renoted(k, *kind))).collect()
}

/// 받은 파일의 그림 스트림 가운데 병합본에서 없어지거나 까닭 없이 바뀐 첫 것. 바뀔 수 있는 것은 둘이다: 받은 파일의 기록이 그 번호를 쓰지 않고 병합본의
/// 기록은 쓰며 바이트가 R1의 것이거나, 지운 그림을 비운 것이다(`emptied_ok`). 확장자는 보지 않는다. 기록을 읽지 못하면 모두 쓰던 것으로 본다.
fn lost_bin([o, x, r]: [&BTreeMap<String, Vec<u8>>; 3], uses: Option<(&Uses, &Uses)>, packed: bool) -> Option<usize> {
    let number = |n: &str| u32::from_str_radix(n.strip_prefix("/BinData/BIN")?.split('.').next()?, 16).ok();
    fn find<'a>(s: &'a BTreeMap<String, Vec<u8>>, n: &str) -> Option<&'a Vec<u8>> {
        s.get(n).or_else(|| s.iter().find(|(k, _)| k.eq_ignore_ascii_case(n)).map(|(_, v)| v))
    }
    let bins = o.iter().filter(|(n, _)| n.starts_with("/BinData/"));
    bins.enumerate().find_map(|(i, (n, was))| {
        let now = find(x, n);
        let free = || {
            let (Some(id), Some((had, has))) = (number(n), uses) else { return false };
            now.is_some() && now == find(r, n) && !had.names(id) && has.names(id) || emptied_ok(id, now.map(Vec::as_slice), had, has, packed)
        };
        (now != Some(was) && !free()).then_some(i)
    })
}

fn hwp_sections(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
    dropped: bool,
) -> Result<(), VerifyFailure> {
    let o = cfb_streams(&base.orig).map_err(|_| BROKEN)?;
    let x = cfb_streams(merged).map_err(|_| BROKEN)?;
    let r = cfb_streams(r1).map_err(|_| BROKEN)?;
    let comp_o = header_attr(&o).map_err(|_| BROKEN)? & 1 == 1;
    let comp_x = compressed(&x).map_err(|_| BROKEN)?;
    let comp_r = compressed(&r).map_err(|_| BROKEN)?;
    let names = section_names(&o).map_err(|_| BROKEN)?;
    let [o_info, r_info, x_info] = [(&o, comp_o), (&r, comp_r), (&x, comp_x)].map(|(s, comp)| plain(s, "/DocInfo", comp).map_err(|_| BROKEN));
    let (o_info, r_info, x_info) = (o_info?, r_info?, x_info?);
    let shift = Shift::of(&o_info, &base.docinfo_r0, &r_info).ok_or(BROKEN)?;
    if !info_ok(&o_info, &shift.apply(&r_info).ok_or(BROKEN)?, &x_info, &shift) {
        return Err(VerifyFailure::Header);
    }
    let uses = |s: &BTreeMap<String, Vec<u8>>, info: &[u8], comp: bool| {
        let all = names.iter().map(|n| plain(s, n, comp).ok()).collect::<Option<Vec<_>>>()?;
        Uses::read(info, &all, s.keys().any(|n| n.contains("DocHistory")))
    };
    let (had, has) = (uses(&o, &o_info, comp_o), uses(&x, &x_info, comp_x));
    if let Some(index) = lost_bin([&o, &x, &r], had.as_ref().zip(has.as_ref()), comp_o) {
        return Err(VerifyFailure::Pictures { index });
    }
    for kind in renoted_kinds(base, journal) {
        let all = names.iter().map(|n| hwp_numbers(kind, &plain(&x, n, comp_x).ok()?).map(|c| c.0)).collect::<Option<Vec<_>>>();
        // 문서 속성(첫 레코드, 태그 16): 구역 수, 쪽, 각주, 미주 시작 번호(u16씩).
        let props = parse_recs(&x_info).ok().and_then(|v| v.into_iter().find(|r| r.tag == 16));
        let at = if kind == NoteKind::End { 6 } else { 4 };
        let first = props.and_then(|r| le16(x_info.get(r.body..r.end)?, at));
        check_numbers(kind, &all.ok_or(BROKEN)?, first.ok_or(BROKEN)?, journal)?;
    }
    let mut memos = [HwpMemos::default(), HwpMemos::default(), HwpMemos::default()];
    let mut ends = [0; 2];
    for (k, name) in names.iter().enumerate() {
        let section = u32::try_from(k).map_err(|_| BROKEN)?;
        let st = VerifyFailure::Structure { section, unit: 0 };
        let ob = plain(&o, name, comp_o).map_err(|_| st)?;
        let xb = plain(&x, name, comp_x).map_err(|_| st)?;
        let rb = plain(&r, name, comp_r).map_err(|_| st)?;
        for (m, b) in memos.iter_mut().zip([&ob, &xb, &rb]) {
            m.read(section, b).ok_or(st)?;
        }
        if ob == xb {
            continue;
        }
        let (tagged, lost) = (hwp_tagged(&x, &xb), dropped && hwp_tagged(&r, &rb) && !hwp_tagged(&o, &ob));
        // R1의 그림 번호는 받은 번호로 바꾸어 견준다(`Shift`).
        let rb = shift.apply(&rb).ok_or(st)?;
        // 구역 끝 목록은 마지막 문단의 것이 아니다. 따로 본다(`check_hwp_memos`).
        let [ob, xb, rb] = [&ob, &xb, &rb].map(|b| split_tail(b).map(|s| s.0));
        let (ob, xb, rb) = (ob.map_err(|_| st)?, xb.map_err(|_| st)?, rb.map_err(|_| st)?);
        let slices = |b: &[u8]| -> Option<(Vec<Range<usize>>, usize)> {
            let us = units(&parse_recs(b).ok()?);
            let paras = us.iter().take_while(|u| u.tag == TAG_PARA_HEADER).count();
            Some((us.iter().map(|u| u.start..u.end).collect(), paras))
        };
        let (Some((uo, nop)), Some((ux, _)), Some((ur, nrp))) = (slices(ob), slices(xb), slices(rb)) else {
            return Err(st);
        };
        ends = [section, u32::try_from(nrp.saturating_sub(1)).unwrap_or(u32::MAX)];
        let (Some(o), Some(x), Some(r)) = (cut(ob, &uo), cut(xb, &ux), cut(rb, &ur)) else { return Err(st) };
        let bare = o.iter().take(nop).all(|u| hwp_lines(u).is_some_and(|l| l.first().is_some_and(|p| !p.0)));
        let sec = Sec { was: base.notes.get(k), o, x, r, nop, nrp };
        let locks = base.locks.get(k).map(Vec::as_slice).unwrap_or(&[]);
        let hashes = base.sections.get(k).map(Vec::as_slice).unwrap_or(&[]);
        check_section(&HwpUnits { tagged, lost, bare, ext: base.options.ext_payload }, section, &sec, (hashes, locks), journal)?;
    }
    let [o, x, r] = &memos;
    let last = u32::try_from(names.len()).unwrap_or(u32::MAX).saturating_sub(1);
    let unit = if ends[0] == last { ends[1] } else { 0 };
    if hwp_memos_ok(o, x, r, last, journal) { Ok(()) } else { Err(VerifyFailure::Outside { section: last, unit }) }
}

/// 구역 끝 목록의 묶음 하나(모듈 주석 "hwp의 메모").
#[derive(PartialEq)]
struct HwpList {
    section: u32,
    /// 메모의 글이면 그 번호.
    memo: Option<u32>,
    bytes: Vec<u8>,
}

/// hwp의 메모 필드 하나.
struct HwpMemo {
    number: u32,
    id: u32,
    /// 끝 표지가 같은 문단에서 이 필드를 닫고, 메모의 표지이며, 그 번호를 적었는가.
    closed: bool,
}

/// 파일 하나의 메모 필드와 구역 끝 목록, 그리고 모든 필드의 번호.
#[derive(Default)]
struct HwpMemos {
    memos: Vec<HwpMemo>,
    ids: HashSet<u32>,
    lists: Vec<HwpList>,
}

impl HwpMemos {
    fn read(&mut self, section: u32, b: &[u8]) -> Option<()> {
        let recs = parse_recs(b).ok()?;
        let end = b.len() - split_tail(b).ok()?.1.len();
        // 문단마다(수준으로 가린다) 아직 짝짓지 않은, 끝을 품은 컨트롤 글자들의 닫힘.
        let mut open: Vec<(u16, std::vec::IntoIter<Option<u32>>)> = Vec::new();
        for r in recs.iter().filter(|r| r.start < end) {
            let body = b.get(r.body..r.end)?;
            while open.last().is_some_and(|(level, _)| r.level <= *level) {
                open.pop();
            }
            match r.tag {
                TAG_PARA_TEXT => open.push((r.level.checked_sub(1)?, hwp_closings(body)?.into_iter())),
                TAG_CTRL_HEADER => {
                    let own = open.last_mut().filter(|(level, _)| r.level == level + 1);
                    let closing = own.and_then(|(_, marks)| marks.next()).flatten();
                    if body.get(3) != Some(&b'%') {
                        continue;
                    }
                    let le32 = |at: usize| body.get(at..at + 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
                    let units = le16(body, 9)? as usize;
                    let command: String = char::decode_utf16(body.get(11..11 + 2 * units)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)))
                        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
                        .collect();
                    let id = le32(11 + 2 * units).unwrap_or(0);
                    self.ids.insert(id);
                    if let Some(rest) = command.strip_prefix("MEMO/") {
                        let said = rest.split('/').nth(1).and_then(|n| n.parse().ok()).unwrap_or(0);
                        let number = le32(15 + 2 * units).filter(|n| *n > 0).unwrap_or(said);
                        self.memos.push(HwpMemo { number, id, closed: number == said && closing.is_some_and(|n| n == number & 0xffff) });
                    }
                }
                _ => {}
            }
        }
        let mut lists: Vec<HwpList> = Vec::new();
        let mut before = 0;
        for r in recs.iter().filter(|r| r.start >= end) {
            let bytes = b.get(r.start..r.end)?;
            let opens = r.level == 1 && (r.tag == 93 || (r.tag == TAG_LIST_HEADER && before != 93));
            match lists.last_mut() {
                Some(l) if !opens => l.bytes.extend_from_slice(bytes),
                _ => {
                    let memo = b.get(r.body..r.body + 4).filter(|_| r.tag == 93).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
                    lists.push(HwpList { section, memo, bytes: bytes.to_vec() });
                }
            }
            before = r.tag;
        }
        self.lists.append(&mut lists);
        Some(())
    }

    fn list(&self, n: u32) -> Option<&HwpList> {
        self.lists.iter().find(|l| l.memo == Some(n))
    }

    fn fields(&self, n: u32) -> usize {
        self.memos.iter().filter(|m| m.number == n).count()
    }
}

/// PARA_TEXT에서 컨트롤 레코드가 있는 글자(확장 컨트롤)마다, 필드의 시작이면 그것을 같은 문단에서 닫는 메모 끝 표지의 번호. 한 문단의 끝 표지는
/// 가장 가까운 시작을 닫는다.
fn hwp_closings(text: &[u8]) -> Option<Vec<Option<u32>>> {
    let mut out: Vec<Option<u32>> = Vec::new();
    let mut open = Vec::new();
    for (code, extra) in glyphs(text)? {
        match code {
            1..=3 | 11 | 12 | 14..=18 | 21..=23 => {
                if code == 3 {
                    open.push(out.len());
                }
                out.push(None);
            }
            // 한컴의 메모 끝 표지: `em%`로 시작하고 다섯째 단위가 메모 번호다.
            4 => {
                let number = extra.filter(|e| e.starts_with(b"em%")).and_then(|e| le16(e, 8));
                if let Some(at) = open.pop() {
                    *out.get_mut(at)? = number;
                }
            }
            _ => {}
        }
    }
    Some(out)
}

/// 메모의 글이 글 문단뿐이고, 목록 머리의 문단 수가 맞는가.
fn hwp_plain_list(l: &HwpList) -> Option<bool> {
    let recs = parse_recs(&l.bytes).ok()?;
    let [_, head, rest @ ..] = &recs[..] else { return Some(false) };
    let paras = rest.iter().filter(|r| r.tag == TAG_PARA_HEADER).count();
    let text = rest.iter().all(|r| (TAG_PARA_HEADER..=70).contains(&r.tag) && r.tag != TAG_PARA_LINE_SEG && r.level <= 2);
    let inner = rest.iter().filter(|r| r.tag == TAG_PARA_TEXT).all(|r| {
        l.bytes.get(r.body..r.end).and_then(glyphs).is_some_and(|g| g.iter().all(|(c, _)| !matches!(c, 1..=8 | 11 | 12 | 14..=23)))
    });
    Some(paras > 0 && text && inner && le16(l.bytes.get(head.body..head.end)?, 0)? as usize == paras)
}

/// 병합본 `x`의 메모가 모듈 주석 "hwp의 메모"를 지키는가. `last`는 마지막 구역.
fn hwp_memos_ok(o: &HwpMemos, x: &HwpMemos, r: &HwpMemos, last: u32, journal: &EditJournal) -> bool {
    let knew = |n: u32| o.fields(n) > 0 || o.list(n).is_some();
    let pages = |m: &HwpMemos| m.lists.iter().filter(|l| l.memo.is_none()).map(|l| (l.section, l.bytes.clone())).collect::<Vec<_>>();
    let elsewhere = |m: &HwpMemos| m.lists.iter().filter(|l| l.section != last).map(|l| l.bytes.clone()).collect::<Vec<_>>();
    let list_ok = |l: &HwpList| {
        let Some(n) = l.memo else { return true };
        let count = |m: &HwpMemos| m.lists.iter().filter(|k| k.memo == Some(n)).count();
        if o.lists.contains(l) {
            let same = |m: &HwpMemos| m.lists.iter().filter(|k| *k == l).count();
            // 번호가 겹치면 없어진 필드의 수만큼만 빠진다.
            let left = if count(o) > 1 { count(x) + o.fields(n) == count(o) + x.fields(n) && x.fields(n) == r.fields(n) } else { count(x) == 1 };
            return left && same(x) <= same(o);
        }
        let (alone, plain) = (count(x) == 1, hwp_plain_list(l) == Some(true));
        let new = !knew(n) && matches!(&x.memos.iter().filter(|m| m.number == n).collect::<Vec<_>>()[..], [m] if m.closed && !o.ids.contains(&m.id));
        alone && plain && r.lists.contains(l) && (new || (journal.memo_edited(n) && x.fields(n) > 0))
    };
    let gone = |l: &&HwpList| l.memo.is_some_and(|n| x.list(n).is_none());
    let field_ok = |m: &HwpMemo| {
        let listed = o.list(m.number).is_some() || !knew(m.number);
        !listed || x.list(m.number).is_some()
    };
    pages(o) == pages(x)
        && elsewhere(o) == elsewhere(x)
        && x.lists.iter().all(list_ok)
        && o.lists.iter().filter(gone).filter_map(|l| l.memo).all(|n| o.fields(n) > 0 && r.fields(n) == 0 && x.fields(n) == 0)
        && x.memos.iter().all(field_ok)
        && r.memos.iter().filter(|m| !knew(m.number)).all(|m| x.fields(m.number) == r.fields(m.number))
}

// ---- hwpx ----

/// R1 쪽과 견줄 때 보지 않는 묶음 항목 참조 속성(병합이 `Fixer`로 O 항목 id로 바꾼다).
const ITEM_REFS: &[&str] = &["binaryItemIDRef", "idRef"];

/// 하위 나무째 바꿔도 되는 `ctrl`의 바로 아래 요소.
const PLAIN_ELEMS: &[&str] = &["colPr", "header", "footer", "footNote", "pageNum", "pageHiding", "newNum"];

/// 토큰열에서 요소 `els`의 속성 `attr` 값(들)을 비운다.
fn blank_attrs(t: &mut [Tok], els: Option<&[&str]>, attrs: &[&str]) {
    for tok in t.iter_mut() {
        if let Tok::Open(n, a) = tok {
            if els.is_some_and(|e| !e.contains(&n.as_str())) {
                continue;
            }
            for (k, v) in a.iter_mut() {
                if attrs.contains(&k.as_str()) {
                    v.clear();
                }
            }
        }
    }
}

fn toks_eq(a: &[Tok], b: &[Tok]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| tok_eq(x, y))
}

/// 글 `s`의 정규화 토큰열(같은 묶음 경계 뺌). `r1`이면 묶음 항목 참조 값을 비운다.
fn hwpx_toks(s: &str, r1: bool) -> Option<Vec<Tok>> {
    let mut t = drop_run_seams(norm_tokens(s).ok()?);
    if r1 {
        blank_attrs(&mut t, None, ITEM_REFS);
    }
    Some(t)
}

fn hwpx_eq(a: &str, b: &str, r1: bool) -> bool {
    matches!((hwpx_toks(a, r1), hwpx_toks(b, r1)), (Some(p), Some(q)) if toks_eq(&p, &q))
}

/// 용지 값의 자리: (요소, 속성, 속성이 없을 때 rhwp가 읽는 값).
const PAGE_ATTRS: [(&str, &str, &str); 11] = [
    ("pagePr", "width", "0"),
    ("pagePr", "height", "0"),
    ("margin", "left", "0"),
    ("margin", "right", "0"),
    ("margin", "gutter", "0"),
    ("margin", "top", "0"),
    ("margin", "bottom", "0"),
    ("margin", "header", "0"),
    ("margin", "footer", "0"),
    ("pagePr", "landscape", "WIDELY"),
    ("pagePr", "gutterType", "LEFT_ONLY"),
];

/// 하나뿐인 `pagePr`과 그 안의 `margin`에서 `PAGE_ATTRS`마다 값의 범위. 요소가 하나씩이 아니면 `None`.
fn hwpx_page_at(u: &str) -> Option<[Option<Range<usize>>; 11]> {
    let mut at: [Option<Range<usize>>; 11] = Default::default();
    let (mut inside, mut pages, mut margins) = (false, 0, 0);
    for t in scan_tags(u).ok()? {
        let name = local(t.name(u));
        match (name, t.kind) {
            ("pagePr", TagKind::Close) => inside = false,
            ("pagePr", _) => {
                pages += 1;
                inside = t.kind == TagKind::Open;
            }
            ("margin", k) if inside && k != TagKind::Close => margins += 1,
            _ => continue,
        }
        for (n, v) in attr_spans(u, &t) {
            if let Some(i) = PAGE_ATTRS.iter().position(|(e, a, _)| *e == name && u.get(n.clone()) == Some(a)) {
                *at.get_mut(i)? = Some(v);
            }
        }
    }
    (pages == 1 && margins == 1).then_some(at)
}

/// 용지 값 글자들(없는 속성은 기본값).
fn hwpx_page(u: &str) -> Option<Vec<String>> {
    let at = hwpx_page_at(u)?;
    at.iter()
        .zip(PAGE_ATTRS)
        .map(|(r, (_, _, d))| r.as_ref().map_or(Some(d), |r| u.get(r.clone())).map(str::to_string))
        .collect()
}

/// 있는 용지 값 속성마다 글자를 `f(순번)`으로 바꾼 것(`None`이면 그대로).
fn hwpx_with_page<'s>(u: &str, f: impl Fn(usize) -> Option<&'s str>) -> Option<String> {
    let mut at: Vec<(Range<usize>, &str)> =
        hwpx_page_at(u)?.into_iter().enumerate().filter_map(|(i, r)| Some((r?, f(i)?))).collect();
    at.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut s = u.to_string();
    for (r, v) in at {
        s.replace_range(r, v);
    }
    Some(s)
}

/// 용지 값을 비우면 같은가.
fn hwpx_eq_but_page(a: &str, b: &str, r1: bool) -> bool {
    let blank = |u: &str| hwpx_with_page(u, |_| Some(""));
    matches!((blank(a), blank(b)), (Some(p), Some(q)) if hwpx_eq(&p, &q, r1))
}

/// 줄 배치 요소 하나: 그 안 요소마다 (이름, 이름순 속성).
type Seg = Vec<(String, Vec<(String, String)>)>;

/// 줄 배치 안 요소 하나의 (이름, 이름순 속성). 기준(B)은 원본의 접두어로, R1은 rhwp의 접두어로 적히므로 이름은 접두어를 뗀 것이다.
fn seg_elem(x: &str, t: &Tag) -> Option<(String, Vec<(String, String)>)> {
    let attr = |(n, v): (Range<usize>, Range<usize>)| Some((x.get(n)?.to_string(), x.get(v)?.to_string()));
    let mut a: Vec<_> = attr_spans(x, t).into_iter().map(attr).collect::<Option<_>>()?;
    a.sort();
    Some((local(t.name(x)).to_string(), a))
}

/// 글 안 줄 배치 요소들(차례대로). 요소 사이에 글이 있으면 그것도 이름 없는 요소로 적는다.
fn hwpx_segs_in(x: &str) -> Option<Vec<Seg>> {
    let mut out = Vec::new();
    let mut seg: Option<(Seg, usize)> = None;
    for t in scan_tags(x).ok()? {
        let array = local(t.name(x)) == "linesegarray";
        if array && t.kind != TagKind::Close {
            seg = Some((Seg::new(), t.start));
        }
        let Some((s, done)) = seg.as_mut() else { continue };
        let text = x.get(*done..t.start)?;
        if !text.is_empty() {
            s.push((String::new(), vec![(text.to_string(), String::new())]));
        }
        *done = t.end;
        if t.kind != TagKind::Close {
            s.push(seg_elem(x, &t)?);
        }
        if array && t.kind != TagKind::Open {
            out.push(seg.take()?.0);
        }
    }
    Some(out)
}

/// 단위의 줄 배치 요소들: (본문 폭을 따라 다시 접히는 문단마다, 그 밖의 문단 것 차례대로). 다시 접히는 문단은 최상위 `p`와
/// `p/run/ctrl/footNote/subList/p`다.
fn hwpx_segs(u: &str) -> Option<(Vec<Vec<Seg>>, Vec<Seg>)> {
    const NOTE: [&str; 5] = ["p", "run", "ctrl", "footNote", "subList"];
    let (mut body, mut other): (Vec<Vec<Seg>>, Vec<Seg>) = (Vec::new(), Vec::new());
    let mut path: Vec<&str> = Vec::new();
    // 열린 문단마다: 다시 접히는 문단이면 `body`의 순번.
    let mut paras: Vec<Option<usize>> = Vec::new();
    let mut seg: Option<Seg> = None;
    for t in scan_tags(u).ok()? {
        let name = local(t.name(u));
        if t.kind != TagKind::Close {
            if name == "p" {
                let refolds = path.is_empty() || path == NOTE;
                if refolds {
                    body.push(Vec::new());
                }
                if t.kind == TagKind::Open {
                    paras.push(refolds.then(|| body.len() - 1));
                }
            }
            if name == "linesegarray" {
                seg = Some(Vec::new());
            }
            if let Some(s) = seg.as_mut() {
                s.push(seg_elem(u, &t)?);
            }
        }
        if name == "linesegarray" && t.kind != TagKind::Open {
            let s = seg.take()?;
            match paras.last()? {
                Some(i) => body.get_mut(*i)?.push(s),
                None => other.push(s),
            }
        }
        match t.kind {
            TagKind::Open => path.push(name),
            TagKind::Close => {
                if path.pop() == Some("p") {
                    paras.pop();
                }
            }
            TagKind::Empty => {}
        }
    }
    Some((body, other))
}

/// 구역이나 단위의 각주(미주) 번호: 만난 차례의 번호들과 값의 자리. 각주는 `footNote@number`, 안의 번호는 그 안 각주 종류
/// `autoNum@num`이다. 매기는 방식은 `footNotePr/numbering`에 있다. 미주는 `endNote`, `ENDNOTE`, `endNotePr`다.
fn hwpx_numbers(kind: NoteKind, x: &str) -> Option<(Counted, Vec<Range<usize>>)> {
    let (mut out, mut at) = (Counted::default(), Vec::new());
    let (elem, elem_pr, own) = match kind {
        NoteKind::Foot => ("footNote", "footNotePr", "FOOTNOTE"),
        NoteKind::End => ("endNote", "endNotePr", "ENDNOTE"),
    };
    // 지금 든 요소: 각주(미주), 그 모양.
    let (mut note, mut shape) = (false, false);
    for t in scan_tags(x).ok()? {
        let name = local(t.name(x));
        let open = t.kind == TagKind::Open;
        match name {
            _ if name == elem => note = open,
            _ if name == elem_pr => shape = open,
            "autoNum" | "newNum" | "numbering" => {}
            _ => continue,
        }
        if t.kind == TagKind::Close {
            continue;
        }
        let spans = attr_spans(x, &t);
        let span = |k: &str| spans.iter().find(|(n, _)| x.get(n.clone()) == Some(k)).map(|(_, v)| v.clone());
        let text = |k: &str| span(k).and_then(|v| x.get(v));
        let of_note = text("numType") == Some(own);
        match name {
            _ if name == elem => {
                out.marks.push(Mark::Note(text("number")?.parse().ok()?, Vec::new()));
                at.push(span("number")?);
            }
            "autoNum" if note && of_note => {
                out.inner(text("num")?.parse().ok()?);
                at.push(span("num")?);
            }
            "newNum" if of_note => out.marks.push(Mark::Restart(text("num")?.parse().ok()?)),
            "numbering" if shape => {
                out.how = match text("type") {
                    Some("ON_SECTION") => Numbering::Section,
                    Some("ON_PAGE") => Numbering::Page,
                    _ => Numbering::Continue,
                };
                out.start = text("newNum").map_or(Some(1), |v| v.parse().ok())?;
            }
            _ => {}
        }
    }
    Some((out, at))
}

// ---- hwpx 필드와 메모 ----

/// 메모 글의 토큰으로 있어도 되는 요소(줄 배치는 토큰에 없다).
const MEMO_TEXT: &[&str] = &["p", "run", "t", "tab", "lineBreak", "nbSpace", "fwSpace", "hyphen"];

/// 필드 하나. `at`은 (구역, 단위), `para`는 품은 `p`를 연 토큰의 순번.
struct Begin {
    at: (u32, u32),
    para: Option<usize>,
    /// 품은 글 목록(`subList`)을 연 토큰의 순번. 본문이면 없다.
    list: Option<usize>,
    from: usize,
    id: String,
    /// 메모면 (메모 번호, 글이 글 문단뿐인가).
    memo: Option<(String, bool)>,
    /// 시작부터 닫기까지의 토큰.
    own: Vec<Tok>,
}

/// 끝 표지 하나. `id`는 가리키는 필드의 번호, 나머지는 `Begin`과 같다.
struct End {
    at: (u32, u32),
    para: Option<usize>,
    list: Option<usize>,
    from: usize,
    id: String,
}

#[derive(Default)]
struct Fields {
    begins: Vec<Begin>,
    ends: Vec<End>,
    /// 번호마다의 필드 수(메모가 아닌 것, 메모).
    counts: BTreeMap<String, [usize; 2]>,
}

impl Fields {
    fn count(&self, id: &str, memo: bool) -> usize {
        self.counts.get(id).map_or(0, |n| n[usize::from(memo)])
    }

    /// 어느 필드의 시작이나 끝이라도 이 번호를 쓰는가.
    fn knows(&self, id: &str) -> bool {
        self.counts.contains_key(id) || self.ends.iter().any(|e| e.id == id)
    }

    /// 구역 하나의 필드를 더한다. 단위로 나누지 못하거나 토큰을 읽지 못하면 `BROKEN`.
    fn read(&mut self, section: usize, x: &str) -> Result<(), VerifyFailure> {
        self.gather(section, x).ok_or(BROKEN)
    }

    fn gather(&mut self, section: usize, x: &str) -> Option<()> {
        let marks = |x: &str| x.contains("fieldBegin") || x.contains("fieldEnd");
        if !marks(x) {
            return Some(());
        }
        let units = top_units(x, &para_prefix(&root_namespaces(x).ok()?).ok()?).ok()?;
        for (u, unit) in units.into_iter().enumerate() {
            let unit = x.get(unit)?;
            if !marks(unit) {
                continue;
            }
            let at = (u32::try_from(section).ok()?, u32::try_from(u).ok()?);
            let t = hwpx_toks(unit, true)?;
            let (mut paras, mut lists): (Vec<usize>, Vec<usize>) = Default::default();
            for (i, tok) in t.iter().enumerate() {
                let (para, list) = (paras.last().copied(), lists.last().copied());
                match tok {
                    Tok::Open(n, _) if n == "p" => paras.push(i),
                    Tok::Close(n) if n == "p" => drop(paras.pop()),
                    Tok::Open(n, _) if n == "subList" => lists.push(i),
                    Tok::Close(n) if n == "subList" => drop(lists.pop()),
                    Tok::Open(n, a) if n == "fieldEnd" => {
                        self.ends.push(End { at, para, list, from: i, id: tok_attr(a, "beginIDRef").to_string() });
                    }
                    Tok::Open(n, a) if n == "fieldBegin" => {
                        let id = tok_attr(a, "id").to_string();
                        let own = t.get(i..=tok_close(&t, i)?)?.to_vec();
                        let memo = if tok_attr(a, "type") == "MEMO" { Some(read_memo(&own)?) } else { None };
                        self.counts.entry(id.clone()).or_default()[usize::from(memo.is_some())] += 1;
                        self.begins.push(Begin { at, para, list, from: i, id, memo, own });
                    }
                    _ => {}
                }
            }
        }
        Some(())
    }
}

fn tok_attr<'t>(attrs: &'t [(String, String)], name: &str) -> &'t str {
    attrs.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v.as_str())
}

/// 연 토큰 `i`를 닫는 토큰의 순번.
fn tok_close(t: &[Tok], i: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (k, tok) in t.iter().enumerate().skip(i) {
        match tok {
            Tok::Open(..) => depth += 1,
            Tok::Close(_) => depth = depth.checked_sub(1)?,
            Tok::Text(_) => {}
        }
        if depth == 0 {
            return Some(k);
        }
    }
    None
}

/// 메모 필드의 토큰들에서 (메모 번호, 글이 글 문단뿐인가). 명령의 번호가 다르거나 메모 명령이 아니면 거짓이다.
fn read_memo(t: &[Tok]) -> Option<(String, bool)> {
    let value = |name: &str| {
        let mut found = t.windows(2).filter(|w| {
            matches!(&w[0], Tok::Open(n, a) if matches!(n.as_str(), "integerParam" | "stringParam") && tok_attr(a, "name") == name)
        });
        match (found.next(), found.next()) {
            (Some([_, Tok::Text(v)]), None) => v.trim().to_string(),
            _ => String::new(),
        }
    };
    let (number, command) = (value("Number"), value("Command"));
    let parts: Vec<&str> = command.splitn(4, '/').collect();
    let named = !number.is_empty() && parts.len() == 4 && parts[0] == "MEMO" && parts[2] == number;
    let lists: Vec<usize> = (0..t.len()).filter(|&i| matches!(&t[i], Tok::Open(n, _) if n == "subList")).collect();
    let [list] = lists[..] else { return Some((number, false)) };
    let inner = t.get(list + 1..tok_close(t, list)?)?;
    let paras = inner.iter().any(|k| matches!(k, Tok::Open(n, _) if n == "p"));
    let plain = inner.iter().all(|k| !matches!(k, Tok::Open(n, _) if !MEMO_TEXT.contains(&n.as_str())));
    Some((number, named && paras && plain))
}

/// 메모가 아닌 필드의 안에 있어도 되는 요소.
fn is_argument(name: &str) -> bool {
    name == "parameters" || name.strip_suffix("Param").is_some_and(|kind| kind.chars().all(|c| c.is_ascii_lowercase()))
}

/// 병합본(`x`)의 필드가 모듈 주석 "새 필드"와 "메모"를 지키는가. 어기면 그 자리의 `Outside`.
fn check_fields(o: &Fields, x: &Fields, r: &Fields) -> Result<(), VerifyFailure> {
    let out = |at: (u32, u32)| Err(VerifyFailure::Outside { section: at.0, unit: at.1 });
    for b in &x.begins {
        if x.count(&b.id, b.memo.is_some()) <= o.count(&b.id, b.memo.is_some()) {
            continue;
        }
        let ends: Vec<_> = x.ends.iter().filter(|e| e.id == b.id).collect();
        let [end] = ends[..] else { return out(b.at) };
        let after = end.at == b.at && b.para.is_some() && end.para.is_some() && end.from > b.from;
        let good = match &b.memo {
            Some((number, plain)) => {
                let numbered = x.begins.iter().filter(|c| c.memo.as_ref().is_some_and(|m| m.0 == *number)).count();
                *plain && end.para == b.para && numbered == 1
            }
            None => end.list == b.list && b.own[1..].iter().all(|t| !matches!(t, Tok::Open(n, _) if !is_argument(n))),
        };
        let alone = x.count(&b.id, false) + x.count(&b.id, true) == 1;
        let mut twins = r.begins.iter().filter(|c| c.id == b.id);
        let same = matches!((twins.next(), twins.next()), (Some(twin), None) if twin.memo.is_some() == b.memo.is_some() && toks_eq(&twin.own, &b.own));
        if o.knows(&b.id) || !after || !good || !alone || !same {
            return out(b.at);
        }
    }
    // R1의 새 메모가 빠졌거나, R1에 남은 받은 메모가 없어졌다. 받은 메모의 번호가 u32가 아니면 rhwp가 R1에 다른 번호로 적으므로, 그런
    // 문서에서는 R1에만 있는 번호를 새 메모라고 하지 않는다(빠진 메모는 다시 연 뒤 `memo_walk`가 찾는다).
    let odd = |b: &Begin| b.memo.is_some() && !b.id.parse::<u32>().is_ok_and(|n| n > 0 && n.to_string() == b.id);
    let renamed = o.begins.iter().any(odd);
    let need = |id: &str| match o.count(id, true) {
        0 if renamed => 0,
        n => r.count(id, true).min(n.max(1)),
    };
    let lost = |b: &&Begin| b.memo.is_some() && x.count(&b.id, true) < need(&b.id);
    r.begins.iter().find(lost).map_or(Ok(()), |b| out(b.at))
}

/// 표지 하나의 자리: (구역·단위, 품은 `p`, 토큰의 순번).
type Spot = ((u32, u32), Option<usize>, usize);

/// 받은 필드의 시작과 끝이 병합본에서도 짝을 이루고 차례가 맞는가. 받은 파일에서 번호가 하나뿐이고 한 문단에서 시작이 끝보다 앞이던 필드만
/// 본다: 병합본에 시작이나 끝이 남았으면 둘 다 하나씩이고 시작이 앞이어야 한다(문단이 나뉘어 다른 문단에서 끝나는 것은 된다). 번호가 겹치거나
/// 처음부터 뒤집혀 온 필드는 보지 않는다. 어기면 그 자리의 `Outside`.
fn check_order(o: &Fields, x: &Fields) -> Result<(), VerifyFailure> {
    fn marks(f: &Fields) -> BTreeMap<&str, [Vec<Spot>; 2]> {
        let mut out: BTreeMap<&str, [Vec<Spot>; 2]> = BTreeMap::new();
        f.begins.iter().for_each(|b| out.entry(&b.id).or_default()[0].push((b.at, b.para, b.from)));
        f.ends.iter().for_each(|e| out.entry(&e.id).or_default()[1].push((e.at, e.para, e.from)));
        out
    }
    let now = marks(x);
    for (id, [begins, ends]) in marks(o) {
        let ([b], [e]) = (&begins[..], &ends[..]) else { continue };
        if b.1.is_none() || (b.0, b.1) != (e.0, e.1) || b.2 > e.2 {
            continue;
        }
        let Some([begins, ends]) = now.get(id) else { continue };
        let fits = matches!((&begins[..], &ends[..]), ([b], [e]) if (b.0, b.2) < (e.0, e.2));
        if let (false, Some(at)) = (fits, begins.iter().chain(ends).map(|s| s.0).min()) {
            return Err(VerifyFailure::Outside { section: at.0, unit: at.1 });
        }
    }
    Ok(())
}

struct HwpxUnits<'a> {
    /// R1 구역의 문단 접두어(기준 해시를 다시 잴 때).
    r_pfx: &'a str,
}

impl Units for HwpxUnits<'_> {
    type Buf = str;

    fn numbers(&self, kind: NoteKind, u: &str) -> Option<Vec<u32>> {
        hwpx_numbers(kind, u).map(|(c, _)| flat(&c))
    }

    fn renumber(&self, kind: NoteKind, u: &str, v: &[u32]) -> Option<String> {
        let (_, at) = hwpx_numbers(kind, u)?;
        let mut out = u.to_string();
        // 뒤에서부터 바꿔 앞의 자리가 밀리지 않게 한다.
        for (at, v) in at.iter().zip(v).rev() {
            out.replace_range(at.clone(), &v.to_string());
        }
        (at.len() == v.len()).then_some(out)
    }

    fn eq(&self, a: &str, b: &str, r1: bool) -> bool {
        hwpx_eq(a, b, r1)
    }

    fn inner(&self, o: &str, inner: &InnerUnit, r: &str, x: &str, at: UnitAt<'_>, wide: bool) -> Result<bool, ()> {
        let (Some(xt), Some(rt)) = (hwpx_tree(x), hwpx_tree(r)) else { return Err(()) };
        if !same_shape(&xt, &rt) {
            return Err(());
        }
        let Ok(b) = std::str::from_utf8(&inner.r0) else { return Ok(false) };
        let (Some(ot), Some(bt)) = (hwpx_tree(o), hwpx_tree(b)) else { return Ok(false) };
        let t = HwpxTrees { bufs: [o, b, r, x] };
        Ok(Walk { t: &t, at, ext: false, wide }.para(Four { o: &ot, b: &bt, r: &rt, x: &xt }, Some(&inner.root), &[]))
    }

    fn planted(&self, o: &str, r: &str, x: &str, h0: &UnitHash) -> bool {
        let (Some(po), Some(at), Some(pr), Some(px)) = (hwpx_page(o), hwpx_page_at(o), hwpx_page(r), hwpx_page(x)) else {
            return false;
        };
        // O에 있는 값만 R1에 되돌려 넣는다(없는 것은 rhwp가 적은 기본값 그대로).
        let back = hwpx_with_page(r, |i| at.get(i)?.as_ref().and(po.get(i)).map(String::as_str));
        px == pr
            && hwpx_eq_but_page(x, o, false)
            && back.and_then(|b| hwpx::unit_hash(&b, self.r_pfx).ok()).is_some_and(|h| h.masked == h0.masked)
    }

    fn body_width(&self, u: &str) -> Option<i64> {
        let p = hwpx_page(u)?;
        let n = |i: usize| p.get(i).and_then(|s| s.parse::<i64>().ok());
        let wide = p.get(9)?.eq_ignore_ascii_case("NARROWLY");
        Some(n(usize::from(wide))? - n(2)? - n(3)? - n(4)?)
    }

    fn layout_ok(&self, o: Option<&str>, r: &str, x: &str, wide: bool) -> bool {
        if !wide && o.is_none_or(|o| o == x) {
            return true;
        }
        let (Some((bx, ex)), Some((br, er))) = (hwpx_segs(x), hwpx_segs(r)) else { return false };
        let so = match o.map(hwpx_segs) {
            Some(None) => return false,
            Some(Some(s)) => Some(s),
            None => None,
        };
        // 원본에서 온 단위: 그 밖의 줄 배치는 없어지지 않는다.
        let rest = so.as_ref().is_none_or(|(_, eo)| ex.len() == eo.len() || ex == er);
        if wide {
            let none_in_o = |i: usize| so.as_ref().and_then(|(bo, _)| bo.get(i)).is_some_and(Vec::is_empty);
            let follows = |(i, (a, b)): (usize, (&Vec<Seg>, &Vec<Seg>))| a == b || (a.is_empty() && none_in_o(i));
            rest && bx.len() == br.len() && bx.iter().zip(&br).enumerate().all(follows)
        } else {
            let count = |b: &[Vec<Seg>]| b.iter().map(Vec::len).sum::<usize>();
            so.as_ref().is_none_or(|(bo, _)| count(&bx) == count(bo) || bx == br) && rest
        }
    }
}

/// 누름틀을 연 `ctrl` 글 → (`dirty`를 1에서 0으로 바꾼 글, 명령). 필드가 하나가 아니거나 누름틀이 아니거나 0이면 `None`.
fn hwpx_emptied(s: &str) -> Option<(String, String)> {
    let toks = norm_tokens(s).ok()?;
    let begins: Vec<_> = toks.iter().filter_map(|t| if let Tok::Open(n, a) = t { (n == "fieldBegin").then_some(a) } else { None }).collect();
    let [attrs] = begins[..] else { return None };
    let has = |a: &[(String, String)], k: &str, v: &str| a.iter().any(|(n, w)| n == k && w == v);
    if !has(attrs, "type", "CLICK_HERE") || !has(attrs, "dirty", "1") {
        return None;
    }
    let command = toks.windows(2).find_map(|w| match w {
        [Tok::Open(n, a), Tok::Text(t)] if n == "stringParam" && has(a, "name", "Command") => Some(t.clone()),
        _ => None,
    })?;
    let tag = scan_tags(s).ok()?.into_iter().find(|t| local(t.name(s)) == "fieldBegin")?;
    let at = attr_spans(s, &tag).into_iter().find(|(n, _)| s.get(n.clone()) == Some("dirty"))?.1;
    Some((format!("{}0{}", s.get(..at.start)?, s.get(at.end..)?), command))
}

/// `rest`의 첫 `ctrl`이 필드의 끝이면 그 앞의 글. 그 앞에 묶음과 글 말고 다른 요소가 있으면 `None`.
fn hwpx_until_end(rest: &str) -> Option<String> {
    let (mut out, mut from) = (String::new(), 0);
    let tags = scan_tags(rest).ok()?;
    for (i, t) in tags.iter().enumerate() {
        out.push_str(rest.get(from..t.start)?);
        from = t.end;
        match local(t.name(rest)) {
            "ctrl" => return tags.get(i + 1).filter(|t| local(t.name(rest)) == "fieldEnd").map(|_| hwpx::unescape(&out)),
            "run" | "t" => {}
            _ => return None,
        }
    }
    None
}

/// 누름틀을 연 `ctrl` 글 → `dirty`를 0에서 1로 바꾼 글. `dirty`가 없으면 그대로. 필드가 하나가 아니거나 누름틀이 아니거나 `dirty`가 다른 값이면
/// `None`.
fn hwpx_marked(s: &str) -> Option<String> {
    let tags = scan_tags(s).ok()?;
    let begins: Vec<_> = tags.iter().filter(|t| t.kind != TagKind::Close && local(t.name(s)) == "fieldBegin").collect();
    let [tag] = begins[..] else { return None };
    let attrs: Vec<(&str, Range<usize>)> = attr_spans(s, tag).into_iter().map(|(n, v)| Some((s.get(n)?, v))).collect::<Option<_>>()?;
    let find = |name: &str| attrs.iter().find(|a| a.0 == name).map(|a| a.1.clone());
    if s.get(find("type")?) != Some("CLICK_HERE") {
        return None;
    }
    match find("dirty") {
        None => Some(s.to_string()),
        Some(v) if s.get(v.clone()) == Some("0") => Some(format!("{}1{}", s.get(..v.start)?, s.get(v.end..)?)),
        Some(_) => None,
    }
}

/// `rest`(누름틀을 연 `ctrl`의 뒤)의 첫 `ctrl`이 필드의 끝이고 그 앞에 글이 있는가. 글 묶음 밖에 다른 요소가 있으면 거짓이다.
fn hwpx_slot_filled(rest: &str) -> bool {
    let Ok(tags) = scan_tags(rest) else { return false };
    // `hp:t`의 안인가, 그 안에 글자나 요소(탭 따위)가 있었는가, 앞 태그의 끝.
    let (mut inside, mut some, mut from) = (false, false, 0);
    for (i, t) in tags.iter().enumerate() {
        some |= inside && t.start > from;
        from = t.end;
        match (local(t.name(rest)), t.kind) {
            ("t", kind) => inside = kind == TagKind::Open,
            // 형광펜의 처음과 끝은 글이 아니다.
            (name, _) if inside => some |= !name.starts_with("markpen"),
            ("run", _) => {}
            ("ctrl", TagKind::Open) => return some && tags.get(i + 1).is_some_and(|t| local(t.name(rest)) == "fieldEnd"),
            _ => return false,
        }
    }
    false
}

struct HwpxTrees<'a> {
    /// O, B, R, X 차례.
    bufs: [&'a str; 4],
}

impl HwpxTrees<'_> {
    fn buf(&self, w: Who) -> &str {
        self.bufs[w as usize]
    }

    /// 하위 나무의 글. `own`이면 자기 조각들만 이은 것(자식 자리마다 빈 요소를 둔다).
    fn text(&self, n: &Node, w: Who, own: bool) -> Option<String> {
        if !own {
            return self.buf(w).get(n.span()).map(str::to_string);
        }
        n.own().map(|r| self.buf(w).get(r.clone())).collect::<Option<Vec<_>>>().map(|v| v.join("<_kid/>"))
    }
}

/// `ctrl` 요소 글 하나 → (그 안의 개체 요소를 모두 `<obj/>`로 바꾸고 `p`로 감싼 글, 개체 요소 글들). 표와 `ctrl` 말고 문단 안에
/// 놓이는 요소가 개체다. 태그만 훑어 가장 바깥 것을 도려낸다.
fn cut_objects(s: &str) -> Option<(String, Vec<&str>)> {
    const OBJECTS: [&str; 15] = [
        "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole", "chart",
        "textart", "video", "secPr",
    ];
    let (mut text, mut out) = (String::from("<p>"), Vec::new());
    // 열려 있는 개체의 (시작, 그 안에 더 열린 태그 수)와 그 앞까지 옮긴 자리.
    let (mut open, mut done): (Option<(usize, usize)>, usize) = (None, 0);
    for t in scan_tags(s).ok()?.iter() {
        let end = match (&mut open, t.kind) {
            (None, TagKind::Close) => None,
            (None, kind) if OBJECTS.contains(&local(t.name(s))) => {
                text.push_str(s.get(done..t.start)?);
                (open, done) = (Some((t.start, 0)), t.start);
                (kind == TagKind::Empty).then_some(t.end)
            }
            (Some((_, 0)), TagKind::Close) => Some(t.end),
            (Some((_, n)), TagKind::Close) => {
                *n -= 1;
                None
            }
            (Some((_, n)), TagKind::Open) => {
                *n += 1;
                None
            }
            _ => None,
        };
        if let Some(end) = end {
            out.push(s.get(open.take()?.0..end)?);
            text.push_str("<obj/>");
            done = end;
        }
    }
    text.push_str(s.get(done..)?);
    text.push_str("</p>");
    open.is_none().then_some((text, out))
}

/// 미주 하나만 든 `ctrl` 글을 가른 것.
struct NoteCut<'a> {
    /// 첫 문단 앞, 마지막 문단 뒤.
    frame: (&'a str, &'a str),
    /// 문단마다: 안의 컨트롤을 `<obj/>`로 바꾼 글, 컨트롤 글들.
    paras: Vec<(String, Vec<&'a str>)>,
}

/// `ctrl > endNote > subList > p…` 하나뿐인 꼴만 가른다. 문단 사이에는 빈칸만 있어야 한다.
fn cut_note(s: &str) -> Option<NoteCut<'_>> {
    const FRAME: [&str; 3] = ["ctrl", "endNote", "subList"];
    const CONTROLS: [&str; 17] = [
        "tbl", "pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole",
        "chart", "textart", "video", "ctrl", "secPr",
    ];
    let mut path: Vec<&str> = Vec::new();
    // 연 틀의 수, 지금 문단의 (글, 컨트롤들), 지금 컨트롤의 (시작, 그 깊이), 여기까지 옮긴 자리, 첫 문단의 시작.
    let mut opened = 0;
    let mut para: Option<(String, Vec<&str>)> = None;
    // 지금 지나는 컨트롤의 (시작 자리, 깊이).
    let mut control: Option<(usize, usize)> = None;
    let (mut done, mut first, mut paras) = (0usize, None, Vec::new());
    for t in scan_tags(s).ok()? {
        let name = local(t.name(s));
        if t.kind != TagKind::Close {
            let depth = path.len();
            match (&mut para, &control) {
                (None, _) if depth == 3 && name == "p" => {
                    if first.get_or_insert(t.start) != &t.start && !s.get(done..t.start)?.trim().is_empty() {
                        return None;
                    }
                    (para, done) = (Some(Default::default()), t.start);
                }
                // 문단 밖: 틀 셋이 저마다 한 번.
                (None, _) => {
                    if t.kind == TagKind::Empty || opened != depth || FRAME.get(depth) != Some(&name) {
                        return None;
                    }
                    opened += 1;
                }
                (Some((text, _)), None) if CONTROLS.contains(&name) => {
                    text.push_str(s.get(done..t.start)?);
                    (control, done) = (Some((t.start, depth)), t.start);
                }
                _ => {}
            }
            path.push(name);
        }
        if t.kind != TagKind::Open {
            path.pop()?;
            if let (Some((text, found)), Some((at, _))) = (&mut para, control.take_if(|c| c.1 == path.len())) {
                found.push(s.get(at..t.end)?);
                text.push_str("<obj/>");
                done = t.end;
            }
            if path.len() == 3 {
                if let Some((mut text, found)) = para.take() {
                    text.push_str(s.get(done..t.end)?);
                    paras.push((text, found));
                    done = t.end;
                }
            }
        }
    }
    let frame = (s.get(..first?)?, s.get(done..)?);
    (path.is_empty() && opened == 3).then_some(NoteCut { frame, paras })
}

/// 글에서 줄 배치 요소를 뺀 것.
fn without_segs(s: &str) -> Option<String> {
    let (mut out, mut done, mut inside) = (String::new(), 0, false);
    for t in scan_tags(s).ok()?.iter().filter(|t| local(t.name(s)) == "linesegarray") {
        if !inside {
            out.push_str(s.get(done..t.start)?);
        }
        inside = t.kind == TagKind::Open;
        done = t.end;
    }
    out.push_str(s.get(done..)?);
    (!inside).then_some(out)
}

/// 글이 쓰는 모양 번호: (요소, 속성, 값).
fn shape_refs(s: &str) -> Option<HashSet<(String, String, String)>> {
    let mut out = HashSet::new();
    for t in scan_tags(s).ok()?.iter().filter(|t| t.kind != TagKind::Close) {
        for (n, v) in attr_spans(s, t) {
            let n = s.get(n)?;
            if n.ends_with("IDRef") {
                out.insert((local(t.name(s)).to_string(), n.to_string(), s.get(v)?.to_string()));
            }
        }
    }
    Some(out)
}

impl Trees for HwpxTrees<'_> {
    fn note_ok(&self, n: Four<'_>) -> bool {
        let cut = |c: &Node, w: Who| self.buf(w).get(c.span()).and_then(cut_note);
        let (Some(o), Some(b), Some(r), Some(x)) = (cut(n.o, Who::O), cut(n.b, Who::B), cut(n.r, Who::R), cut(n.x, Who::X)) else {
            return false;
        };
        let segs_eq = |p: &str, q: &str| matches!((hwpx_segs_in(p), hwpx_segs_in(q)), (Some(p), Some(q)) if p == q);
        // 번호와 모양.
        let whole = |c: &NoteCut<'_>| format!("{}{}", c.frame.0, c.frame.1);
        if x.frame != o.frame || !hwpx_eq(&whole(&b), &whole(&r), true) || !hwpx_eq(&whole(&o), &whole(&b), false) {
            return false;
        }
        // 컨트롤.
        let all = |c: &NoteCut<'_>| c.paras.iter().flat_map(|p| p.1.iter()).map(|s| s.to_string()).collect::<Vec<_>>();
        let (co, cb, cr, cx) = (all(&o), all(&b), all(&r), all(&x));
        if cx != co || cb.len() != co.len() || cr.len() != cb.len() || !cb.iter().zip(&cr).all(|(b, r)| hwpx_eq(b, r, true) && segs_eq(b, r)) {
            return false;
        }
        // 문단.
        let (o, b, r, x) = (&o.paras, &b.paras, &r.paras, &x.paras);
        if o.len() != b.len() || r.len() != x.len() || !o.iter().zip(b).all(|(o, b)| hwpx_eq(&o.0, &b.0, false)) {
            return false;
        }
        let refs = |v: &[(String, Vec<&str>)]| v.iter().map(|p| shape_refs(&p.0)).collect::<Option<Vec<_>>>().map(|v| v.into_iter().flatten().collect::<HashSet<_>>());
        if !matches!((refs(x), refs(o)), (Some(x), Some(o)) if x.is_subset(&o)) {
            return false;
        }
        let (n0, n1) = (b.len(), r.len());
        let same = |i: usize, j: usize| hwpx_eq(&b[i].0, &r[j].0, true);
        let front = (0..n0.min(n1)).take_while(|&k| same(k, k)).count();
        let back = (1..=n0.min(n1) - front).take_while(|&k| same(n0 - k, n1 - k)).count();
        (0..n1).all(|j| {
            let i = if j < front { Some(j) } else if j >= n1 - back { Some(n0 - (n1 - j)) } else { (n0 == n1 && same(j, j)).then_some(j) };
            let (xt, rt) = (&x[j].0, &r[j].0);
            let taken = hwpx_eq(xt, rt, true) && segs_eq(xt, rt);
            let Some(i) = i else { return taken };
            let (ot, bt) = (&o[i].0, &b[i].0);
            if segs_eq(bt, rt) {
                return xt == ot;
            }
            // 줄이 밀렸다. 이식할 자리가 원본에 없으면 문단을 통째로 받는다. 줄을 옮기지 않는 저장(`KeepOriginal`)은 O 그대로다.
            let count = |s: &str| hwpx_segs_in(s).map(|v| v.len());
            let text = matches!((without_segs(xt), without_segs(ot)), (Some(p), Some(q)) if p == q);
            xt == ot || (text && segs_eq(xt, rt)) || (count(ot) != count(rt) && taken)
        })
    }

    fn untouched(&self, b: &Node, r: &Node, own: bool) -> bool {
        let (Some(b), Some(r)) = (self.text(b, Who::B, own), self.text(r, Who::R, own)) else { return false };
        hwpx_eq(&b, &r, true) && matches!((hwpx_segs_in(&b), hwpx_segs_in(&r)), (Some(p), Some(q)) if p == q)
    }

    fn exact(&self, x: &Node, o: &Node, own: bool) -> bool {
        matches!((self.text(x, Who::X, own), self.text(o, Who::O, own)), (Some(p), Some(q)) if p == q)
    }

    fn own_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who, fields: bool) -> bool {
        let r1 = wa == Who::R || wb == Who::R;
        let own = |n: &Node, w: Who| -> Option<Vec<Tok>> {
            let mut t = own_toks(n, self.buf(w))?;
            if fields && n.label == "tbl" {
                blank_attrs(&mut t, Some(&["sz", "cellSz"]), &["height"]);
            }
            if r1 {
                blank_attrs(&mut t, None, ITEM_REFS);
            }
            Some(t)
        };
        matches!((own(a, wa), own(b, wb)), (Some(p), Some(q)) if toks_eq(&p, &q))
    }

    fn span_eq(&self, a: &Node, wa: Who, b: &Node, wb: Who) -> bool {
        match (self.buf(wa).get(a.span()), self.buf(wb).get(b.span())) {
            (Some(p), Some(q)) => hwpx_eq(p, q, wa == Who::R || wb == Who::R),
            _ => false,
        }
    }

    fn plain(&self, n: &Node, w: Who) -> bool {
        let Some(t) = self.buf(w).get(n.span()).and_then(|s| norm_tokens(s).ok()) else { return false };
        match t.first() {
            Some(Tok::Open(n, _)) if n == "secPr" => return true,
            Some(Tok::Open(n, _)) if n == "ctrl" => {}
            _ => return false,
        }
        // `ctrl` 바로 아래 요소가 모두 정해 둔 것이어야 한다.
        let (mut depth, mut kids) = (0i32, 0u32);
        for x in &t {
            match x {
                Tok::Open(n, _) => {
                    if depth == 1 {
                        if !PLAIN_ELEMS.contains(&n.as_str()) {
                            return false;
                        }
                        kids += 1;
                    }
                    depth += 1;
                }
                Tok::Close(_) => depth -= 1,
                Tok::Text(_) => {}
            }
        }
        kids > 0
    }

    fn objects_ok(&self, n: Four<'_>, at: UnitAt<'_>, wide: bool) -> bool {
        let four = [(n.o, Who::O), (n.b, Who::B), (n.r, Who::R), (n.x, Who::X)];
        let head = |t: &Tok| matches!(t, Tok::Open(n, _) if n == "header" || n == "footer");
        let heads = four.iter().all(|(c, w)| {
            self.plain(c, *w) && self.text(c, *w, false).and_then(|s| norm_tokens(&s).ok()).is_some_and(|t| t.iter().any(head))
        });
        let Some([o, b, r, x]) = heads.then(|| four.map(|(c, w)| self.buf(w).get(c.span()).and_then(cut_objects))) else { return false };
        let (Some((ot, oo)), Some((bt, bo)), Some((rt, ro)), Some((xt, xo))) = (o, b, r, x) else { return false };
        // 개체: 병합본은 원본 바이트 그대로이고, 고치는 동안 바뀌지 않았다.
        let still = |b: &str, r: &str| hwpx_eq(b, r, true) && matches!((hwpx_segs_in(b), hwpx_segs_in(r)), (Some(p), Some(q)) if p == q);
        if xo != oo || bo.len() != oo.len() || ro.len() != bo.len() || !bo.iter().zip(&ro).all(|(b, r)| still(b, r)) {
            return false;
        }
        // 나머지: 통째로 받는 컨트롤의 규칙 그대로.
        let trees = [&ot, &bt, &rt, &xt].map(|s| hwpx_tree(s).and_then(|n| n.children().next().cloned()));
        let [Some(o), Some(b), Some(r), Some(x)] = trees else { return false };
        let t = HwpxTrees { bufs: [&ot, &bt, &rt, &xt] };
        let w = Walk { t: &t, at, ext: false, wide };
        let n = Four { o: &o, b: &b, r: &r, x: &x };
        w.plain(n) && w.kept(n)
    }

    fn frame_kept(&self, n: Four<'_>) -> bool {
        // 자기 조각의 글 그대로. 목록이면 여는 태그와 닫는 태그(문단 사이 조각의 수는 문단 수를 따른다).
        let own = |a: &Node, w: Who| -> Option<Vec<&str>> {
            let v: Vec<&str> = a.own().map(|r| self.buf(w).get(r.clone())).collect::<Option<_>>()?;
            Some(if a.kind == Kind::List { v.first().into_iter().chain(v.last()).copied().collect() } else { v })
        };
        matches!((own(n.x, Who::X), own(n.o, Who::O)), (Some(p), Some(q)) if p == q)
            && self.own_eq(n.x, Who::X, n.o, Who::O, false)
            && self.own_eq(n.r, Who::R, n.b, Who::B, false)
    }

    fn page_ok(&self, n: Four<'_>) -> bool {
        let get = |a: &Node, w: Who| self.buf(w).get(a.span());
        let (Some(o), Some(b), Some(r), Some(x)) = (get(n.o, Who::O), get(n.b, Who::B), get(n.r, Who::R), get(n.x, Who::X))
        else {
            return false;
        };
        let same = |p: &str, q: &str| matches!((hwpx_page(p), hwpx_page(q)), (Some(a), Some(b)) if a == b);
        same(o, b) && same(x, r) && hwpx_eq_but_page(o, x, false) && hwpx_eq_but_page(b, r, true)
    }

    fn emptied_ok(&self, p: Four<'_>, n: Four<'_>) -> bool {
        let get = |a: &Node, w: Who| self.buf(w).get(a.span());
        let (Some(o), Some(b), Some(r), Some(x)) = (get(n.o, Who::O), get(n.b, Who::B), get(n.r, Who::R), get(n.x, Who::X))
        else {
            return false;
        };
        let (Some((o, command)), Some((b, _))) = (hwpx_emptied(o), hwpx_emptied(b)) else { return false };
        let text = self.buf(Who::X).get(n.x.span().end..p.x.span().end).and_then(hwpx_until_end);
        x == o && hwpx_eq(&b, r, true) && text.is_some_and(|t| says_guide(&command, &t))
    }

    fn filled_ok(&self, p: Four<'_>, n: Four<'_>) -> bool {
        let get = |a: &Node, w: Who| self.buf(w).get(a.span());
        let (Some(o), Some(b), Some(r), Some(x)) = (get(n.o, Who::O), get(n.b, Who::B), get(n.r, Who::R), get(n.x, Who::X))
        else {
            return false;
        };
        let rest = self.buf(Who::X).get(n.x.span().end..p.x.span().end);
        // R1에는 표지가 서 있어야 한다: 아무것도 바뀌지 않은 것은 여기로 오지 않는다.
        let stands = hwpx_marked(r).is_none() && hwpx_marked(b).is_some_and(|b| hwpx_eq(&b, r, true));
        stands && hwpx_marked(o).is_some_and(|o| x == o) && rest.is_some_and(hwpx_slot_filled)
    }
}

fn open_zip(b: &[u8]) -> Result<ZipArchive<Cursor<&[u8]>>, VerifyFailure> {
    ZipArchive::new(Cursor::new(b)).map_err(|_| BROKEN)
}

/// 새 개체에 선언해도 되는 이름공간: (선언, 주소). 다시 연 rhwp도 이 접두어로 읽는다.
const CORE: (&str, &str) = ("xmlns:hc", "http://www.hancom.co.kr/hwpml/2011/core");
/// 그 이름공간을 쓰는 개체 요소.
const DRAWN: [&str; 13] =
    ["pic", "rect", "line", "ellipse", "arc", "polygon", "curve", "connectLine", "container", "equation", "ole", "textart", "video"];

/// 단위 `x`의 이름공간 선언과, 어디에도 선언되지 않은 접두어들. `root`는 구역 뿌리의 선언이다.
struct Names<'a> {
    /// (든 요소, 요소, 선언, 주소, 그 선언을 뺀 여는 태그).
    declared: Vec<(&'a str, &'a str, &'a str, &'a str, String)>,
    loose: HashSet<&'a str>,
}

fn names<'a>(x: &'a str, root: &BTreeMap<String, String>) -> Option<Names<'a>> {
    let mut out = Names { declared: Vec::new(), loose: HashSet::new() };
    // 열린 요소마다 (이름, 거기 선언된 접두어들).
    let mut open: Vec<(&str, Vec<&str>)> = Vec::new();
    for t in &scan_tags(x).ok()? {
        let name = t.name(x);
        let attrs: Vec<(&str, &str, Range<usize>)> = attr_spans(x, t).into_iter().map(|(n, v)| Some((x.get(n.clone())?, x.get(v.clone())?, n.start..v.end + 1))).collect::<Option<_>>()?;
        if t.kind != TagKind::Close {
            let mut here = Vec::new();
            for (n, v, at) in attrs.iter().filter(|(n, ..)| *n == "xmlns" || n.starts_with("xmlns:")) {
                let bare = format!("{}{}", x.get(t.start..at.start)?.trim_end(), x.get(at.end..t.end)?);
                out.declared.push((open.last().map_or("", |(n, _)| local(n)), local(name), *n, *v, bare));
                here.push(n.strip_prefix("xmlns:").unwrap_or_default());
            }
            open.push((name, here));
        }
        let used = std::iter::once(name).chain(attrs.iter().map(|(n, ..)| *n)).filter_map(|n| n.split_once(':')).map(|(p, _)| p);
        let known = |p: &str| matches!(p, "xml" | "xmlns") || root.contains_key(p) || open.iter().any(|(_, d)| d.contains(&p));
        out.loose.extend(used.filter(|p| !known(p)));
        if t.kind != TagKind::Open {
            open.pop();
        }
    }
    Some(out)
}

/// 병합본 단위 `x`의 이름공간이 원본 단위 `o`(새 단위면 `None`)에서 새 개체의 `hc` 선언만큼만 달라졌는가.
fn names_ok(o: Option<&str>, x: &str, root: &BTreeMap<String, String>) -> bool {
    if o == Some(x) {
        return true;
    }
    let (Some(x), Some(o_names)) = (names(x, root), names(o.unwrap_or_default(), root)) else { return false };
    let free = !root.contains_key("hc") && root.values().all(|uri| uri != CORE.1);
    let received = |name: &str, key: &str, uri: &str| o_names.declared.iter().any(|(_, n, k, u, _)| (*n, *k, *u) == (name, key, uri));
    let fresh = |parent: &str, name: &str, key: &str, uri: &str, bare: &str| {
        free && (key, uri) == CORE && parent == "run" && DRAWN.contains(&name) && !o.is_some_and(|o| o.contains(bare))
    };
    x.declared.iter().all(|(parent, name, key, uri, bare)| received(name, key, uri) || fresh(parent, name, key, uri, bare))
        && x.loose.is_subset(&o_names.loose)
}

fn hwpx_sections(
    base: &PreserveBase,
    merged: &[u8],
    r1: &[u8],
    journal: &EditJournal,
) -> Result<(), VerifyFailure> {
    let o_paths = section_paths(&base.orig).map_err(|_| BROKEN)?;
    let r_paths = section_paths(r1).map_err(|_| BROKEN)?;
    let (mut oz, mut xz, mut rz) = (open_zip(&base.orig)?, open_zip(merged)?, open_zip(r1)?);
    let o_head = read_text(&mut oz, hwpx::HEADER_XML).map_err(|_| BROKEN)?;
    let x_head = read_text(&mut xz, hwpx::HEADER_XML).map_err(|_| BROKEN)?;
    if o_head != x_head {
        let r0 = std::str::from_utf8(&base.docinfo_r0).map_err(|_| BROKEN)?;
        let r_head = read_text(&mut rz, hwpx::HEADER_XML).map_err(|_| BROKEN)?;
        let all = |z: &mut ZipArchive<Cursor<&[u8]>>| {
            o_paths.iter().take(base.sections.len()).map(|p| read_text(z, p).map_err(|_| BROKEN)).collect::<Result<Vec<_>, _>>()
        };
        if !header_ok(&o_head, r0, &r_head, &x_head) || !refs_ok((&o_head, &all(&mut oz)?), (&x_head, &all(&mut xz)?)) {
            return Err(VerifyFailure::Header);
        }
    }
    for kind in renoted_kinds(base, journal) {
        let mut all = Vec::with_capacity(base.sections.len());
        for p in o_paths.iter().take(base.sections.len()) {
            let x = read_text(&mut xz, p).map_err(|_| BROKEN)?;
            all.push(hwpx_numbers(kind, &x).ok_or(BROKEN)?.0);
        }
        // 문서의 시작 번호: 머리의 `beginNum@footnote`나 `@endnote`(없으면 1).
        let attr = if kind == NoteKind::End { "endnote" } else { "footnote" };
        let tags = scan_tags(&x_head).map_err(|_| BROKEN)?;
        let begin = tags.iter().find(|t| t.kind != TagKind::Close && local(t.name(&x_head)) == "beginNum");
        let value = begin.and_then(|t| attr_spans(&x_head, t).into_iter().find(|(n, _)| x_head.get(n.clone()) == Some(attr)));
        let first = value.map_or(Some(1), |(_, v)| x_head.get(v)?.parse().ok());
        check_numbers(kind, &all, first.ok_or(BROKEN)?, journal)?;
    }
    let edited: Vec<&str> = std::iter::once(hwpx::HEADER_XML).chain(o_paths.iter().take(base.sections.len()).map(String::as_str)).collect();
    check_pack(&base.orig, merged, &edited)?;
    let (mut of, mut xf, mut rf) = (Fields::default(), Fields::default(), Fields::default());
    // 머리가 센 것보다 많은 구역은 병합이 손대지 않는다. 그 필드도 센다.
    for (k, p) in o_paths.iter().enumerate().skip(base.sections.len()) {
        of.read(k, &read_text(&mut oz, p).map_err(|_| BROKEN)?)?;
        xf.read(k, &read_text(&mut xz, p).map_err(|_| BROKEN)?)?;
    }
    for k in 0..base.sections.len() {
        let section = u32::try_from(k).map_err(|_| BROKEN)?;
        let st = VerifyFailure::Structure { section, unit: 0 };
        let (Some(op), Some(rp)) = (o_paths.get(k), r_paths.get(k)) else { return Err(st) };
        let ox = read_text(&mut oz, op).map_err(|_| st)?;
        let xx = read_text(&mut xz, op).map_err(|_| st)?;
        let rx = read_text(&mut rz, rp).map_err(|_| st)?;
        of.read(k, &ox)?;
        xf.read(k, &xx)?;
        rf.read(k, &rx)?;
        if ox == xx {
            continue;
        }
        let pfx = |x: &str| root_namespaces(x).and_then(|n| para_prefix(&n)).map_err(|_| st);
        let (o_pfx, r_pfx) = (pfx(&ox)?, pfx(&rx)?);
        let uo = top_units(&ox, &o_pfx).map_err(|_| st)?;
        let ux = top_units(&xx, &o_pfx).map_err(|_| st)?;
        let ur = top_units(&rx, &r_pfx).map_err(|_| st)?;
        // 구역 머리(뿌리 시작 태그 등)와 꼬리 원문은 O 그대로여야 한다.
        let head = |x: &'_ str, u: &[Range<usize>]| x.get(..u.first().map_or(x.len(), |r| r.start)).map(str::to_string);
        let tail = |x: &'_ str, u: &[Range<usize>]| x.get(u.last().map_or(x.len(), |r| r.end)..).map(str::to_string);
        if head(&xx, &ux) != head(&ox, &uo) {
            return Err(VerifyFailure::Outside { section, unit: 0 });
        }
        if tail(&xx, &ux) != tail(&ox, &uo) {
            let last = u32::try_from(ux.len().saturating_sub(1)).unwrap_or(u32::MAX);
            return Err(VerifyFailure::Outside { section, unit: last });
        }
        let (Some(o), Some(x), Some(r)) = (cut_str(&ox, &uo), cut_str(&xx, &ux), cut_str(&rx, &ur)) else {
            return Err(st);
        };
        let root = root_namespaces(&ox).map_err(|_| st)?;
        let map = journal.section(section);
        for (i, x) in x.iter().enumerate() {
            let from = map.map_or(Some(i), |m| m.get(i).copied().flatten().map(|oi| oi as usize));
            if !names_ok(from.and_then(|oi| o.get(oi).copied()), x, &root) {
                return Err(VerifyFailure::Outside { section, unit: u32::try_from(i).unwrap_or(u32::MAX) });
            }
        }
        let sec = Sec { was: base.notes.get(k), nop: o.len(), nrp: r.len(), o, x, r };
        let locks = base.locks.get(k).map(Vec::as_slice).unwrap_or(&[]);
        let hashes = base.sections.get(k).map(Vec::as_slice).unwrap_or(&[]);
        check_section(&HwpxUnits { r_pfx: &r_pfx }, section, &sec, (hashes, locks), journal)?;
    }
    check_fields(&of, &xf, &rf)?;
    check_order(&of, &xf)
}

#[cfg(test)]
mod tests {
    use super::super::slot_bit;
    use super::*;

    /// 원본에 없던 이름공간 선언은 새 개체의 `hc` 하나만 받는다.
    #[test]
    fn only_a_new_object_may_declare_the_core_names() {
        let hc = r#" xmlns:hc="http://www.hancom.co.kr/hwpml/2011/core""#;
        let para = |inside: &str| format!(r#"<hp:p id="1"><hp:run charPrIDRef="0">{inside}</hp:run></hp:p>"#);
        let pic = |id: u32, names: &str| format!(r#"<hp:pic{names} id="{id}"><hc:img binaryItemIDRef="a"/></hp:pic>"#);
        let root: BTreeMap<String, String> = [("hp".to_string(), "p".to_string())].into();
        let ok = |o: &str, x: &str| names_ok(Some(o), x, &root);
        let text = para("<hp:t>가</hp:t>");
        assert!(ok(&text, &para(&pic(1, hc))) && names_ok(None, &para(&pic(1, hc)), &root));
        for (what, x) in [
            ("선언 없음", para(&pic(1, ""))),
            ("다른 주소", para(&pic(1, r#" xmlns:hc="http://www.hancom.co.kr/hwpml/2016/core""#))),
            ("다른 접두어", para(&pic(1, r#" xmlns:q="http://www.hancom.co.kr/hwpml/2011/core""#).replace("hc:img", "q:img"))),
            ("접두어 없는 선언", para(&pic(1, r#" xmlns="http://www.hancom.co.kr/hwpml/2011/core""#).replace("hc:img", "img"))),
            ("선언 둘", para(&pic(1, &format!(r#"{hc} xmlns:q="u""#)))),
            ("문단", para(&pic(1, "")).replacen("<hp:p", &format!("<hp:p{hc}"), 1)),
            ("글", para(&format!("<hp:t{hc}>가</hp:t>"))),
            ("안쪽 요소", para(&pic(1, "")).replace("<hc:img", &format!("<hc:img{hc}"))),
        ] {
            assert!(!ok(&text, &x), "{what}");
            assert!(!names_ok(None, &x, &root), "새 문단: {what}");
        }
        // 받은 개체에는 붙이지 못한다. 받은 선언은 그대로 둔다.
        let received = para(r#"<hp:rect id="7"></hp:rect>"#);
        assert!(!ok(&received, &para(&format!(r#"<hp:rect{hc} id="7"></hp:rect>"#))));
        assert!(ok(&para(&pic(1, hc)), &para(&format!("{}<hp:t>나</hp:t>", pic(1, hc)))));
        assert!(!ok(&para(&pic(1, hc)), &para(&pic(1, ""))), "받은 선언을 잃음");
        // 뿌리에 선언이 있으면 새로 적지 않는다. 원본부터 선언이 없던 접두어는 묻지 않는다.
        for root in [[("hp", "p"), ("hc", "http://www.hancom.co.kr/hwpml/2011/core")], [("hp", "p"), ("ns1", CORE.1)], [("hp", "p"), ("hc", "u")]] {
            let root = root.map(|(p, u)| (p.to_string(), u.to_string())).into();
            assert!(!names_ok(Some(&text), &para(&pic(1, hc)), &root));
        }
        assert!(ok(&para(&pic(1, "")), &para(&format!("{}<hp:t>나</hp:t>", pic(1, "")))));
    }

    /// 누름틀 하나: (컨트롤 id, 속성, 이름, 명령). 이름은 hwp에서 CTRL_DATA 자식 레코드다.
    #[derive(Clone, Copy)]
    struct Slot(&'static str, u32, &'static str, &'static str);

    const FLAG: u32 = 1 << 15;
    const FULL: Slot = Slot("%clk", 1 | FLAG, "성명", "이름;");
    const EMPTY: Slot = Slot("%clk", 1, "성명", "이름;");

    fn rec(tag: u16, level: u32, body: &[u8]) -> Vec<u8> {
        let head = u32::from(tag) | level << 10 | (body.len() as u32) << 20;
        [&head.to_le_bytes()[..], body].concat()
    }

    fn utf16(s: &str) -> Vec<u8> {
        s.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    /// 앞글, 다른 누름틀 하나(표지 1, 글 "남"), 살피는 누름틀 `slot`(글 `text`)이 든 문단.
    fn hwp(slot: Slot, text: &str) -> Vec<u8> {
        let id = |s: &str| s.bytes().rev().collect::<Vec<u8>>();
        let mark = |code: u16, id: &[u8]| [&code.to_le_bytes()[..], id, &[0; 8], &code.to_le_bytes()].concat();
        let body = |Slot(name, flags, _, command): Slot| {
            let len = command.encode_utf16().count() as u16;
            [&id(name)[..], &flags.to_le_bytes(), &[9], &len.to_le_bytes(), &utf16(command), &7u32.to_le_bytes(), &[0; 4]].concat()
        };
        let ends = mark(4, b"klc%");
        // 탭은 여덟 칸이고 너비는 어떤 값이든 된다(짝 없는 대리 문자와 같은 값도).
        let tab: Vec<u8> = [9u16, 0xD800, 0, 0, 0, 0, 0, 9].iter().flat_map(|u| u.to_le_bytes()).collect();
        let text = text.split('\t').map(utf16).collect::<Vec<_>>().join(&tab[..]);
        let line = [utf16("앞"), mark(3, b"klc%"), utf16("남"), ends.clone(), mark(3, &id(slot.0)), text, ends, utf16("뒤\r")].concat();
        [
            rec(TAG_PARA_HEADER, 0, &[0; 24]),
            rec(TAG_PARA_TEXT, 1, &line),
            rec(TAG_CTRL_HEADER, 1, &body(FULL)),
            rec(TAG_CTRL_HEADER, 1, &body(slot)),
            rec(87, 2, &utf16(slot.2)),
        ]
        .concat()
    }

    fn hwpx(slot: Slot, text: &str) -> String {
        let one = |Slot(id, flags, name, command): Slot, n: u32, text: &str| {
            let kind = if id == "%clk" { "CLICK_HERE" } else { "DATE" };
            let (editable, dirty) = (flags & 1, flags >> 15 & 1);
            let text = text.replace('\t', r#"<hp:tab width="0" leader="0" type="1"/>"#);
            format!(
                r#"<hp:ctrl><hp:fieldBegin id="{n}" type="{kind}" name="{name}" editable="{editable}" dirty="{dirty}"><hp:parameters cnt="1" name=""><hp:stringParam name="Command">{command}</hp:stringParam></hp:parameters></hp:fieldBegin></hp:ctrl><hp:t>{text}</hp:t><hp:ctrl><hp:fieldEnd beginIDRef="{n}"/></hp:ctrl>"#
            )
        };
        format!(r#"<hp:p id="0"><hp:run charPrIDRef="0"><hp:t>앞</hp:t>{}{}<hp:t>뒤</hp:t></hp:run></hp:p>"#, one(FULL, 6, "남"), one(slot, 7, text))
    }

    /// O, R0', R1, 병합본의 (틀, 글)마다 (병합이 고른 것 = 병합본인가, 독립 검사가 받는가). `t`는 살피는 틀의 자리.
    fn judged(four: [(Slot, &str); 4], hwpx_form: bool) -> (bool, bool) {
        // hwpx는 필드의 끝도 컨트롤 마디다.
        let t = if hwpx_form { 2 } else { 1 };
        if hwpx_form {
            judged_hwpx(four.map(|(s, text)| hwpx(s, text)), t)
        } else {
            let u = four.map(|(s, text)| hwp(s, text));
            let n = u.each_ref().map(|x| hwp_tree(x).expect("나무"));
            let kid = |i: usize| n[i].children().nth(t).expect("틀");
            let s = |i: usize| &u[i][kid(i).span()];
            let took = slot_bit::hwp(s(0), s(1), s(2), &u[2], &n[2], t);
            let trees = HwpTrees { bufs: [&u[0], &u[1], &u[2], &u[3]] };
            let p = Four { o: &n[0], b: &n[1], r: &n[2], x: &n[3] };
            let kid = p.kids().nth(t).expect("틀");
            (took.as_deref() == Some(s(3)), trees.emptied_ok(p, kid) || trees.filled_ok(p, kid))
        }
    }

    fn judged_hwpx(u: [String; 4], t: usize) -> (bool, bool) {
        let n = u.each_ref().map(|x| hwpx_tree(x).expect("나무"));
        let kid = |i: usize| n[i].children().nth(t).expect("틀");
        let s = |i: usize| &u[i][kid(i).span()];
        let took = slot_bit::hwpx(s(0), s(1), s(2), &u[2], &n[2], t);
        let trees = HwpxTrees { bufs: [&u[0], &u[1], &u[2], &u[3]] };
        let p = Four { o: &n[0], b: &n[1], r: &n[2], x: &n[3] };
        let kid = p.kids().nth(t).expect("틀");
        (took.as_deref() == Some(s(3)), trees.emptied_ok(p, kid) || trees.filled_ok(p, kid))
    }

    /// 병합도 독립 검사도, 필드 컨트롤에서 값이 없어진 누름틀의 비트 15가 1에서 0이 된 것만 받는다.
    #[test]
    fn only_the_bit_of_an_emptied_slot_is_taken() {
        let value = (FULL, "홍길동");
        let guide = (EMPTY, "이름");
        for form in [false, true] {
            assert_eq!(judged([value, value, guide, guide], form), (true, true), "hwpx {form}: 비운 틀");
            // R0'와 원본이 다른 곳(여기서는 이름)은 원본대로 남는다.
            let own = |s: Slot| Slot(s.0, s.1, "원본", s.3);
            assert_eq!(judged([(own(FULL), "홍길동"), value, guide, (own(EMPTY), "이름")], form), (true, true), "hwpx {form}: 원본의 이름");
            assert_eq!(judged([(own(FULL), "홍길동"), value, guide, guide], form), (false, false), "hwpx {form}: 원본의 이름을 잃음");

            let same = |s: Slot, text: &'static str| [value, value, (s, text), (s, text)];
            let date = |s: Slot| Slot("%dte", s.1, s.2, s.3);
            let bad = [
                ("글이 남은 틀", same(EMPTY, "홍길동")),
                ("글이 조금 남은 틀", same(EMPTY, "이름홍")),
                ("안내문도 없는 틀", same(EMPTY, "")),
                ("다른 비트도 바뀜", same(Slot("%clk", 0, "성명", "이름;"), "이름")),
                ("다른 비트만 바뀜", same(Slot("%clk", FLAG, "성명", "이름;"), "이름")),
                ("이름이 바뀜", same(Slot("%clk", 1, "직책", "이름;"), "이름")),
                ("안내문이 바뀜", same(Slot("%clk", 1, "성명", "직책;"), "직책")),
                ("다른 필드", [(date(FULL), "홍길동"), (date(FULL), "홍길동"), (date(EMPTY), "이름"), (date(EMPTY), "이름")]),
            ];
            for (what, four) in bad {
                assert_eq!(judged(four, form), (false, false), "hwpx {form}: {what}");
            }
            // R1은 맞는데 병합본만 틀린 것도 독립 검사가 거절한다.
            for (what, x) in [("글이 남음", (EMPTY, "홍길동")), ("다른 비트", (Slot("%clk", 0, "성명", "이름;"), "이름"))] {
                assert!(!judged([value, value, guide, x], form).1, "hwpx {form}: 병합본만 {what}");
            }
        }
    }

    /// 받은 필드가 이번에 지워졌어도, 그 번호(끝 표지만 쓰는 번호도)를 물려받은 메모는 새 메모가 아니다.
    #[test]
    fn a_new_memo_never_takes_a_received_number() {
        let list = |paras: &str| {
            let x = format!(r#"<hs:sec xmlns:hs="s" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">{paras}</hs:sec>"#);
            let mut f = Fields::default();
            f.read(0, &x).expect("읽기");
            f
        };
        let memo = r#"<hp:p><hp:run><hp:ctrl><hp:fieldBegin id="7" type="MEMO"><hp:parameters cnt="2"><hp:stringParam name="Command">MEMO/65535/1/1/2//\;;</hp:stringParam><hp:integerParam name="Number">1</hp:integerParam></hp:parameters><hp:subList><hp:p><hp:run><hp:t>글</hp:t></hp:run></hp:p></hp:subList></hp:fieldBegin></hp:ctrl><hp:t>가</hp:t><hp:ctrl><hp:fieldEnd beginIDRef="7"/></hp:ctrl></hp:run></hp:p>"#;
        let (now, r1) = (list(memo), list(memo));
        let at = Err(VerifyFailure::Outside { section: 0, unit: 0 });
        for (was, want) in [
            ("<hp:p/>", Ok(())),
            (r#"<hp:p><hp:ctrl><hp:fieldBegin id="7" type="HYPERLINK"/></hp:ctrl></hp:p>"#, at),
            (r#"<hp:p><hp:ctrl><hp:fieldEnd beginIDRef="7"/></hp:ctrl></hp:p>"#, at),
        ] {
            assert_eq!(check_fields(&list(was), &now, &r1), want, "{was}");
        }
        // 끝 표지가 같은 단위의 다른 칸 문단에 있거나, 글이 R1의 것과 다르다.
        let cells = |inner: &str| list(&format!("<hp:p><hp:run><hp:tbl><hp:subList>{inner}</hp:subList></hp:tbl></hp:run></hp:p>"));
        let apart = memo.replace("<hp:t>가</hp:t>", "<hp:t>가</hp:t></hp:run></hp:p><hp:p><hp:run>");
        assert_eq!(check_fields(&list("<hp:p/>"), &cells(memo), &cells(memo)), Ok(()));
        assert_eq!(check_fields(&list("<hp:p/>"), &cells(&apart), &cells(&apart)), at);
        assert_eq!(check_fields(&list("<hp:p/>"), &now, &list(&memo.replace("글", "말"))), at);
    }

    /// 메모가 아닌 새 필드(붙인 칸의 링크와 누름틀). 병합과 같은 것을 따로 본다.
    #[test]
    fn a_new_plain_field_is_whole_and_stays_in_its_list() {
        let list = |paras: &str| {
            let x = format!(r#"<hs:sec xmlns:hs="s" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">{paras}</hs:sec>"#);
            let mut f = Fields::default();
            f.read(0, &x).expect("읽기");
            f
        };
        let at = Err(VerifyFailure::Outside { section: 0, unit: 0 });
        let begin = |inner: &str| format!(r#"<hp:ctrl><hp:fieldBegin id="7" type="CLICK_HERE">{inner}</hp:fieldBegin></hp:ctrl>"#);
        let b = begin(r#"<hp:parameters cnt="1"><hp:stringParam name="Command">이름</hp:stringParam></hp:parameters>"#);
        let e = r#"<hp:ctrl><hp:fieldEnd beginIDRef="7"/></hp:ctrl>"#.to_string();
        let t = "<hp:t>글</hp:t>";
        let p = |inner: &str| format!("<hp:p><hp:run>{inner}</hp:run></hp:p>");
        let cells = |list: &[String]| p(&format!("<hp:tbl>{}</hp:tbl>", list.iter().map(|c| format!("<hp:subList>{c}</hp:subList>")).collect::<String>()));
        let sound = p(&format!("{b}{t}{e}"));
        for (now, want) in [
            (sound.clone(), Ok(())),
            (cells(&[format!("{}{}", p(&b), p(&e))]), Ok(())),
            (cells(&[p(&b), p(&e)]), at),
            (format!("{}{}", p(&b), p(&e)), at),
            (p(&format!("{e}{t}{b}")), at),
            (p(&b), at),
            (p(&format!("{b}{t}{e}{e}")), at),
            (p(&format!("{}{t}{e}", begin(&format!("<hp:subList>{}</hp:subList>", p(t))))), at),
        ] {
            let now = list(&now);
            assert_eq!(check_fields(&list("<hp:p/>"), &now, &now), want);
        }
        let now = list(&sound);
        for was in [p(&b), p(&e)] {
            assert_eq!(check_fields(&list(&was), &now, &now), if was.contains("fieldBegin") { Ok(()) } else { at }, "{was}");
        }
        assert_eq!(check_fields(&list("<hp:p/>"), &now, &list(&sound.replace("이름", "성명"))), at, "R1과 다른 필드");
        assert_eq!(check_fields(&list("<hp:p/>"), &now, &list("<hp:p/>")), at, "R1에 없는 필드");
    }

    /// 받은 필드의 끝이 시작보다 먼저 적히거나, 한쪽만 남거나, 끝이 둘이면 거절한다. 통째로 지웠거나 문단이 나뉜 것은 된다. 받은 파일에서 번호가
    /// 겹치거나 처음부터 뒤집혀 있던 필드는 보지 않는다.
    #[test]
    fn a_received_field_keeps_its_start_before_its_end() {
        let list = |paras: &str| {
            let x = format!(r#"<hs:sec xmlns:hs="s" xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph">{paras}</hs:sec>"#);
            let mut f = Fields::default();
            f.read(0, &x).expect("읽기");
            f
        };
        let b = r#"<hp:ctrl><hp:fieldBegin id="7" type="HYPERLINK"/></hp:ctrl>"#;
        let e = r#"<hp:ctrl><hp:fieldEnd beginIDRef="7"/></hp:ctrl>"#;
        let p = |inner: &str| format!("<hp:p><hp:run>{inner}</hp:run></hp:p>");
        let t = "<hp:t>글</hp:t>";
        let sound = p(&format!("{b}{t}{e}"));
        let (turned, twice) = (p(&format!("{t}{e}{b}")), p(&format!("{b}{t}{e}{t}{e}")));
        let (begun, ended) = (p(&format!("{b}{t}")), p(&format!("{t}{e}")));
        let bad = |unit| Err(VerifyFailure::Outside { section: 0, unit });
        let front = p(t);
        for (what, now, want) in [
            ("그대로", sound.clone(), Ok(())),
            ("뒤 문단에", format!("{front}{sound}"), Ok(())),
            ("글을 모두 지움", p(&format!("{b}{e}")), Ok(())),
            ("필드째 지움", front.clone(), Ok(())),
            ("문단이 나뉨", format!("{begun}{ended}"), Ok(())),
            ("뒤집힘", format!("{front}{turned}"), bad(1)),
            ("문단이 뒤집힘", format!("{ended}{begun}"), bad(0)),
            ("시작만", begun.clone(), bad(0)),
            ("끝만", format!("{front}{ended}"), bad(1)),
            ("끝이 둘", twice.clone(), bad(0)),
        ] {
            assert_eq!(check_order(&list(&sound), &list(&now)), want, "{what}");
        }
        // 받을 때부터 성하지 않던 필드.
        for was in [turned.clone(), begun.clone(), ended, twice, format!("{sound}{sound}"), format!("{begun}{}", p(e))] {
            assert_eq!(check_order(&list(&was), &list(&turned)), Ok(()), "{was}");
        }
        assert_eq!(check_order(&list(&front), &list(&turned)), Ok(()), "받은 파일에 없던 번호는 `check_fields`가 본다");
    }

    /// 거꾸로, 글이 든 누름틀의 비트 15가 0에서 1이 된 것도 받는다. 글이 안내문과 같아도 된다.
    #[test]
    fn only_the_bit_of_a_filled_slot_is_taken() {
        let (guide, bare) = ((EMPTY, "이름"), (EMPTY, ""));
        let own = |s: Slot| Slot(s.0, s.1, "원본", s.3);
        for form in [false, true] {
            for was in [guide, bare] {
                for text in ["홍길동", "이름", "홍\t길동", "\t"] {
                    let value = (FULL, text);
                    assert_eq!(judged([was, was, value, value], form), (true, true), "hwpx {form}: {text:?}을 채움");
                    let kept = [(own(EMPTY), was.1), was, value, (own(FULL), text)];
                    assert_eq!(judged(kept, form), (true, true), "hwpx {form}: 원본의 이름");
                    assert_eq!(judged([kept[0], was, value, value], form), (false, false), "hwpx {form}: 원본의 이름을 잃음");
                }
            }
            let same = |s: Slot, text: &'static str| [guide, guide, (s, text), (s, text)];
            let date = |s: Slot| Slot("%dte", s.1, s.2, s.3);
            let bad = [
                ("빈 틀에 비트만", same(FULL, "")),
                ("다른 비트도 바뀜", same(Slot("%clk", FLAG, "성명", "이름;"), "홍길동")),
                ("다른 비트만 바뀜", same(Slot("%clk", 0, "성명", "이름;"), "홍길동")),
                ("이름이 바뀜", same(Slot("%clk", 1 | FLAG, "직책", "이름;"), "홍길동")),
                ("안내문이 바뀜", same(Slot("%clk", 1 | FLAG, "성명", "직책;"), "홍길동")),
                ("1에서 0으로", [(FULL, "이름"), (FULL, "이름"), (EMPTY, "홍길동"), (EMPTY, "홍길동")]),
                ("원본에는 서 있던 비트", [(FULL, "이름"), guide, (FULL, "홍길동"), (FULL, "홍길동")]),
                ("다른 필드", [(date(EMPTY), "이름"), (date(EMPTY), "이름"), (date(FULL), "홍길동"), (date(FULL), "홍길동")]),
            ];
            for (what, four) in bad {
                assert_eq!(judged(four, form), (false, false), "hwpx {form}: {what}");
            }
            // R1은 맞는데 병합본만 틀린 것도 독립 검사가 거절한다.
            let value = (FULL, "홍길동");
            for (what, x) in [("글이 없음", (FULL, "")), ("비트가 없음", (EMPTY, "홍길동")), ("다른 비트", (Slot("%clk", FLAG, "성명", "이름;"), "홍길동"))] {
                assert!(!judged([guide, guide, value, x], form).1, "hwpx {form}: 병합본만 {what}");
            }
        }
    }

    /// hwpx 원본에 `dirty`가 적혀 있지 않으면 더하지 않는다. 필드의 끝만 바뀐 것은 누구도 받지 않는다.
    #[test]
    fn a_mark_that_was_not_written_is_not_added() {
        let (was, now) = (hwpx(EMPTY, "이름"), hwpx(FULL, "홍길동"));
        let silent = |s: &str| s.replacen(r#" dirty="0""#, "", 1);
        assert_ne!(silent(&was), was);
        assert_eq!(judged_hwpx([silent(&was), was.clone(), now.clone(), silent(&hwpx(EMPTY, "홍길동"))], 2), (true, true), "그대로 둔다");
        assert_eq!(judged_hwpx([silent(&was), was.clone(), now.clone(), now.clone()], 2), (false, false), "더한 병합본");
        let ended = |s: &str| s.replace(r#"beginIDRef="7""#, r#"beginIDRef="7" fieldid="1""#);
        assert_eq!(judged_hwpx([was.clone(), was, ended(&now), ended(&now)], 3), (false, false), "끝 표지");
        // 글 없이 형광펜의 표지만 있는 틀은 채운 것이 아니다.
        let rest = |t: &str| format!(r#"<hp:t>{t}</hp:t><hp:ctrl><hp:fieldEnd beginIDRef="7"/></hp:ctrl>"#);
        let pen = |t: &str| rest(&format!(r##"<hp:markpenBegin color="#FFFF00"/>{t}<hp:markpenEnd/>"##));
        assert_eq!([pen(""), pen("홍"), rest("<hp:tab/>"), rest("")].map(|x| hwpx_slot_filled(&x)), [false, true, true, false], "형광펜");
    }
}
