//! 解碼後、送進輸出緩衝前的處理：增益、聲道、等化器、重採樣。

use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Indexing, Resampler};

use std::collections::VecDeque;

use super::settings::{EQ_BANDS, Equalizer};

const RESAMPLE_CHUNK: usize = 1024;

pub fn db_to_gain(db: f64) -> f64 {
    10f64.powf(db / 20.0)
}

/// RBJ peaking EQ, transposed direct form II
#[derive(Clone)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    state: Vec<[f64; 2]>,
}

impl Biquad {
    fn peaking(rate: f64, freq: f64, gain_db: f64, channels: usize) -> Self {
        let a = 10f64.powf(gain_db / 40.0);
        let w = std::f64::consts::TAU * freq / rate;
        let alpha = w.sin() / (2.0 * std::f64::consts::SQRT_2);
        let a0 = 1.0 + alpha / a;
        Self {
            b: [
                (1.0 + alpha * a) / a0,
                -2.0 * w.cos() / a0,
                (1.0 - alpha * a) / a0,
            ],
            a: [-2.0 * w.cos() / a0, (1.0 - alpha / a) / a0],
            state: vec![[0.0; 2]; channels],
        }
    }
    fn run(&mut self, x: f64, channel: usize) -> f64 {
        let s = &mut self.state[channel];
        let y = self.b[0] * x + s[0];
        s[0] = self.b[1] * x - self.a[0] * y + s[1];
        s[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

struct Resample {
    inner: Fft<f64>,
    channels: usize,
    ratio: f64,
    pending: Vec<f64>,
    /// 開頭要丟掉的濾波器延遲 (影格)
    delay: usize,
    fed: u64,
    produced: u64,
}

impl Resample {
    fn new(from: u32, to: u32, channels: usize) -> Result<Self, String> {
        let inner = Fft::new(
            from as usize,
            to as usize,
            RESAMPLE_CHUNK,
            channels,
            FixedSync::Input,
        )
        .map_err(|e| format!("無法建立重採樣器：{e}"))?;
        Ok(Self {
            delay: inner.output_delay(),
            inner,
            channels,
            ratio: to as f64 / from as f64,
            pending: Vec::new(),
            fed: 0,
            produced: 0,
        })
    }

    fn step(&mut self, partial: Option<usize>, out: &mut Vec<f64>) -> Result<(), String> {
        let frames = self.inner.input_frames_next();
        let have = partial.unwrap_or(frames);
        let mut input = Indexing::new();
        if partial.is_some() {
            input = input.partial_len(have);
        }
        let adapter = InterleavedSlice::new(
            &self.pending,
            self.channels,
            self.pending.len() / self.channels,
        )
        .map_err(|e| e.to_string())?;
        let result = self
            .inner
            .process(&adapter, Some(&input))
            .map_err(|e| format!("重採樣失敗：{e}"))?
            .take_data();
        let skip = self.delay.min(result.len() / self.channels);
        self.delay -= skip;
        out.extend_from_slice(&result[skip * self.channels..]);
        self.produced += (result.len() / self.channels - skip) as u64;
        self.pending.drain(..have * self.channels);
        Ok(())
    }

    fn feed(&mut self, samples: &[f64]) -> Result<Vec<f64>, String> {
        self.pending.extend_from_slice(samples);
        self.fed += (samples.len() / self.channels) as u64;
        let mut out = Vec::new();
        while self.pending.len() / self.channels >= self.inner.input_frames_next() {
            self.step(None, &mut out)?;
        }
        Ok(out)
    }

    /// 擠出濾波器裡剩下的影格，並裁成準確長度，接下一首才不會有縫
    fn finish(&mut self) -> Result<Vec<f64>, String> {
        let target = (self.fed as f64 * self.ratio).round() as u64;
        let mut out = Vec::new();
        while self.produced < target {
            let rest = self.pending.len() / self.channels;
            self.step(Some(rest), &mut out)?;
        }
        let extra = (self.produced - target) as usize * self.channels;
        out.truncate(out.len().saturating_sub(extra));
        Ok(out)
    }
}

const LOOKAHEAD_SECONDS: f64 = 0.0015;
const RELEASE_SECONDS: f64 = 0.06;

/// 前視限幅器。有損解碼與重採樣後的峰值常會超過 0 dB，直接切平會產生刺耳的諧波，
/// 所以提早把音量平順壓下來。沒有超過 0 dB 的內容一個位元都不會改。
struct Limiter {
    channels: usize,
    lookahead: usize,
    release: f64,
    delayed: VecDeque<f64>,
    /// 視窗內的最小增益 (單調佇列)：(影格序號, 需要的增益)
    lowest: VecDeque<(u64, f64)>,
    held: f64,
    recent: VecDeque<f64>,
    /// `recent` 裡不是 1 的個數，為 0 時完全不處理
    active: usize,
    frame: u64,
}

impl Limiter {
    fn new(rate: u32, channels: usize) -> Self {
        let lookahead = ((rate as f64 * LOOKAHEAD_SECONDS) as usize).max(1);
        Self {
            channels,
            lookahead,
            release: 1.0 - (-1.0 / (RELEASE_SECONDS * rate as f64)).exp(),
            delayed: VecDeque::new(),
            lowest: VecDeque::new(),
            held: 1.0,
            recent: std::iter::repeat_n(1.0, lookahead).collect(),
            active: 0,
            frame: 0,
        }
    }

    /// 推進一個影格，回傳 `lookahead - 1` 影格之前那個位置的增益
    fn gain(&mut self, peak: f64) -> f64 {
        let needed = if peak > 1.0 { 1.0 / peak } else { 1.0 };
        while self.lowest.back().is_some_and(|l| l.1 >= needed) {
            self.lowest.pop_back();
        }
        self.lowest.push_back((self.frame, needed));
        if self.lowest[0].0 + self.lookahead as u64 <= self.frame {
            self.lowest.pop_front();
        }
        self.frame += 1;

        let released = self.held + (1.0 - self.held) * self.release;
        let released = if released > 0.999_999 { 1.0 } else { released };
        self.held = released.min(self.lowest[0].1);
        self.recent.push_back(self.held);
        self.active += (self.held != 1.0) as usize;
        self.active -= (self.recent.pop_front() != Some(1.0)) as usize;
        if self.active == 0 {
            1.0
        } else {
            self.recent.iter().sum::<f64>() / self.lookahead as f64
        }
    }

    fn emit(&mut self, gain: f64, out: &mut Vec<f64>) {
        for sample in self.delayed.drain(..self.channels) {
            out.push(if gain == 1.0 { sample } else { sample * gain });
        }
    }

    fn process(&mut self, samples: &[f64]) -> Vec<f64> {
        let mut out = Vec::with_capacity(samples.len());
        for frame in samples.chunks_exact(self.channels) {
            self.delayed.extend(frame);
            let gain = self.gain(frame.iter().fold(0.0, |a, b| b.abs().max(a)));
            if self.delayed.len() >= self.lookahead * self.channels {
                self.emit(gain, &mut out);
            }
        }
        out
    }

    fn finish(&mut self) -> Vec<f64> {
        let mut out = Vec::new();
        // 比視窗還短的內容要先補足延遲
        for _ in self.delayed.len() / self.channels..self.lookahead - 1 {
            self.gain(0.0);
        }
        while !self.delayed.is_empty() {
            let gain = self.gain(0.0);
            self.emit(gain, &mut out);
        }
        out
    }
}

pub struct Pipeline {
    gain: f64,
    from: usize,
    to: usize,
    eq: Vec<Biquad>,
    resample: Option<Resample>,
    limiter: Option<Limiter>,
}

pub struct Format {
    pub rate: u32,
    pub channels: usize,
}

impl Pipeline {
    pub fn new(
        from: Format,
        to: Format,
        gain: f64,
        eq: Option<&Equalizer>,
        limit: bool,
    ) -> Result<Self, String> {
        let mut total = gain;
        let mut filters = Vec::new();
        if let Some(eq) = eq {
            total *= db_to_gain(eq.preamp_db);
            for (freq, db) in EQ_BANDS.into_iter().zip(eq.bands_db) {
                if db != 0.0 && freq < from.rate as f64 * 0.45 {
                    filters.push(Biquad::peaking(from.rate as f64, freq, db, to.channels));
                }
            }
        }
        Ok(Self {
            gain: total,
            from: from.channels,
            to: to.channels,
            eq: filters,
            resample: (from.rate != to.rate)
                .then(|| Resample::new(from.rate, to.rate, to.channels))
                .transpose()?,
            limiter: limit.then(|| Limiter::new(to.rate, to.channels)),
        })
    }

    /// 不改動 0 dB 以內的取樣值
    pub fn is_transparent(&self) -> bool {
        self.gain == 1.0 && self.from == self.to && self.eq.is_empty() && self.resample.is_none()
    }

    pub fn process(&mut self, samples: Vec<f64>) -> Result<Vec<f64>, String> {
        let samples = if self.is_transparent() {
            samples
        } else {
            self.convert(samples)?
        };
        Ok(match &mut self.limiter {
            Some(limiter) => limiter.process(&samples),
            None => samples,
        })
    }

    fn convert(&mut self, samples: Vec<f64>) -> Result<Vec<f64>, String> {
        let mut samples = remix(samples, self.from, self.to);
        for frame in samples.chunks_exact_mut(self.to) {
            for (channel, sample) in frame.iter_mut().enumerate() {
                *sample *= self.gain;
                for filter in &mut self.eq {
                    *sample = filter.run(*sample, channel);
                }
            }
        }
        match &mut self.resample {
            Some(resample) => resample.feed(&samples),
            None => Ok(samples),
        }
    }

    pub fn finish(&mut self) -> Result<Vec<f64>, String> {
        let tail = self
            .resample
            .as_mut()
            .map_or(Ok(Vec::new()), Resample::finish)?;
        Ok(match &mut self.limiter {
            Some(limiter) => {
                let mut out = limiter.process(&tail);
                out.extend(limiter.finish());
                out
            }
            None => tail,
        })
    }
}

fn remix(samples: Vec<f64>, from: usize, to: usize) -> Vec<f64> {
    if from == to {
        return samples;
    }
    let mut out = Vec::with_capacity(samples.len() / from * to);
    for frame in samples.chunks_exact(from) {
        match (from, to) {
            (1, _) => out.extend((0..to).map(|c| if c < 2 { frame[0] } else { 0.0 })),
            (2, 1) => out.push((frame[0] + frame[1]) / 2.0),
            (3.., 1 | 2) => {
                // WAVE 順序：FL FR FC LFE 之後依左右成對
                let side = std::f64::consts::FRAC_1_SQRT_2;
                let mut mix = [frame[0], frame[1]];
                let mut weight = 1.0;
                mix[0] += frame[2] * side;
                mix[1] += frame[2] * side;
                weight += side;
                for pair in frame.get(4..).unwrap_or(&[]).as_chunks::<2>().0 {
                    mix[0] += pair[0] * side;
                    mix[1] += pair[1] * side;
                    weight += side;
                }
                let mix = mix.map(|v| v / weight);
                if to == 2 {
                    out.extend(mix)
                } else {
                    out.push((mix[0] + mix[1]) / 2.0)
                }
            }
            _ => out.extend((0..to).map(|c| frame.get(c).copied().unwrap_or(0.0))),
        }
    }
    out
}

/// 便宜的 xorshift，只用來產生抖動雜訊
pub struct Dither(u64);

impl Default for Dither {
    fn default() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }
}

impl Dither {
    fn uniform(&mut self) -> f64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
    /// TPDF，±1 LSB
    fn next(&mut self) -> f64 {
        self.uniform() - self.uniform()
    }
}

/// 轉成 little-endian 整數 PCM。有效位元靠左對齊，符合 WASAPI 對 24-in-32 的要求。
pub fn quantize(
    samples: &[f64],
    valid: u16,
    stored: u16,
    dither: Option<&mut Dither>,
    out: &mut Vec<u8>,
) {
    let scale = 2f64.powi(valid as i32 - 1);
    let bytes = stored as usize / 8;
    let mut dither = dither;
    out.clear();
    for sample in samples {
        let mut value = sample * scale;
        if let Some(d) = dither.as_deref_mut() {
            value += d.next();
        }
        let value = value.round().clamp(-scale, scale - 1.0) as i64;
        let value = (value << (stored - valid)) as i32;
        out.extend_from_slice(&value.to_le_bytes()[..bytes]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(rate: u32) -> Format {
        Format { rate, channels: 2 }
    }

    #[test]
    fn quantize_is_bit_exact() {
        for v in [i16::MIN, -12345, -1, 0, 1, 12345, i16::MAX] {
            let mut out = Vec::new();
            quantize(&[v as f64 / 32768.0], 16, 16, None, &mut out);
            assert_eq!(out, v.to_le_bytes());
        }
        for v in [i32::MIN, -7, 0, 123_456_789, i32::MAX] {
            let mut out = Vec::new();
            quantize(&[v as f64 / 2f64.powi(31)], 32, 32, None, &mut out);
            assert_eq!(out, v.to_le_bytes());
        }
        // 24-bit 放在 32-bit 容器要靠左
        let mut out = Vec::new();
        quantize(&[1.0 / 8_388_608.0], 24, 32, None, &mut out);
        assert_eq!(out, 256i32.to_le_bytes());
        quantize(&[9.0, -9.0], 24, 24, None, &mut out);
        assert_eq!(out, [0xff, 0xff, 0x7f, 0, 0, 0x80]);
    }

    #[test]
    fn untouched_audio_is_transparent() {
        let mut p = Pipeline::new(stereo(44100), stereo(44100), 1.0, None, true).unwrap();
        assert!(p.is_transparent());
        let input: Vec<f64> = (0..5000).map(|i| (i as f64 * 0.37).sin()).collect();
        let mut out = p.process(input.clone()).unwrap();
        out.extend(p.finish().unwrap());
        assert_eq!(out, input);
        let flat = Equalizer {
            enabled: true,
            ..Default::default()
        };
        assert!(
            Pipeline::new(stereo(44100), stereo(44100), 1.0, Some(&flat), true)
                .unwrap()
                .is_transparent()
        );
    }

    #[test]
    fn resampling_keeps_length_and_signal() {
        let (from, to) = (44100, 48000);
        let mut p = Pipeline::new(stereo(from), stereo(to), 1.0, None, true).unwrap();
        let tone = |i: usize, rate: u32| {
            (std::f64::consts::TAU * 1000.0 * i as f64 / rate as f64).sin() * 0.5
        };
        let input: Vec<f64> = (0..from as usize)
            .flat_map(|i| [tone(i, from); 2])
            .collect();
        let mut out = Vec::new();
        for chunk in input.chunks(2 * 777) {
            out.extend(p.process(chunk.to_vec()).unwrap());
        }
        out.extend(p.finish().unwrap());
        assert_eq!(out.len() / 2, to as usize);
        for i in 2000..to as usize - 2000 {
            assert!((out[i * 2] - tone(i, to)).abs() < 1e-3, "frame {i}");
        }
    }

    #[test]
    fn equalizer_boosts_its_band() {
        let mut eq = Equalizer {
            enabled: true,
            ..Default::default()
        };
        eq.bands_db[5] = 6.0;
        let mut p = Pipeline::new(stereo(48000), stereo(48000), 1.0, Some(&eq), true).unwrap();
        let input: Vec<f64> = (0..48000)
            .flat_map(|i| [(std::f64::consts::TAU * 1000.0 * i as f64 / 48000.0).sin() * 0.1; 2])
            .collect();
        let peak = p.process(input).unwrap()[48000..]
            .iter()
            .fold(0f64, |a, b| a.max(b.abs()));
        assert!((20.0 * (peak / 0.1).log10() - 6.0).abs() < 0.1);
    }

    #[test]
    fn mono_fills_both_channels() {
        assert_eq!(remix(vec![0.5, 1.0], 1, 2), vec![0.5, 0.5, 1.0, 1.0]);
        let surround = remix(vec![1.0; 6], 6, 2);
        assert!((surround[0] - 1.0).abs() < 1e-9 && surround.len() == 2);
    }

    #[test]
    fn limiter_tames_peaks_smoothly() {
        // 1.0 以內的部分、超過的部分、再回到以內
        let tone = |i: usize| {
            let level = if (20_000..30_000).contains(&i) {
                1.4
            } else {
                0.9
            };
            (std::f64::consts::TAU * 997.0 * i as f64 / 48000.0).sin() * level
        };
        let input: Vec<f64> = (0..80_000).flat_map(|i| [tone(i), tone(i) * 0.5]).collect();
        let mut limiter = Limiter::new(48000, 2);
        let mut out = Vec::new();
        for chunk in input.chunks(2 * 333) {
            out.extend(limiter.process(chunk));
        }
        out.extend(limiter.finish());
        assert_eq!(out.len(), input.len());
        assert!(out.iter().all(|v| v.abs() <= 1.0 + 1e-12));
        assert_eq!(out[..2 * 19_900], input[..2 * 19_900], "沒超過就不動");
        assert_eq!(out[2 * 70_000..], input[2 * 70_000..], "之後完全恢復");
        // 兩聲道用同一個增益，聲像才不會飄
        assert!(
            out.as_chunks::<2>()
                .0
                .iter()
                .all(|f| (f[0] * 0.5 - f[1]).abs() < 1e-12)
        );

        let mut short = Limiter::new(48000, 2);
        assert!(short.process(&[2.0, 0.0]).is_empty());
        let tail = short.finish();
        assert!(tail.len() == 2 && tail[0] <= 1.0 + 1e-12);
    }
}
