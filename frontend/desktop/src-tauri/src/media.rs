//! 作業系統的媒體控制：鍵盤媒體鍵、耳機按鈕與系統的「正在播放」面板。
//!
//! 聲音不是由 WebView 播放，瀏覽器的 Media Session 不會生效，必須自己向系統註冊。

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use souvlaki::{
    MediaControlEvent, MediaControls, MediaMetadata, MediaPlayback, MediaPosition, PlatformConfig,
    SeekDirection,
};
use tauri::{AppHandle, Emitter, Manager};

use crate::AppState;

const COVER_SIZE: u32 = 512;
const SEEK_STEP: f64 = 10.0;
/// 沒有封面時顯示程式圖示，否則會留著上一首的圖
const ICON: &[u8] = include_bytes!("../icons/128x128@2x.png");

#[derive(Clone, Deserialize)]
pub struct NowPlaying {
    title: String,
    artist: String,
    album: String,
    cover: Option<Cover>,
}

#[derive(Clone, Deserialize)]
#[serde(untagged)]
enum Cover {
    Source { source: String, id: String },
    Url { url: String },
}

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Status {
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
}

/// 傳給前端的動作。佇列由前端管理，所以由前端決定怎麼處理。
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "action", rename_all = "camelCase")]
enum Action {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
    SeekBy { seconds: f64 },
    SeekTo { seconds: f64 },
}

enum Message {
    Track(u64, Option<NowPlaying>),
    CoverUrl(u64, String),
    CoverImage(u64, Vec<u8>),
    Status(Status),
}

pub struct MediaSession {
    sender: Sender<Message>,
    serial: AtomicU64,
}

fn action(event: MediaControlEvent) -> Option<Action> {
    let signed = |direction, seconds: f64| match direction {
        SeekDirection::Forward => seconds,
        SeekDirection::Backward => -seconds,
    };
    Some(match event {
        MediaControlEvent::Play => Action::Play,
        // 停止也當成暫停，再按播放才能接著聽
        MediaControlEvent::Pause | MediaControlEvent::Stop => Action::Pause,
        MediaControlEvent::Toggle => Action::Toggle,
        MediaControlEvent::Next => Action::Next,
        MediaControlEvent::Previous => Action::Previous,
        MediaControlEvent::Seek(direction) => Action::SeekBy {
            seconds: signed(direction, SEEK_STEP),
        },
        MediaControlEvent::SeekBy(direction, by) => Action::SeekBy {
            seconds: signed(direction, by.as_secs_f64()),
        },
        MediaControlEvent::SetPosition(MediaPosition(at)) => Action::SeekTo {
            seconds: at.as_secs_f64(),
        },
        _ => return None,
    })
}

fn seconds(value: f64) -> Duration {
    Duration::try_from_secs_f64(value).unwrap_or_default()
}

fn file_url(path: &Path) -> String {
    // Windows 只接受反斜線，重組一次讓分隔符號一致
    let path: PathBuf = path.components().collect();
    format!("file://{}", path.display())
}

/// 系統面板靠這個識別碼找到開始功能表的捷徑，才會顯示程式名稱與圖示
#[cfg(windows)]
fn identify(id: &str) {
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    // SAFETY: 只傳入以零結尾、呼叫期間有效的字串
    let _ = unsafe { SetCurrentProcessExplicitAppUserModelID(&windows::core::HSTRING::from(id)) };
}

impl MediaSession {
    pub fn start(app: &AppHandle, covers: PathBuf) -> Self {
        #[cfg(windows)]
        identify(&app.config().identifier);
        let (sender, receiver) = channel();
        let app = app.clone();
        // 載入封面檔會等待系統，不能放在介面執行緒
        std::thread::spawn(move || Worker::new(app, covers).run(receiver));
        Self {
            sender,
            serial: AtomicU64::new(0),
        }
    }

    pub fn set_status(&self, status: Status) {
        let _ = self.sender.send(Message::Status(status));
    }

    pub fn set_track(&self, app: &AppHandle, track: Option<NowPlaying>) {
        let serial = self.serial.fetch_add(1, Ordering::Relaxed) + 1;
        let cover = track.as_ref().and_then(|t| t.cover.clone());
        let _ = self.sender.send(Message::Track(serial, track));
        match cover {
            Some(Cover::Url { url }) if url.starts_with("http") => {
                let _ = self.sender.send(Message::CoverUrl(serial, url));
            }
            Some(Cover::Source { source, id }) => {
                let (app, sender) = (app.clone(), self.sender.clone());
                std::thread::spawn(move || {
                    // 封面網址帶有登入憑證，不能交給系統，先下載成檔案
                    let state = app.state::<AppState>();
                    let Ok(image) = crate::load_cover(&state, &source, &id, COVER_SIZE) else {
                        return;
                    };
                    let _ = sender.send(Message::CoverImage(serial, image.bytes));
                });
            }
            _ => {}
        }
    }
}

struct Worker {
    app: AppHandle,
    covers: PathBuf,
    /// 有歌曲時才註冊，否則系統面板會出現空白的項目
    controls: Option<MediaControls>,
    serial: u64,
    track: Option<NowPlaying>,
    cover: String,
    status: Status,
}

impl Worker {
    fn new(app: AppHandle, covers: PathBuf) -> Self {
        // 上次留下的封面不再需要
        let _ = fs::remove_dir_all(&covers);
        let _ = fs::create_dir_all(&covers);
        let _ = fs::write(covers.join("icon.png"), ICON);
        Self {
            cover: file_url(&covers.join("icon.png")),
            app,
            covers,
            controls: None,
            serial: 0,
            track: None,
            status: Status::default(),
        }
    }

    fn run(mut self, messages: Receiver<Message>) {
        for message in messages {
            // 媒體控制壞掉不該影響播放，記下來就好
            if let Err(e) = self.handle(message) {
                eprintln!("系統媒體控制：{e}");
            }
        }
    }

    fn handle(&mut self, message: Message) -> Result<(), String> {
        match message {
            Message::Track(serial, track) => {
                self.serial = serial;
                self.cover = file_url(&self.covers.join("icon.png"));
                self.track = track;
                if self.track.is_none() {
                    // 放掉就會向系統取消註冊
                    self.controls = None;
                    return Ok(());
                }
                if self.controls.is_none() {
                    self.controls = Some(self.connect()?);
                    self.show_status()?;
                }
                self.show_track()
            }
            Message::CoverUrl(serial, url) if serial == self.serial => {
                self.cover = url;
                self.show_track()
            }
            Message::CoverImage(serial, bytes) if serial == self.serial => {
                // 系統可能還在讀上一張，每首歌用不同的檔名
                let path = self.covers.join(format!("{serial}.img"));
                fs::write(&path, bytes).map_err(|e| e.to_string())?;
                self.cover = file_url(&path);
                self.show_track()?;
                for entry in fs::read_dir(&self.covers).into_iter().flatten().flatten() {
                    let old = entry.path();
                    if old != path && old.extension().is_some_and(|e| e == "img") {
                        let _ = fs::remove_file(old);
                    }
                }
                Ok(())
            }
            Message::CoverUrl(..) | Message::CoverImage(..) => Ok(()),
            Message::Status(status) => {
                let resized = status.duration != self.status.duration;
                self.status = status;
                if resized {
                    self.show_track()?;
                }
                self.show_status()
            }
        }
    }

    fn connect(&self) -> Result<MediaControls, String> {
        #[cfg(windows)]
        let hwnd = {
            let window = self.app.get_webview_window("main").ok_or("沒有主視窗")?;
            Some(window.hwnd().map_err(|e| e.to_string())?.0)
        };
        #[cfg(not(windows))]
        let hwnd = None;
        let mut controls = MediaControls::new(PlatformConfig {
            display_name: "Lithium Player",
            dbus_name: "lithium_player",
            hwnd,
        })
        .map_err(|e| e.to_string())?;
        let app = self.app.clone();
        controls
            .attach(move |event| {
                if let Some(action) = action(event) {
                    let _ = app.emit("media", action);
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(controls)
    }

    fn show_track(&mut self) -> Result<(), String> {
        let (Some(controls), Some(track)) = (&mut self.controls, &self.track) else {
            return Ok(());
        };
        let metadata = MediaMetadata {
            title: Some(&track.title),
            artist: Some(&track.artist),
            album: Some(&track.album),
            cover_url: Some(&self.cover),
            duration: Some(seconds(self.status.duration)),
        };
        // 封面載不進去時，至少要顯示正確的歌名
        controls
            .set_metadata(metadata.clone())
            .or_else(|_| {
                controls.set_metadata(MediaMetadata {
                    cover_url: None,
                    ..metadata
                })
            })
            .map_err(|e| e.to_string())
    }

    fn show_status(&mut self) -> Result<(), String> {
        let Some(controls) = &mut self.controls else {
            return Ok(());
        };
        let progress = Some(MediaPosition(seconds(self.status.position)));
        controls
            .set_playback(if self.status.playing {
                MediaPlayback::Playing { progress }
            } else {
                MediaPlayback::Paused { progress }
            })
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn events_become_actions() {
        assert_eq!(action(MediaControlEvent::Stop), Some(Action::Pause));
        assert_eq!(
            action(MediaControlEvent::Seek(SeekDirection::Backward)),
            Some(Action::SeekBy { seconds: -10.0 })
        );
        assert_eq!(action(MediaControlEvent::Quit), None);
        let json = serde_json::to_string(&Action::SeekTo { seconds: 1.5 }).unwrap();
        assert_eq!(json, r#"{"action":"seekTo","seconds":1.5}"#);
    }

    #[test]
    fn bad_times_are_harmless() {
        assert_eq!(seconds(f64::NAN), Duration::ZERO);
        assert_eq!(seconds(-1.0), Duration::ZERO);
    }

    #[test]
    fn reads_both_kinds_of_cover() {
        let parse = |cover: &str| {
            let text = format!(r#"{{"title":"t","artist":"","album":"","cover":{cover}}}"#);
            serde_json::from_str::<NowPlaying>(&text).unwrap().cover
        };
        assert!(matches!(
            parse(r#"{"source":"a","id":"b"}"#),
            Some(Cover::Source { .. })
        ));
        assert!(matches!(
            parse(r#"{"url":"https://x"}"#),
            Some(Cover::Url { .. })
        ));
        assert!(parse("null").is_none());
    }
}
