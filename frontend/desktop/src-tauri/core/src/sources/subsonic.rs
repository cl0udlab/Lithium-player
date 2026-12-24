//! Subsonic / OpenSubsonic 用戶端，直接連伺服器，不經過 Lithium 後端。

use std::sync::Arc;

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::Sha256;

use super::{Image, SourceConfig, StreamOptions, read_image};
use crate::audio::{HttpRequest, Locator};
use crate::http;

const API_VERSION: &str = "1.16.1";
/// 與後端的 "LithiumPlayer" 區分，伺服器才會當成不同的播放器
const CLIENT: &str = "LithiumDesktop";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Auth {
    /// MD5(密碼 + salt)，密碼不會直接送出
    #[default]
    Token,
    /// 舊式密碼參數，給不支援 token 的伺服器 (例如 LDAP 帳號)
    Password,
    /// OpenSubsonic apiKeyAuthentication 擴充
    ApiKey,
}

fn hex(bytes: impl AsRef<[u8]>) -> String {
    bytes.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// 演算法與 `backend/src/core/subsonic.py` 的 `Connection.identity` 相同
pub fn identity(url: &str, username: &str) -> String {
    hex(Sha256::digest(format!("{url}\n{username}")))
}

fn explain(code: i64, message: &str) -> String {
    match code {
        40 => "帳號或密碼錯誤".into(),
        41 => "伺服器不支援 token 驗證，請把驗證方式改成「密碼」".into(),
        42 => "伺服器不支援這種驗證方式".into(),
        43 => "伺服器收到互相衝突的驗證資訊".into(),
        44 => "API key 無效".into(),
        50 => "這個帳號沒有權限執行此操作".into(),
        70 => "伺服器找不到要求的內容".into(),
        _ if message.is_empty() => format!("Subsonic 錯誤（代碼 {code}）"),
        _ => format!("Subsonic 錯誤：{message}"),
    }
}

/// 從串流端點回傳的 JSON 找出錯誤訊息
pub fn error_message(body: &str) -> Option<String> {
    let body: Value = serde_json::from_str(body).ok()?;
    let error = body.get("subsonic-response")?.get("error")?;
    Some(explain(
        error.get("code").and_then(Value::as_i64).unwrap_or(0),
        error
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default(),
    ))
}

pub struct Subsonic {
    agent: ureq::Agent,
    config: SourceConfig,
    secret: String,
}

impl Subsonic {
    pub fn new(agent: ureq::Agent, config: SourceConfig, secret: String) -> Self {
        Self {
            agent,
            config,
            secret,
        }
    }

    fn credentials(&self) -> Vec<(String, String)> {
        let user = || ("u".to_string(), self.config.username.clone());
        match self.config.auth {
            Auth::Token => {
                let salt = format!("{:032x}", rand::random::<u128>());
                let token = hex(Md5::digest(format!("{}{salt}", self.secret)));
                vec![user(), ("t".into(), token), ("s".into(), salt)]
            }
            Auth::Password => vec![user(), ("p".into(), format!("enc:{}", hex(&self.secret)))],
            // 規格規定使用 apiKey 時不能帶 u
            Auth::ApiKey => vec![("apiKey".into(), self.secret.clone())],
        }
    }

    fn url(&self, method: &str, params: &[(String, String)]) -> String {
        let mut all = self.credentials();
        all.extend([
            ("v".into(), API_VERSION.into()),
            ("c".into(), CLIENT.into()),
            ("f".into(), "json".into()),
        ]);
        all.extend_from_slice(params);
        format!("{}/rest/{method}?{}", self.config.url, http::query(&all))
    }

    pub fn call(&self, method: &str, params: &[(String, String)]) -> Result<Value, String> {
        if method.is_empty() || !method.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Err("無效的 API 方法".into());
        }
        let mut response = self
            .agent
            .get(self.url(method, params))
            .call()
            .map_err(|e| http::describe(&e))?;
        let status = response.status();
        let body: Result<Value, _> = response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_json();
        let Some(Value::Object(mut reply)) = body
            .ok()
            .and_then(|mut b| b.get_mut("subsonic-response").map(Value::take))
        else {
            return Err(if status.is_success() {
                "這個網址不是 Subsonic 伺服器".into()
            } else {
                format!("伺服器回應 {}", status.as_u16())
            });
        };
        if reply.get("status").and_then(Value::as_str) != Some("ok") {
            let error = reply.remove("error").unwrap_or_default();
            return Err(explain(
                error.get("code").and_then(Value::as_i64).unwrap_or(0),
                error
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or_default(),
            ));
        }
        Ok(Value::Object(reply))
    }

    pub fn cover(&self, id: &str, size: u32) -> Result<Image, String> {
        let params = [("id".into(), id.into()), ("size".into(), size.to_string())];
        let response = self
            .agent
            .get(self.url("getCoverArt", &params))
            .call()
            .map_err(|e| http::describe(&e))?;
        read_image(response)
    }

    pub fn stream(self: &Arc<Self>, track: &str, options: StreamOptions) -> Arc<dyn Locator> {
        let mut params = vec![("id".to_string(), track.to_string())];
        if options.max_bitrate == 0 {
            params.push(("format".into(), "raw".into()));
        } else {
            params.push(("maxBitRate".into(), options.max_bitrate.to_string()));
            params.push(("format".into(), options.format));
        }
        Arc::new(Stream {
            client: self.clone(),
            params,
        })
    }
}

struct Stream {
    client: Arc<Subsonic>,
    params: Vec<(String, String)>,
}

impl Locator for Stream {
    fn request(&self, _renew: bool) -> Result<HttpRequest, String> {
        Ok(HttpRequest {
            url: self.client.url("stream", &self.params),
            headers: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::Kind;

    fn client(auth: Auth) -> Subsonic {
        let config = SourceConfig {
            id: "a".into(),
            kind: Kind::Subsonic,
            name: String::new(),
            url: "https://music.example.com".into(),
            username: "me".into(),
            auth,
        };
        Subsonic::new(http::agent(), config, "sesame".into())
    }

    #[test]
    fn identity_matches_backend() {
        // python: hashlib.sha256(b"https://music.example.com\nme").hexdigest()
        assert_eq!(
            identity("https://music.example.com", "me"),
            "6245333ba74c9c8c905086803fc9a379638ff28a97ad1f80a91f0dd0c5431eb2"
        );
    }

    #[test]
    fn token_auth_never_sends_the_password() {
        let url = client(Auth::Token).url("ping", &[]);
        assert!(!url.contains("sesame") && url.contains("u=me") && url.contains("&t="));
        assert_ne!(url, client(Auth::Token).url("ping", &[]), "每次請求換 salt");
    }

    #[test]
    fn other_auth_modes() {
        assert!(
            client(Auth::Password)
                .url("ping", &[])
                .contains("p=enc%3A736573616d65")
        );
        let url = client(Auth::ApiKey).url("ping", &[]);
        assert!(url.contains("apiKey=sesame") && !url.contains("u=me"));
    }

    #[test]
    fn rejects_path_tricks() {
        assert!(client(Auth::Token).call("../admin", &[]).is_err());
    }
}
