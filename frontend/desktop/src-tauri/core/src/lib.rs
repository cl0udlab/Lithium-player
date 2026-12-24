//! Lithium 桌面版核心。刻意不依賴 Tauri，音訊與來源邏輯才能單獨測試。

pub mod audio;
pub mod backgrounds;
pub mod config;
pub mod http;
pub mod library;
pub mod lyrics;
pub mod secrets;
pub mod sources;
