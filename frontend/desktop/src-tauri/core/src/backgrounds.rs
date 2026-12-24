//! 播放畫面的自訂背景。檔案複製進資料夾，原檔搬走也不受影響。

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

pub const IMAGES: [&str; 7] = ["jpg", "jpeg", "png", "webp", "avif", "gif", "bmp"];
pub const VIDEOS: [&str; 3] = ["mp4", "webm", "m4v"];

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Background {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub path: PathBuf,
}

pub struct Backgrounds(PathBuf);

fn kind(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    if IMAGES.contains(&extension.as_str()) {
        Some("image")
    } else {
        VIDEOS.contains(&extension.as_str()).then_some("video")
    }
}

impl Backgrounds {
    pub fn open(dir: PathBuf) -> Result<Self, String> {
        fs::create_dir_all(&dir).map_err(|e| format!("無法建立背景資料夾：{e}"))?;
        Ok(Self(dir))
    }

    pub fn dir(&self) -> &Path {
        &self.0
    }

    /// 新的在前
    pub fn list(&self) -> Result<Vec<Background>, String> {
        let mut found: Vec<_> = fs::read_dir(&self.0)
            .map_err(|e| format!("無法讀取背景資料夾：{e}"))?
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                Some(Background {
                    id: entry.file_name().into_string().ok()?,
                    kind: kind(&path)?,
                    path,
                })
            })
            .collect();
        found.sort_by(|a, b| b.id.cmp(&a.id));
        Ok(found)
    }

    pub fn add(&self, source: &Path) -> Result<Background, String> {
        let kind = kind(source).ok_or("只支援 JPG、PNG、WebP、AVIF、GIF、BMP、MP4 與 WebM")?;
        let extension = source
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let id = format!("{now:020}.{extension}");
        let path = self.0.join(&id);
        // 先用不會被列出的副檔名，複製到一半失敗時不會留下壞掉的背景
        let partial = self.0.join(format!("{id}.part"));
        let copied = fs::copy(source, &partial).and_then(|_| fs::rename(&partial, &path));
        if let Err(e) = copied {
            let _ = fs::remove_file(&partial);
            return Err(format!("無法複製背景檔案：{e}"));
        }
        Ok(Background { id, kind, path })
    }

    pub fn remove(&self, id: &str) -> Result<(), String> {
        // 只刪列得出來的檔案，識別碼就不可能指到資料夾外面
        let found = self.list()?.into_iter().find(|b| b.id == id);
        let background = found.ok_or("找不到這個背景")?;
        fs::remove_file(background.path).map_err(|e| format!("無法刪除背景：{e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manages_copies() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("海.PNG");
        fs::write(&source, b"png").unwrap();
        fs::write(dir.path().join("x.txt"), b"no").unwrap();
        let store = Backgrounds::open(dir.path().join("backgrounds")).unwrap();
        let first = store.add(&source).unwrap();
        fs::remove_file(&source).unwrap();
        assert_eq!(fs::read(&first.path).unwrap(), b"png");
        assert_eq!(store.list().unwrap(), std::slice::from_ref(&first));
        assert!(store.add(&dir.path().join("x.txt")).is_err());
        assert!(store.remove("../x.txt").is_err());
        store.remove(&first.id).unwrap();
        assert!(store.list().unwrap().is_empty());
    }
}
