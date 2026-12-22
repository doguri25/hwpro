//! 시험용 서명 만들기(testkit). 고정 씨앗의 열쇠로 `latest.json`을 만든다. 배포 앱에는 들어가지 않는다.

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use ed25519_dalek::{Signer, SigningKey};

use super::manifest::{put_string, signed_bytes, PublicKey, NAMESPACE};

/// 고정 씨앗으로 만든 시험 열쇠.
pub struct TestKey(SigningKey);

impl TestKey {
    pub fn from_seed(seed: u8) -> TestKey {
        TestKey(SigningKey::from_bytes(&[seed; 32]))
    }

    fn public_blob(&self) -> Vec<u8> {
        let mut out = Vec::new();
        put_string(&mut out, b"ssh-ed25519");
        put_string(&mut out, self.0.verifying_key().as_bytes());
        out
    }

    /// `keys.txt`의 한 줄 꼴.
    pub fn public_line(&self) -> String {
        format!("ssh-ed25519 {} test", STANDARD.encode(self.public_blob()))
    }

    pub fn public(&self) -> PublicKey {
        PublicKey::parse_line(&self.public_line()).expect("시험 열쇠")
    }

    /// 칸마다 값을 정해 만든 SSHSIG 묶음(틀린 값도 그대로 넣는다). 서명은 예약 칸을 비운 바이트에 한다.
    pub fn sshsig(&self, version: u32, namespace: &str, reserved: &[u8], hash: &[u8], message: &[u8]) -> Vec<u8> {
        let mut sig = Vec::new();
        put_string(&mut sig, b"ssh-ed25519");
        let signed = signed_bytes(namespace, hash, message).expect("해시 이름");
        put_string(&mut sig, &self.0.sign(&signed).to_bytes());
        let mut out = b"SSHSIG".to_vec();
        out.extend_from_slice(&version.to_be_bytes());
        put_string(&mut out, &self.public_blob());
        put_string(&mut out, namespace.as_bytes());
        put_string(&mut out, reserved);
        put_string(&mut out, hash);
        put_string(&mut out, &sig);
        out
    }

    /// `ssh-keygen`처럼 70자마다 줄을 바꾼 외피.
    pub fn armor(blob: &[u8]) -> String {
        let text = STANDARD.encode(blob);
        let mut out = String::from("-----BEGIN SSH SIGNATURE-----\n");
        for line in text.as_bytes().chunks(70) {
            out.push_str(std::str::from_utf8(line).unwrap_or_default());
            out.push('\n');
        }
        out + "-----END SSH SIGNATURE-----\n"
    }
}

/// 목록 글에 서명한 `latest.json`.
pub fn latest_json(key: &TestKey, manifest: &str) -> String {
    let sig = TestKey::armor(&key.sshsig(1, NAMESPACE, b"", b"sha512", manifest.as_bytes()));
    serde_json::json!({ "schema": 1, "manifest": manifest, "signature": sig }).to_string()
}
