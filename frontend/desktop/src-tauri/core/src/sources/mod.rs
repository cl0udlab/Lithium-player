//! 遠端音樂來源。每個來源有自己的識別碼、憑證與連線，彼此獨立，
//! 直連 Subsonic 與 Lithium 後端可以同時存在。

pub mod lithium;
pub mod subsonic;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::audio::{HttpMedia, Media};
use crate::config::ConfigFile;
use crate::http;
use crate::secrets::SecretStore;
use lithium::Lithium;
use subsonic::{Auth, Subsonic};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Subsonic,
    Lithium,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceConfig {
    pub id: String,
    pub kind: Kind,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub auth: Auth,
}

/// 新增或更新來源時的輸入。`id` 有值代表更新。
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInput {
    pub id: Option<String>,
    pub kind: Kind,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub username: String,
    /// 密碼或 API key。更新時留空代表沿用。
    #[serde(default)]
    pub secret: String,
    #[serde(default)]
    pub auth: Auth,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceView {
    #[serde(flatten)]
    pub config: SourceConfig,
    /// 與 Lithium 後端記錄的來源識別碼相同，用來判斷兩邊是不是同一首歌
    pub identity: Option<String>,
}

pub struct Image {
    pub bytes: Vec<u8>,
    pub mime: String,
}

pub struct StreamOptions {
    pub max_bitrate: u32,
    pub format: String,
}

#[derive(Clone)]
enum Client {
    Subsonic(Arc<Subsonic>),
    Lithium(Arc<Lithium>),
}

pub struct Sources {
    agent: ureq::Agent,
    config: Arc<ConfigFile>,
    secrets: Arc<dyn SecretStore>,
    clients: Mutex<HashMap<String, Client>>,
}

impl Sources {
    pub fn new(config: Arc<ConfigFile>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            agent: http::agent(),
            config,
            secrets,
            clients: Mutex::default(),
        }
    }

    pub fn list(&self) -> Vec<SourceView> {
        self.config
            .get()
            .sources
            .into_iter()
            .map(|config| SourceView {
                identity: (config.kind == Kind::Subsonic)
                    .then(|| subsonic::identity(&config.url, &config.username)),
                config,
            })
            .collect()
    }

    /// 先確認能登入才儲存，不會讓錯誤的設定蓋掉可用的連線
    pub fn save(&self, input: SourceInput) -> Result<String, String> {
        let id = match &input.id {
            Some(id) => id.clone(),
            None => format!("{:016x}", rand::random::<u64>()),
        };
        let mut config = SourceConfig {
            id: id.clone(),
            kind: input.kind,
            name: input.name.trim().to_string(),
            url: http::normalize_base(&input.url)?,
            username: input.username.trim().to_string(),
            auth: input.auth,
        };
        if config.name.is_empty() {
            config.name = config
                .url
                .split("://")
                .nth(1)
                .unwrap_or("伺服器")
                .to_string();
        }
        let previous = self.config.get().sources.into_iter().find(|s| s.id == id);
        if input.id.is_some() && previous.is_none() {
            return Err("找不到這個來源".into());
        }
        // 只有連到同一台伺服器的同一個帳號才能沿用舊憑證，避免送到別的主機
        let same_account = previous.is_some_and(|p| {
            p.kind == config.kind && p.url == config.url && p.username == config.username
        });
        let client = match config.kind {
            Kind::Subsonic => {
                let secret = if !input.secret.is_empty() {
                    input.secret
                } else if same_account {
                    self.secrets.get(&id)?.unwrap_or_default()
                } else {
                    String::new()
                };
                if secret.is_empty() {
                    return Err("請輸入密碼或 API key".into());
                }
                let client = Subsonic::new(self.agent.clone(), config.clone(), secret.clone());
                client.call("ping", &[])?;
                self.secrets.set(&id, &secret)?;
                Client::Subsonic(Arc::new(client))
            }
            Kind::Lithium => {
                config.url = lithium::discover(&self.agent, &config.url)?;
                let client = Lithium::new(self.agent.clone(), config.clone(), self.secrets.clone());
                if !input.secret.is_empty() {
                    client.login(&input.secret)?;
                } else if same_account {
                    client.get("/user/me", &[])?;
                } else {
                    return Err("請輸入密碼".into());
                }
                Client::Lithium(Arc::new(client))
            }
        };
        self.config
            .update(|c| match c.sources.iter_mut().find(|s| s.id == id) {
                Some(existing) => *existing = config,
                None => c.sources.push(config),
            })?;
        self.clients().insert(id.clone(), client);
        Ok(id)
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        self.secrets.delete(id)?;
        self.config.update(|c| c.sources.retain(|s| s.id != id))?;
        self.clients().remove(id);
        Ok(())
    }

    fn clients(&self) -> std::sync::MutexGuard<'_, HashMap<String, Client>> {
        self.clients.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn client(&self, id: &str) -> Result<Client, String> {
        if let Some(client) = self.clients().get(id) {
            return Ok(client.clone());
        }
        let config = self
            .config
            .get()
            .sources
            .into_iter()
            .find(|s| s.id == id)
            .ok_or("找不到這個來源")?;
        let client = match config.kind {
            Kind::Subsonic => {
                let secret = self
                    .secrets
                    .get(id)?
                    .ok_or("找不到已儲存的密碼，請重新輸入")?;
                Client::Subsonic(Arc::new(Subsonic::new(self.agent.clone(), config, secret)))
            }
            Kind::Lithium => Client::Lithium(Arc::new(Lithium::new(
                self.agent.clone(),
                config,
                self.secrets.clone(),
            ))),
        };
        Ok(self
            .clients()
            .entry(id.to_string())
            .or_insert(client)
            .clone())
    }

    /// Subsonic 傳方法名稱 (`getAlbum`)，Lithium 傳路徑 (`/library/albums`)
    pub fn request(
        &self,
        id: &str,
        target: &str,
        params: &[(String, String)],
    ) -> Result<Value, String> {
        match self.client(id)? {
            Client::Subsonic(client) => client.call(target, params),
            Client::Lithium(client) => client.get(target, params),
        }
    }

    pub fn cover(&self, id: &str, cover: &str, size: u32) -> Result<Image, String> {
        match self.client(id)? {
            Client::Subsonic(client) => client.cover(cover, size),
            Client::Lithium(client) => client.cover(cover, size),
        }
    }

    pub fn media(&self, id: &str, track: &str, options: StreamOptions) -> Result<Media, String> {
        let locator = match self.client(id)? {
            Client::Subsonic(client) => client.stream(track, options),
            Client::Lithium(client) => client.stream(track)?,
        };
        HttpMedia::open(self.agent.clone(), locator)
            .map(Media::Http)
            .map_err(|e| format!("無法建立暫存檔：{e}"))
    }
}

fn read_image(mut response: ureq::http::Response<ureq::Body>) -> Result<Image, String> {
    let mime = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    if !response.status().is_success() || !mime.starts_with("image/") {
        return Err("找不到封面".into());
    }
    let bytes = response
        .body_mut()
        .with_config()
        .limit(20 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| http::describe(&e))?;
    Ok(Image { bytes, mime })
}
