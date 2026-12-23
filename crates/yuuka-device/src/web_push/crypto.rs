//! Web Push の暗号処理。通知の暗号化（RFC 8291・aes128gcm = RFC 8188）と、サーバーの署名（VAPID・RFC 8292）。
//!
//! どちらも `ring`（rustls と同じ実装）だけで組み立てる。OpenSSL に依存する Web Push 用クレートは使わない。

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use reqwest::Url;
use ring::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_128_GCM, NONCE_LEN};
use ring::agreement::{agree_ephemeral, EphemeralPrivateKey, UnparsedPublicKey, ECDH_P256};
use ring::hkdf::{KeyType, Prk, Salt, HKDF_SHA256};
use ring::rand::{SecureRandom as _, SystemRandom};
use ring::signature::{EcdsaKeyPair, KeyPair as _, ECDSA_P256_SHA256_FIXED_SIGNING};
use serde_json::json;

/// 非圧縮形式の P-256 公開鍵の長さ（先頭 0x04 + X + Y）。
const PUBLIC_KEY_LEN: usize = 65;
/// 購読の `auth`（共有の値）の長さ（RFC 8291 §3.2）。
const AUTH_LEN: usize = 16;
/// 本文ごとの salt の長さ（RFC 8188 §2.1）。
const SALT_LEN: usize = 16;
/// レコード長。プッシュサービスは 4096 バイトまでの本文しか受け付けない（RFC 8030 §7.2）。
const RECORD_SIZE: u32 = 4096;
/// 1 通に載せられる平文の上限（4096 − ヘッダー 86 − 区切り 1 − 認証タグ 16）。
pub(super) const MAX_PLAINTEXT_LEN: usize = 3993;
/// VAPID の署名の有効期間（秒）。RFC 8292 の上限は 24 時間。
const VAPID_TTL_SECS: u64 = 12 * 60 * 60;

/// 購読の鍵（ブラウザの `PushSubscription.getKey()`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ClientKeys {
    p256dh: Vec<u8>,
    auth: Vec<u8>,
}

impl ClientKeys {
    /// base64url の文字列から読む。長さか形式が違えば `None`。
    pub(super) fn parse(p256dh: &str, auth: &str) -> Option<Self> {
        let decode = |v: &str| URL_SAFE_NO_PAD.decode(v.trim().trim_end_matches('=')).ok();
        let (p256dh, auth) = (decode(p256dh)?, decode(auth)?);
        let valid = p256dh.len() == PUBLIC_KEY_LEN
            && p256dh.first() == Some(&0x04)
            && auth.len() == AUTH_LEN;
        valid.then_some(Self { p256dh, auth })
    }
}

/// `plaintext` を購読の鍵で暗号化し、そのまま POST できる本文にする。
///
/// # Errors
/// 平文が長すぎる・公開鍵が曲線上の点でない・乱数を得られないとき。
pub(super) fn encrypt(keys: &ClientKeys, plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let rng = SystemRandom::new();
    let mut salt = [0u8; SALT_LEN];
    rng.fill(&mut salt)
        .map_err(|_| "乱数を得られません".to_owned())?;
    let private = EphemeralPrivateKey::generate(&ECDH_P256, &rng)
        .map_err(|_| "一時鍵を作れません".to_owned())?;
    let public = private
        .compute_public_key()
        .map_err(|_| "一時鍵を作れません".to_owned())?;
    let peer = UnparsedPublicKey::new(&ECDH_P256, keys.p256dh.as_slice());
    agree_ephemeral(private, &peer, |secret| {
        seal(secret, public.as_ref(), keys, &salt, plaintext)
    })
    .map_err(|_| "購読の公開鍵が正しくありません".to_owned())?
}

/// 共有秘密から鍵を導き、`aes128gcm` の 1 レコードの本文を組み立てる（RFC 8291 §3.4）。
fn seal(
    ecdh_secret: &[u8],
    server_public: &[u8],
    keys: &ClientKeys,
    salt: &[u8; SALT_LEN],
    plaintext: &[u8],
) -> Result<Vec<u8>, String> {
    if plaintext.len() > MAX_PLAINTEXT_LEN {
        return Err("通知が長すぎます".to_owned());
    }
    let prk_key = Salt::new(HKDF_SHA256, &keys.auth).extract(ecdh_secret);
    let ikm: [u8; 32] = expand(
        &prk_key,
        &[
            b"WebPush: info\0".as_slice(),
            keys.p256dh.as_slice(),
            server_public,
        ],
    )?;
    let prk = Salt::new(HKDF_SHA256, salt).extract(&ikm);
    let cek: [u8; 16] = expand(&prk, &[b"Content-Encoding: aes128gcm\0".as_slice()])?;
    let nonce: [u8; NONCE_LEN] = expand(&prk, &[b"Content-Encoding: nonce\0".as_slice()])?;

    // 最後のレコードの区切りは 0x02（詰め物は付けない）。
    let mut record = plaintext.to_vec();
    record.push(0x02);
    let key = UnboundKey::new(&AES_128_GCM, &cek)
        .map(LessSafeKey::new)
        .map_err(|_| "暗号化の鍵を作れません".to_owned())?;
    // 鍵は salt と一時鍵から 1 通ごとに作るので、nonce が同じ鍵で使い回されることはない。
    key.seal_in_place_append_tag(
        Nonce::assume_unique_for_key(nonce),
        Aad::empty(),
        &mut record,
    )
    .map_err(|_| "暗号化できません".to_owned())?;

    let key_len = u8::try_from(server_public.len()).map_err(|_| "一時鍵が長すぎます".to_owned())?;
    let mut body = Vec::with_capacity(SALT_LEN + 5 + server_public.len() + record.len());
    body.extend_from_slice(salt);
    body.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    body.push(key_len);
    body.extend_from_slice(server_public);
    body.extend_from_slice(&record);
    Ok(body)
}

/// HKDF-Expand の出力の長さ。
struct OutputLen(usize);

impl KeyType for OutputLen {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand<const N: usize>(prk: &Prk, info: &[&[u8]]) -> Result<[u8; N], String> {
    let mut out = [0u8; N];
    prk.expand(info, OutputLen(N))
        .and_then(|okm| okm.fill(&mut out))
        .map_err(|_| "鍵を導出できません".to_owned())?;
    Ok(out)
}

/// サーバーの VAPID 鍵。
pub(super) struct VapidKey {
    pair: EcdsaKeyPair,
    /// 公開鍵（base64url）。ブラウザの `applicationServerKey` に渡す。
    public_key: String,
}

impl VapidKey {
    /// 新しい鍵を PKCS#8（DER）で作る。
    ///
    /// # Errors
    /// 乱数を得られないとき。
    pub(super) fn generate_pkcs8() -> Result<Vec<u8>, String> {
        EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, &SystemRandom::new())
            .map(|doc| doc.as_ref().to_vec())
            .map_err(|_| "VAPID の鍵を作れません".to_owned())
    }

    /// PKCS#8（DER）から読む。
    ///
    /// # Errors
    /// P-256 の PKCS#8 でないとき。
    pub(super) fn from_pkcs8(der: &[u8]) -> Result<Self, String> {
        let pair =
            EcdsaKeyPair::from_pkcs8(&ECDSA_P256_SHA256_FIXED_SIGNING, der, &SystemRandom::new())
                .map_err(|_| "VAPID の鍵の形式が違います".to_owned())?;
        let public_key = URL_SAFE_NO_PAD.encode(pair.public_key().as_ref());
        Ok(Self { pair, public_key })
    }

    /// 公開鍵（base64url）。
    pub(super) fn public_key(&self) -> &str {
        &self.public_key
    }

    /// `endpoint` への送信に付ける `Authorization` ヘッダー（RFC 8292 §3）。`now` は UNIX 秒。
    ///
    /// # Errors
    /// 署名できないとき。
    pub(super) fn authorization(
        &self,
        endpoint: &Url,
        subject: &str,
        now: u64,
    ) -> Result<String, String> {
        let header = URL_SAFE_NO_PAD.encode(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = json!({
            "aud": endpoint.origin().ascii_serialization(),
            "exp": now + VAPID_TTL_SECS,
            "sub": subject,
        });
        let message = format!("{header}.{}", URL_SAFE_NO_PAD.encode(claims.to_string()));
        let signature = self
            .pair
            .sign(&SystemRandom::new(), message.as_bytes())
            .map_err(|_| "VAPID の署名ができません".to_owned())?;
        Ok(format!(
            "vapid t={message}.{}, k={}",
            URL_SAFE_NO_PAD.encode(signature.as_ref()),
            self.public_key
        ))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;
    use ring::signature::{UnparsedPublicKey as VerifyKey, ECDSA_P256_SHA256_FIXED};

    const UA_PUBLIC: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";

    fn b64(v: &str) -> Vec<u8> {
        URL_SAFE_NO_PAD.decode(v).unwrap()
    }

    /// RFC 8291 付録 A の例と同じ本文になる。
    #[test]
    fn seal_matches_the_rfc8291_example() {
        let keys = ClientKeys::parse(UA_PUBLIC, AUTH).unwrap();
        let salt: [u8; SALT_LEN] = b64("DGv6ra1nlYgDCS1FRnbzlw").try_into().unwrap();
        let body = seal(
            &b64("kyrL1jIIOHEzg3sM2ZWRHDRB62YACZhhSlknJ672kSs"),
            &b64("BP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A8"),
            &keys,
            &salt,
            b"When I grow up, I want to be a watermelon",
        )
        .unwrap();
        assert_eq!(
            URL_SAFE_NO_PAD.encode(body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn encrypted_bodies_fit_in_one_record() {
        let keys = ClientKeys::parse(UA_PUBLIC, AUTH).unwrap();
        let body = encrypt(&keys, &[b'x'; MAX_PLAINTEXT_LEN]).unwrap();
        assert_eq!(body.len(), 4096);
        assert!(encrypt(&keys, &[b'x'; MAX_PLAINTEXT_LEN + 1]).is_err());
        // salt と一時鍵は 1 通ごとに変わる。
        assert_ne!(encrypt(&keys, b"a").unwrap(), encrypt(&keys, b"a").unwrap());
    }

    #[test]
    fn broken_client_keys_are_rejected() {
        assert!(ClientKeys::parse(UA_PUBLIC, "short").is_none());
        assert!(ClientKeys::parse("!!!", AUTH).is_none());
        assert!(ClientKeys::parse(&format!("{UA_PUBLIC}="), &format!("{AUTH}==")).is_some());
        // 長さは合っていても曲線上の点でなければ暗号化できない。
        let mut point = vec![0x04];
        point.extend_from_slice(&[1u8; 64]);
        let keys = ClientKeys::parse(&URL_SAFE_NO_PAD.encode(point), AUTH).unwrap();
        assert!(encrypt(&keys, b"a").is_err());
    }

    #[test]
    fn vapid_header_is_signed_for_the_endpoint_origin() {
        let key = VapidKey::from_pkcs8(&VapidKey::generate_pkcs8().unwrap()).unwrap();
        let endpoint = Url::parse("https://push.example:8443/send/abc?x=1").unwrap();
        let header = key
            .authorization(&endpoint, "https://yuuka.example", 1_000)
            .unwrap();
        let (token, public) = header
            .strip_prefix("vapid t=")
            .unwrap()
            .split_once(", k=")
            .unwrap();
        assert_eq!(public, key.public_key());
        let (message, signature) = token.rsplit_once('.').unwrap();
        VerifyKey::new(&ECDSA_P256_SHA256_FIXED, b64(public))
            .verify(message.as_bytes(), &b64(signature))
            .unwrap();
        let claims: serde_json::Value =
            serde_json::from_slice(&b64(message.split_once('.').unwrap().1)).unwrap();
        assert_eq!(
            claims,
            json!({ "aud": "https://push.example:8443", "exp": 1_000 + VAPID_TTL_SECS, "sub": "https://yuuka.example" })
        );
        assert!(VapidKey::from_pkcs8(b"broken").is_err());
    }
}
