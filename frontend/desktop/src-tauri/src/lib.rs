mod commands;
mod media;

use std::path::PathBuf;
use std::sync::Arc;

use lithium_core::audio::Engine;
use lithium_core::backgrounds::Backgrounds;
use lithium_core::config::ConfigFile;
use lithium_core::library::Library;
use lithium_core::lyrics::Finder;
use lithium_core::secrets::Keyring;
use lithium_core::sources::{Image, Sources};
use tauri::http::{Response, StatusCode, header};
use tauri::{App, Emitter, Manager};

pub struct AppState {
    pub config: Arc<ConfigFile>,
    pub sources: Arc<Sources>,
    pub library: Arc<Library>,
    pub engine: Engine,
    pub lyrics: Arc<Finder>,
    pub backgrounds: Arc<Backgrounds>,
    pub media: media::MediaSession,
}

fn setup(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    // 開發或測試時可以指到別的資料夾，不影響平常使用的設定
    let dir = match std::env::var_os("LITHIUM_DATA_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => app.path().app_local_data_dir()?,
    };
    let config = Arc::new(ConfigFile::load(&dir)?);
    let handle = app.handle().clone();
    let engine = Engine::start(config.get().audio, move |event| {
        let _ = handle.emit("player", event);
    })?;
    let backgrounds = Backgrounds::open(dir.join("backgrounds"))?;
    // 畫面只能讀這個資料夾，不能讀使用者的其他檔案
    app.asset_protocol_scope()
        .allow_directory(backgrounds.dir(), false)?;
    let media = media::MediaSession::start(app.handle(), dir.join("now-playing"));
    app.manage(AppState {
        media,
        lyrics: Arc::new(Finder::new(dir.join("lyrics"))),
        backgrounds: Arc::new(backgrounds),
        sources: Arc::new(Sources::new(config.clone(), Arc::new(Keyring))),
        library: Arc::new(Library::open(&dir.join("library.db"))?),
        config,
        engine,
    });
    Ok(())
}

/// 路徑是編碼過的 `來源/封面識別碼/尺寸`，識別碼本身可能含有斜線
fn cover(state: &AppState, path: &str) -> Result<Image, String> {
    let path = percent_encoding::percent_decode_str(path.trim_start_matches('/'))
        .decode_utf8()
        .map_err(|e| e.to_string())?;
    let (source, rest) = path.split_once('/').ok_or("無效的封面路徑")?;
    let (id, size) = rest.rsplit_once('/').ok_or("無效的封面路徑")?;
    let size = size
        .parse::<u32>()
        .map_err(|e| e.to_string())?
        .clamp(32, 2000);
    load_cover(state, source, id, size)
}

fn load_cover(state: &AppState, source: &str, id: &str, size: u32) -> Result<Image, String> {
    if source == commands::LOCAL {
        state.library.cover(id.parse().map_err(|_| "無效的曲目")?)
    } else {
        state.sources.cover(source, id, size)
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .setup(setup)
        .register_asynchronous_uri_scheme_protocol("cover", |context, request, responder| {
            let app = context.app_handle().clone();
            tauri::async_runtime::spawn_blocking(move || {
                let response = match cover(&app.state::<AppState>(), request.uri().path()) {
                    Ok(image) => Response::builder()
                        .header(header::CONTENT_TYPE, image.mime)
                        .header(header::CACHE_CONTROL, "max-age=86400")
                        // 歌詞演出要從封面取色
                        .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, "*")
                        .body(image.bytes),
                    Err(_) => Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .body(Vec::new()),
                };
                if let Ok(response) = response {
                    responder.respond(response);
                }
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::audio_devices,
            commands::audio_settings,
            commands::set_audio_settings,
            commands::play,
            commands::set_next,
            commands::pause,
            commands::resume,
            commands::stop,
            commands::seek,
            commands::set_volume,
            commands::sources,
            commands::save_source,
            commands::remove_source,
            commands::source_request,
            commands::library_folders,
            commands::library_add_folder,
            commands::library_remove_folder,
            commands::library_scan,
            commands::library_tracks,
            commands::library_albums,
            commands::library_album,
            commands::library_lyrics,
            commands::find_lyrics,
            commands::backgrounds,
            commands::add_background,
            commands::remove_background,
            commands::media_track,
            commands::media_state,
        ])
        .run(tauri::generate_context!())
        .expect("無法啟動 Lithium Player");
}
