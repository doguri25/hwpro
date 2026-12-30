//! 보낼 것 한 벌: 문맥을 고르고 가려 지시문까지 다 짜 둔 것([`Ready`]). 제공자는 이것만 받아 그대로 보낸다. 그래서 화면에 보인 글
//! ([`Ready::parts`]·[`Ready::selection`]·[`Ready::request`])과 나가는 글이 어긋날 길이 없다.
//!
//! 화면에 보이지 않는 것은 고정 지시문과 틀(번호표, `role`, 문자 참조)뿐이다.

use serde::{Deserialize, Serialize};

use super::context::{self, Context};
use super::mask::{self, Mapping};
use super::{ParaRef, ParaText, Prompt, SuggestReq};
use crate::protocol::{ErrorCode, TextPos};

/// 보내는 문단의 몫.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PartRole {
    /// 고칠 수 있는 문단.
    Target,
    /// 앱이 고른 글에 덧붙인 앞뒤 문단.
    Around,
    /// 표의 이름표 칸.
    Label,
}

/// 보내는 문단 하나. `text`는 가린 뒤의, 곧 실제로 나가는 글이다.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiPart {
    pub at: ParaRef,
    pub role: PartRole,
    /// 가리기 전 문단 글의 글자 수(종이에 칠할 범위의 끝).
    pub chars: u32,
    /// 표의 값이면 그 이름표들(`parts`의 차례). 화면이 `이름표: 값`으로 적는다.
    pub labels: Vec<u32>,
    /// 종이에서 잘 보이지 않는 글(바탕과 거의 같은 색, 읽을 수 없이 작은 글)이 들었다.
    pub faint: bool,
    pub text: String,
}

/// 글 내용은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for AiPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AiPart").field("at", &self.at).field("role", &self.role).field("chars", &self.chars).finish()
    }
}

/// 무엇을 보내는가.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AskKind {
    /// 고른 글과 앞뒤 문단(`bare`로 짰으면 고른 글뿐).
    Selection,
    /// 고른 칸들의 글. 합친 칸 때문에 앱이 범위를 넓히기도 하므로, 고른 글과 달리 보인 뒤에만 보낸다.
    Cells,
    /// 문서 전체.
    Whole,
    /// 날짜나 전화번호 같은 갈래의 꼴이 든 문단.
    Sort,
    /// 요청에 적은 말이 있는 문단.
    Word,
    /// 커서가 있는 문단.
    Caret,
    /// 맞춤법과 문장 검토: 고른 글(없으면 문서 전체)에서 틀린 곳을 찾는다.
    Review,
    /// 양식 채우기: `parts`는 빈칸의 이름이고 `request`는 붙여 넣은 자료다(`crate::ai::fill`).
    Fill,
    /// 받은 공문 정리: 고치지 않고 읽기만 할 문서 글 전체(`crate::ai::digest`).
    Brief,
}

/// 한 번에 다 보내지 못한 검토의 나머지.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AiRest {
    /// 남은 문단의 수(글자가 있는 것만).
    pub count: u32,
    /// 이어서 볼 첫 문단. `ai_prepare`의 `from`으로 준다.
    pub at: TextPos,
}

/// 추리지 못한 까닭. 아무것도 보내지 않는다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MissWhy {
    /// 그 말이 문서에 없다.
    None,
    /// 본문과 표에는 없고 머리말, 각주, 글상자에만 있다.
    ZoneOnly,
    /// 여러 곳에 있다.
    Many,
    /// 한 번에 보낼 수 있는 양을 넘는다.
    TooMany,
    /// 어디를 고칠지 알 수 없다.
    NoTarget,
    /// 가리킨 곳이 모두 잠겼다. `word`가 없으면 커서가 있는 문단이다.
    Locked,
    /// 고른 글이 가린 개인정보의 일부뿐이다.
    Masked,
    /// 표에서 그 값이 들 칸이 비었다. 빈 칸은 AI가 채울 수 없다. `word`가 없으면 고른 칸이(`brief`면 문서가) 모두 비었다.
    Blank,
}

/// `ai_prepare`의 답.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum AiPrepared {
    /// `ai_suggest { docId, prepId }`가(`brief`면 `ai_brief`가) 이 글을 그대로 보낸다.
    Ready {
        prep_id: String,
        revision: u64,
        kind: AskKind,
        /// 보내는 문단 모두(문서 차례). 여기 없는 문서 글은 나가지 않는다.
        parts: Vec<AiPart>,
        /// 고른 글(가린 뒤). `parts`의 문단에 든 글을 다시 적은 것이다. 고르지 않았으면 빈 글.
        selection: String,
        /// 요청 말(가린 뒤).
        request: String,
        /// `parts`의 글자 수.
        chars: u32,
        /// 자리표로 가린 곳의 수.
        masked: u32,
        /// 고칠 곳이지만 잠겨서 싣지 않은 문단의 수.
        locked: u32,
        /// 양이 많다. 내용을 보이고 다시 물은 뒤에만 보낸다.
        confirm: bool,
        /// 문서 전체를 보내지만 살피지 않은 글(글상자, 머리말, 각주 따위)의 문단 수. `brief`가 아니면 0.
        outside: u32,
        /// 문서가 길어 이번에 싣지 않은 뒤쪽(검토만).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        rest: Option<AiRest>,
    },
    Miss {
        why: MissWhy,
        /// 요청에서 읽은 찾을 말.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        word: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        count: Option<u32>,
    },
}

/// 글 내용은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for AiPrepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiPrepared::Ready { prep_id, revision, kind, parts, .. } => {
                f.debug_struct("Ready").field("prep_id", prep_id).field("revision", revision).field("kind", kind).field("parts", parts).finish()
            }
            AiPrepared::Miss { why, count, .. } => f.debug_struct("Miss").field("why", why).field("count", count).finish(),
        }
    }
}

/// 무엇을 부탁하는가. 고정 지시문과 생각의 깊이가 다르다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Aim {
    /// 사용자가 적은 대로 고친다.
    Edit,
    /// 맞춤법과 문장을 검토한다.
    Review,
}

impl Aim {
    /// 고른 글을 보낼 때의 지시문.
    fn chosen(self) -> &'static str {
        match self {
            Aim::Edit => context::SYSTEM,
            Aim::Review => context::SYSTEM_REVIEW,
        }
    }
}

/// 보낼 것 한 벌.
#[derive(Clone, PartialEq, Eq)]
pub struct Ready {
    aim: Aim,
    ctx: Context,
    mapping: Mapping,
    /// 가린 문단 글(`ctx.sent`와 같은 차례), 고른 글, 요청 말.
    masked: Vec<String>,
    selection: String,
    /// 고른 글이 가린 값의 일부뿐이다.
    only_part: bool,
    request: String,
    prompt: Prompt,
}

/// 글 내용은 `Debug`에 싣지 않는다.
impl std::fmt::Debug for Ready {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ready").field("ctx", &self.ctx).field("mapping", &self.mapping).field("prompt", &self.prompt).finish()
    }
}

impl Ready {
    /// 고른 글과 앞뒤 한 문단. `bare`면 앞뒤 문단을 뺀다.
    pub fn selected(req: &SuggestReq, bare: bool, aim: Aim) -> Result<Ready, ErrorCode> {
        Ok(Ready::seal(context::build(&req.paras, &req.from, &req.to, bare)?, aim, aim.chosen(), &req.prompt))
    }

    /// 고른 칸들의 문단. 고른 글과 같되 앞뒤 문단이 없다.
    pub fn cells(paras: Vec<ParaText>, request: &str, aim: Aim) -> Result<Ready, ErrorCode> {
        Ok(Ready::seal(context::build_cells(paras)?, aim, aim.chosen(), request))
    }

    /// 검토할 문서의 문단들. `locked`는 잠겨서 뺀 문단의 수다.
    pub fn review(paras: Vec<ParaText>, locked: u32, request: &str) -> Result<Ready, ErrorCode> {
        Ok(Ready::seal(context::build_review(paras, locked)?, Aim::Review, context::SYSTEM_REVIEW, request))
    }

    /// 요청 말로 추린 문단들. `paras`는 문서 차례이고 거짓은 이름표 칸이다. `caret`: 가리키는 말이 없어 커서가 있는 문단을 쓴다.
    pub fn picked(paras: Vec<(ParaText, bool)>, caret: bool, request: &str) -> Result<Ready, ErrorCode> {
        let system = if caret { context::SYSTEM_CARET } else { context::SYSTEM_PICKED };
        Ok(Ready::seal(context::build_picked(paras)?, Aim::Edit, system, request))
    }

    fn seal(ctx: Context, aim: Aim, system: &'static str, request: &str) -> Ready {
        // 문단 글과 사용자의 말을 한 대응표로 가린다(같은 값은 같은 자리표). 고른 글은 따로 가리지 않고 가린 문단에서 오려 낸다: 따로 가리면
        // 가린 값의 일부만 골랐을 때 그 글자가 드러난다.
        let mut sources: Vec<&str> = ctx.sent.iter().map(|s| s.text.as_str()).collect();
        sources.push(request);
        let (covered, mapping) = mask::cover(&sources, &ctx.sent.iter().map(|s| &s.at).collect::<Vec<_>>());
        let mut masked: Vec<String> = covered.iter().map(mask::Covered::whole).collect();
        let request = masked.pop().unwrap_or_default();
        let picks = || ctx.sent.iter().zip(&covered).filter_map(|(s, c)| s.sel.map(|(a, b)| (c, a as usize, b as usize)));
        let selection = if ctx.picked { String::new() } else { picks().map(|(c, a, b)| c.cut(a, b)).collect::<Vec<_>>().join("\n") };
        let only_part = !ctx.picked && {
            let mut filled = picks().filter(|(_, a, b)| a < b).peekable();
            filled.peek().is_some() && filled.all(|(c, a, b)| c.only_part(a, b))
        };
        let prompt = Prompt { system, user: context::render(&ctx, &masked, &selection, &request) };
        Ready { aim, ctx, mapping, masked, selection, only_part, request, prompt }
    }

    pub fn aim(&self) -> Aim {
        self.aim
    }

    pub fn context(&self) -> &Context {
        &self.ctx
    }

    pub fn mapping(&self) -> &Mapping {
        &self.mapping
    }

    pub fn prompt(&self) -> &Prompt {
        &self.prompt
    }

    /// 고칠 수 있는 글의 글자 수(시간 제한을 정하는 데 쓴다).
    pub fn size(&self) -> usize {
        self.ctx.selected_text().chars().count()
    }

    /// 보내는 문단들(가린 뒤). `labels`와 `faint`는 문서를 아는 쪽이 채운다.
    pub fn parts(&self) -> Vec<AiPart> {
        let aside = if self.ctx.picked { PartRole::Label } else { PartRole::Around };
        self.ctx
            .sent
            .iter()
            .zip(&self.masked)
            .map(|(s, text)| AiPart {
                at: s.at.clone(),
                role: if s.target { PartRole::Target } else { aside },
                chars: s.text.chars().count() as u32,
                labels: Vec::new(),
                faint: false,
                text: text.clone(),
            })
            .collect()
    }

    /// 고른 글(가린 뒤). 고르지 않았으면 빈 글.
    pub fn selection(&self) -> &str {
        &self.selection
    }

    /// 고른 글이 가린 값의 일부뿐인가. AI에는 자리표만 보여 그 일부를 고칠 길이 없다.
    pub fn picks_only_a_masked_part(&self) -> bool {
        self.only_part
    }

    /// 요청 말(가린 뒤).
    pub fn request(&self) -> &str {
        &self.request
    }

    /// 자리표로 가린 곳의 수. 고른 글은 문단에 이미 들어 있어 세지 않는다.
    pub fn masked(&self) -> usize {
        self.masked.iter().chain([&self.request]).map(|t| self.mapping.count_in(t)).sum()
    }
}
