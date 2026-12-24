//! 不開 GUI 就能測試音訊引擎：
//!   cargo run -p lithium-core --example play -- [--device 識別碼] [--exclusive] [--polling] [--seek 秒] [--pause] 檔案...
//!   cargo run -p lithium-core --example play -- --decode 檔案...

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use lithium_core::audio::decoder::{Decoder, Message};
use lithium_core::audio::settings::ExclusiveTiming;
use lithium_core::audio::{AudioSettings, Engine, Event, Media, PlayRequest, list_devices};

fn main() {
    let mut settings = AudioSettings::default();
    let (mut files, mut seek, mut pause, mut decode) = (Vec::new(), None, false, false);
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--exclusive" => settings.exclusive = true,
            "--device" => settings.device_id = args.next(),
            "--polling" => settings.exclusive_timing = ExclusiveTiming::Polling,
            "--bit-perfect" => settings.bit_perfect = true,
            "--buffer" => {
                settings.device_buffer_ms = args.next().and_then(|v| v.parse().ok()).unwrap_or(0)
            }
            "--seek" => seek = args.next().and_then(|v| v.parse::<f64>().ok()),
            "--pause" => pause = true,
            "--decode" => decode = true,
            _ => files.push(PathBuf::from(arg)),
        }
    }
    if decode {
        return files.iter().for_each(|file| decode_file(file));
    }
    for device in list_devices().unwrap_or_default() {
        println!(
            "{} {} [{}]",
            if device.is_default { "*" } else { " " },
            device.name,
            device.id
        );
    }

    let (tx, rx) = mpsc::channel();
    let engine = Engine::start(settings, move |event| drop(tx.send(event))).unwrap();
    let request = |index: usize| {
        files.get(index).map(|file| PlayRequest {
            token: index.to_string(),
            media: Media::File(file.clone()),
            replay_gain: Default::default(),
            duration: None,
        })
    };
    let Some(first) = request(0) else { return };
    let start = Instant::now();
    engine.play(first, 0.0);
    engine.set_next(request(1));
    let mut index = 0;
    let mut acted = false;
    while let Ok(event) = rx.recv_timeout(Duration::from_secs(10)) {
        println!("{:7.3} {event:?}", start.elapsed().as_secs_f64());
        match event {
            Event::Advanced { .. } => {
                index += 1;
                engine.set_next(request(index + 1));
            }
            Event::Ended { .. } | Event::Error { .. } => break,
            Event::State { position, .. } if position > 0.5 && !acted => {
                acted = true;
                if pause {
                    engine.pause();
                    std::thread::sleep(Duration::from_millis(500));
                    engine.resume();
                }
                if let Some(at) = seek {
                    engine.seek(at);
                }
            }
            _ => {}
        }
    }
}

fn decode_file(file: &std::path::Path) {
    let decoder = Decoder::spawn(Media::File(file.to_path_buf()), 0.0, 0);
    let (mut info, mut samples, mut peak) = (None, 0, 0f64);
    let result = loop {
        match decoder.messages.recv() {
            Ok(Message::Ready(i)) => info = Some(i),
            Ok(Message::Chunk(chunk)) => {
                samples += chunk.len();
                peak = chunk.iter().fold(peak, |a, b| a.max(b.abs()));
            }
            Ok(Message::End) => break "ok".to_string(),
            Ok(Message::Failed(message)) => break message,
            Err(e) => break e.to_string(),
        }
    };
    let frames = info.as_ref().map_or(0, |i| samples / i.channels);
    println!(
        "{} {result} frames={frames} peak={peak:.4} {info:?}",
        file.display()
    );
}
