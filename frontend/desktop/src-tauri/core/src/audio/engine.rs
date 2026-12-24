//! 播放引擎。佇列由前端管理，引擎只知道「目前」與「下一首」，藉此做無縫接軌。

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, unbounded};
use serde::Serialize;

use super::decoder::{Decoder, Message, SourceInfo};
use super::dsp::{Format, Pipeline, db_to_gain};
use super::media::Media;
use super::output::{Output, OutputSpec};
use super::settings::{AudioSettings, ReplayGainMode};

/// 目前這首剩下多久時開始準備下一首
const PRELOAD_SECONDS: f64 = 20.0;
const POSITION_INTERVAL: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReplayGain {
    pub track_db: Option<f64>,
    pub album_db: Option<f64>,
    pub track_peak: Option<f64>,
    pub album_peak: Option<f64>,
}

pub struct PlayRequest {
    /// 由呼叫端決定的識別碼，事件會原樣帶回
    pub token: String,
    pub media: Media,
    pub replay_gain: ReplayGain,
    /// 解碼前已知的長度
    pub duration: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Stopped,
    Loading,
    Playing,
    Paused,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignalPath {
    pub source: SourceInfo,
    pub output: OutputSpec,
    pub resampled: bool,
    pub replay_gain_db: f64,
    pub equalizer: bool,
    /// 送到裝置的取樣值與解碼結果完全相同
    pub bit_perfect: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Event {
    State {
        token: Option<String>,
        status: Status,
        position: f64,
        duration: Option<f64>,
    },
    /// 無縫接到下一首（只在引擎自行換歌時發出）
    Advanced {
        token: String,
    },
    Ended {
        token: String,
    },
    Signal {
        path: Option<SignalPath>,
    },
    /// `device` 為 true 代表問題出在輸出裝置，換一首歌也沒用
    Error {
        token: Option<String>,
        message: String,
        device: bool,
    },
    /// 播放不受影響，但使用者應該知道
    Notice {
        message: String,
    },
}

enum Command {
    Play(PlayRequest, f64),
    SetNext(Option<PlayRequest>),
    Pause,
    Resume,
    Stop,
    Seek(f64),
    Volume(f64),
    Settings(Box<AudioSettings>),
}

#[derive(Clone)]
pub struct Engine {
    commands: Sender<Command>,
}

impl Engine {
    pub fn start(
        settings: AudioSettings,
        emit: impl Fn(Event) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (tx, rx) = unbounded();
        std::thread::Builder::new()
            .name("lithium-engine".into())
            .spawn(move || {
                Player::new(rx, settings.sanitized(), Box::new(emit)).run();
            })?;
        Ok(Self { commands: tx })
    }
    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }
    pub fn play(&self, request: PlayRequest, start: f64) {
        self.send(Command::Play(request, start));
    }
    pub fn set_next(&self, request: Option<PlayRequest>) {
        self.send(Command::SetNext(request));
    }
    pub fn pause(&self) {
        self.send(Command::Pause);
    }
    pub fn resume(&self) {
        self.send(Command::Resume);
    }
    pub fn stop(&self) {
        self.send(Command::Stop);
    }
    pub fn seek(&self, seconds: f64) {
        self.send(Command::Seek(seconds));
    }
    pub fn set_volume(&self, volume: f64) {
        self.send(Command::Volume(volume));
    }
    pub fn set_settings(&self, settings: AudioSettings) {
        self.send(Command::Settings(Box::new(settings)));
    }
}

/// 正在解碼的歌
struct Playing {
    request: Arc<PlayRequest>,
    decoder: Decoder,
    pipeline: Option<Pipeline>,
    /// 已處理、還沒塞進輸出緩衝的取樣
    pending: Vec<f64>,
    offset: usize,
    start: f64,
    ended: bool,
}

/// 輸出緩衝裡屬於某一首歌的區段。解碼會跑在播放前面，要靠它知道現在聽到哪首。
struct Segment {
    request: Arc<PlayRequest>,
    info: SourceInfo,
    start_sample: u64,
    start_seconds: f64,
    gain_db: f64,
    transparent: bool,
}

struct Next {
    request: Arc<PlayRequest>,
    decoder: Option<Decoder>,
    info: Option<SourceInfo>,
}

struct Player {
    commands: Receiver<Command>,
    emit: Box<dyn Fn(Event) + Send>,
    settings: AudioSettings,
    volume: f64,
    output: Option<Output>,
    playing: Option<Playing>,
    next: Option<Next>,
    segments: VecDeque<Segment>,
    paused: bool,
    /// 解碼器與裝置已放掉，恢復時從這裡重新開始
    suspended: Option<(Arc<PlayRequest>, f64)>,
    last_state: Option<(Option<String>, Status, Instant)>,
    last_signal: Option<SignalPath>,
}

impl Player {
    fn new(
        commands: Receiver<Command>,
        settings: AudioSettings,
        emit: Box<dyn Fn(Event) + Send>,
    ) -> Self {
        Self {
            commands,
            emit,
            settings,
            volume: 1.0,
            output: None,
            playing: None,
            next: None,
            segments: VecDeque::new(),
            paused: false,
            suspended: None,
            last_state: None,
            last_signal: None,
        }
    }

    fn run(mut self) {
        loop {
            let active = self.playing.is_some() && !self.paused;
            let wait = Duration::from_millis(if active { 5 } else { 100 });
            match self.commands.recv_timeout(wait) {
                Ok(command) => {
                    self.handle(command);
                    while let Ok(command) = self.commands.try_recv() {
                        self.handle(command);
                    }
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.check_output();
            self.pump();
            self.advance_segments();
            self.report(false);
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Play(request, start) => {
                self.next = None;
                self.paused = false;
                self.begin(Arc::new(request), start);
            }
            Command::SetNext(request) => self.set_next(request),
            Command::Pause => self.pause(),
            Command::Resume => {
                self.paused = false;
                if let Some((request, at)) = self.suspended.take() {
                    self.begin(request, at);
                } else if let Some(output) = &self.output {
                    output.set_paused(false);
                }
            }
            Command::Stop => self.reset(),
            Command::Seek(seconds) => {
                let seconds = if seconds.is_finite() {
                    seconds.max(0.0)
                } else {
                    0.0
                };
                if let Some((_, at)) = &mut self.suspended {
                    *at = seconds;
                } else if let Some(request) = self.audible() {
                    self.rewind_next();
                    self.begin(request, seconds);
                }
            }
            Command::Volume(volume) => {
                self.volume = if volume.is_finite() {
                    volume.clamp(0.0, 1.0)
                } else {
                    1.0
                };
                if let Some(output) = &self.output {
                    output.shared.set_volume(self.output_volume());
                }
                self.report_signal();
            }
            Command::Settings(settings) => self.apply(settings.sanitized()),
        }
        self.report(true);
    }

    fn output_volume(&self) -> f64 {
        if self.settings.bit_perfect {
            1.0
        } else {
            self.volume
        }
    }

    /// 使用者現在聽到的那首
    fn audible(&self) -> Option<Arc<PlayRequest>> {
        self.segments
            .front()
            .map(|s| s.request.clone())
            .or_else(|| self.playing.as_ref().map(|p| p.request.clone()))
            .or_else(|| self.suspended.as_ref().map(|s| s.0.clone()))
    }

    fn position(&self) -> f64 {
        if let Some((_, at)) = &self.suspended {
            return *at;
        }
        if let (Some(segment), Some(output)) = (self.segments.front(), &self.output) {
            let samples = output.heard().saturating_sub(segment.start_sample);
            let frames = samples as f64 / output.spec.channels as f64;
            return segment.start_seconds + frames / output.spec.sample_rate as f64;
        }
        self.playing.as_ref().map_or(0.0, |p| p.start)
    }

    fn duration(&self) -> Option<f64> {
        self.segments
            .front()
            .and_then(|s| s.info.duration)
            .or_else(|| self.audible()?.duration)
    }

    /// 丟掉緩衝內容，從指定位置開始播一首歌。輸出裝置盡量沿用。
    fn begin(&mut self, request: Arc<PlayRequest>, start: f64) {
        self.suspended = None;
        self.segments.clear();
        if let Some(output) = &self.output {
            output.discard();
            output.set_paused(self.paused);
        }
        let decoder = self.decode(&request, start);
        self.playing = Some(Playing {
            request,
            decoder,
            pipeline: None,
            pending: Vec::new(),
            offset: 0,
            start,
            ended: false,
        });
    }

    fn decode(&self, request: &PlayRequest, start: f64) -> Decoder {
        Decoder::spawn(
            request.media.clone(),
            start,
            self.settings.network_buffer_kb as u64 * 1024,
        )
    }

    fn reset(&mut self) {
        self.playing = None;
        self.next = None;
        self.suspended = None;
        self.segments.clear();
        self.output = None;
        self.paused = false;
        self.report_signal();
    }

    /// 記住位置後放掉裝置與解碼器
    fn suspend(&mut self) {
        if let Some(request) = self.audible() {
            let at = self.position();
            self.rewind_next();
            self.playing = None;
            self.segments.clear();
            self.suspended = Some((request, at));
        }
        self.output = None;
    }

    fn pause(&mut self) {
        if self.paused || (self.playing.is_none() && self.segments.is_empty()) {
            return;
        }
        self.paused = true;
        let Some(output) = &self.output else { return };
        output.set_paused(true);
        if output.spec.exclusive {
            // 暫停時不該繼續霸佔裝置，其他程式才能出聲
            std::thread::sleep(Duration::from_secs_f64(
                (output.spec.buffer_ms / 1000.0).min(0.1) + 0.01,
            ));
            self.suspend();
        }
    }

    fn apply(&mut self, settings: AudioSettings) {
        if settings == self.settings {
            return;
        }
        let reopen = self.settings.output_differs(&settings);
        self.settings = settings;
        if self.suspended.is_some() {
            return;
        }
        let (Some(request), at) = (self.audible(), self.position()) else {
            self.output = None;
            return;
        };
        self.rewind_next();
        if reopen {
            self.suspend();
            if self.paused {
                return;
            }
        } else if let Some(output) = &self.output {
            output.shared.set_volume(self.output_volume());
        }
        self.begin(request, at);
    }

    /// 下一首已經提前進了緩衝，但目前這首要重來時，把它退回「下一首」
    fn rewind_next(&mut self) {
        if self.segments.len() > 1
            && let Some(last) = self.segments.back()
        {
            self.next = Some(Next {
                request: last.request.clone(),
                decoder: None,
                info: None,
            });
        } else if let (Some(playing), Some(front)) = (&self.playing, self.segments.front())
            && !Arc::ptr_eq(&playing.request, &front.request)
        {
            self.next = Some(Next {
                request: playing.request.clone(),
                decoder: None,
                info: None,
            });
        }
    }

    fn set_next(&mut self, request: Option<PlayRequest>) {
        let token = request.as_ref().map(|r| r.token.as_str());
        let committed = self
            .playing
            .as_ref()
            .zip(self.segments.front())
            .filter(|(playing, front)| !Arc::ptr_eq(&playing.request, &front.request))
            .map(|(playing, _)| playing.request.token.clone());
        if let Some(committed) = committed {
            if token == Some(committed.as_str()) {
                return;
            }
            // 佇列變了，但舊的下一首已經在緩衝裡：從目前位置重新來過
            if let Some(front) = self.audible() {
                let at = self.position();
                self.begin(front, at);
            }
        } else if self.next.as_ref().map(|n| n.request.token.as_str()) == token {
            return;
        }
        self.next = request.map(|r| Next {
            request: Arc::new(r),
            decoder: None,
            info: None,
        });
    }

    fn check_output(&mut self) {
        let Some(message) = self.output.as_ref().and_then(Output::failure) else {
            return;
        };
        self.suspend();
        self.paused = true;
        (self.emit)(Event::Error {
            token: self.suspended.as_ref().map(|s| s.0.token.clone()),
            message,
            device: true,
        });
        self.report_signal();
        self.report(true);
    }

    fn pump(&mut self) {
        // 每輪有上限，指令才不會被餓死
        for _ in 0..64 {
            self.preload();
            let Some(playing) = &mut self.playing else {
                return;
            };
            if playing.offset < playing.pending.len() {
                let Some(output) = &mut self.output else {
                    return;
                };
                playing.offset += output.push(&playing.pending[playing.offset..]);
                if playing.offset < playing.pending.len() {
                    return;
                }
            }
            if playing.ended {
                if !self.finish_track() {
                    return;
                }
                continue;
            }
            let result = match playing.decoder.messages.try_recv() {
                Ok(Message::Ready(info)) => {
                    if self.configure(info) {
                        Ok(())
                    } else {
                        return;
                    }
                }
                Ok(Message::Chunk(samples)) => match &mut playing.pipeline {
                    Some(pipeline) => pipeline.process(samples).map(|out| {
                        playing.pending = out;
                        playing.offset = 0;
                    }),
                    None => Ok(()),
                },
                Ok(Message::End) => {
                    playing.ended = true;
                    let tail = playing
                        .pipeline
                        .as_mut()
                        .map_or(Ok(Vec::new()), Pipeline::finish);
                    tail.map(|out| {
                        playing.pending = out;
                        playing.offset = 0;
                    })
                }
                Ok(Message::Failed(message)) => Err(message),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => Err("解碼執行緒異常結束".into()),
            };
            if let Err(message) = result {
                return self.fail(message, false);
            }
        }
    }

    fn fail(&mut self, message: String, device: bool) {
        let token = self.playing.as_ref().map(|p| p.request.token.clone());
        self.reset();
        (self.emit)(Event::Error {
            token,
            message,
            device,
        });
        self.report(true);
    }

    /// 目前開著的裝置能不能直接接著播這個格式
    fn reusable(&self, info: &SourceInfo) -> bool {
        self.output
            .as_ref()
            .is_some_and(|o| !o.spec.exclusive || o.request == (info.sample_rate, info.channels))
    }

    /// 知道音源格式後，準備輸出與處理鏈
    fn configure(&mut self, info: SourceInfo) -> bool {
        if !self.reusable(&info) {
            self.output = None;
            // 裝置換了，取樣計數從零開始，舊區段不再有意義
            self.segments.clear();
            let volume = self.output_volume();
            let (rate, channels) = (info.sample_rate, info.channels);
            let mut opened = Output::open(&self.settings, rate, channels, volume);
            if let (Err(reason), true) = (&opened, self.settings.exclusive) {
                (self.emit)(Event::Notice {
                    message: format!("{reason}。已改用共享模式播放"),
                });
                let shared = AudioSettings {
                    exclusive: false,
                    ..self.settings.clone()
                };
                opened = Output::open(&shared, rate, channels, volume);
            }
            match opened {
                Ok(output) => {
                    output.set_paused(self.paused);
                    self.output = Some(output);
                }
                Err(message) => {
                    self.fail(message, true);
                    return false;
                }
            }
        }
        let (Some(output), Some(playing)) = (&self.output, &mut self.playing) else {
            return false;
        };
        let gain_db = replay_gain(&self.settings, &playing.request.replay_gain);
        let equalizer = (self.settings.equalizer.enabled && !self.settings.bit_perfect)
            .then_some(&self.settings.equalizer);
        let from = Format {
            rate: info.sample_rate,
            channels: info.channels,
        };
        let to = Format {
            rate: output.spec.sample_rate,
            channels: output.spec.channels,
        };
        let pipeline = match Pipeline::new(
            from,
            to,
            db_to_gain(gain_db),
            equalizer,
            !self.settings.bit_perfect,
        ) {
            Ok(pipeline) => pipeline,
            Err(message) => {
                self.fail(message, false);
                return false;
            }
        };
        let transparent = pipeline.is_transparent();
        let deeper = info.bits.is_none_or(|bits| bits > output.spec.bits as u32);
        output.set_dither(output.spec.bits < 24 && (deeper || !transparent));
        self.segments.push_back(Segment {
            request: playing.request.clone(),
            info,
            start_sample: output.written(),
            start_seconds: playing.start,
            gain_db,
            transparent,
        });
        playing.pipeline = Some(pipeline);
        self.report_signal();
        self.report(true);
        true
    }

    fn preload(&mut self) {
        let remaining = self.duration().map_or(0.0, |d| d - self.position());
        let ended = self.playing.as_ref().is_none_or(|p| p.ended);
        let Some(next) = &self.next else { return };
        if next.decoder.is_none() && (ended || remaining < PRELOAD_SECONDS) {
            let decoder = self.decode(&next.request, 0.0);
            if let Some(next) = &mut self.next {
                next.decoder = Some(decoder);
            }
        }
    }

    /// 目前這首已全部進緩衝。回傳 true 表示已換到下一首，可以繼續解碼。
    fn finish_track(&mut self) -> bool {
        let drained = self.output.as_ref().is_none_or(Output::silent);
        let Some(next) = &mut self.next else {
            if drained {
                self.end();
            }
            return false;
        };
        if next.info.is_none()
            && let Some(decoder) = &next.decoder
        {
            match decoder.messages.try_recv() {
                Ok(Message::Ready(info)) => next.info = Some(info),
                // 下一首打不開：先把這首播完，再當成一般播放錯誤回報
                Ok(Message::Failed(message)) if drained => {
                    let token = next.request.token.clone();
                    self.reset();
                    (self.emit)(Event::Advanced {
                        token: token.clone(),
                    });
                    (self.emit)(Event::Error {
                        token: Some(token),
                        message,
                        device: false,
                    });
                    self.report(true);
                    return false;
                }
                Ok(Message::Failed(message)) => {
                    // 放回去等播完，通道已空所以用新的包裝
                    let (tx, rx) = crossbeam_channel::bounded(1);
                    let _ = tx.send(Message::Failed(message));
                    if let Some(decoder) = &mut next.decoder {
                        decoder.messages = rx;
                    }
                    return false;
                }
                _ => {}
            }
        }
        let Some(info) = next.info.clone() else {
            return false;
        };
        let seamless = self.settings.gapless && self.reusable(&info);
        if !seamless && !drained {
            return false;
        }
        let Some(Next {
            request,
            decoder: Some(decoder),
            ..
        }) = self.next.take()
        else {
            return false;
        };
        if !seamless {
            // 上一首已播完，區段清掉後 configure 會重新開始計算
            self.segments.clear();
            (self.emit)(Event::Advanced {
                token: request.token.clone(),
            });
        }
        self.playing = Some(Playing {
            request,
            decoder,
            pipeline: None,
            pending: Vec::new(),
            offset: 0,
            start: 0.0,
            ended: false,
        });
        self.configure(info)
    }

    fn end(&mut self) {
        let token = self.audible().map(|r| r.token.clone());
        self.reset();
        if let Some(token) = token {
            (self.emit)(Event::Ended { token });
        }
        self.report(true);
    }

    /// 播放跨過區段邊界時才通知換歌
    fn advance_segments(&mut self) {
        let Some(heard) = self.output.as_ref().map(Output::heard) else {
            return;
        };
        while self
            .segments
            .get(1)
            .is_some_and(|s| heard >= s.start_sample)
        {
            self.segments.pop_front();
            if let Some(front) = self.segments.front() {
                (self.emit)(Event::Advanced {
                    token: front.request.token.clone(),
                });
            }
            self.report_signal();
            self.report(true);
        }
    }

    fn status(&self) -> Status {
        if self.paused {
            Status::Paused
        } else if self.playing.is_none() {
            Status::Stopped
        } else if self.segments.is_empty() || self.starving() {
            Status::Loading
        } else {
            Status::Playing
        }
    }

    /// 緩衝見底，正在等網路
    fn starving(&self) -> bool {
        self.output.as_ref().is_some_and(Output::drained)
            && self.playing.as_ref().is_some_and(|p| !p.ended)
    }

    fn report(&mut self, force: bool) {
        let token = self.audible().map(|r| r.token.clone());
        let status = self.status();
        let due = match &self.last_state {
            Some((t, s, at)) => {
                *t != token
                    || *s != status
                    || (status == Status::Playing && at.elapsed() >= POSITION_INTERVAL)
            }
            None => true,
        };
        if !due && !force {
            return;
        }
        self.last_state = Some((token.clone(), status, Instant::now()));
        (self.emit)(Event::State {
            token,
            status,
            position: self.position(),
            duration: self.duration(),
        });
    }

    fn report_signal(&mut self) {
        // 換歌或跳轉的空檔保留上一次的資訊，畫面才不會閃
        if self.segments.is_empty() && (self.playing.is_some() || self.suspended.is_some()) {
            return;
        }
        let path = self
            .segments
            .front()
            .zip(self.output.as_ref())
            .map(|(segment, output)| SignalPath {
                source: segment.info.clone(),
                resampled: segment.info.sample_rate != output.spec.sample_rate,
                replay_gain_db: segment.gain_db,
                equalizer: self.settings.equalizer.enabled && !self.settings.bit_perfect,
                bit_perfect: output.spec.exclusive
                    && segment.transparent
                    && segment.info.lossless
                    && segment
                        .info
                        .bits
                        .is_some_and(|bits| bits <= output.spec.bits as u32)
                    && self.output_volume() == 1.0,
                output: output.spec.clone(),
            });
        if path != self.last_signal {
            self.last_signal = path.clone();
            (self.emit)(Event::Signal { path });
        }
    }
}

/// 套用的增益 (dB)。沒有標籤時不動，有峰值資訊時保證不削波。
fn replay_gain(settings: &AudioSettings, tags: &ReplayGain) -> f64 {
    if settings.bit_perfect {
        return 0.0;
    }
    let (gain, peak) = match settings.replay_gain {
        ReplayGainMode::Off => return 0.0,
        ReplayGainMode::Track => (
            tags.track_db.or(tags.album_db),
            tags.track_peak.or(tags.album_peak),
        ),
        ReplayGainMode::Album => (
            tags.album_db.or(tags.track_db),
            tags.album_peak.or(tags.track_peak),
        ),
    };
    let Some(gain) = gain.filter(|g| g.is_finite()) else {
        return 0.0;
    };
    let gain = (gain + settings.replay_gain_preamp_db).clamp(-30.0, 20.0);
    match peak {
        Some(peak) if peak > 0.0 => gain.min(-20.0 * peak.log10()),
        _ => gain,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_gain_never_clips() {
        let tags = ReplayGain {
            track_db: Some(6.0),
            track_peak: Some(0.9),
            album_db: Some(-3.0),
            album_peak: None,
        };
        let mut settings = AudioSettings {
            replay_gain: ReplayGainMode::Track,
            ..Default::default()
        };
        assert!((replay_gain(&settings, &tags) - 0.915).abs() < 0.001);
        settings.replay_gain = ReplayGainMode::Album;
        assert_eq!(replay_gain(&settings, &tags), -3.0);
        settings.bit_perfect = true;
        assert_eq!(replay_gain(&settings, &tags), 0.0);
        settings.bit_perfect = false;
        assert_eq!(replay_gain(&settings, &ReplayGain::default()), 0.0);
    }
}
