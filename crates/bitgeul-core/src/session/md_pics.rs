//! 마크다운의 그림: 문서 폴더에서 읽기, 새 그림의 파일 이름 정하기, 저장할 때 파일로 두기.
//!
//! - 읽는 것은 상대 경로뿐이다(`markdown::pic::local_paths`). 인터넷 주소의 그림은 내려받지 않고 경로를 적은 글로 보인다.
//! - 새 그림은 문서와 같은 폴더의 `<문서 이름>.assets/그림N.확장자`에 둔다. 이름은 한 번 정하면 문서를 닫을 때까지 같다. 이미 있는 파일은
//!   바이트가 같을 때만 다시 쓰고, 다르면 다음 번호로 간다. 문서에서 그림을 지워도 파일은 지우지 않는다(다른 문서가 쓰고 있을 수 있다).
//! - 그림 파일을 먼저 쓰고 문서를 쓴다. 그림을 쓰지 못하면 문서도 그대로 두고, 문서를 쓰지 못하면 이번에 둔 그림과 폴더를 거둔다([`Beside`]).
//! - 다른 폴더에 저장하거나 사본을 만들면 받은 그림도 새 폴더의 같은 상대 경로에 둔다([`Beside::carry`]). 글은 바꾸지 않는다.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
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

/// 파일 `path`가 폴더 `folder` 밖에 있는가. `../`와 심볼릭 링크를 모두 따라가서 본다.
fn is_outside(path: &Path, folder: &Path) -> bool {
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    !real(path).zip(real(folder)).is_some_and(|(p, f)| p.starts_with(f))
}

/// 블록마다 문서 폴더에서 읽은 그림과, 그 가운데 폴더 밖에서 온 것. 읽지 못한 것은 들지 않는다.
pub(super) fn load(blocks: &[Block], folder: Option<&Path>) -> (BTreeMap<usize, BuildPic>, BTreeSet<usize>) {
    let (mut out, mut outside) = (BTreeMap::new(), BTreeSet::new());
    let Some(folder) = folder else { return (out, outside) };
    let mut room = MAX_BYTES;
    for (i, pic) in blocks.iter().enumerate().filter_map(|(i, b)| b.pic.as_ref().map(|p| (i, p))) {
        if out.len() >= MAX_PICS {
            break;
        }
        let read = local_paths(&pic.path, folder).into_iter().find_map(|p| fsio::read_picture(&p, None).ok().map(|b| (p, b)));
        let Some((path, bytes)) = read.filter(|r| r.1.len() <= room) else { continue };
        let Some(built) = build_pic(bytes, &pic.alt) else { continue };
        room -= built.bytes.len();
        out.insert(i, built);
        if is_outside(&path, folder) {
            outside.insert(i);
        }
    }
    (out, outside)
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

/// 이번 저장에서 문서 옆에 만든 그림 파일과 폴더. 문서를 쓴 뒤 [`Beside::keep`]을 부르지 않으면 버려지면서 모두 거둔다. 있던 것은 건드리지 않는다.
#[derive(Debug, Default)]
pub(crate) struct Beside {
    files: Vec<PathBuf>,
    dirs: Vec<PathBuf>,
    /// 새 폴더에 함께 두지 못한 그림의 수.
    left: u32,
}

impl Beside {
    /// 문서도 썼다. 함께 두지 못한 그림의 수를 준다.
    pub(crate) fn keep(mut self) -> u32 {
        self.files.clear();
        // 그림을 두지 못해 빈 채로 남은 폴더만 지워진다.
        self.sweep();
        self.left
    }

    /// 문서를 `target`에 쓰지 못했다고 한다. 그래도 그 자리에 `bytes`가 있으면(쓴 뒤에 지문을 읽지 못함) 그림을 둔다.
    pub(crate) fn failed(self, target: &Path, bytes: &[u8]) {
        if same_file(target, bytes) {
            self.keep();
        }
    }

    fn sweep(&mut self) {
        self.files.drain(..).for_each(|f| drop(std::fs::remove_file(f)));
        // 안의 것부터. 그사이 다른 것이 든 폴더는 지워지지 않는다.
        self.dirs.drain(..).rev().for_each(|d| drop(std::fs::remove_dir(d)));
    }

    /// 폴더를 하나씩 만들며 만든 것을 적어 둔다.
    fn make_dir(&mut self, dir: &Path) -> std::io::Result<()> {
        if dir.as_os_str().is_empty() || dir.is_dir() {
            return Ok(());
        }
        dir.parent().map_or(Ok(()), |up| self.make_dir(up))?;
        std::fs::create_dir(dir)?;
        self.dirs.push(dir.to_owned());
        Ok(())
    }

    /// 새 그림 파일을 둔다. 같은 파일이 이미 있으면 쓰지 않는다.
    pub(crate) fn put(&mut self, assets: &[Asset]) -> Result<(), SaveReason> {
        for a in assets.iter().filter(|a| !same_file(&a.path, &a.bytes)) {
            let failed = |what: &str| {
                eprintln!("빛글: 문서 옆에 그림 파일을 두지 못함({what})");
                SaveReason::WriteFailed
            };
            let dir = a.path.parent().ok_or(SaveReason::WriteFailed)?;
            self.make_dir(dir).map_err(|_| failed("폴더"))?;
            self.write(&a.path, &a.bytes).ok_or_else(|| failed("쓰기"))?;
        }
        Ok(())
    }

    fn write(&mut self, path: &Path, bytes: &[u8]) -> Option<()> {
        fsio::stage(path, bytes).ok()?.commit_new().ok()?;
        self.files.push(path.to_owned());
        Some(())
    }

    /// 글이 가리키는(`addresses`) 문서 폴더 안의 그림을 `folders`(차례로 찾는다)에서 `to`의 같은 상대 경로로 옮겨 적는다. 옮길 수 없는 것
    /// (`../`로 밖을 가리킴, 다른 내용의 파일이 이미 있음, 쓰지 못함)은 센다. 원래도 없던 그림은 세지 않는다. `again`이면 이미 옮긴 뒤라
    /// 그 자리에 파일이 있기만 하면 넘어간다.
    pub(crate) fn carry(&mut self, addresses: &[String], folders: &[PathBuf], to: &Path, again: bool) {
        for address in addresses {
            let there = local_paths(address, to);
            if again && there.iter().any(|p| p.is_file()) {
                continue;
            }
            let read = |paths: Vec<PathBuf>| paths.into_iter().find_map(|p| fsio::read_picture(&p, None).ok().map(|b| (p, b)));
            let Some((folder, (path, bytes))) = folders.iter().filter(|f| *f != to).find_map(|f| read(local_paths(address, f)).map(|r| (f, r))) else { continue };
            let done = match read(there) {
                Some((_, there)) => there == bytes,
                None => self.carry_one(folder, &path, &bytes, to).is_some(),
            };
            self.left += u32::from(!done);
        }
    }

    fn carry_one(&mut self, folder: &Path, path: &Path, bytes: &[u8], to: &Path) -> Option<()> {
        let names: Vec<_> = path.strip_prefix(folder).ok()?.components().filter(|c| *c != Component::CurDir).collect();
        let inside = names.iter().all(|c| matches!(c, Component::Normal(_))) && !is_outside(path, folder);
        let (name, up) = names.split_last().filter(|_| inside)?;
        let mut dir = to.to_owned();
        for c in up {
            dir.push(c);
            // 링크를 따라가면 새 폴더 밖에 쓰게 된다.
            match std::fs::symlink_metadata(&dir) {
                Ok(m) if m.is_dir() => {}
                Ok(_) => return None,
                Err(_) => {
                    std::fs::create_dir(&dir).ok()?;
                    self.dirs.push(dir.clone());
                }
            }
        }
        // 끊어진 링크도 있는 것이다(`commit_new`가 그 이름을 덮지 않는다).
        self.write(&dir.join(name), bytes)
    }
}

impl Drop for Beside {
    fn drop(&mut self) {
        self.sweep();
    }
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
