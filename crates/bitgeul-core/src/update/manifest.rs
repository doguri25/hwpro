//! 업데이트 목록(`latest.json`) 풀기. **서명을 먼저 확인하고, 맞을 때만 목록 글을 푼다.**
//!
//! 겉: `{"schema":1,"manifest":"<글>","signature":"-----BEGIN SSH SIGNATURE-----\n…"}`(64KB까지). 서명은 `manifest` 글의
//! UTF-8 바이트에 한 OpenSSH 서명(SSHSIG, `ssh-keygen -Y sign -n bitgeul-update`)이다.
//!
//! 서명 읽기는 직접 쓴다(꼴이 짧고, 받는 것을 좁게 정할 수 있다). 받는 것은 하나뿐이다:
//! 외피(BEGIN·END 줄과 그 사이의 base64) → `SSHSIG` + 판 1 + 공개 열쇠(`ssh-ed25519`) + 이름 공간 `bitgeul-update` +
//! 빈 예약 칸 + 해시 이름(`sha512`·`sha256`) + 서명(`ssh-ed25519`, 64바이트). 남는 바이트·모르는 판·다른 이름 공간·
//! 알지 못하는 열쇠는 모두 거절한다. 서명 자체는 `ed25519-dalek`의 `verify_strict`로 본다.
//!
//! 확인을 끄는 길은 없다. 열쇠가 하나도 없으면 무엇도 맞지 않는다.

use std::collections::BTreeMap;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256, Sha512};

/// 서명의 이름 공간. 같은 열쇠로 다른 데 쓴 서명을 업데이트 목록이라 속이지 못하게 한다.
pub const NAMESPACE: &str = "bitgeul-update";
/// 목록의 `app` 칸(앱 식별자).
pub const APP_ID: &str = "kr.bitgeul.editor";
/// `latest.json` 크기 한도.
pub const MAX_LATEST_BYTES: u64 = 64 * 1024;
/// 설치 파일 크기 한도.
pub const MAX_FILE_BYTES: u64 = 200 * 1024 * 1024;
/// `keys.txt`에서 받는 열쇠 수(열쇠를 바꾸는 동안만 둘이다).
pub const MAX_KEYS: usize = 2;

pub(super) const MAX_NOTES: usize = 5;
pub(super) const MAX_NOTE_CHARS: usize = 120;
const MAX_NAME_LEN: usize = 128;
const MAX_VERSION_LEN: usize = 64;

const KEY_TYPE: &[u8] = b"ssh-ed25519";
const MAGIC: &[u8] = b"SSHSIG";
const SIG_VERSION: u32 = 1;
const ARMOR_BEGIN: &str = "-----BEGIN SSH SIGNATURE-----\n";
const ARMOR_END: &str = "\n-----END SSH SIGNATURE-----";

/// 목록을 받아들이지 않음(서명·꼴·값 가운데 하나라도 틀림). 까닭은 기록으로만 쓴다(화면에는 `UPDATE_REJECTED`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rejected(pub &'static str);

/// 믿는 공개 열쇠 하나.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PublicKey(VerifyingKey);

impl PublicKey {
    /// `ssh-ed25519 <base64> [설명]` 한 줄. 꼴이 다르거나 약한 열쇠면 `None`.
    pub fn parse_line(line: &str) -> Option<PublicKey> {
        let mut words = line.split_ascii_whitespace();
        if words.next()?.as_bytes() != KEY_TYPE {
            return None;
        }
        let blob = STANDARD.decode(words.next()?).ok()?;
        read_public_key(&blob).map(PublicKey)
    }
}

/// `keys.txt`를 읽는다: 한 줄에 하나, 빈 줄과 `#` 줄은 건너뛴다. 읽지 못하는 줄이 있거나 [`MAX_KEYS`]보다 많으면
/// 빈 목록이다(반만 맞는 목록으로 켜지지 않게 — 저장소의 파일은 `keys_file_is_well_formed` 시험이 지킨다).
pub fn parse_keys(text: &str) -> Vec<PublicKey> {
    let mut out = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        match PublicKey::parse_line(line) {
            Some(k) if out.len() < MAX_KEYS => out.push(k),
            _ => return Vec::new(),
        }
    }
    out
}

/// 길이(u32, 큰 쪽 먼저) + 바이트로 이어진 SSH 꼴을 앞에서부터 읽는다.
struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn u32(&mut self) -> Option<u32> {
        self.take(4)?.try_into().ok().map(u32::from_be_bytes)
    }

    fn string(&mut self) -> Option<&'a [u8]> {
        let n = usize::try_from(self.u32()?).ok()?;
        self.take(n)
    }

    /// 남은 바이트가 없어야 한다.
    fn end(self) -> Option<()> {
        self.0.is_empty().then_some(())
    }
}

/// 공개 열쇠 묶음: string `ssh-ed25519` + string 32바이트. 약한(작은 차수) 열쇠는 받지 않는다.
fn read_public_key(blob: &[u8]) -> Option<VerifyingKey> {
    let mut r = Reader(blob);
    if r.string()? != KEY_TYPE {
        return None;
    }
    let raw: &[u8; 32] = r.string()?.try_into().ok()?;
    r.end()?;
    VerifyingKey::from_bytes(raw).ok().filter(|k| !k.is_weak())
}

/// 서명 묶음: string `ssh-ed25519` + string 64바이트.
fn read_signature(blob: &[u8]) -> Option<Signature> {
    let mut r = Reader(blob);
    if r.string()? != KEY_TYPE {
        return None;
    }
    let raw: &[u8; 64] = r.string()?.try_into().ok()?;
    r.end()?;
    Some(Signature::from_bytes(raw))
}

/// 외피를 벗긴다. BEGIN 줄로 시작하고 END 줄로 끝나야 하며(맨 끝 줄바꿈 하나는 있어도 된다), 사이는 base64 줄뿐이다.
fn unarmor(text: &str) -> Option<Vec<u8>> {
    let body = text.strip_suffix('\n').unwrap_or(text).strip_prefix(ARMOR_BEGIN)?.strip_suffix(ARMOR_END)?;
    let joined: String = body.split('\n').collect();
    STANDARD.decode(joined).ok()
}

pub(crate) fn put_string(out: &mut Vec<u8>, bytes: &[u8]) {
    // 여기 넣는 것은 이름·해시처럼 짧은 것뿐이다.
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(bytes);
}

/// 실제로 서명하는 바이트: `SSHSIG` + 이름 공간 + 빈 예약 칸 + 해시 이름 + 글의 해시. 모르는 해시 이름이면 `None`.
pub(crate) fn signed_bytes(namespace: &str, hash_name: &[u8], message: &[u8]) -> Option<Vec<u8>> {
    let hash: Vec<u8> = match hash_name {
        b"sha512" => Sha512::digest(message).to_vec(),
        b"sha256" => Sha256::digest(message).to_vec(),
        _ => return None,
    };
    let mut out = MAGIC.to_vec();
    put_string(&mut out, namespace.as_bytes());
    put_string(&mut out, b"");
    put_string(&mut out, hash_name);
    put_string(&mut out, &hash);
    Some(out)
}

/// `message`가 `keys` 가운데 하나로 서명됐는지 본다.
pub fn verify(keys: &[PublicKey], message: &[u8], armored: &str) -> Result<(), Rejected> {
    let blob = unarmor(armored).ok_or(Rejected("서명 외피가 다름"))?;
    let (key, hash_name, sig) = read_sshsig(&blob).ok_or(Rejected("서명 꼴이 다름"))?;
    if !keys.iter().any(|k| k.0 == key) {
        return Err(Rejected("모르는 열쇠"));
    }
    let signed = signed_bytes(NAMESPACE, hash_name, message).ok_or(Rejected("모르는 해시"))?;
    key.verify_strict(&signed, &sig).map_err(|_| Rejected("서명이 맞지 않음"))
}

/// SSHSIG 묶음을 읽는다. 판·이름 공간·예약 칸이 다르거나 남는 바이트가 있으면 `None`.
fn read_sshsig(blob: &[u8]) -> Option<(VerifyingKey, &[u8], Signature)> {
    let mut r = Reader(blob);
    if r.take(MAGIC.len())? != MAGIC || r.u32()? != SIG_VERSION {
        return None;
    }
    let key = read_public_key(r.string()?)?;
    if r.string()? != NAMESPACE.as_bytes() || !r.string()?.is_empty() {
        return None;
    }
    let hash_name = r.string()?;
    let sig = read_signature(r.string()?)?;
    r.end()?;
    Some((key, hash_name, sig))
}

/// 확인을 마친 목록.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub version: Version,
    pub published: String,
    pub notes: Vec<String>,
    /// 갈래 이름(`macos-arm64` 따위) → 파일.
    pub files: BTreeMap<String, FileEntry>,
}

/// 갈래 하나의 설치 파일.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct FileEntry {
    pub name: String,
    pub bytes: u64,
    /// 소문자 16진 64자(읽을 때 소문자로 맞춘다).
    pub sha256: String,
}

#[derive(Deserialize)]
struct Envelope {
    schema: u64,
    manifest: String,
    signature: String,
}

#[derive(Deserialize)]
struct RawManifest {
    app: String,
    version: String,
    published: String,
    notes: Vec<String>,
    files: BTreeMap<String, FileEntry>,
}

/// `latest.json`을 확인하고 푼다. 겉을 벗긴 뒤 **서명이 맞을 때만** 목록 글을 읽는다.
pub fn parse_latest(bytes: &[u8], keys: &[PublicKey]) -> Result<Manifest, Rejected> {
    if bytes.len() as u64 > MAX_LATEST_BYTES {
        return Err(Rejected("목록이 너무 큼"));
    }
    let env: Envelope = serde_json::from_slice(bytes).map_err(|_| Rejected("목록 겉 꼴이 다름"))?;
    if env.schema != 1 {
        return Err(Rejected("모르는 목록 판"));
    }
    verify(keys, env.manifest.as_bytes(), &env.signature)?;
    parse_manifest(&env.manifest)
}

/// 서명이 맞은 목록 글을 푼다. 모르는 칸은 무시하고, 틀린 것이 하나라도 있으면 통째로 거절한다.
fn parse_manifest(text: &str) -> Result<Manifest, Rejected> {
    let mut raw: RawManifest = serde_json::from_str(text).map_err(|_| Rejected("목록 글 꼴이 다름"))?;
    if raw.app != APP_ID {
        return Err(Rejected("다른 앱의 목록"));
    }
    if raw.version.len() > MAX_VERSION_LEN {
        return Err(Rejected("버전이 틀림"));
    }
    // 빌드 덧말(`+…`)은 견주기에 쓰지 않는 값이라 받지 않는다(같은 버전이 둘로 보이지 않게).
    let version = Version::parse(&raw.version).ok().filter(|v| v.build.is_empty()).ok_or(Rejected("버전이 틀림"))?;
    if !date_ok(&raw.published) {
        return Err(Rejected("날짜가 틀림"));
    }
    let note_ok = |n: &String| n.chars().count() <= MAX_NOTE_CHARS && !n.chars().any(char::is_control);
    if raw.notes.len() > MAX_NOTES || !raw.notes.iter().all(note_ok) {
        return Err(Rejected("바뀐 것 글이 틀림"));
    }
    for f in raw.files.values_mut() {
        f.sha256.make_ascii_lowercase();
        if !name_ok(&f.name)
            || !(1..=MAX_FILE_BYTES).contains(&f.bytes)
            || f.sha256.len() != 64
            || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(Rejected("파일 칸이 틀림"));
        }
    }
    Ok(Manifest { version, published: raw.published, notes: raw.notes, files: raw.files })
}

/// `YYYY-MM-DD`(숫자 자리만 본다. 보이기만 하는 값이다).
fn date_ok(s: &str) -> bool {
    s.len() == 10 && s.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() })
}

/// 폴더를 벗어날 수 없는 파일 이름: 글자·숫자·`.`·`-`·`_`만, `.`으로 시작하지 않음.
fn name_ok(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_NAME_LEN
        && !s.starts_with('.')
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

#[cfg(test)]
mod tests {
    use super::super::testsign::{latest_json, TestKey};
    use super::*;
    use serde_json::{json, Value};

    const REAL_KEY: &str = include_str!("../../tests/update_samples/key.pub");
    const REAL_TEXT: &str = include_str!("../../tests/update_samples/manifest.txt");
    const REAL_512: &str = include_str!("../../tests/update_samples/sshkeygen-sha512.sig");
    const REAL_256: &str = include_str!("../../tests/update_samples/sshkeygen-sha256.sig");
    const REAL_OTHER_NS: &str = include_str!("../../tests/update_samples/sshkeygen-other-namespace.sig");

    fn good() -> Value {
        json!({
            "app": APP_ID, "version": "0.1.0-demo.3", "published": "2026-12-22", "notes": ["한 줄"],
            "files": { "macos-arm64": { "name": "a_1.app.tar.gz", "bytes": 10, "sha256": "ab".repeat(32) } }
        })
    }

    fn parse(m: &Value) -> Result<Manifest, Rejected> {
        let key = TestKey::from_seed(1);
        parse_latest(latest_json(&key, &m.to_string()).as_bytes(), &[key.public()])
    }

    /// 저장소의 `keys.txt`: 빈 줄·설명 줄 밖의 모든 줄이 열쇠로 읽히고 둘을 넘지 않는다.
    #[test]
    fn keys_file_is_well_formed() {
        let text = include_str!("keys.txt");
        let lines = text.lines().filter(|l| !l.trim().is_empty() && !l.trim().starts_with('#')).count();
        assert!(lines <= MAX_KEYS);
        assert_eq!(parse_keys(text).len(), lines, "읽지 못하는 열쇠 줄이 있다");
    }

    #[test]
    fn keys_parse_all_or_nothing() {
        let (a, b, c) = (TestKey::from_seed(1), TestKey::from_seed(2), TestKey::from_seed(3));
        let two = format!("# 설명\n\n{}\n  {} 다른 설명 \n", a.public_line(), b.public_line());
        assert_eq!(parse_keys(&two), [a.public(), b.public()]);
        assert!(parse_keys("# 설명만\n").is_empty());
        assert!(parse_keys(&format!("{two}{}\n", c.public_line())).is_empty(), "셋은 받지 않는다");
        assert!(parse_keys(&format!("{}\nssh-ed25519 AAAA\n", a.public_line())).is_empty());
        assert!(parse_keys("ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAAB").is_empty());
        // 약한 열쇠(작은 차수 점: 모두 0)는 받지 않는다.
        let mut weak = Vec::new();
        put_string(&mut weak, KEY_TYPE);
        put_string(&mut weak, &[0u8; 32]);
        assert_eq!(PublicKey::parse_line(&format!("ssh-ed25519 {}", STANDARD.encode(&weak))), None);
        // 남는 바이트.
        let mut long = Vec::new();
        put_string(&mut long, KEY_TYPE);
        put_string(&mut long, a.public().0.as_bytes());
        long.push(0);
        assert_eq!(PublicKey::parse_line(&format!("ssh-ed25519 {}", STANDARD.encode(&long))), None);
    }

    /// 진짜 `ssh-keygen -Y sign`이 만든 서명(버린 열쇠)을 읽고 확인한다.
    #[test]
    fn real_ssh_keygen_signatures_verify() {
        let keys = parse_keys(REAL_KEY);
        assert_eq!(keys.len(), 1);
        for sig in [REAL_512, REAL_256] {
            assert_eq!(verify(&keys, REAL_TEXT.as_bytes(), sig), Ok(()));
            assert!(verify(&keys, format!("{REAL_TEXT} ").as_bytes(), sig).is_err(), "글이 다르면");
            assert_eq!(verify(&[], REAL_TEXT.as_bytes(), sig), Err(Rejected("모르는 열쇠")));
            assert_eq!(verify(&[TestKey::from_seed(1).public()], REAL_TEXT.as_bytes(), sig), Err(Rejected("모르는 열쇠")));
        }
        assert_eq!(verify(&keys, REAL_TEXT.as_bytes(), REAL_OTHER_NS), Err(Rejected("서명 꼴이 다름")));
        let latest = json!({ "schema": 1, "manifest": REAL_TEXT, "signature": REAL_512 }).to_string();
        let m = parse_latest(latest.as_bytes(), &keys).unwrap();
        assert_eq!(m.version, Version::parse("0.1.0-demo.9").unwrap());
        assert_eq!(m.files.len(), 3);
    }

    /// 배포가 쓰는 길 그대로 만든 `latest.json`(`scripts/update-manifest.mjs`의 make → `ssh-keygen -Y sign` → wrap, 버린 열쇠)을
    /// 읽는다. 만드는 쪽과 읽는 쪽의 꼴과 갈래 이름이 어긋나면 새 판이 아무에게도 가지 않으므로 여기서 잡는다.
    #[test]
    fn list_made_by_the_release_script_is_accepted() {
        use super::super::install::Target;
        let keys = parse_keys(include_str!("../../tests/update_samples/script-key.pub"));
        let latest = include_bytes!("../../tests/update_samples/script-latest.json");
        let m = parse_latest(latest, &keys).unwrap();
        assert_eq!(m.version, Version::parse("0.1.0-demo.3").unwrap());
        assert_eq!(m.notes, ["자동 업데이트", "오른쪽을 눌러도 글이 이어서 써집니다"]);
        assert_eq!(m.files.len(), 3);
        for t in [Target::MacosArm64, Target::Ubuntu2204Amd64, Target::Ubuntu2404Amd64] {
            assert!(m.files[t.name()].name.ends_with(t.suffix()), "{}", t.name());
        }
        assert_eq!(m.files["ubuntu24.04-amd64"].sha256, "bcdd0738722770cf6b89f3be33c1cc6a3248c533d6240543f759267be59b1404");
    }

    /// 서명 묶음의 어느 칸이 달라도 거절한다.
    #[test]
    fn altered_signature_blobs_are_rejected() {
        let key = TestKey::from_seed(7);
        let keys = [key.public()];
        let msg = b"list";
        let ok = |b: &[u8]| verify(&keys, msg, &TestKey::armor(b)).is_ok();
        let blob = key.sshsig(SIG_VERSION, NAMESPACE, b"", b"sha512", msg);
        assert!(ok(&blob));
        assert!(ok(&key.sshsig(1, NAMESPACE, b"", b"sha256", msg)));
        assert!(!ok(&key.sshsig(2, NAMESPACE, b"", b"sha512", msg)), "모르는 판");
        assert!(!ok(&key.sshsig(1, "file", b"", b"sha512", msg)), "다른 이름 공간");
        assert!(!ok(&key.sshsig(1, NAMESPACE, b"x", b"sha512", msg)), "예약 칸");
        assert!(!ok(&[&blob[..], b"\0"].concat()), "남는 바이트");
        for cut in [0, 3, 6, 9, 20, blob.len() - 1] {
            assert!(!ok(&blob[..cut]), "{cut}");
        }
        // 한 바이트만 바뀌어도(어느 자리든) 맞지 않는다.
        for i in 0..blob.len() {
            let mut b = blob.clone();
            b[i] ^= 1;
            assert!(!ok(&b), "{i}");
        }
        // 외피.
        let text = TestKey::armor(&blob);
        assert!(verify(&keys, msg, text.trim_end()).is_ok());
        for bad in [
            format!("{text}more"),
            format!(" {text}"),
            text.replace("SSH SIGNATURE", "PGP SIGNATURE"),
            text.replace('\n', "\r\n"),
            text.replacen("U1NI", "U1N!", 1),
            String::new(),
        ] {
            assert!(verify(&keys, msg, &bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn signature_is_checked_before_the_list_is_read() {
        let key = TestKey::from_seed(1);
        // 목록 글은 엉망이지만 서명이 틀린 것이 먼저다.
        let forged = json!({ "schema": 1, "manifest": "{", "signature": "x" }).to_string();
        assert_eq!(parse_latest(forged.as_bytes(), &[key.public()]), Err(Rejected("서명 외피가 다름")));
        assert_eq!(parse(&json!("{")), Err(Rejected("목록 글 꼴이 다름")));
        let other = TestKey::from_seed(2);
        let latest = latest_json(&other, &good().to_string());
        assert_eq!(parse_latest(latest.as_bytes(), &[key.public()]), Err(Rejected("모르는 열쇠")));
        // 둘 가운데 하나면 된다(열쇠를 바꾸는 동안).
        assert!(parse_latest(latest.as_bytes(), &[key.public(), other.public()]).is_ok());
        // 겉의 판과 크기.
        let v2 = latest.replacen("\"schema\":1", "\"schema\":2", 1);
        assert_eq!(parse_latest(v2.as_bytes(), &[other.public()]), Err(Rejected("모르는 목록 판")));
        let big = format!("{latest}{}", " ".repeat(MAX_LATEST_BYTES as usize));
        assert_eq!(parse_latest(big.as_bytes(), &[other.public()]), Err(Rejected("목록이 너무 큼")));
    }

    #[test]
    fn list_values_are_checked() {
        let m = parse(&good()).unwrap();
        assert_eq!(m.notes, ["한 줄"]);
        assert_eq!(m.files["macos-arm64"].bytes, 10);
        // 모르는 칸은 무시한다. SHA의 큰 글자는 작은 글자로.
        let mut v = good();
        v["later"] = json!({ "x": 1 });
        v["files"]["macos-arm64"]["later"] = json!(true);
        v["files"]["macos-arm64"]["sha256"] = json!("AB".repeat(32));
        assert_eq!(parse(&v).unwrap(), m);

        let long = "가".repeat(121);
        let bad: &[(&str, Value)] = &[
            ("/app", json!("kr.other.app")),
            ("/version", json!("1.0")),
            ("/version", json!("v1.0.0")),
            ("/version", json!("1.0.0+build")),
            ("/version", json!(1)),
            ("/published", json!("2026/12/22")),
            ("/published", json!("오늘")),
            ("/notes", json!(["1", "2", "3", "4", "5", "6"])),
            ("/notes", json!([long])),
            ("/notes", json!(["줄\n바꿈"])),
            ("/notes", json!("글")),
            ("/files", json!([])),
            ("/files/macos-arm64/name", json!("../x")),
            ("/files/macos-arm64/name", json!("..")),
            ("/files/macos-arm64/name", json!("a b")),
            ("/files/macos-arm64/name", json!("")),
            ("/files/macos-arm64/bytes", json!(0)),
            ("/files/macos-arm64/bytes", json!(-1)),
            ("/files/macos-arm64/bytes", json!(MAX_FILE_BYTES + 1)),
            ("/files/macos-arm64/sha256", json!("ab".repeat(31))),
            ("/files/macos-arm64/sha256", json!("zz".repeat(32))),
        ];
        for (at, value) in bad {
            let mut v = good();
            *v.pointer_mut(at).unwrap() = value.clone();
            assert!(parse(&v).is_err(), "{at} = {value}");
        }
        for gone in ["app", "version", "published", "notes", "files"] {
            let mut v = good();
            v.as_object_mut().unwrap().remove(gone);
            assert!(parse(&v).is_err(), "{gone} 빠짐");
        }
        // 다른 갈래의 칸이 틀려도 통째로 거절한다.
        let mut v = good();
        v["files"]["ubuntu24.04-amd64"] = json!({ "name": "/etc/x", "bytes": 1, "sha256": "ab".repeat(32) });
        assert!(parse(&v).is_err());
    }
}
