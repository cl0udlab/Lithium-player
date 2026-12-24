#![allow(dead_code)]

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|h| h.0 == name)
            .map(|h| h.1.as_str())
    }
    pub fn range_start(&self) -> usize {
        self.header("range")
            .and_then(|r| r.strip_prefix("bytes=")?.split('-').next()?.parse().ok())
            .unwrap_or(0)
    }
}

pub struct Reply {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// 宣告的長度，與 body 不同時代表模擬斷線
    pub length: Option<usize>,
}

impl Reply {
    pub fn json(status: u16, body: &str) -> Self {
        Self {
            status,
            headers: vec![("content-type", "application/json".into())],
            body: body.into(),
            length: None,
        }
    }
    pub fn audio(data: &[u8], start: usize, ranged: bool) -> Self {
        let mut headers = vec![("content-type", "audio/wav".to_string())];
        if !ranged {
            return Self {
                status: 200,
                headers,
                body: data.to_vec(),
                length: None,
            };
        }
        headers.push((
            "content-range",
            format!("bytes {start}-{}/{}", data.len() - 1, data.len()),
        ));
        Self {
            status: 206,
            headers,
            body: data[start..].to_vec(),
            length: None,
        }
    }
}

pub struct Server {
    pub url: String,
    pub log: Arc<Mutex<Vec<String>>>,
}

impl Server {
    pub fn start(handler: impl Fn(&Request, usize) -> Reply + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let (seen, handler) = (log.clone(), Arc::new(handler));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (seen, handler) = (seen.clone(), handler.clone());
                std::thread::spawn(move || serve(stream, &seen, &*handler));
            }
        });
        Self { url, log }
    }
    pub fn requests(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }
}

fn serve(
    stream: TcpStream,
    log: &Mutex<Vec<String>>,
    handler: &(dyn Fn(&Request, usize) -> Reply + Send + Sync),
) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap().to_string();
    let target = parts.next().unwrap();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut headers = Vec::new();
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let Some((name, value)) = line.trim().split_once(':') else {
            break;
        };
        headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
    }
    let mut request = Request {
        method,
        path: path.into(),
        query: query.into(),
        headers,
        body: String::new(),
    };
    let length = request
        .header("content-length")
        .and_then(|l| l.parse().ok())
        .unwrap_or(0);
    let mut body = vec![0; length];
    std::io::Read::read_exact(&mut reader, &mut body).unwrap();
    request.body = String::from_utf8(body).unwrap();

    let index = {
        let mut log = log.lock().unwrap();
        log.push(format!(
            "{} {} {}",
            request.method,
            request.path,
            request.header("range").unwrap_or("-")
        ));
        log.len() - 1
    };
    let reply = handler(&request, index);
    let mut head = format!("HTTP/1.1 {} X\r\nconnection: close\r\n", reply.status);
    head += &format!(
        "content-length: {}\r\n",
        reply.length.unwrap_or(reply.body.len())
    );
    for (name, value) in reply.headers {
        head += &format!("{name}: {value}\r\n");
    }
    let mut stream = stream;
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(b"\r\n");
    let _ = stream.write_all(&reply.body);
}

/// 每個影格的左右聲道都是可辨識的遞增值，能精準驗證位置
pub fn wav(rate: u32, seconds: u32) -> Vec<u8> {
    let frames = rate * seconds;
    let size = frames * 4;
    let mut out = Vec::with_capacity(size as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + size).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend(1u16.to_le_bytes());
    out.extend(2u16.to_le_bytes());
    out.extend(rate.to_le_bytes());
    out.extend((rate * 4).to_le_bytes());
    out.extend(4u16.to_le_bytes());
    out.extend(16u16.to_le_bytes());
    out.extend(b"data");
    out.extend(size.to_le_bytes());
    for i in 0..frames {
        out.extend(((i & 0x7fff) as i16).to_le_bytes());
        out.extend(((i >> 15) as i16).to_le_bytes());
    }
    out
}

/// 還原 `wav` 寫入的影格編號
pub fn frame_number(samples: &[f64]) -> u32 {
    (samples[0] * 32768.0) as u32 | (((samples[1] * 32768.0) as u32) << 15)
}
