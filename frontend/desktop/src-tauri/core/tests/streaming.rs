mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{Reply, Server, frame_number, wav};
use lithium_core::audio::decoder::{Decoder, Message, SourceInfo};
use lithium_core::audio::{HttpMedia, HttpRequest, Locator, Media};

struct Fixed(String);

impl Locator for Fixed {
    fn request(&self, renew: bool) -> Result<HttpRequest, String> {
        let token = if renew { "new" } else { "old" };
        Ok(HttpRequest {
            url: self.0.clone(),
            headers: vec![("x-token".into(), token.into())],
        })
    }
}

fn open(server: &Server) -> Media {
    let agent = lithium_core::http::agent();
    Media::Http(HttpMedia::open(agent, Arc::new(Fixed(format!("{}/song", server.url)))).unwrap())
}

fn decode(media: Media, start: f64) -> Result<(SourceInfo, Vec<f64>), String> {
    let decoder = Decoder::spawn(media, start, 4096);
    let mut info = None;
    let mut samples = Vec::new();
    loop {
        match decoder
            .messages
            .recv_timeout(Duration::from_secs(20))
            .expect("解碼卡住")
        {
            Message::Ready(i) => info = Some(i),
            Message::Chunk(chunk) => samples.extend(chunk),
            Message::End => return Ok((info.unwrap(), samples)),
            Message::Failed(message) => return Err(message),
        }
    }
}

#[test]
fn streams_whole_file_bit_exact() {
    let data = wav(44100, 5);
    let server = Server::start(move |r, _| Reply::audio(&data, r.range_start(), true));
    let (info, samples) = decode(open(&server), 0.0).unwrap();
    assert_eq!(
        (info.sample_rate, info.channels, info.bits),
        (44100, 2, Some(16))
    );
    assert!(info.lossless);
    assert_eq!(info.duration, Some(5.0));
    assert_eq!(samples.len(), 44100 * 5 * 2);
    assert!(
        samples
            .chunks(2)
            .enumerate()
            .all(|(i, f)| frame_number(f) == i as u32)
    );
}

#[test]
fn seeks_with_range_to_the_exact_frame() {
    let data = wav(48000, 60);
    let server = Server::start(move |r, _| Reply::audio(&data, r.range_start(), true));
    let (_, samples) = decode(open(&server), 55.5).unwrap();
    assert_eq!(frame_number(&samples), 48000 * 111 / 2);
    assert_eq!(samples.len(), 48000 * 9 / 2 * 2);
}

#[test]
fn seeking_without_range_support_still_lands_exactly() {
    let data = wav(44100, 10);
    let server = Server::start(move |_, _| Reply::audio(&data, 0, false));
    let (_, samples) = decode(open(&server), 7.0).unwrap();
    assert_eq!(frame_number(&samples), 44100 * 7);
}

#[test]
fn second_decoder_reuses_downloaded_audio() {
    let data = wav(44100, 5);
    let server = Server::start(move |r, _| Reply::audio(&data, r.range_start(), true));
    let media = open(&server);
    decode(media.clone(), 0.0).unwrap();
    let before = server.requests().len();
    decode(media, 2.0).unwrap();
    assert_eq!(server.requests().len(), before, "已下載的內容不該重新下載");
}

#[test]
fn resumes_after_dropped_connection() {
    let data = wav(44100, 5);
    let total = data.len();
    let server = Server::start(move |r, index| {
        let mut reply = Reply::audio(&data, r.range_start(), true);
        if index == 0 {
            reply.length = Some(total);
            reply.body.truncate(total / 3);
        }
        reply
    });
    let (_, samples) = decode(open(&server), 0.0).unwrap();
    assert_eq!(samples.len(), 44100 * 5 * 2);
    assert!(
        samples
            .chunks(2)
            .enumerate()
            .all(|(i, f)| frame_number(f) == i as u32)
    );
}

#[test]
fn renews_expired_credentials_once() {
    let data = wav(44100, 1);
    let server = Server::start(move |r, _| match r.header("x-token") {
        Some("new") => Reply::audio(&data, 0, true),
        _ => Reply::json(401, "{}"),
    });
    assert!(decode(open(&server), 0.0).is_ok());

    let denied = Server::start(|_, _| Reply::json(401, "{}"));
    assert!(decode(open(&denied), 0.0).unwrap_err().contains("沒有權限"));
    assert_eq!(denied.requests().len(), 2);
}

#[test]
fn reports_subsonic_error_bodies() {
    let server = Server::start(|_, _| {
        Reply::json(
            200,
            r#"{"subsonic-response":{"status":"failed","error":{"code":70,"message":"x"}}}"#,
        )
    });
    assert!(decode(open(&server), 0.0).unwrap_err().contains("找不到"));
}

#[test]
fn garbage_is_an_error_not_a_hang() {
    let server = Server::start(|_, _| Reply::audio(&[7; 50_000], 0, true));
    assert!(decode(open(&server), 0.0).is_err());
}

/// Lithium 後端轉送網路音訊時，每個回應只給一小段，即使請求的是整個檔案
#[test]
fn continues_when_server_limits_each_range() {
    let data = wav(44100, 5);
    let server = Server::start(move |r, _| {
        let start = r.range_start();
        let end = (start + 200_000).min(data.len());
        let mut reply = Reply::audio(&data, start, true);
        reply.headers.pop();
        reply.headers.push((
            "content-range",
            format!("bytes {start}-{}/{}", end - 1, data.len()),
        ));
        reply.body.truncate(end - start);
        reply
    });
    let media = open(&server);
    let (_, samples) = decode(media.clone(), 0.0).unwrap();
    assert_eq!(samples.len(), 44100 * 5 * 2);
    assert!(
        samples
            .chunks(2)
            .enumerate()
            .all(|(i, f)| frame_number(f) == i as u32)
    );
    let (_, tail) = decode(open(&server), 4.0).unwrap();
    assert_eq!(frame_number(&tail), 44100 * 4);
}
