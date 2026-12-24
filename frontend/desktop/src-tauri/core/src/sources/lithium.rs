//! Lithium 後端用戶端。使用自己的登入工作階段，不影響瀏覽器裡的登入狀態。

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Image, SourceConfig, read_image};
use crate::audio::{HttpRequest, Locator};
use crate::http;
use crate::secrets::SecretStore;

type Response = ureq::http::Response<ureq::Body>;

/// 專案附的 nginx 對 /api 限制每秒 10 個請求，網頁版也共用這個額度
const SPACING: Duration = Duration::from_millis(125);
const RATE_LIMIT_RETRIES: u32 = 4;

#[derive(Clone, Default, Serialize, Deserialize)]
struct Tokens {
    access: String,
    refresh: String,
}

/// 使用者可能輸入前端網址 (API 在 /api) 或直接輸入後端網址
pub fn discover(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let mut last = None;
    for base in [url.to_string(), format!("{url}/api")] {
        match agent.get(format!("{base}/ping")).call() {
            Ok(mut response) => {
                let body: Option<Value> = response.body_mut().read_json().ok();
                if body.is_some_and(|b| b["ping"] == "pong") {
                    return Ok(base);
                }
            }
            Err(e) => last = Some(http::describe(&e)),
        }
    }
    Err(last.unwrap_or_else(|| "這個網址不是 Lithium 伺服器".into()))
}

pub struct Lithium {
    agent: ureq::Agent,
    config: SourceConfig,
    secrets: Arc<dyn SecretStore>,
    tokens: Mutex<Option<Tokens>>,
    next_slot: Mutex<Instant>,
}

impl Lithium {
    pub fn new(agent: ureq::Agent, config: SourceConfig, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            agent,
            config,
            secrets,
            tokens: Mutex::new(None),
            next_slot: Mutex::new(Instant::now()),
        }
    }

    pub fn login(&self, password: &str) -> Result<(), String> {
        let body = json!({ "username": self.config.username, "password": password });
        let mut response = self
            .agent
            .post(format!("{}/auth/login", self.config.url))
            .send_json(body)
            .map_err(|e| http::describe(&e))?;
        let reply: Value = response.body_mut().read_json().unwrap_or_default();
        if !response.status().is_success() {
            return Err(match reply["detail"].as_str() {
                Some("Invalid credentials") => "帳號或密碼錯誤".into(),
                Some(detail) => detail.to_string(),
                None => format!("伺服器回應 {}", response.status().as_u16()),
            });
        }
        let text = |key: &str| {
            reply[key]
                .as_str()
                .map(str::to_string)
                .ok_or("伺服器回應格式不正確")
        };
        self.store(Tokens {
            access: text("access_token")?,
            refresh: text("refresh_token")?,
        })
    }

    fn store(&self, tokens: Tokens) -> Result<(), String> {
        let text = serde_json::to_string(&tokens).map_err(|e| e.to_string())?;
        self.secrets.set(&self.config.id, &text)?;
        *self.tokens.lock().unwrap_or_else(|e| e.into_inner()) = Some(tokens);
        Ok(())
    }

    fn access(&self) -> Result<String, String> {
        let mut tokens = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        if tokens.is_none() {
            let saved = self
                .secrets
                .get(&self.config.id)?
                .ok_or("尚未登入，請重新輸入密碼")?;
            *tokens =
                Some(serde_json::from_str(&saved).map_err(|_| "登入資料毀損，請重新輸入密碼")?);
        }
        Ok(tokens
            .as_ref()
            .map(|t| t.access.clone())
            .unwrap_or_default())
    }

    /// 換新 access token。`rejected` 是剛被拒絕的那個，別的執行緒可能已經換好了。
    fn refresh(&self, rejected: &str) -> Result<String, String> {
        let mut guard = self.tokens.lock().unwrap_or_else(|e| e.into_inner());
        let tokens = guard.as_mut().ok_or("尚未登入")?;
        if tokens.access != rejected {
            return Ok(tokens.access.clone());
        }
        let mut response = self
            .agent
            .post(format!("{}/auth/refresh", self.config.url))
            .query("refresh_token", &tokens.refresh)
            .send_empty()
            .map_err(|e| http::describe(&e))?;
        if !response.status().is_success() {
            return Err("登入已過期，請到「來源」重新輸入密碼".into());
        }
        let reply: Value = response.body_mut().read_json().unwrap_or_default();
        tokens.access = reply["access_token"]
            .as_str()
            .ok_or("伺服器回應格式不正確")?
            .to_string();
        if let Some(refresh) = reply["refresh_token"].as_str() {
            tokens.refresh = refresh.to_string();
        }
        let text = serde_json::to_string(&tokens).map_err(|e| e.to_string())?;
        self.secrets.set(&self.config.id, &text)?;
        Ok(tokens.access.clone())
    }

    fn pace(&self) {
        let wait = {
            let mut next = self.next_slot.lock().unwrap_or_else(|e| e.into_inner());
            let slot = (*next).max(Instant::now());
            *next = slot + SPACING;
            slot.saturating_duration_since(Instant::now())
        };
        std::thread::sleep(wait);
    }

    fn send(&self, url: &str, paced: bool) -> Result<Response, String> {
        let mut access = self.access()?;
        let mut renewed = false;
        let mut limited = 0;
        loop {
            if paced {
                self.pace();
            }
            let response = self
                .agent
                .get(url)
                .header("Authorization", format!("Bearer {access}"))
                .call()
                .map_err(|e| http::describe(&e))?;
            match response.status().as_u16() {
                401 if !renewed => {
                    access = self.refresh(&access)?;
                    renewed = true;
                }
                429 if limited < RATE_LIMIT_RETRIES => {
                    limited += 1;
                    std::thread::sleep(Duration::from_millis(250 << limited));
                }
                _ => return Ok(response),
            }
        }
    }

    pub fn get(&self, path: &str, params: &[(String, String)]) -> Result<Value, String> {
        let url = self.url(path, params)?;
        let mut response = self.send(&url, true)?;
        let status = response.status();
        let body: Result<Value, _> = response
            .body_mut()
            .with_config()
            .limit(64 * 1024 * 1024)
            .read_json();
        if !status.is_success() {
            return Err(body
                .ok()
                .and_then(|b| b["detail"].as_str().map(str::to_string))
                .unwrap_or_else(|| format!("伺服器回應 {}", status.as_u16())));
        }
        body.map_err(|_| "伺服器回應格式不正確".into())
    }

    fn url(&self, path: &str, params: &[(String, String)]) -> Result<String, String> {
        if !path.starts_with('/') || path.contains(['?', '#', '\\']) || path.contains("..") {
            return Err("無效的 API 路徑".into());
        }
        let query = http::query(params);
        let mark = if query.is_empty() { "" } else { "?" };
        Ok(format!("{}{path}{mark}{query}", self.config.url))
    }

    pub fn cover(&self, cover: &str, size: u32) -> Result<Image, String> {
        let cover = cover.strip_prefix("/api").unwrap_or(cover);
        let url = if cover.starts_with("/subsonic/") {
            format!("{}{cover}", self.config.url)
        } else {
            let params = [
                ("image_id".into(), cover.into()),
                ("image_size".into(), size.to_string()),
            ];
            self.url("/file/image", &params)?
        };
        // 封面在 nginx 有獨立規則，不佔 API 額度
        read_image(self.send(&url, false)?)
    }

    /// `track` 是 "music-12" 或 "stream-34"：兩張表的 ID 會重複，必須帶上種類
    pub fn stream(self: &Arc<Self>, track: &str) -> Result<Arc<dyn Locator>, String> {
        let (kind, id) = track
            .split_once('-')
            .filter(|(kind, id)| matches!(*kind, "music" | "stream") && id.parse::<u64>().is_ok())
            .ok_or("無效的曲目")?;
        Ok(Arc::new(Stream {
            url: format!("{}/stream/{kind}/{id}", self.config.url),
            client: self.clone(),
            used: Mutex::default(),
        }))
    }
}

struct Stream {
    client: Arc<Lithium>,
    url: String,
    used: Mutex<String>,
}

impl Locator for Stream {
    fn request(&self, renew: bool) -> Result<HttpRequest, String> {
        let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        *used = if renew {
            self.client.refresh(&used)?
        } else {
            self.client.access()?
        };
        self.client.pace();
        Ok(HttpRequest {
            url: self.url.clone(),
            headers: vec![("Authorization".into(), format!("Bearer {used}"))],
        })
    }
}
