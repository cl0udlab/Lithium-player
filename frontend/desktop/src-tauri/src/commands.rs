use std::path::PathBuf;

use lithium_core::audio::engine::ReplayGain;
use lithium_core::audio::{AudioSettings, Device, Media, PlayRequest, list_devices};
use lithium_core::backgrounds::Background;
use lithium_core::library::{LocalAlbum, LocalTrack, Page, ScanReport};
use lithium_core::lyrics::Query;
use lithium_core::sources::{SourceInput, SourceView, StreamOptions};
use serde::Deserialize;
use serde_json::Value;
use tauri::{AppHandle, Emitter, State};

use crate::AppState;
use crate::media::{NowPlaying, Status};

/// 本機音樂庫的來源識別碼
pub const LOCAL: &str = "local";

type Result<T> = std::result::Result<T, String>;

/// 網路與磁碟工作不能佔住主執行緒，否則畫面會卡住
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| format!("背景工作異常結束：{e}"))?
}

#[tauri::command]
pub async fn audio_devices() -> Result<Vec<Device>> {
    blocking(list_devices).await
}

#[tauri::command]
pub fn audio_settings(state: State<AppState>) -> AudioSettings {
    state.config.get().audio
}

#[tauri::command]
pub fn set_audio_settings(state: State<AppState>, settings: AudioSettings) -> Result<()> {
    let settings = settings.sanitized();
    state.config.update(|c| c.audio = settings.clone())?;
    state.engine.set_settings(settings);
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackRef {
    token: String,
    source: String,
    id: String,
    duration: Option<f64>,
    #[serde(default)]
    replay_gain: Option<Gain>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Gain {
    track_gain: Option<f64>,
    album_gain: Option<f64>,
    track_peak: Option<f64>,
    album_peak: Option<f64>,
}

fn prepare(state: &AppState, track: TrackRef) -> Result<PlayRequest> {
    let (media, replay_gain) = if track.source == LOCAL {
        let id = track.id.parse().map_err(|_| "無效的曲目")?;
        let (path, gain) = state.library.playback(id)?;
        (Media::File(path), gain)
    } else {
        let audio = state.config.get().audio;
        let options = StreamOptions {
            max_bitrate: audio.max_bitrate,
            format: audio.transcode_format,
        };
        let gain = track
            .replay_gain
            .map_or(ReplayGain::default(), |g| ReplayGain {
                track_db: g.track_gain,
                album_db: g.album_gain,
                track_peak: g.track_peak,
                album_peak: g.album_peak,
            });
        (
            state.sources.media(&track.source, &track.id, options)?,
            gain,
        )
    };
    Ok(PlayRequest {
        token: track.token,
        media,
        replay_gain,
        duration: track.duration,
    })
}

#[tauri::command]
pub fn play(state: State<AppState>, track: TrackRef, start: f64) -> Result<()> {
    state.engine.play(prepare(&state, track)?, start);
    Ok(())
}

#[tauri::command]
pub fn set_next(state: State<AppState>, track: Option<TrackRef>) -> Result<()> {
    let request = track.map(|t| prepare(&state, t)).transpose()?;
    state.engine.set_next(request);
    Ok(())
}

#[tauri::command]
pub fn pause(state: State<AppState>) {
    state.engine.pause();
}

#[tauri::command]
pub fn resume(state: State<AppState>) {
    state.engine.resume();
}

#[tauri::command]
pub fn stop(state: State<AppState>) {
    state.engine.stop();
}

#[tauri::command]
pub fn seek(state: State<AppState>, seconds: f64) {
    state.engine.seek(seconds);
}

#[tauri::command]
pub fn set_volume(state: State<AppState>, volume: f64) {
    state.engine.set_volume(volume);
}

#[tauri::command]
pub fn sources(state: State<AppState>) -> Vec<SourceView> {
    state.sources.list()
}

#[tauri::command]
pub async fn save_source(state: State<'_, AppState>, input: SourceInput) -> Result<String> {
    let sources = state.sources.clone();
    blocking(move || sources.save(input)).await
}

#[tauri::command]
pub async fn remove_source(state: State<'_, AppState>, id: String) -> Result<()> {
    let sources = state.sources.clone();
    blocking(move || sources.remove(&id)).await
}

#[tauri::command]
pub async fn source_request(
    state: State<'_, AppState>,
    id: String,
    target: String,
    params: Vec<(String, String)>,
) -> Result<Value> {
    let sources = state.sources.clone();
    blocking(move || sources.request(&id, &target, &params)).await
}

#[tauri::command]
pub async fn library_folders(state: State<'_, AppState>) -> Result<Vec<String>> {
    let library = state.library.clone();
    blocking(move || library.folders()).await
}

#[tauri::command]
pub async fn library_add_folder(state: State<'_, AppState>, path: String) -> Result<()> {
    let library = state.library.clone();
    blocking(move || library.add_folder(&path)).await
}

#[tauri::command]
pub async fn library_remove_folder(state: State<'_, AppState>, path: String) -> Result<()> {
    let library = state.library.clone();
    blocking(move || library.remove_folder(&path)).await
}

#[tauri::command]
pub async fn library_scan(app: AppHandle, state: State<'_, AppState>) -> Result<ScanReport> {
    let library = state.library.clone();
    blocking(move || {
        library.scan(|progress| {
            let _ = app.emit("scan", progress);
        })
    })
    .await
}

#[tauri::command]
pub async fn library_tracks(
    state: State<'_, AppState>,
    query: String,
    limit: u32,
    offset: u32,
) -> Result<Page<LocalTrack>> {
    let library = state.library.clone();
    blocking(move || library.tracks(&query, limit, offset)).await
}

#[tauri::command]
pub async fn library_albums(
    state: State<'_, AppState>,
    query: String,
    newest: bool,
    limit: u32,
    offset: u32,
) -> Result<Page<LocalAlbum>> {
    let library = state.library.clone();
    blocking(move || library.albums(&query, newest, limit, offset)).await
}

#[tauri::command]
pub async fn library_album(state: State<'_, AppState>, key: String) -> Result<Vec<LocalTrack>> {
    let library = state.library.clone();
    blocking(move || library.album_tracks(&key)).await
}

#[tauri::command]
pub async fn library_lyrics(state: State<'_, AppState>, id: i64) -> Result<Option<String>> {
    let library = state.library.clone();
    blocking(move || library.lyrics(id)).await
}

#[tauri::command]
pub async fn find_lyrics(state: State<'_, AppState>, song: Query) -> Result<Option<String>> {
    let finder = state.lyrics.clone();
    blocking(move || finder.find(&song)).await
}

#[tauri::command]
pub async fn backgrounds(state: State<'_, AppState>) -> Result<Vec<Background>> {
    let store = state.backgrounds.clone();
    blocking(move || store.list()).await
}

#[tauri::command]
pub async fn add_background(state: State<'_, AppState>, path: PathBuf) -> Result<Background> {
    let store = state.backgrounds.clone();
    blocking(move || store.add(&path)).await
}

#[tauri::command]
pub async fn remove_background(state: State<'_, AppState>, id: String) -> Result<()> {
    let store = state.backgrounds.clone();
    blocking(move || store.remove(&id)).await
}

/// 告訴作業系統正在播放什麼，null 代表沒有東西在播
#[tauri::command]
pub fn media_track(app: AppHandle, state: State<AppState>, track: Option<NowPlaying>) {
    state.media.set_track(&app, track);
}

#[tauri::command]
pub fn media_state(state: State<AppState>, playing: bool, position: f64, duration: f64) {
    state.media.set_status(Status {
        playing,
        position,
        duration,
    });
}
