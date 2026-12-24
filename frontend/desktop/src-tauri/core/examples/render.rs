//! 檔案 → 解碼 → 處理鏈 → f64 原始資料，不經過音效裝置：render 輸出取樣率 輸入 輸出
use lithium_core::audio::Media;
use lithium_core::audio::decoder::{Decoder, Message};
use lithium_core::audio::dsp::{Format, Pipeline};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let rate: u32 = args[0].parse().unwrap();
    let decoder = Decoder::spawn(Media::File(args[1].clone().into()), 0.0, 0);
    let (mut pipeline, mut out) = (None, Vec::new());
    loop {
        match decoder.messages.recv().unwrap() {
            Message::Ready(i) => {
                let from = Format {
                    rate: i.sample_rate,
                    channels: i.channels,
                };
                pipeline = Some(
                    Pipeline::new(from, Format { rate, channels: 2 }, 1.0, None, true).unwrap(),
                );
            }
            Message::Chunk(c) => out.extend(pipeline.as_mut().unwrap().process(c).unwrap()),
            Message::End => break,
            Message::Failed(e) => panic!("{e}"),
        }
    }
    out.extend(pipeline.unwrap().finish().unwrap());
    let bytes: Vec<u8> = out.iter().flat_map(|v| v.to_le_bytes()).collect();
    std::fs::write(&args[2], bytes).unwrap();
}
