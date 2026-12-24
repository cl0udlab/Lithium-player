mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use common::{Reply, Server};
use lithium_core::config::ConfigFile;
use lithium_core::secrets::{MemoryStore, SecretStore};
use lithium_core::sources::subsonic::Auth;
use lithium_core::sources::{Kind, SourceInput, Sources, StreamOptions};

struct Setup {
    sources: Sources,
    secrets: Arc<MemoryStore>,
    dir: tempfile::TempDir,
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let secrets = Arc::new(MemoryStore::default());
    let config = Arc::new(ConfigFile::load(dir.path()).unwrap());
    Setup {
        sources: Sources::new(config, secrets.clone()),
        secrets,
        dir,
    }
}

fn input(kind: Kind, url: &str) -> SourceInput {
    SourceInput {
        id: None,
        kind,
        name: "家裡".into(),
        url: url.into(),
        username: "me".into(),
        secret: "sesame".into(),
        auth: Auth::Token,
    }
}

const OK: &str = r#"{"subsonic-response":{"status":"ok","album":{"id":"1"}}}"#;
const DENIED: &str = r#"{"subsonic-response":{"status":"failed","error":{"code":40}}}"#;

#[test]
fn subsonic_saves_only_working_logins() {
    let server = Server::start(|r, _| {
        Reply::json(
            200,
            if r.query.contains("u=me&") {
                OK
            } else {
                DENIED
            },
        )
    });
    let s = setup();
    let mut wrong = input(Kind::Subsonic, &server.url);
    wrong.username = "nobody".into();
    assert_eq!(s.sources.save(wrong).unwrap_err(), "帳號或密碼錯誤");
    assert!(s.sources.list().is_empty());

    let id = s.sources.save(input(Kind::Subsonic, &server.url)).unwrap();
    let album = s
        .sources
        .request(&id, "getAlbum", &[("id".into(), "1".into())])
        .unwrap();
    assert_eq!(album["album"]["id"], "1");
    let saved = std::fs::read_to_string(s.dir.path().join("config.json")).unwrap();
    assert!(!saved.contains("sesame"), "密碼不能寫進設定檔");

    s.sources.remove(&id).unwrap();
    assert!(s.sources.list().is_empty() && s.secrets.get(&id).unwrap().is_none());
}

#[test]
fn stored_password_is_not_sent_to_a_new_host() {
    let server = Server::start(|_, _| Reply::json(200, OK));
    let other = Server::start(|_, _| Reply::json(200, OK));
    let s = setup();
    let id = s.sources.save(input(Kind::Subsonic, &server.url)).unwrap();
    let mut moved = input(Kind::Subsonic, &other.url);
    moved.id = Some(id.clone());
    moved.secret = String::new();
    assert!(s.sources.save(moved).is_err());
    assert!(other.requests().is_empty());

    let mut renamed = input(Kind::Subsonic, &server.url);
    renamed.id = Some(id);
    renamed.secret = String::new();
    renamed.name = "新名字".into();
    s.sources.save(renamed).unwrap();
    assert_eq!(s.sources.list()[0].config.name, "新名字");
}

fn lithium(expired: Arc<AtomicUsize>) -> Server {
    Server::start(move |r, _| match r.path.as_str() {
        "/api/ping" => Reply::json(200, r#"{"ping":"pong"}"#),
        "/api/auth/login" if r.body.contains("sesame") => {
            Reply::json(200, r#"{"access_token":"a1","refresh_token":"r1"}"#)
        }
        "/api/auth/login" => Reply::json(400, r#"{"detail":"Invalid credentials"}"#),
        "/api/auth/refresh" => {
            assert_eq!(r.query, "refresh_token=r1");
            expired.fetch_add(1, Ordering::SeqCst);
            Reply::json(200, r#"{"access_token":"a2","refresh_token":null}"#)
        }
        "/api/library/albums" if r.header("authorization") == Some("Bearer a2") => {
            Reply::json(200, r#"{"items":[],"total":0}"#)
        }
        "/api/library/albums" => Reply::json(401, "{}"),
        _ => Reply::json(404, r#"{"detail":"找不到"}"#),
    })
}

#[test]
fn lithium_finds_api_and_refreshes_once_for_parallel_requests() {
    let refreshed = Arc::new(AtomicUsize::new(0));
    let server = lithium(refreshed.clone());
    let s = setup();
    let id = s.sources.save(input(Kind::Lithium, &server.url)).unwrap();
    assert!(s.sources.list()[0].config.url.ends_with("/api"));
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                assert_eq!(
                    s.sources.request(&id, "/library/albums", &[]).unwrap()["total"],
                    0
                )
            });
        }
    });
    assert_eq!(refreshed.load(Ordering::SeqCst), 1);
    assert_eq!(s.sources.request(&id, "/nope", &[]).unwrap_err(), "找不到");
    assert!(s.sources.request(&id, "/../secret", &[]).is_err());
}

#[test]
fn lithium_waits_out_rate_limits() {
    let server = Server::start(|r, index| match r.path.as_str() {
        "/ping" => Reply::json(200, r#"{"ping":"pong"}"#),
        "/auth/login" => Reply::json(200, r#"{"access_token":"a","refresh_token":"r"}"#),
        _ if index < 4 => Reply::json(429, "{}"),
        _ => Reply::json(200, "{}"),
    });
    let s = setup();
    let id = s.sources.save(input(Kind::Lithium, &server.url)).unwrap();
    assert!(s.sources.request(&id, "/playlist/playlist", &[]).is_ok());
}

#[test]
fn both_sources_coexist() {
    let subsonic = Server::start(|_, _| Reply::json(200, OK));
    let backend = lithium(Arc::default());
    let s = setup();
    let direct = s
        .sources
        .save(input(Kind::Subsonic, &subsonic.url))
        .unwrap();
    let remote = s.sources.save(input(Kind::Lithium, &backend.url)).unwrap();
    assert_ne!(direct, remote);
    s.sources.remove(&remote).unwrap();
    assert!(
        s.sources.request(&direct, "ping", &[]).is_ok(),
        "移除一個不影響另一個"
    );
}

#[test]
fn lithium_track_ids_keep_their_kind() {
    let server = lithium(Arc::default());
    let s = setup();
    let id = s.sources.save(input(Kind::Lithium, &server.url)).unwrap();
    let options = || StreamOptions {
        max_bitrate: 0,
        format: "raw".into(),
    };
    assert!(s.sources.media(&id, "music-1", options()).is_ok());
    for bad in ["1", "music-", "video-1", "music-1/../../x"] {
        assert!(s.sources.media(&id, bad, options()).is_err(), "{bad}");
    }
}
