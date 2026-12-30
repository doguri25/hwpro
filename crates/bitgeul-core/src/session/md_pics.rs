//! 마크다운의 그림: 문서 폴더에서 읽기, 새 그림의 파일 이름 정하기, 저장할 때 파일로 두기.
//!
//! - 읽는 것은 상대 경로뿐이다(`markdown::pic::local_paths`). 인터넷 주소의 그림은 내려받지 않고 경로를 적은 글로 보인다.
//! - 새 그림은 문서와 같은 폴더의 `<문서 이름>.assets/그림N.확장자`에 둔다. 이름은 한 번 정하면 문서를 닫을 때까지 같다. 이미 있는 파일은
//!   바이트가 같을 때만 다시 쓰고, 다르면 다음 번호로 간다. 문서에서 그림을 지워도 파일은 지우지 않는다(다른 문서가 쓰고 있을 수 있다).
//! - 그림 파일을 먼저 쓰고 문서를 쓴다. 그림을 쓰지 못하면 문서도 그대로 둔다.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use sha2::{Digest, Sha256};

use crate::engine::md_pic::{build_pic, BuildPic};
use crate::engine::{DocEngine, EngineError};
use crate::fsio;
use crate::markdown::pic::{address, local_paths};
use crate::markdown::{Block, Pic};
use crate::protocol::{EditCmd, ErrorCode, SaveReason, TextPos};

use super::md_blocks;
use super::source::{unsupported, MdDoc, MdPara};

/// 한 문서에서 보이는 그림의 수와 바이트의 한도. 넘는 그림은 경로를 적은 글로 보인다.
const MAX_PICS: usize = 300;
const MAX_BYTES: usize = 100 << 20;

/// 블록마다 문서 폴더에서 읽은 그림. 읽지 못한 것은 들지 않는다.
pub(super) fn load(blocks: &[Block], folder: Option<&Path>) -> BTreeMap<usize, BuildPic> {
    let mut out = BTreeMap::new();
    let Some(folder) = folder else { return out };
    let mut room = MAX_BYTES;
    for (i, pic) in blocks.iter().enumerate().filter_map(|(i, b)| b.pic.as_ref().map(|p| (i, p))) {
        if out.len() >= MAX_PICS {
            break;
        }
        let read = local_paths(&pic.path, folder).iter().find_map(|p| fsio::read_picture(p, None).ok());
        let Some(built) = read.filter(|b| b.len() <= room).and_then(|b| build_pic(b, &pic.alt)) else { continue };
        room -= built.bytes.len();
        out.insert(i, built);
    }
    out
}

/// 새로 넣은 그림 하나(저장 한 벌에 담는다).
pub(crate) struct NewPic {
    bin: u16,
    ext: String,
    bytes: Arc<[u8]>,
    sha: [u8; 32],
}

/// 새 그림의 그림 표 번호마다 마크다운에 적을 주소와 대체 글.
pub(crate) type Names = BTreeMap<u16, Pic>;

/// 새 그림의 파일 이름. 폴더가 바뀌면(다른 이름으로 저장) 새로 정한다.
#[derive(Debug, Default)]
pub(super) struct Placed {
    dir: PathBuf,
    names: BTreeMap<[u8; 32], String>,
}

/// 쓸 그림 파일 하나.
pub(crate) struct Asset {
    path: PathBuf,
    bytes: Arc<[u8]>,
}

/// 문단 `para`에 든 그림이 받은 그림 그대로인가.
pub(super) fn is_given(md: &MdDoc, para: &MdPara) -> bool {
    para.pic.is_some() && para.block().is_some_and(|b| md.pics.get(&b) == para.pic.as_ref())
}

/// 지금 문단들의 새 그림. 바이트를 읽지 못하면 저장할 수 없다.
pub(super) fn fresh(md: &MdDoc, engine: &DocEngine, paras: &[MdPara]) -> Result<Vec<NewPic>, EngineError> {
    let mut out: Vec<NewPic> = Vec::new();
    for p in paras.iter().filter(|p| !is_given(md, p)) {
        let Some(bin) = p.pic.filter(|b| out.iter().all(|n| n.bin != *b)) else { continue };
        let pic = engine.picture_bytes(bin).ok_or_else(|| EngineError::edit_failed("새 그림의 바이트가 없음"))?;
        let sha = Sha256::digest(&pic.bytes).into();
        out.push(NewPic { bin, ext: pic.ext, bytes: pic.bytes, sha });
    }
    Ok(out)
}

fn same_file(path: &Path, bytes: &[u8]) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == bytes.len() as u64) && std::fs::read(path).is_ok_and(|b| b == bytes)
}

/// 문서가 `target`에 있을 때 새 그림마다의 이름과 쓸 파일. 파일은 쓰지 않는다.
pub(super) fn assign(md: &MdDoc, target: &Path, pics: &[NewPic]) -> (Names, Vec<Asset>) {
    let mut names = Names::new();
    let mut assets = Vec::new();
    if pics.is_empty() {
        return (names, assets);
    }
    let (folder, dir) = folder_of(target);
    let mut placed = md.placed.lock().unwrap_or_else(|e| e.into_inner());
    if placed.dir != dir {
        *placed = Placed { dir: dir.clone(), names: BTreeMap::new() };
    }
    for pic in pics {
        // 그사이 그 이름의 파일이 다른 것이 되었으면 덮어쓰지 않고 새 이름을 정한다.
        let free = |name: &str| std::fs::symlink_metadata(dir.join(name)).is_err() || same_file(&dir.join(name), &pic.bytes);
        let known = placed.names.get(&pic.sha).filter(|n| free(n)).cloned();
        let name = known.unwrap_or_else(|| {
            let taken = |name: &String| placed.names.iter().any(|(sha, n)| n == name && *sha != pic.sha);
            let all = (1u32..).map(|n| format!("그림{n}.{}", pic.ext));
            all.into_iter().find(|n| !taken(n) && free(n)).unwrap_or_default()
        });
        placed.names.insert(pic.sha, name.clone());
        let alt = name.rsplit_once('.').map_or(name.as_str(), |(a, _)| a).to_owned();
        names.insert(pic.bin, Pic { path: address(&format!("{folder}/{name}")), alt });
        assets.push(Asset { path: dir.join(&name), bytes: pic.bytes.clone() });
    }
    (names, assets)
}

/// 문서 `target` 옆에 처음 두는 그림마다의 상대 경로와 쓸 파일. 이름은 비었거나 같은 바이트가 든 첫 번호다.
pub(super) fn beside(target: &Path, pics: &[(&str, Arc<[u8]>)]) -> (Vec<String>, Vec<Asset>) {
    let (folder, dir) = folder_of(target);
    let mut names: Vec<String> = Vec::new();
    let mut assets = Vec::new();
    for (ext, bytes) in pics {
        let free = |name: &String| {
            let path = dir.join(name);
            !names.iter().any(|n| n.ends_with(&format!("/{name}"))) && (std::fs::symlink_metadata(&path).is_err() || same_file(&path, bytes))
        };
        let name = (1u32..).map(|n| format!("그림{n}.{ext}")).find(free).unwrap_or_default();
        names.push(format!("{folder}/{name}"));
        assets.push(Asset { path: dir.join(&name), bytes: bytes.clone() });
    }
    (names, assets)
}

/// 문서 옆 그림 폴더의 이름과 자리.
fn folder_of(target: &Path) -> (String, PathBuf) {
    let stem = target.file_stem().map_or_else(|| "그림".to_owned(), |s| s.to_string_lossy().into_owned());
    let folder = format!("{stem}.assets");
    let dir = target.parent().unwrap_or(Path::new("")).join(&folder);
    (folder, dir)
}

/// 그림 파일을 둔다. 같은 파일이 이미 있으면 쓰지 않는다.
pub(crate) fn put(assets: &[Asset]) -> Result<(), SaveReason> {
    for a in assets.iter().filter(|a| !same_file(&a.path, &a.bytes)) {
        let failed = |what: &str| {
            eprintln!("빛글: 문서 옆에 그림 파일을 두지 못함({what})");
            SaveReason::WriteFailed
        };
        let dir = a.path.parent().ok_or(SaveReason::WriteFailed)?;
        std::fs::create_dir_all(dir).map_err(|_| failed("폴더"))?;
        let staged = fsio::stage(&a.path, &a.bytes).map_err(|_| failed("쓰기"))?;
        staged.commit_new().map_err(|_| failed("이름"))?;
    }
    Ok(())
}

/// 그림을 넣고 지우는 명령을 엔진에 넣을 묶음으로 푼다. 그림은 새 본문 문단 하나를 차지한다: 글 가운데면 문단을 나누고 그 사이에 둔다.
pub(super) fn expand(md: &MdDoc, engine: &DocEngine, cmds: &[EditCmd]) -> Result<Vec<EditCmd>, EngineError> {
    let [cmd] = cmds else { return Err(unsupported()) };
    let mut rows = md_blocks::rows(md, engine);
    let fits = |rows: &[md_blocks::Row]| if md_blocks::can_save(md, rows) { Ok(()) } else { Err(unsupported()) };
    match cmd {
        EditCmd::DeletePicture { target } => {
            let p = target.para as usize;
            if target.section != 0 || !target.cell.is_empty() || p >= rows.len() {
                return Ok(vec![cmd.clone()]); // 엔진이 거절한다.
            }
            if rows[p].pic.is_none() || !rows[p].open() {
                return Err(EngineError::part_locked(0, target.para));
            }
            rows[p] = rows[p].clone().with_pic(None);
            fits(&rows).map(|()| vec![cmd.clone()])
        }
        EditCmd::InsertPicture { at, name, width, height, .. } => {
            let p = at.para as usize;
            if !at.cell.is_empty() {
                return Err(unsupported());
            }
            let Some(row) = rows.get(p).filter(|_| at.section == 0) else { return Ok(vec![cmd.clone()]) };
            if !row.open() {
                return Err(EngineError::part_locked(0, at.para));
            }
            let (out, k) = md_blocks::room_for_block(&mut rows, p, at.offset);
            // 번호는 아직 모른다. 받은 그림의 것이 아니기만 하면 된다.
            rows[k] = rows[k].clone().body().with_pic(Some(u16::MAX));
            fits(&rows)?;
            let at = TextPos { section: 0, para: k as u32, offset: 0, cell: Vec::new() };
            let put = EditCmd::InsertPicture { at, name: name.clone(), width: *width, height: *height, placement: crate::protocol::Placement::Inline };
            Ok(out.into_iter().chain([put]).collect())
        }
        EditCmd::SetPicture { .. } | EditCmd::ShapePicture { .. } | EditCmd::PictureCaption { .. } => Err(unsupported()),
        _ => Err(EngineError::new(ErrorCode::BadArgs, "그림 명령이 아님")),
    }
}
