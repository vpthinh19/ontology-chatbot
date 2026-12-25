//! Kiểm chữ ký OIDC mà Pub/Sub gắn vào mỗi lần gọi (JWT, RS256, khoá công khai của Google).

use std::time::{Duration, Instant};

use aws_lc_rs::signature::{RSA_PKCS1_2048_8192_SHA256, RsaPublicKeyComponents};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::Client;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;

const KEYS_URL: &str = "https://www.googleapis.com/oauth2/v3/certs";
const ISSUERS: &[&str] = &["https://accounts.google.com", "accounts.google.com"];
const KEYS_LIFETIME: Duration = Duration::from_secs(3600);
/// Độ lệch đồng hồ cho phép, tính bằng giây.
const LEEWAY: i64 = 30;

pub struct OidcVerifier {
    http: Client,
    audience: String,
    /// Tài khoản dịch vụ được phép gọi.
    email: String,
    keys: Mutex<Option<(KeySet, Instant)>>,
}

#[derive(Clone, Deserialize)]
struct KeySet {
    keys: Vec<Key>,
}

/// Khoá công khai RSA dạng JWK; `n`, `e` mã hoá base64url.
#[derive(Clone, Deserialize)]
struct Key {
    kid: String,
    n: String,
    e: String,
}

#[derive(Deserialize)]
struct Header {
    alg: String,
    kid: String,
}

#[derive(Deserialize)]
struct Claims {
    iss: String,
    aud: String,
    exp: i64,
    email: String,
    #[serde(default)]
    email_verified: bool,
}

impl OidcVerifier {
    pub fn new(http: Client, audience: &str, email: &str) -> Self {
        Self { http, audience: audience.into(), email: email.into(), keys: Mutex::default() }
    }

    /// `now`: giây Unix.
    pub async fn verify(&self, token: &str, now: i64) -> bool {
        match self.keys().await {
            Ok(keys) => self.check(token, &keys, now).is_some(),
            Err(error) => {
                tracing::warn!(%error, "không tải được khoá công khai của Google");
                false
            }
        }
    }

    async fn keys(&self) -> Result<KeySet, reqwest::Error> {
        let mut keys = self.keys.lock().await;
        if let Some((keys, read_at)) = &*keys
            && read_at.elapsed() < KEYS_LIFETIME
        {
            return Ok(keys.clone());
        }
        let fresh: KeySet = self.http.get(KEYS_URL).send().await?.error_for_status()?.json().await?;
        *keys = Some((fresh.clone(), Instant::now()));
        Ok(fresh)
    }

    fn check(&self, token: &str, keys: &KeySet, now: i64) -> Option<()> {
        let (signed, signature) = token.rsplit_once('.')?;
        let (header, claims) = signed.split_once('.')?;
        let header: Header = decode(header)?;
        let key = keys.keys.iter().find(|key| key.kid == header.kid && header.alg == "RS256")?;
        let bytes = |text: &str| URL_SAFE_NO_PAD.decode(text).ok();
        let public = RsaPublicKeyComponents { n: bytes(&key.n)?, e: bytes(&key.e)? };
        public.verify(&RSA_PKCS1_2048_8192_SHA256, signed.as_bytes(), &bytes(signature)?).ok()?;

        let claims: Claims = decode(claims)?;
        let valid = ISSUERS.contains(&claims.iss.as_str())
            && claims.aud == self.audience
            && claims.exp + LEEWAY > now
            && claims.email == self.email
            && claims.email_verified;
        valid.then_some(())
    }
}

fn decode<T: DeserializeOwned>(part: &str) -> Option<T> {
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(part).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::rsa::{KeyPair, KeySize};
    use aws_lc_rs::signature::{KeyPair as _, RSA_PKCS1_SHA256};
    use serde_json::{Value, json};

    use super::*;

    const NOW: i64 = 1_800_000_000;

    fn sign(pair: &KeyPair, claims: &Value) -> String {
        let encode = |value: &Value| URL_SAFE_NO_PAD.encode(value.to_string());
        let signed = format!("{}.{}", encode(&json!({"alg": "RS256", "kid": "k1"})), encode(claims));
        let mut signature = vec![0; pair.public_modulus_len()];
        pair.sign(&RSA_PKCS1_SHA256, &SystemRandom::new(), signed.as_bytes(), &mut signature).unwrap();
        format!("{signed}.{}", URL_SAFE_NO_PAD.encode(signature))
    }

    #[test]
    fn only_a_fresh_token_signed_for_this_service_is_accepted() {
        let pair = KeyPair::generate(KeySize::Rsa2048).unwrap();
        let public = pair.public_key();
        let part = |bytes: &[u8]| URL_SAFE_NO_PAD.encode(bytes);
        let key = Key {
            kid: "k1".into(),
            n: part(public.modulus().big_endian_without_leading_zero()),
            e: part(public.exponent().big_endian_without_leading_zero()),
        };
        let keys = KeySet { keys: vec![key] };
        let verifier = OidcVerifier::new(Client::new(), "https://dich-vu/events", "push@du-an");
        let good = json!({
            "iss": "https://accounts.google.com", "aud": "https://dich-vu/events",
            "exp": NOW + 60, "email": "push@du-an", "email_verified": true,
        });
        assert!(verifier.check(&sign(&pair, &good), &keys, NOW).is_some());

        for (claim, value) in [
            ("aud", json!("https://noi-khac")),
            ("exp", json!(NOW - 60)),
            ("email", json!("la@du-an")),
            ("iss", json!("https://noi-khac")),
            ("email_verified", json!(false)),
        ] {
            let mut claims = good.clone();
            claims[claim] = value;
            assert!(verifier.check(&sign(&pair, &claims), &keys, NOW).is_none(), "{claim}");
        }
        let other = KeyPair::generate(KeySize::Rsa2048).unwrap();
        assert!(verifier.check(&sign(&other, &good), &keys, NOW).is_none());
        assert!(verifier.check("a.b", &keys, NOW).is_none());
    }
}
