//! 每首歌一條解碼執行緒。跳轉就是換一條新的，不必中斷卡在網路讀取的舊執行緒。

use std::fs::File;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossbeam_channel::{Receiver, SendTimeoutError, Sender, bounded};
use serde::Serialize;
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::Time;

use super::media::Media;

/// Symphonia 沒有內建 Opus
static CODECS: LazyLock<CodecRegistry> = LazyLock::new(|| {
    let mut registry = CodecRegistry::new();
    symphonia::default::register_enabled_codecs(&mut registry);
    registry.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
    registry
});

const LOSSLESS: [&str; 6] = ["flac", "alac", "pcm", "wavpack", "ape", "tta"];

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub codec: String,
    pub lossless: bool,
    pub sample_rate: u32,
    pub channels: usize,
    pub bits: Option<u32>,
    /// 平均位元率 (kbps)
    pub bitrate: Option<u32>,
    pub duration: Option<f64>,
}

pub enum Message {
    Ready(SourceInfo),
    /// 交錯排列的 PCM。f64 能無損表示 32-bit 整數。
    Chunk(Vec<f64>),
    End,
    Failed(String),
}

pub struct Decoder {
    pub messages: Receiver<Message>,
    cancel: Arc<AtomicBool>,
}

impl Drop for Decoder {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Decoder {
    pub fn spawn(media: Media, start: f64, prebuffer: u64) -> Self {
        let (tx, rx) = bounded(16);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let failed = tx.clone();
        let spawned = std::thread::Builder::new()
            .name("lithium-decode".into())
            .spawn(move || {
                let result = run(media, start, prebuffer, &flag, &tx);
                if !flag.load(Ordering::Relaxed) {
                    let last = match result {
                        Ok(()) => Message::End,
                        Err(message) => Message::Failed(message),
                    };
                    send(&tx, last, &flag);
                }
            });
        if spawned.is_err() {
            let _ = failed.try_send(Message::Failed("無法建立解碼執行緒".into()));
        }
        Self {
            messages: rx,
            cancel,
        }
    }
}

/// ALAC 的位元深度只寫在 magic cookie 的第 6 個位元組
fn alac_bits(codec: &str, cookie: Option<&[u8]>) -> Option<u32> {
    let bits = *cookie.filter(|_| codec == "alac")?.get(5)? as u32;
    [16, 20, 24, 32].contains(&bits).then_some(bits)
}

fn send(tx: &Sender<Message>, mut message: Message, cancel: &AtomicBool) -> bool {
    loop {
        match tx.send_timeout(message, Duration::from_millis(50)) {
            Ok(()) => return true,
            Err(SendTimeoutError::Disconnected(_)) => return false,
            Err(SendTimeoutError::Timeout(back)) => {
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                message = back;
            }
        }
    }
}

fn run(
    media: Media,
    start: f64,
    prebuffer: u64,
    cancel: &Arc<AtomicBool>,
    tx: &Sender<Message>,
) -> Result<(), String> {
    let mut hint = Hint::new();
    let source: Box<dyn MediaSource> = match &media {
        Media::File(path) => {
            if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                hint.with_extension(ext);
            }
            Box::new(File::open(path).map_err(|e| format!("無法開啟檔案：{e}"))?)
        }
        Media::Http(http) => {
            http.wait_ready(prebuffer, cancel)?;
            if let Some(kind) = http.content_type() {
                hint.mime_type(&kind);
            }
            Box::new(http.reader(cancel.clone()))
        }
    };
    let byte_len = source.byte_len();
    let stream = MediaSourceStream::new(source, Default::default());
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| format!("無法辨識音訊格式：{e}"))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("檔案裡沒有音軌")?;
    let track_id = track.id;
    let time_base = track.time_base;
    let params = match &track.codec_params {
        Some(CodecParameters::Audio(params)) => params.clone(),
        _ => return Err("不支援的音訊編碼".into()),
    };
    let duration = match (time_base, track.duration) {
        (Some(base), Some(ticks)) => base.calc_duration(ticks).map(|t| t.as_secs_f64()),
        _ => None,
    }
    .or_else(|| Some(track.num_frames? as f64 / params.sample_rate? as f64))
    .filter(|d| *d > 0.0);

    let mut decoder = CODECS
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|e| format!("不支援的音訊編碼：{e}"))?;
    let codec = decoder.codec_info().short_name.to_string();

    // 跳轉不一定能落在準確位置，多出來的影格在下面丟掉
    let mut skip_seconds = 0.0;
    if start > 0.0 {
        let time = Time::try_from_secs_f64(start).ok_or("無效的播放位置")?;
        let to = SeekTo::Time {
            time,
            track_id: Some(track_id),
        };
        match format.seek(SeekMode::Accurate, to) {
            Ok(at) => {
                decoder.reset();
                if let Some(base) = time_base {
                    let gap = base.calc_time_saturating(at.required_ts).as_secs_f64()
                        - base.calc_time_saturating(at.actual_ts).as_secs_f64();
                    skip_seconds = gap.max(0.0);
                }
            }
            // 轉碼中的串流不能跳轉，只能從頭解碼到目標
            Err(_) => skip_seconds = start,
        }
    }

    let mut ready = false;
    let mut skip = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(());
        }
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            // 有些封裝格式用 EOF 錯誤表示結尾
            Err(Error::IoError(e)) if ready && e.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(e) => return Err(format!("讀取音訊失敗：{e}")),
        };
        if packet.track_id != track_id {
            continue;
        }
        let buffer = match decoder.decode(&packet) {
            Ok(buffer) => buffer,
            // 單一損壞的封包不該讓整首歌停下來
            Err(Error::DecodeError(_)) => continue,
            Err(e) => return Err(format!("解碼失敗：{e}")),
        };
        if buffer.frames() == 0 {
            continue;
        }
        let rate = buffer.spec().rate();
        let channels = buffer.spec().channels().count();
        if !ready {
            ready = true;
            skip = (skip_seconds * rate as f64).round() as usize * channels;
            let lossless = LOSSLESS.iter().any(|name| codec.starts_with(name));
            let info = SourceInfo {
                lossless,
                // 有損格式沒有位元深度可言，部分封裝仍會填 32
                bits: params
                    .bits_per_sample
                    .or_else(|| alac_bits(&codec, params.extra_data.as_deref()))
                    .filter(|_| lossless),
                bitrate: byte_len
                    .zip(duration)
                    .map(|(bytes, secs)| (bytes as f64 * 8.0 / secs / 1000.0).round() as u32),
                codec: codec.clone(),
                sample_rate: rate,
                channels,
                duration,
            };
            if !send(tx, Message::Ready(info), cancel) {
                return Ok(());
            }
        }
        let mut samples = Vec::new();
        buffer.copy_to_vec_interleaved::<f64>(&mut samples);
        if skip > 0 {
            let n = skip.min(samples.len());
            samples.drain(..n);
            skip -= n;
        }
        if !samples.is_empty() && !send(tx, Message::Chunk(samples), cancel) {
            return Ok(());
        }
    }
    if ready {
        Ok(())
    } else {
        Err("檔案裡沒有可播放的音訊".into())
    }
}
