use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use serde::{Deserialize, Serialize};

use crate::audio::AudioSettings;
use crate::sources::SourceConfig;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub sources: Vec<SourceConfig>,
    pub audio: AudioSettings,
}

pub struct ConfigFile {
    path: PathBuf,
    current: Mutex<Config>,
}

impl ConfigFile {
    pub fn load(dir: &Path) -> Result<Self, String> {
        fs::create_dir_all(dir).map_err(|e| format!("無法建立設定資料夾：{e}"))?;
        let path = dir.join("config.json");
        let current = match fs::read_to_string(&path) {
            Ok(text) => serde_json::from_str(&text).unwrap_or_else(|_| {
                // 壞掉的設定檔留著備查，不要直接蓋掉
                let _ = fs::rename(&path, dir.join("config.broken.json"));
                Config::default()
            }),
            Err(_) => Config::default(),
        };
        Ok(Self {
            path,
            current: Mutex::new(current),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Config> {
        self.current.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self) -> Config {
        self.lock().clone()
    }

    pub fn update(&self, change: impl FnOnce(&mut Config)) -> Result<(), String> {
        let mut current = self.lock();
        let mut next = current.clone();
        change(&mut next);
        let text = serde_json::to_string_pretty(&next).map_err(|e| e.to_string())?;
        let temporary = self.path.with_extension("tmp");
        fs::write(&temporary, text)
            .and_then(|_| fs::rename(&temporary, &self.path))
            .map_err(|e| format!("無法儲存設定：{e}"))?;
        *current = next;
        Ok(())
    }
}
