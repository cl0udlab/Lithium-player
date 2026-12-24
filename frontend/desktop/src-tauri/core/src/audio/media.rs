//! 音源：本機檔案，或邊下載邊播放、可用 HTTP Range 跳轉的網路串流。

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use symphonia::core::io::MediaSource;

const BLOCK: usize = 64 * 1024;
/// 目標比目前下載位置超前這麼多時，直接用 Range 重新連線而不是等它下載到
const JUMP: u64 = 1024 * 1024;
const MAX_FAILURES: u32 = 5;

pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
}

/// 產生串流請求。每次（重新）連線都會呼叫，過期的憑證才有機會更新。
pub trait Locator: Send + Sync {
    /// `renew` 為 true 表示上一次請求被拒絕 (401)
    fn request(&self, renew: bool) -> Result<HttpRequest, String>;
}

#[derive(Clone)]
pub enum Media {
    File(PathBuf),
    Http(Arc<HttpMedia>),
}

/// 已下載的位元組區間，保持排序且不重疊
#[derive(Default)]
struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    fn add(&mut self, start: u64, end: u64) {
        if start >= end {
            return;
        }
        let mut merged = (start, end);
        self.0.retain(|&(s, e)| {
            let apart = e < merged.0 || s > merged.1;
            if !apart {
                merged = (merged.0.min(s), merged.1.max(e));
            }
            apart
        });
        let at = self.0.partition_point(|r| r.0 < merged.0);
        self.0.insert(at, merged);
    }
    /// 從 pos 起連續可讀的終點
    fn end_from(&self, pos: u64) -> u64 {
        self.0
            .iter()
            .find(|&&(s, e)| s <= pos && pos < e)
            .map_or(pos, |r| r.1)
    }
    fn next_start_after(&self, pos: u64) -> Option<u64> {
        self.0.iter().map(|r| r.0).find(|&s| s > pos)
    }
}

struct State {
    file: File,
    have: Ranges,
    len: Option<u64>,
    ranged: bool,
    /// 第一個回應的標頭已收到
    opened: bool,
    content_type: Option<String>,
    want: u64,
    error: Option<String>,
    closed: bool,
}

struct Inner {
    state: Mutex<State>,
    changed: Condvar,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

pub struct HttpMedia {
    inner: Arc<Inner>,
}

impl Drop for HttpMedia {
    fn drop(&mut self) {
        self.inner.lock().closed = true;
        self.inner.changed.notify_all();
    }
}

impl HttpMedia {
    pub fn open(agent: ureq::Agent, locator: Arc<dyn Locator>) -> io::Result<Arc<Self>> {
        let inner = Arc::new(Inner {
            state: Mutex::new(State {
                file: tempfile::tempfile()?,
                have: Ranges::default(),
                len: None,
                ranged: false,
                opened: false,
                content_type: None,
                want: 0,
                error: None,
                closed: false,
            }),
            changed: Condvar::new(),
        });
        let worker = inner.clone();
        std::thread::Builder::new()
            .name("lithium-download".into())
            .spawn(move || download(&worker, &agent, locator.as_ref()))?;
        Ok(Arc::new(Self { inner }))
    }

    pub fn content_type(&self) -> Option<String> {
        self.inner.lock().content_type.clone()
    }

    /// 等到開頭至少下載了 `bytes`（或整首下載完）
    pub fn wait_ready(&self, bytes: u64, cancel: &AtomicBool) -> Result<(), String> {
        let mut state = self.inner.lock();
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err("已取消".into());
            }
            let have = state.have.end_from(0);
            if state.opened && (have >= bytes || state.len.is_some_and(|len| have >= len)) {
                return Ok(());
            }
            if let Some(error) = &state.error {
                return Err(error.clone());
            }
            state = self.wait(state);
        }
    }

    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        // 逾時是為了讓呼叫端有機會檢查取消旗標
        self.inner
            .changed
            .wait_timeout(state, Duration::from_millis(100))
            .unwrap_or_else(|e| e.into_inner())
            .0
    }

    pub fn reader(self: &Arc<Self>, cancel: Arc<AtomicBool>) -> HttpReader {
        let state = self.inner.lock();
        HttpReader {
            len: state.len,
            seekable: state.ranged && state.len.is_some(),
            media: self.clone(),
            cancel,
            pos: 0,
        }
    }
}

pub struct HttpReader {
    media: Arc<HttpMedia>,
    cancel: Arc<AtomicBool>,
    pos: u64,
    len: Option<u64>,
    seekable: bool,
}

impl Read for HttpReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let mut state = self.media.inner.lock();
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(io::ErrorKind::ConnectionAborted, "已取消"));
            }
            let end = state.have.end_from(self.pos);
            if end > self.pos {
                let n = buf.len().min((end - self.pos) as usize);
                state.file.seek(SeekFrom::Start(self.pos))?;
                state.file.read_exact(&mut buf[..n])?;
                self.pos += n as u64;
                return Ok(n);
            }
            if state.len.is_some_and(|len| self.pos >= len) {
                return Ok(0);
            }
            if let Some(error) = &state.error {
                return Err(io::Error::other(error.clone()));
            }
            state.want = self.pos;
            self.media.inner.changed.notify_all();
            state = self.media.wait(state);
        }
    }
}

impl Seek for HttpReader {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
            SeekFrom::End(delta) => self.len.and_then(|len| len.checked_add_signed(delta)),
        };
        self.pos = target.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        Ok(self.pos)
    }
}

impl MediaSource for HttpReader {
    fn is_seekable(&self) -> bool {
        self.seekable
    }
    fn byte_len(&self) -> Option<u64> {
        self.len
    }
}

/// `bytes 0-99/1234` -> (0, Some(1234))
fn parse_content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

enum Fetch {
    /// 還有洞要補或要跳到別處，立刻繼續
    Again,
    Closed,
}

fn download(inner: &Inner, agent: &ureq::Agent, locator: &dyn Locator) {
    let mut failures = 0;
    let mut renew = false;
    loop {
        // 找下一段需要的資料；都有了就等新的跳轉目標
        let start = {
            let mut state = inner.lock();
            loop {
                if state.closed {
                    return;
                }
                let pos = state.have.end_from(state.want);
                if !state.opened || state.len.is_none_or(|len| pos < len) {
                    break pos;
                }
                state = inner.changed.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        };
        let before = inner.lock().have.end_from(start);
        match fetch(inner, agent, locator, start, &mut renew) {
            Ok(Fetch::Closed) => return,
            Ok(Fetch::Again) => failures = 0,
            Err(FetchError::Fatal(message)) => return fail(inner, message),
            Err(FetchError::Retry(message)) => {
                let progressed = inner.lock().have.end_from(start) > before;
                failures = if progressed { 1 } else { failures + 1 };
                if failures >= MAX_FAILURES {
                    return fail(inner, message);
                }
                std::thread::sleep(Duration::from_millis(300 << failures));
            }
        }
    }
}

fn fail(inner: &Inner, message: String) {
    inner.lock().error = Some(message);
    inner.changed.notify_all();
}

enum FetchError {
    Retry(String),
    Fatal(String),
}

fn fetch(
    inner: &Inner,
    agent: &ureq::Agent,
    locator: &dyn Locator,
    start: u64,
    renew: &mut bool,
) -> Result<Fetch, FetchError> {
    let was_renewed = std::mem::take(renew);
    let request = locator.request(was_renewed).map_err(FetchError::Fatal)?;
    let mut call = agent
        .get(&request.url)
        .header("Accept-Encoding", "identity")
        .header("Range", format!("bytes={start}-"));
    for (name, value) in &request.headers {
        call = call.header(name, value);
    }
    let mut response = call
        .call()
        .map_err(|e| FetchError::Retry(crate::http::describe(&e)))?;
    let status = response.status().as_u16();
    if status == 401 && !was_renewed {
        *renew = true;
        return Ok(Fetch::Again);
    }
    if status == 429 || status >= 500 {
        return Err(FetchError::Retry(format!("伺服器回應 {status}")));
    }
    if status >= 400 {
        return Err(FetchError::Fatal(match status {
            401 | 403 => "沒有權限播放這首歌，請檢查帳號".into(),
            404 => "伺服器找不到這首歌".into(),
            _ => format!("伺服器回應 {status}"),
        }));
    }

    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned)
    };
    let content_type = header("content-type").map(|v| v.to_ascii_lowercase());
    // Subsonic 用 200 + JSON/XML 回報錯誤
    if let Some(kind) = &content_type
        && ["json", "xml", "text/"].iter().any(|t| kind.contains(t))
    {
        let body = response.body_mut().read_to_string().unwrap_or_default();
        return Err(FetchError::Fatal(
            crate::sources::subsonic::error_message(&body)
                .unwrap_or_else(|| "伺服器沒有回傳音訊".into()),
        ));
    }

    let range = (status == 206)
        .then(|| header("content-range"))
        .flatten()
        .and_then(|v| parse_content_range(&v));
    let mut pos = range.map_or(0, |r| r.0);
    let total = match range {
        Some((_, total)) => total,
        None => header("content-length").and_then(|v| v.parse().ok()),
    };
    {
        let mut state = inner.lock();
        state.opened = true;
        state.ranged = range.is_some();
        state.content_type = content_type;
        state.len = total.or(state.len);
        inner.changed.notify_all();
    }

    let mut body = response.body_mut().as_reader();
    let mut buf = vec![0; BLOCK];
    loop {
        let n = body
            .read(&mut buf)
            .map_err(|e| FetchError::Retry(format!("下載中斷：{e}")))?;
        let mut state = inner.lock();
        if state.closed {
            return Ok(Fetch::Closed);
        }
        if n == 0 {
            match state.len {
                None => state.len = Some(pos),
                // 有些來源一次只給一段，有進度就繼續要下一段
                Some(len) if pos < len && pos <= start => {
                    return Err(FetchError::Retry("伺服器提早結束連線".into()));
                }
                _ => {}
            }
            inner.changed.notify_all();
            return Ok(Fetch::Again);
        }
        let write = state
            .file
            .seek(SeekFrom::Start(pos))
            .and_then(|_| state.file.write_all(&buf[..n]));
        if let Err(e) = write {
            return Err(FetchError::Fatal(format!("無法寫入暫存檔：{e}")));
        }
        state.have.add(pos, pos + n as u64);
        pos += n as u64;
        inner.changed.notify_all();

        if state.ranged {
            let missing = state.have.end_from(state.want);
            let elsewhere = missing < pos || missing > pos + JUMP;
            let wanted = state.len.is_none_or(|len| missing < len);
            let overlapping = state.have.end_from(pos) > pos
                || state.have.next_start_after(pos).is_some_and(|s| s <= pos);
            if (elsewhere && wanted) || overlapping {
                return Ok(Fetch::Again);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_merge_and_find_gaps() {
        let mut r = Ranges::default();
        r.add(100, 200);
        r.add(0, 50);
        assert_eq!(r.end_from(0), 50);
        assert_eq!(r.end_from(60), 60);
        r.add(50, 100);
        assert_eq!(r.0, vec![(0, 200)]);
        r.add(300, 400);
        r.add(150, 350);
        assert_eq!(r.0, vec![(0, 400)]);
    }

    #[test]
    fn content_range() {
        assert_eq!(parse_content_range("bytes 5-9/100"), Some((5, Some(100))));
        assert_eq!(parse_content_range("bytes 0-9/*"), Some((0, None)));
        assert_eq!(parse_content_range("nope"), None);
    }
}
