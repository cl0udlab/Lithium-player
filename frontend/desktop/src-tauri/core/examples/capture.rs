//! 錄下輸出裝置的混音結果 (loopback)：capture 秒數 輸出.f32 [端點 ID | pid:程序編號]
#[cfg(windows)]
use std::time::{Duration, Instant};
#[cfg(windows)]
use wasapi::{AudioClient, DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

#[cfg(not(windows))]
fn main() {
    eprintln!("只支援 Windows");
}

#[cfg(windows)]
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let seconds: f64 = args[0].parse().unwrap();
    let _ = wasapi::initialize_mta();
    let target = args.get(2).map(String::as_str);
    let (mut client, format) = match target.and_then(|t| t.strip_prefix("pid:")) {
        Some(pid) => (
            // 只錄這個程式與它的子程序
            AudioClient::new_application_loopback_client(pid.parse().unwrap(), true).unwrap(),
            WaveFormat::new(32, 32, SampleType::Float, 48000, 2, None),
        ),
        None => {
            let devices = DeviceEnumerator::new().unwrap();
            let device = match target {
                Some(id) => devices.get_device(id),
                None => devices.get_default_device(Direction::Render),
            }
            .unwrap();
            let client = device.get_iaudioclient().unwrap();
            let format = client.get_mixformat().unwrap();
            (client, format)
        }
    };
    println!(
        "{} Hz, {} ch, {} bit",
        format.get_samplespersec(),
        format.get_nchannels(),
        format.get_bitspersample()
    );
    let mode = StreamMode::PollingShared {
        autoconvert: target.is_some_and(|t| t.starts_with("pid:")),
        buffer_duration_hns: 5_000_000,
    };
    client
        .initialize_client(&format, Direction::Capture, mode, None)
        .unwrap();
    let capture = client.get_audiocaptureclient().unwrap();
    client.start_stream().unwrap();
    let (start, mut data) = (Instant::now(), std::collections::VecDeque::new());
    while start.elapsed().as_secs_f64() < seconds {
        while capture.get_next_packet_size().unwrap().unwrap_or(0) > 0 {
            let info = capture.read_from_device_to_deque(&mut data).unwrap();
            if info.flags.data_discontinuity {
                println!("錄音端中斷 @{}", data.len());
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    std::fs::write(&args[1], data.make_contiguous()).unwrap();
}
