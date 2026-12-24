mod common;

use common::{Reply, Server};
use lithium_core::lyrics::{Finder, Query};

fn song() -> Query {
    Query {
        title: "夜航".into(),
        artist: "海風".into(),
        album: String::new(),
        duration: 200.0,
    }
}

fn result(title: &str, artist: &str, duration: u32, text: &str) -> String {
    format!(
        r#"{{"trackName":"{title}","artistName":"{artist}","duration":{duration},"syncedLyrics":"{text}","plainLyrics":"純文字"}}"#
    )
}

#[test]
fn picks_the_right_version_and_caches_it() {
    let lrclib = Server::start(|r, _| match r.path.as_str() {
        "/get" => Reply::json(404, "{}"),
        _ => Reply::json(
            200,
            &format!(
                "[{},{},{}]",
                result("夜航", "別人", 230, "[00:01.00]錯"),
                result("夜航 (Live)", "海風", 204, "[00:01.00]現場"),
                result("夜航", "海風", 201, "[00:01.00]對")
            ),
        ),
    });
    let amll = Server::start(|_, _| Reply::json(200, r#"{"data":{"items":[]}}"#));
    let dir = tempfile::tempdir().unwrap();
    let finder = Finder::with_servers(dir.path().join("c"), &lrclib.url, &amll.url);
    assert_eq!(
        finder.find(&song()).unwrap().as_deref(),
        Some("[00:01.00]對")
    );
    let before = lrclib.requests().len();
    assert_eq!(
        finder.find(&song()).unwrap().as_deref(),
        Some("[00:01.00]對")
    );
    assert_eq!(lrclib.requests().len(), before, "第二次用快取");

    let mut other = song();
    other.title = "完全不同".into();
    assert_eq!(finder.find(&other).unwrap(), None, "不能拿別首歌的歌詞");
}

#[test]
fn prefers_word_timing() {
    let lrclib =
        Server::start(|_, _| Reply::json(200, &result("夜航", "海風", 200, "[00:01.00]逐句")));
    let amll = Server::start(|r, _| match r.path.as_str() {
        "/search" => Reply::json(
            200,
            r#"{"data":{"items":[{"id":7,"musicNames":["夜航"],"artistNames":["海風"]}]}}"#,
        ),
        _ => {
            assert_eq!(r.query, "id=7");
            Reply::json(
                200,
                r#"{"data":{"lyrics":"<tt><p begin='1s'><span begin='1s' end='2s'>字</span></p></tt>"}}"#,
            )
        }
    });
    let dir = tempfile::tempdir().unwrap();
    let finder = Finder::with_servers(dir.path().into(), &lrclib.url, &amll.url);
    let text = finder.find(&song()).unwrap().unwrap();
    assert_eq!(text, "[00:01.000]<00:01.000>字<00:02.000>\n");
}

#[test]
fn outage_is_an_error_but_one_service_is_enough() {
    let down = Server::start(|_, _| Reply::json(503, "{}"));
    let up = Server::start(|_, _| Reply::json(200, &result("夜航", "海風", 200, "[00:01.00]好")));
    let dir = tempfile::tempdir().unwrap();
    let finder = Finder::with_servers(dir.path().into(), &down.url, &down.url);
    assert!(finder.find(&song()).unwrap_err().contains("503"));
    let finder = Finder::with_servers(dir.path().into(), &up.url, &down.url);
    assert_eq!(
        finder.find(&song()).unwrap().as_deref(),
        Some("[00:01.00]好")
    );
}
