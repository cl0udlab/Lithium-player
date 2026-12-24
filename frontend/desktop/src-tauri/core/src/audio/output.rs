//! 輸出裝置。共享模式走 cpal（跨平台），獨佔模式走 WASAPI。

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, FromSample, SampleFormat, SizedSample, StreamConfig, SupportedBufferSize};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::Serialize;

use super::settings::AudioSettings;

/// 淡入淡出長度，避免暫停與調音量時的爆音
const RAMP_SECONDS: f64 = 0.005;
/// 共享模式下系統混音器的大約延遲
const SHARED_LATENCY_MS: f64 = 30.0;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

pub fn list_devices() -> Result<Vec<Device>, String> {
    let host = cpal::default_host();
    let default = host.default_output_device().and_then(|d| d.id().ok());
    let devices = host
        .output_devices()
        .map_err(|e| format!("無法列出音訊裝置：{e}"))?;
    Ok(devices
        .filter_map(|device| {
            let id = device.id().ok()?;
            Some(Device {
                is_default: default.as_ref() == Some(&id),
                name: device.description().ok()?.name().to_string(),
                id: id.to_string(),
            })
        })
        .collect())
}

/// 引擎與音訊回呼共用的狀態，回呼端只碰原子變數
pub struct Shared {
    volume: AtomicU64,
    paused: AtomicBool,
    dither: AtomicBool,
    /// 在這個取樣序號之前的內容都丟掉（跳轉時用）
    discard_until: AtomicU64,
    consumed: AtomicU64,
    failure: Mutex<Option<String>>,
}

impl Shared {
    pub fn set_volume(&self, volume: f64) {
        self.volume.store(volume.to_bits(), Ordering::Relaxed);
    }
    fn fail(&self, message: String) {
        self.failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert(message);
    }
}

struct Feed {
    ring: Consumer<f64>,
    shared: Arc<Shared>,
    channels: usize,
    gain: f64,
    step: f64,
}

impl Feed {
    fn fill(&mut self, out: &mut [f64]) {
        let mut consumed = self.shared.consumed.load(Ordering::Relaxed);
        let discard = self.shared.discard_until.load(Ordering::Acquire);
        if consumed < discard {
            let n = ((discard - consumed) as usize).min(self.ring.slots());
            if let Ok(chunk) = self.ring.read_chunk(n) {
                chunk.commit_all();
                consumed += n as u64;
            }
            self.gain = 0.0;
        }
        let target = if self.shared.paused.load(Ordering::Relaxed) {
            0.0
        } else {
            f64::from_bits(self.shared.volume.load(Ordering::Relaxed))
        };
        let silent =
            target == 0.0 && self.gain == 0.0 && self.shared.paused.load(Ordering::Relaxed);
        let mut written = 0;
        if !silent && consumed >= discard {
            let want = out.len().min(self.ring.slots());
            let want = want - want % self.channels;
            if let Ok(chunk) = self.ring.read_chunk(want) {
                let (a, b) = chunk.as_slices();
                out[..a.len()].copy_from_slice(a);
                out[a.len()..want].copy_from_slice(b);
                chunk.commit_all();
                written = want;
                consumed += want as u64;
            }
        }
        if self.gain != target || target != 1.0 {
            for frame in out[..written].chunks_exact_mut(self.channels) {
                let gap = target - self.gain;
                self.gain += gap.clamp(-self.step, self.step);
                for sample in frame {
                    *sample *= self.gain;
                }
            }
        }
        out[written..].fill(0.0);
        self.shared.consumed.store(consumed, Ordering::Release);
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputSpec {
    pub device: String,
    pub exclusive: bool,
    pub sample_rate: u32,
    pub channels: usize,
    pub bits: u16,
    pub float: bool,
    /// 裝置緩衝 (毫秒)
    pub buffer_ms: f64,
}

enum Handle {
    Cpal {
        _stream: cpal::Stream,
    },
    #[cfg(windows)]
    Exclusive {
        _thread: exclusive::Thread,
    },
}

pub struct Output {
    pub spec: OutputSpec,
    pub shared: Arc<Shared>,
    /// 開啟時要求的來源格式，獨佔模式用來判斷下一首能不能沿用
    pub request: (u32, usize),
    ring: Producer<f64>,
    written: u64,
    /// 環形緩衝見底的時間，用來推算裝置緩衝還剩多少沒播完
    drained_at: Cell<Option<Instant>>,
    _handle: Handle,
}

impl Output {
    pub fn written(&self) -> u64 {
        self.written
    }
    fn consumed(&self) -> u64 {
        self.shared.consumed.load(Ordering::Acquire)
    }
    fn latency(&self) -> Duration {
        let ms = if self.spec.exclusive {
            self.spec.buffer_ms
        } else {
            self.spec.buffer_ms.max(SHARED_LATENCY_MS)
        };
        Duration::from_secs_f64(ms / 1000.0)
    }
    /// 環形緩衝已空 (裝置緩衝裡可能還有聲音)
    pub fn drained(&self) -> bool {
        let drained = self.consumed() >= self.written;
        match (drained, self.drained_at.get()) {
            (true, None) => self.drained_at.set(Some(Instant::now())),
            (false, Some(_)) => self.drained_at.set(None),
            _ => {}
        }
        drained
    }
    /// 使用者實際聽到的取樣位置
    pub fn heard(&self) -> u64 {
        let mut behind = self.latency();
        if self.drained()
            && let Some(at) = self.drained_at.get()
        {
            behind = behind.saturating_sub(at.elapsed());
        }
        let frames = (behind.as_secs_f64() * self.spec.sample_rate as f64) as u64;
        self.consumed()
            .saturating_sub(frames * self.spec.channels as u64)
    }
    /// 所有聲音都播完了，可以安全關閉裝置
    pub fn silent(&self) -> bool {
        self.drained() && self.heard() >= self.written
    }
    pub fn failure(&self) -> Option<String> {
        self.shared
            .failure
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
    pub fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Relaxed);
    }
    pub fn set_dither(&self, dither: bool) {
        self.shared.dither.store(dither, Ordering::Relaxed);
    }
    /// 丟掉所有還沒播出的內容
    pub fn discard(&self) {
        self.shared
            .discard_until
            .store(self.written, Ordering::Release);
    }
    /// 回傳實際寫入的取樣數
    pub fn push(&mut self, samples: &[f64]) -> usize {
        let n = samples.len().min(self.ring.slots());
        let n = n - n % self.spec.channels;
        if n > 0
            && let Ok(chunk) = self.ring.write_chunk_uninit(n)
        {
            chunk.fill_from_iter(samples[..n].iter().copied());
            self.written += n as u64;
        }
        n
    }

    pub fn open(
        settings: &AudioSettings,
        rate: u32,
        channels: usize,
        volume: f64,
    ) -> Result<Self, String> {
        #[cfg(windows)]
        if settings.exclusive {
            return exclusive::open(settings, rate, channels, volume);
        }
        #[cfg(not(windows))]
        if settings.exclusive {
            return Err("獨佔模式目前只支援 Windows (WASAPI)".into());
        }
        open_shared(settings, rate, channels, volume)
    }
}

fn plumbing(
    settings: &AudioSettings,
    rate: u32,
    channels: usize,
    volume: f64,
) -> (Producer<f64>, Feed) {
    let frames = (rate as u64 * settings.decode_buffer_ms as u64 / 1000) as usize;
    let (producer, consumer) = RingBuffer::new(frames.max(4096) * channels);
    let shared = Arc::new(Shared {
        volume: AtomicU64::new(volume.to_bits()),
        paused: AtomicBool::new(false),
        dither: AtomicBool::new(false),
        discard_until: AtomicU64::new(0),
        consumed: AtomicU64::new(0),
        failure: Mutex::new(None),
    });
    let feed = Feed {
        ring: consumer,
        shared,
        channels,
        gain: volume,
        step: 1.0 / (RAMP_SECONDS * rate as f64),
    };
    (producer, feed)
}

fn open_shared(
    settings: &AudioSettings,
    rate: u32,
    channels: usize,
    volume: f64,
) -> Result<Output, String> {
    let host = cpal::default_host();
    let device = match &settings.device_id {
        Some(id) => id
            .parse()
            .ok()
            .and_then(|id| host.device_by_id(&id))
            .ok_or("找不到選擇的輸出裝置，請到音訊設定重新選擇")?,
        None => host
            .default_output_device()
            .ok_or("系統沒有可用的輸出裝置")?,
    };
    let name = device
        .description()
        .map(|d| d.name().to_string())
        .unwrap_or_else(|_| "未知裝置".into());
    let supported = device
        .default_output_config()
        .map_err(|e| format!("無法取得「{name}」的格式：{e}"))?;
    let format = supported.sample_format();
    let mut config: StreamConfig = supported.config();
    let limits = *supported.buffer_size();
    if settings.device_buffer_ms > 0 {
        let frames = config.sample_rate * settings.device_buffer_ms / 1000;
        config.buffer_size = BufferSize::Fixed(match limits {
            SupportedBufferSize::Range { min, max } => frames.clamp(min, max.max(min)),
            SupportedBufferSize::Unknown => frames,
        });
    }
    let out_channels = config.channels as usize;
    let (ring, feed) = plumbing(settings, config.sample_rate, out_channels, volume);
    let shared = feed.shared.clone();
    let result = match format {
        SampleFormat::F32 => build::<f32>(&device, &config, feed),
        SampleFormat::F64 => build::<f64>(&device, &config, feed),
        SampleFormat::I16 => build::<i16>(&device, &config, feed),
        SampleFormat::I24 => build::<cpal::I24>(&device, &config, feed),
        SampleFormat::I32 => build::<i32>(&device, &config, feed),
        SampleFormat::U8 => build::<u8>(&device, &config, feed),
        SampleFormat::U16 => build::<u16>(&device, &config, feed),
        other => return Err(format!("「{name}」使用不支援的格式 {other}")),
    };
    let stream = result.map_err(|e| format!("無法開啟「{name}」：{e}"))?;
    stream
        .play()
        .map_err(|e| format!("無法啟動「{name}」：{e}"))?;
    Ok(Output {
        spec: OutputSpec {
            device: name,
            exclusive: false,
            sample_rate: config.sample_rate,
            channels: out_channels,
            bits: (format.sample_size() * 8) as u16,
            float: format.is_float(),
            buffer_ms: match config.buffer_size {
                BufferSize::Fixed(frames) => frames as f64 * 1000.0 / config.sample_rate as f64,
                BufferSize::Default => 0.0,
            },
        },
        shared,
        request: (rate, channels),
        ring,
        written: 0,
        drained_at: Cell::new(None),
        _handle: Handle::Cpal { _stream: stream },
    })
}

fn build<T>(
    device: &cpal::Device,
    config: &StreamConfig,
    mut feed: Feed,
) -> Result<cpal::Stream, cpal::Error>
where
    T: SizedSample + FromSample<f64>,
{
    let shared = feed.shared.clone();
    let mut scratch: Vec<f64> = Vec::new();
    device.build_output_stream(
        *config,
        move |out: &mut [T], _: &cpal::OutputCallbackInfo| {
            scratch.resize(out.len(), 0.0);
            feed.fill(&mut scratch);
            for (to, from) in out.iter_mut().zip(&scratch) {
                *to = T::from_sample(from.clamp(-1.0, 1.0));
            }
        },
        move |error: cpal::Error| {
            use cpal::ErrorKind::*;
            // 這幾種 cpal 會自己恢復，串流仍然有效
            if !matches!(error.kind(), DeviceChanged | Xrun | RealtimeDenied) {
                shared.fail(format!("音訊裝置中斷：{error}"));
            }
        },
        None,
    )
}

#[cfg(windows)]
mod exclusive {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::{Sender, channel};
    use std::thread::JoinHandle;
    use std::time::Duration;

    use wasapi::{
        AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat,
        calculate_period_100ns, initialize_mta,
    };

    use super::*;
    use crate::audio::dsp::{Dither, quantize};
    use crate::audio::settings::ExclusiveTiming;

    /// 音源取樣率不支援時的替代順序，同倍數優先
    const RATES: [u32; 10] = [
        44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000, 705_600, 768_000,
    ];

    pub struct Thread {
        stop: Arc<AtomicBool>,
        join: Option<JoinHandle<()>>,
    }

    impl Drop for Thread {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            // 等執行緒真的放開裝置，重新開啟時才不會撞到自己
            if let Some(join) = self.join.take() {
                let _ = join.join();
            }
        }
    }

    type Opened = (OutputSpec, Producer<f64>, Arc<Shared>);

    pub fn open(
        settings: &AudioSettings,
        rate: u32,
        channels: usize,
        volume: f64,
    ) -> Result<Output, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let (flag, settings) = (stop.clone(), settings.clone());
        let join = std::thread::Builder::new()
            .name("lithium-wasapi".into())
            .spawn(move || run(&settings, rate, channels, volume, &flag, tx))
            .map_err(|e| e.to_string())?;
        let thread = Thread {
            stop,
            join: Some(join),
        };
        let (spec, ring, shared) = rx
            .recv()
            .map_err(|_| "獨佔輸出執行緒異常結束".to_string())??;
        Ok(Output {
            spec,
            shared,
            request: (rate, channels),
            ring,
            written: 0,
            drained_at: Cell::new(None),
            _handle: Handle::Exclusive { _thread: thread },
        })
    }

    fn explain(error: &WasapiError) -> String {
        let WasapiError::Windows(inner) = error else {
            return error.to_string();
        };
        match inner.code().0 as u32 {
            0x8889_000A => "裝置正被其他程式獨佔使用".into(),
            0x8889_000E => "此裝置不允許獨佔模式，請到 Windows 音效設定的「進階」開啟".into(),
            0x8889_0008 => "裝置不支援這個格式".into(),
            0x8889_0004 => "音訊裝置已移除或設定已變更".into(),
            _ => error.to_string(),
        }
    }

    fn rate_candidates(settings: &AudioSettings, source: u32) -> Vec<u32> {
        let wanted = settings.sample_rate.unwrap_or(source);
        let related = |r: &u32| r.is_multiple_of(wanted) || wanted.is_multiple_of(*r);
        let mut rates = vec![wanted];
        // 先往上找同倍數，再往下，最後才是其他取樣率
        rates.extend(RATES.iter().filter(|r| **r > wanted && related(r)));
        rates.extend(RATES.iter().rev().filter(|r| **r < wanted && related(r)));
        rates.extend(RATES.iter().rev().filter(|r| !related(r)));
        rates
    }

    /// (容器位元, 有效位元)
    fn depth_candidates(settings: &AudioSettings) -> Vec<(u16, u16)> {
        let all = [(32, 32), (32, 24), (24, 24), (16, 16)];
        let mut depths = all.to_vec();
        if let Some(bits) = settings.bit_depth {
            depths.sort_by_key(|d| d.1 != bits);
        }
        depths
    }

    fn negotiate(
        client: &AudioClient,
        settings: &AudioSettings,
        rate: u32,
        channels: usize,
    ) -> Option<(WaveFormat, u16, u16)> {
        let mut layouts = vec![channels.max(2)];
        if channels > 2 {
            layouts.push(2);
        }
        for rate in rate_candidates(settings, rate) {
            for &layout in &layouts {
                for (stored, valid) in depth_candidates(settings) {
                    let format = WaveFormat::new(
                        stored as usize,
                        valid as usize,
                        SampleType::Int,
                        rate as usize,
                        layout,
                        None,
                    );
                    if let Ok(format) = client.is_supported_exclusive_with_quirks(&format) {
                        return Some((format, stored, valid));
                    }
                }
            }
        }
        None
    }

    fn mode(timing: ExclusiveTiming, period: i64, default_period: i64) -> StreamMode {
        match timing {
            ExclusiveTiming::Event => StreamMode::EventsExclusive { period_hns: period },
            ExclusiveTiming::Polling => StreamMode::PollingExclusive {
                period_hns: default_period.min(period),
                buffer_duration_hns: period,
            },
        }
    }

    fn run(
        settings: &AudioSettings,
        rate: u32,
        channels: usize,
        volume: f64,
        stop: &AtomicBool,
        reply: Sender<Result<Opened, String>>,
    ) {
        let _ = initialize_mta();
        let prepared = (|| {
            let enumerator = DeviceEnumerator::new().map_err(|e| explain(&e))?;
            let device = match &settings.device_id {
                // cpal 的識別碼是 "wasapi:<端點 ID>"
                Some(id) => enumerator.get_device(id.split_once(':').map_or(id.as_str(), |p| p.1)),
                None => enumerator.get_default_device(Direction::Render),
            }
            .map_err(|_| "找不到選擇的輸出裝置，請到音訊設定重新選擇".to_string())?;
            let name = device
                .get_friendlyname()
                .unwrap_or_else(|_| "未知裝置".into());
            let mut client = device.get_iaudioclient().map_err(|e| explain(&e))?;
            let (format, stored, valid) = negotiate(&client, settings, rate, channels)
                .ok_or_else(|| format!("「{name}」不允許獨佔模式，或沒有可用的格式"))?;
            let (default_period, _) = client.get_device_period().map_err(|e| explain(&e))?;
            let wanted = match settings.device_buffer_ms {
                // 輪詢靠執行緒定時補資料，需要比事件驅動更多的餘裕
                0 if settings.exclusive_timing == ExclusiveTiming::Polling => default_period * 4,
                0 => default_period,
                ms => ms as i64 * 10_000,
            };
            // Intel HDA 需要 128 位元組對齊
            let period = client
                .calculate_aligned_period_near(wanted, Some(128), &format)
                .map_err(|e| explain(&e))?;
            let timing = settings.exclusive_timing;
            let mut result = client.initialize_client(
                &format,
                Direction::Render,
                mode(timing, period, default_period),
                None,
            );
            if let Err(WasapiError::Windows(e)) = &result
                && e.code().0 as u32 == 0x8889_0019
            {
                // AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED：照文件用驅動回報的大小再開一次
                let frames = client.get_buffer_size().map_err(|e| explain(&e))?;
                let period =
                    calculate_period_100ns(frames as i64, format.get_samplespersec() as i64);
                client = device.get_iaudioclient().map_err(|e| explain(&e))?;
                result = client.initialize_client(
                    &format,
                    Direction::Render,
                    mode(timing, period, default_period),
                    None,
                );
            }
            result.map_err(|e| format!("無法獨佔「{name}」：{}", explain(&e)))?;
            let event = match timing {
                ExclusiveTiming::Event => {
                    Some(client.set_get_eventhandle().map_err(|e| explain(&e))?)
                }
                ExclusiveTiming::Polling => None,
            };
            let render = client.get_audiorenderclient().map_err(|e| explain(&e))?;
            let frames = client.get_buffer_size().map_err(|e| explain(&e))?;
            let spec = OutputSpec {
                device: name,
                exclusive: true,
                sample_rate: format.get_samplespersec(),
                channels: format.get_nchannels() as usize,
                bits: valid,
                float: false,
                buffer_ms: frames as f64 * 1000.0 / format.get_samplespersec() as f64,
            };
            Ok((spec, client, render, event, stored))
        })();
        let (spec, client, render, event, stored) = match prepared {
            Ok(parts) => parts,
            Err(message) => {
                let _ = reply.send(Err(message));
                return;
            }
        };
        let (ring, mut feed) = plumbing(settings, spec.sample_rate, spec.channels, volume);
        let shared = feed.shared.clone();
        let (channels, valid) = (spec.channels, spec.bits);
        let poll = Duration::from_secs_f64((spec.buffer_ms / 4000.0).clamp(0.001, 0.05));
        if reply.send(Ok((spec, ring, shared.clone()))).is_err() {
            return;
        }

        let _priority = Priority::raise();
        let mut samples = Vec::new();
        let mut bytes = Vec::new();
        let mut dither = Dither::default();
        let mut write = || -> Result<(), WasapiError> {
            let frames = client.get_available_space_in_frames()? as usize;
            if frames == 0 {
                return Ok(());
            }
            samples.resize(frames * channels, 0.0);
            feed.fill(&mut samples);
            let dithered =
                shared.dither.load(Ordering::Relaxed) || (valid == 16 && feed.gain != 1.0);
            quantize(
                &samples,
                valid,
                stored,
                dithered.then_some(&mut dither),
                &mut bytes,
            );
            render.write_to_device(&bytes, None)
        };
        let result = (|| {
            write()?;
            client.start_stream()?;
            while !stop.load(Ordering::Relaxed) {
                match &event {
                    Some(event) => event.wait_for_event(2000)?,
                    None => std::thread::sleep(poll),
                }
                write()?;
            }
            client.stop_stream()
        })();
        if let Err(error) = result {
            shared.fail(format!("獨佔輸出中斷：{}", explain(&error)));
        }
    }

    /// 向 MMCSS 登記為 Pro Audio，系統忙碌時才不會斷音
    struct Priority(windows_sys::Win32::Foundation::HANDLE);

    impl Priority {
        fn raise() -> Self {
            let name: Vec<u16> = "Pro Audio\0".encode_utf16().collect();
            let mut index = 0;
            // SAFETY: name 以 NUL 結尾，index 是有效指標
            Self(unsafe {
                windows_sys::Win32::System::Threading::AvSetMmThreadCharacteristicsW(
                    name.as_ptr(),
                    &mut index,
                )
            })
        }
    }

    impl Drop for Priority {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: 由同一條執行緒的 AvSetMmThreadCharacteristicsW 取得
                unsafe {
                    windows_sys::Win32::System::Threading::AvRevertMmThreadCharacteristics(self.0)
                };
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn prefers_source_rate_then_same_family() {
            let settings = AudioSettings::default();
            let rates = rate_candidates(&settings, 44_100);
            assert_eq!(rates[..3], [44_100, 88_200, 176_400]);
            assert_eq!(rate_candidates(&settings, 96_000)[1], 192_000);
        }

        #[test]
        fn honours_requested_depth() {
            let settings = AudioSettings {
                bit_depth: Some(16),
                ..Default::default()
            };
            assert_eq!(depth_candidates(&settings)[0], (16, 16));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(volume: f64) -> (Producer<f64>, Feed) {
        plumbing(&AudioSettings::default(), 48000, 2, volume)
    }

    #[test]
    fn full_volume_is_untouched() {
        let (mut ring, mut feed) = feed(1.0);
        for i in 0..8 {
            ring.push(i as f64 / 10.0).unwrap();
        }
        let mut out = [9.0; 10];
        feed.fill(&mut out);
        assert_eq!(out, [0.0, 0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.0, 0.0]);
        assert_eq!(feed.shared.consumed.load(Ordering::Relaxed), 8);
    }

    #[test]
    fn discard_skips_stale_audio() {
        let (mut ring, mut feed) = feed(1.0);
        for _ in 0..6 {
            ring.push(0.5).unwrap();
        }
        feed.shared.discard_until.store(6, Ordering::Relaxed);
        for _ in 0..2 {
            ring.push(1.0).unwrap();
        }
        let mut out = [0.0; 4];
        feed.fill(&mut out);
        assert!(out[0] > 0.0 && out[0] < 0.1, "從新內容淡入");
        assert_eq!(feed.shared.consumed.load(Ordering::Relaxed), 8);
    }

    #[test]
    fn pause_fades_then_holds_position() {
        let (mut ring, mut feed) = feed(1.0);
        for _ in 0..4000 {
            ring.push(1.0).unwrap();
        }
        feed.shared.paused.store(true, Ordering::Relaxed);
        let mut out = vec![0.0; 1000];
        feed.fill(&mut out);
        assert!(out[0] > 0.9 && out[999] == 0.0);
        let held = feed.shared.consumed.load(Ordering::Relaxed);
        feed.fill(&mut out);
        assert_eq!(feed.shared.consumed.load(Ordering::Relaxed), held);
    }
}
