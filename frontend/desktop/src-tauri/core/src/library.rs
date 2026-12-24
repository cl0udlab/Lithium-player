//! 本機音樂庫：掃描資料夾、讀標籤，存進 SQLite。只讀取檔案，不會修改。

use std::collections::HashMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::UNIX_EPOCH;

use lofty::config::ParseOptions;
use lofty::picture::PictureType;
use lofty::prelude::*;
use lofty::probe::Probe;
use lofty::tag::Tag;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use sha2::{Digest, Sha256};
use walkdir::WalkDir;

use crate::audio::engine::ReplayGain;
use crate::sources::Image;

const EXTENSIONS: [&str; 15] = [
    "mp3", "flac", "m4a", "m4b", "mp4", "aac", "ogg", "oga", "opus", "wav", "aif", "aiff", "caf",
    "mka", "webm",
];
const COVER_NAMES: [&str; 4] = ["cover", "folder", "front", "album"];

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS folders (path TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS tracks (
    id INTEGER PRIMARY KEY,
    path TEXT NOT NULL UNIQUE,
    folder TEXT NOT NULL,
    title TEXT NOT NULL,
    artist TEXT NOT NULL,
    album TEXT NOT NULL,
    album_artist TEXT NOT NULL,
    album_key TEXT NOT NULL,
    track_number INTEGER,
    disc_number INTEGER,
    year INTEGER,
    genre TEXT,
    duration REAL NOT NULL,
    sample_rate INTEGER,
    bit_depth INTEGER,
    bitrate INTEGER,
    codec TEXT NOT NULL,
    size INTEGER NOT NULL,
    mtime INTEGER NOT NULL,
    track_gain REAL, album_gain REAL, track_peak REAL, album_peak REAL
);
CREATE INDEX IF NOT EXISTS tracks_album ON tracks(album_key);
CREATE INDEX IF NOT EXISTS tracks_folder ON tracks(folder);
";

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTrack {
    pub id: i64,
    pub path: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_key: String,
    pub track_number: Option<u32>,
    pub disc_number: Option<u32>,
    pub duration: f64,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u32>,
    pub bitrate: Option<u32>,
    pub codec: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAlbum {
    pub key: String,
    pub title: String,
    pub artist: String,
    pub year: Option<u32>,
    pub tracks: u32,
    /// 用這首歌取封面
    pub cover_track: i64,
}

#[derive(Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: u32,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanReport {
    pub added: u32,
    pub updated: u32,
    pub removed: u32,
    /// 讀不到標籤或格式錯誤的檔案
    pub failed: Vec<String>,
    /// 目前無法存取的資料夾 (例如外接硬碟沒接)，其曲目會保留
    pub unavailable: Vec<String>,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Progress {
    pub done: usize,
    pub total: usize,
}

struct Tags {
    title: String,
    artist: String,
    album: String,
    album_artist: String,
    album_key: String,
    track_number: Option<u32>,
    disc_number: Option<u32>,
    year: Option<u32>,
    genre: Option<String>,
    duration: f64,
    sample_rate: Option<u32>,
    bit_depth: Option<u8>,
    bitrate: Option<u32>,
    codec: String,
    gain: ReplayGain,
}

pub struct Library {
    db: Mutex<Connection>,
    scanning: Mutex<()>,
}

fn sql(error: rusqlite::Error) -> String {
    format!("音樂庫資料庫錯誤：{error}")
}

fn like(query: &str) -> String {
    let escaped = query
        .trim()
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_");
    format!("%{escaped}%")
}

impl Library {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::with(Connection::open(path).map_err(sql)?)
    }

    fn with(db: Connection) -> Result<Self, String> {
        db.pragma_update(None, "journal_mode", "WAL").map_err(sql)?;
        db.execute_batch(SCHEMA).map_err(sql)?;
        Ok(Self {
            db: Mutex::new(db),
            scanning: Mutex::new(()),
        })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn folders(&self) -> Result<Vec<String>, String> {
        let db = self.db();
        let mut query = db
            .prepare("SELECT path FROM folders ORDER BY path")
            .map_err(sql)?;
        let rows = query.query_map([], |r| r.get(0)).map_err(sql)?;
        rows.collect::<Result<_, _>>().map_err(sql)
    }

    pub fn add_folder(&self, path: &str) -> Result<(), String> {
        let folder = Path::new(path);
        if !folder.is_dir() {
            return Err("找不到這個資料夾".into());
        }
        for existing in self.folders()? {
            let known = Path::new(&existing);
            if folder.starts_with(known) {
                return Err(format!("已經包含在「{existing}」裡"));
            }
            if known.starts_with(folder) {
                return Err(format!("請先移除子資料夾「{existing}」"));
            }
        }
        self.db()
            .execute("INSERT INTO folders (path) VALUES (?1)", [path])
            .map_err(sql)?;
        Ok(())
    }

    /// 只從音樂庫移除，不會動到檔案
    pub fn remove_folder(&self, path: &str) -> Result<(), String> {
        let mut db = self.db();
        let tx = db.transaction().map_err(sql)?;
        tx.execute("DELETE FROM tracks WHERE folder = ?1", [path])
            .map_err(sql)?;
        tx.execute("DELETE FROM folders WHERE path = ?1", [path])
            .map_err(sql)?;
        tx.commit().map_err(sql)
    }

    pub fn scan(&self, progress: impl Fn(Progress)) -> Result<ScanReport, String> {
        let _guard = self.scanning.try_lock().map_err(|_| "正在掃描中")?;
        let mut report = ScanReport::default();
        for folder in self.folders()? {
            let root = PathBuf::from(&folder);
            if fs::read_dir(&root).is_err() {
                report.unavailable.push(folder);
                continue;
            }
            self.scan_folder(&folder, &root, &mut report, &progress)?;
        }
        Ok(report)
    }

    fn scan_folder(
        &self,
        folder: &str,
        root: &Path,
        report: &mut ScanReport,
        progress: &impl Fn(Progress),
    ) -> Result<(), String> {
        let mut known: HashMap<String, (i64, i64)> = {
            let db = self.db();
            let mut query = db
                .prepare("SELECT path, size, mtime FROM tracks WHERE folder = ?1")
                .map_err(sql)?;
            let rows = query
                .query_map([folder], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
                .map_err(sql)?;
            rows.collect::<Result<_, _>>().map_err(sql)?
        };
        let mut incomplete = false;
        let mut files = Vec::new();
        for entry in WalkDir::new(root) {
            let Ok(entry) = entry else {
                incomplete = true;
                continue;
            };
            let wanted = entry
                .path()
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()));
            if entry.file_type().is_file() && wanted {
                files.push(entry);
            }
        }
        let total = files.len();
        for (done, entry) in files.into_iter().enumerate() {
            if done % 20 == 0 {
                progress(Progress { done, total });
            }
            let path = entry.path();
            let key = path.to_string_lossy().into_owned();
            let Ok(meta) = entry.metadata() else {
                known.remove(&key);
                report.failed.push(key);
                continue;
            };
            let size = meta.len() as i64;
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64);
            let previous = known.remove(&key);
            if previous == Some((size, mtime)) {
                continue;
            }
            // 壞檔可能讓解析器 panic，不該中斷整次掃描
            let Ok(Some(tags)) = catch_unwind(AssertUnwindSafe(|| read_tags(path))) else {
                report.failed.push(key);
                continue;
            };
            self.save(folder, &key, size, mtime, &tags)?;
            if previous.is_some() {
                report.updated += 1
            } else {
                report.added += 1
            }
        }
        // 有目錄讀不到時，不能把裡面的歌當成已刪除
        if !incomplete {
            let db = self.db();
            for path in known.keys() {
                db.execute("DELETE FROM tracks WHERE path = ?1", [path])
                    .map_err(sql)?;
                report.removed += 1;
            }
        }
        progress(Progress { done: total, total });
        Ok(())
    }

    fn save(
        &self,
        folder: &str,
        path: &str,
        size: i64,
        mtime: i64,
        t: &Tags,
    ) -> Result<(), String> {
        self.db()
            .execute(
                "INSERT INTO tracks (path, folder, title, artist, album, album_artist, album_key,
                    track_number, disc_number, year, genre, duration, sample_rate, bit_depth, bitrate,
                    codec, size, mtime, track_gain, album_gain, track_peak, album_peak)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,?19,?20,?21,?22)
                 ON CONFLICT(path) DO UPDATE SET folder=excluded.folder, title=excluded.title,
                    artist=excluded.artist, album=excluded.album, album_artist=excluded.album_artist,
                    album_key=excluded.album_key, track_number=excluded.track_number,
                    disc_number=excluded.disc_number, year=excluded.year, genre=excluded.genre,
                    duration=excluded.duration, sample_rate=excluded.sample_rate,
                    bit_depth=excluded.bit_depth, bitrate=excluded.bitrate, codec=excluded.codec,
                    size=excluded.size, mtime=excluded.mtime, track_gain=excluded.track_gain,
                    album_gain=excluded.album_gain, track_peak=excluded.track_peak,
                    album_peak=excluded.album_peak",
                params![
                    path, folder, t.title, t.artist, t.album, t.album_artist, t.album_key,
                    t.track_number, t.disc_number, t.year, t.genre, t.duration, t.sample_rate,
                    t.bit_depth, t.bitrate, t.codec, size, mtime, t.gain.track_db, t.gain.album_db,
                    t.gain.track_peak, t.gain.album_peak
                ],
            )
            .map(|_| ())
            .map_err(sql)
    }

    pub fn tracks(&self, query: &str, limit: u32, offset: u32) -> Result<Page<LocalTrack>, String> {
        let db = self.db();
        let filter = "WHERE title LIKE ?1 ESCAPE '\\' OR artist LIKE ?1 ESCAPE '\\' OR album LIKE ?1 ESCAPE '\\'";
        let term = like(query);
        let total = db
            .query_row(
                &format!("SELECT count(*) FROM tracks {filter}"),
                [&term],
                |r| r.get(0),
            )
            .map_err(sql)?;
        let mut statement = db
            .prepare(&format!(
                "SELECT * FROM tracks {filter} ORDER BY title COLLATE NOCASE, id LIMIT ?2 OFFSET ?3"
            ))
            .map_err(sql)?;
        let rows = statement
            .query_map(params![term, limit, offset], track)
            .map_err(sql)?;
        Ok(Page {
            items: rows.collect::<Result<_, _>>().map_err(sql)?,
            total,
        })
    }

    pub fn albums(
        &self,
        query: &str,
        newest: bool,
        limit: u32,
        offset: u32,
    ) -> Result<Page<LocalAlbum>, String> {
        let db = self.db();
        let filter = "WHERE album LIKE ?1 ESCAPE '\\' OR album_artist LIKE ?1 ESCAPE '\\'";
        let term = like(query);
        let total = db
            .query_row(
                &format!("SELECT count(DISTINCT album_key) FROM tracks {filter}"),
                [&term],
                |r| r.get(0),
            )
            .map_err(sql)?;
        let order = if newest {
            "max(id) DESC"
        } else {
            "album COLLATE NOCASE, album_key"
        };
        let mut statement = db
            .prepare(&format!(
                "SELECT album_key, album, CASE WHEN count(DISTINCT album_artist) > 1
                    THEN '多位演出者' ELSE album_artist END, max(year), count(*), min(id)
                 FROM tracks {filter} GROUP BY album_key ORDER BY {order} LIMIT ?2 OFFSET ?3"
            ))
            .map_err(sql)?;
        let rows = statement
            .query_map(params![term, limit, offset], |r| {
                Ok(LocalAlbum {
                    key: r.get(0)?,
                    title: r.get(1)?,
                    artist: r.get(2)?,
                    year: r.get(3)?,
                    tracks: r.get(4)?,
                    cover_track: r.get(5)?,
                })
            })
            .map_err(sql)?;
        Ok(Page {
            items: rows.collect::<Result<_, _>>().map_err(sql)?,
            total,
        })
    }

    pub fn album_tracks(&self, key: &str) -> Result<Vec<LocalTrack>, String> {
        let db = self.db();
        let mut statement = db
            .prepare(
                "SELECT * FROM tracks WHERE album_key = ?1
                 ORDER BY coalesce(disc_number, 1), coalesce(track_number, 9999), path",
            )
            .map_err(sql)?;
        let rows = statement.query_map([key], track).map_err(sql)?;
        rows.collect::<Result<_, _>>().map_err(sql)
    }

    /// 播放需要的資訊
    pub fn playback(&self, id: i64) -> Result<(PathBuf, ReplayGain), String> {
        self.db()
            .query_row(
                "SELECT path, track_gain, album_gain, track_peak, album_peak FROM tracks WHERE id = ?1",
                [id],
                |r| {
                    let gain = ReplayGain {
                        track_db: r.get(1)?,
                        album_db: r.get(2)?,
                        track_peak: r.get(3)?,
                        album_peak: r.get(4)?,
                    };
                    Ok((PathBuf::from(r.get::<_, String>(0)?), gain))
                },
            )
            .optional()
            .map_err(sql)?
            .ok_or_else(|| "音樂庫裡找不到這首歌，請重新掃描".into())
    }

    pub fn cover(&self, id: i64) -> Result<Image, String> {
        let (path, _) = self.playback(id)?;
        embedded_cover(&path)
            .or_else(|| folder_cover(&path))
            .ok_or_else(|| "沒有封面".into())
    }

    /// 同名 .lrc 優先，其次是內嵌歌詞
    pub fn lyrics(&self, id: i64) -> Result<Option<String>, String> {
        let (path, _) = self.playback(id)?;
        if let Ok(bytes) = fs::read(path.with_extension("lrc")) {
            return Ok(Some(decode_text(&bytes)));
        }
        let Some(file) = Probe::open(&path).ok().and_then(|p| p.read().ok()) else {
            return Ok(None);
        };
        Ok(file.tags().iter().find_map(|tag| {
            tag.get_string(ItemKey::Lyrics)
                .or_else(|| tag.get_string(ItemKey::UnsyncLyrics))
                .filter(|text| !text.trim().is_empty())
                .map(str::to_string)
        }))
    }
}

fn track(r: &Row) -> rusqlite::Result<LocalTrack> {
    Ok(LocalTrack {
        id: r.get("id")?,
        path: r.get("path")?,
        title: r.get("title")?,
        artist: r.get("artist")?,
        album: r.get("album")?,
        album_key: r.get("album_key")?,
        track_number: r.get("track_number")?,
        disc_number: r.get("disc_number")?,
        duration: r.get("duration")?,
        sample_rate: r.get("sample_rate")?,
        bit_depth: r.get("bit_depth")?,
        bitrate: r.get("bitrate")?,
        codec: r.get("codec")?,
    })
}

fn decode_text(bytes: &[u8]) -> String {
    match bytes {
        [0xff, 0xfe, rest @ ..] => utf16(rest, u16::from_le_bytes),
        [0xfe, 0xff, rest @ ..] => utf16(rest, u16::from_be_bytes),
        _ => String::from_utf8_lossy(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))
            .into_owned(),
    }
}

fn utf16(bytes: &[u8], read: fn([u8; 2]) -> u16) -> String {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|b| read([b[0], b[1]]))
        .collect();
    String::from_utf16_lossy(&units)
}

fn read_tags(path: &Path) -> Option<Tags> {
    let options = ParseOptions::new().read_cover_art(false);
    let probe = Probe::open(path).ok()?.options(options);
    // 副檔名寫錯的檔案仍能用內容判斷
    let file = probe.guess_file_type().ok()?.read().ok()?;
    let properties = file.properties();
    let tag = file.primary_tag().or_else(|| file.first_tag());
    let text = |key: ItemKey| {
        tag.and_then(|t| t.get_string(key))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    };
    let number = |key: ItemKey| tag.and_then(|t| decibels(t, key));
    let stem = path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let artist = text(ItemKey::TrackArtist).unwrap_or_else(|| "未知演出者".into());
    let album = text(ItemKey::AlbumTitle).unwrap_or_else(|| "未分類專輯".into());
    let album_artist = text(ItemKey::AlbumArtist);
    // 沒有專輯演出者時，同資料夾同專輯名稱視為同一張，合輯才不會被拆散
    let group = album_artist.clone().map_or_else(
        || path.parent().unwrap_or(path).to_string_lossy().into_owned(),
        |a| a.to_lowercase(),
    );
    let digest = Sha256::digest(format!("{group}\n{}", album.to_lowercase()));
    Some(Tags {
        title: text(ItemKey::TrackTitle).unwrap_or(stem),
        album_key: digest[..12].iter().map(|b| format!("{b:02x}")).collect(),
        album_artist: album_artist.unwrap_or_else(|| artist.clone()),
        artist,
        album,
        track_number: tag.and_then(|t| t.track()),
        disc_number: tag.and_then(|t| t.disk()),
        year: text(ItemKey::RecordingDate)
            .or_else(|| text(ItemKey::Year))
            .and_then(|d| d.get(..4)?.parse().ok()),
        genre: text(ItemKey::Genre),
        duration: properties.duration().as_secs_f64(),
        sample_rate: properties.sample_rate(),
        bit_depth: properties.bit_depth(),
        bitrate: properties.audio_bitrate().or(properties.overall_bitrate()),
        codec: format!("{:?}", file.file_type()).to_uppercase(),
        gain: ReplayGain {
            track_db: number(ItemKey::ReplayGainTrackGain),
            album_db: number(ItemKey::ReplayGainAlbumGain),
            track_peak: number(ItemKey::ReplayGainTrackPeak),
            album_peak: number(ItemKey::ReplayGainAlbumPeak),
        },
    })
}

/// "-6.50 dB" -> -6.5
fn decibels(tag: &Tag, key: ItemKey) -> Option<f64> {
    let text = tag.get_string(key)?.trim().to_ascii_lowercase();
    text.trim_end_matches("db")
        .trim()
        .parse()
        .ok()
        .filter(|v: &f64| v.is_finite())
}

fn embedded_cover(path: &Path) -> Option<Image> {
    let file = Probe::open(path)
        .ok()?
        .guess_file_type()
        .ok()?
        .read()
        .ok()?;
    let pictures: Vec<_> = file.tags().iter().flat_map(|t| t.pictures()).collect();
    let picture = pictures
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or(pictures.first())?;
    Some(Image {
        mime: picture
            .mime_type()
            .map_or("image/jpeg", |m| m.as_str())
            .to_string(),
        bytes: picture.data().to_vec(),
    })
}

fn folder_cover(path: &Path) -> Option<Image> {
    let mut found: Vec<(usize, PathBuf, &str)> = fs::read_dir(path.parent()?)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let mime = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
                "jpg" | "jpeg" => "image/jpeg",
                "png" => "image/png",
                "webp" => "image/webp",
                _ => return None,
            };
            let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
            let rank = COVER_NAMES.iter().position(|n| *n == stem)?;
            Some((rank, path, mime))
        })
        .collect();
    found.sort();
    let (_, path, mime) = found.into_iter().next()?;
    Some(Image {
        bytes: fs::read(path).ok()?,
        mime: mime.into(),
    })
}
