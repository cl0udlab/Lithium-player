use serde::{Deserialize, Serialize};

pub const EQ_BANDS: [f64; 10] = [
    31.25, 62.5, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

/// 獨佔模式的時序。事件驅動延遲較低；部分 USB DAC 用輪詢才不會斷續。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExclusiveTiming {
    #[default]
    Event,
    Polling,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Equalizer {
    pub enabled: bool,
    pub preamp_db: f64,
    pub bands_db: [f64; 10],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AudioSettings {
    /// None = 系統預設裝置
    pub device_id: Option<String>,
    pub exclusive: bool,
    pub exclusive_timing: ExclusiveTiming,
    /// 略過音量、等化器與 ReplayGain
    pub bit_perfect: bool,
    /// 獨佔模式輸出取樣率，None = 跟隨音源
    pub sample_rate: Option<u32>,
    /// 獨佔模式輸出位元深度，None = 裝置支援的最高值
    pub bit_depth: Option<u16>,
    /// 裝置緩衝，0 = 由驅動決定
    pub device_buffer_ms: u32,
    /// 預先解碼的 PCM 長度
    pub decode_buffer_ms: u32,
    /// 串流開始播放前至少要下載的量
    pub network_buffer_kb: u32,
    /// Subsonic 串流的位元率上限 (kbps)，0 = 原始檔案
    pub max_bitrate: u32,
    /// 限制位元率時要求伺服器轉出的格式
    pub transcode_format: String,
    pub gapless: bool,
    pub replay_gain: ReplayGainMode,
    pub replay_gain_preamp_db: f64,
    pub equalizer: Equalizer,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self {
            device_id: None,
            exclusive: false,
            exclusive_timing: ExclusiveTiming::Event,
            bit_perfect: false,
            sample_rate: None,
            bit_depth: None,
            device_buffer_ms: 0,
            decode_buffer_ms: 2000,
            network_buffer_kb: 256,
            max_bitrate: 0,
            transcode_format: "mp3".into(),
            gapless: true,
            replay_gain: ReplayGainMode::Off,
            replay_gain_preamp_db: 0.0,
            equalizer: Equalizer::default(),
        }
    }
}

impl AudioSettings {
    /// 設定檔可能被手動改過，夾到引擎能處理的範圍。
    pub fn sanitized(mut self) -> Self {
        let db = |v: f64, limit: f64| {
            if v.is_finite() {
                v.clamp(-limit, limit)
            } else {
                0.0
            }
        };
        self.decode_buffer_ms = self.decode_buffer_ms.clamp(200, 30_000);
        self.device_buffer_ms = self.device_buffer_ms.min(2000);
        self.network_buffer_kb = self.network_buffer_kb.clamp(16, 65_536);
        self.sample_rate = self.sample_rate.filter(|r| (8_000..=768_000).contains(r));
        self.bit_depth = self.bit_depth.filter(|b| [16, 24, 32].contains(b));
        self.replay_gain_preamp_db = db(self.replay_gain_preamp_db, 15.0);
        self.equalizer.preamp_db = db(self.equalizer.preamp_db, 15.0);
        self.equalizer.bands_db = self.equalizer.bands_db.map(|v| db(v, 15.0));
        self
    }

    /// 這些設定改變時必須重新開啟裝置
    pub fn output_differs(&self, other: &Self) -> bool {
        self.device_id != other.device_id
            || self.exclusive != other.exclusive
            || self.exclusive_timing != other.exclusive_timing
            || self.sample_rate != other.sample_rate
            || self.bit_depth != other.bit_depth
            || self.device_buffer_ms != other.device_buffer_ms
            || self.decode_buffer_ms != other.decode_buffer_ms
    }
}
