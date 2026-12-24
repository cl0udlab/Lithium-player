//! 來源沒有歌詞時的線上查找。AMLL 有逐字時間，LRCLIB 收錄較多，兩邊同時問。
//!
//! 結果統一成 LRC；逐字時間用 enhanced LRC 的 `<mm:ss.xxx>` 標記。

use std::fs;
use std::path::PathBuf;
use std::time::Duration;

use roxmltree::Node;
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use unicode_normalization::UnicodeNormalization;

use crate::http::{describe, query};

/// 同名歌曲常有不同版本，長度差太多的時間軸對不上
const TOLERANCE: f64 = 5.0;
const MAX_CANDIDATES: usize = 3;
const TTM: &str = "http://www.w3.org/ns/ttml#metadata";
const ITUNES: &str = "http://music.apple.com/lyric-ttml-internal";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Query {
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration: f64,
}

pub struct Finder {
    agent: ureq::Agent,
    cache: PathBuf,
    lrclib: String,
    amll: String,
}

impl Finder {
    pub fn new(cache: PathBuf) -> Self {
        Self::with_servers(
            cache,
            "https://lrclib.net/api",
            "https://api.amll.dev/v1/lyrics",
        )
    }

    pub fn with_servers(cache: PathBuf, lrclib: &str, amll: &str) -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .user_agent("lyrics-client/1.0")
            .timeout_global(Some(Duration::from_secs(15)))
            .build()
            .into();
        Self {
            agent,
            cache,
            lrclib: lrclib.into(),
            amll: amll.into(),
        }
    }

    /// 都找不到時回傳 None；所有服務都連不上才算錯誤
    pub fn find(&self, song: &Query) -> Result<Option<String>, String> {
        if normalize(&song.title).is_empty() {
            return Ok(None);
        }
        let key = format!(
            "{}\n{}\n{}\n{:.0}",
            song.title, song.artist, song.album, song.duration
        );
        let name: String = Sha256::digest(key.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let path = self.cache.join(name + ".lrc");
        if let Ok(text) = fs::read_to_string(&path) {
            return Ok(Some(text));
        }
        let (words, lines) = std::thread::scope(|scope| {
            let words = scope.spawn(|| self.search_amll(song));
            let lines = self.search_lrclib(song);
            let words = words.join().unwrap_or_else(|_| Err("歌詞解析失敗".into()));
            (words, lines)
        });
        let found = match (words, lines) {
            (Ok(Some(text)), _) | (_, Ok(Some(text))) => text,
            (Err(e), Err(_)) => return Err(e),
            _ => return Ok(None),
        };
        // 只快取有時間軸的，純文字下次再找找看有沒有更好的。寫不進去也只是要重查
        if !found.contains("[0") {
            return Ok(Some(found));
        }
        let _ = fs::create_dir_all(&self.cache).and_then(|_| fs::write(&path, &found));
        Ok(Some(found))
    }

    fn get(&self, url: &str, params: &[(&str, &str)]) -> Result<Value, String> {
        let pairs: Vec<_> = params
            .iter()
            .filter(|p| !p.1.is_empty())
            .map(|p| (p.0.to_string(), p.1.to_string()))
            .collect();
        let url = format!("{url}?{}", query(&pairs));
        let mut last = String::new();
        for attempt in 0..2 {
            if attempt > 0 {
                std::thread::sleep(Duration::from_millis(800));
            }
            match self.agent.get(&url).call() {
                Ok(response) if matches!(response.status().as_u16(), 429 | 500..) => {
                    last = format!("歌詞服務暫時無法使用 ({})", response.status().as_u16());
                }
                Ok(response) if !response.status().is_success() => return Ok(Value::Null),
                Ok(mut response) => {
                    return response.body_mut().read_json().map_err(|e| describe(&e));
                }
                Err(e) => last = describe(&e),
            }
        }
        Err(last)
    }

    fn search_lrclib(&self, song: &Query) -> Result<Option<String>, String> {
        let duration = format!("{:.0}", song.duration);
        let mut plain = None;
        let mut failure = None;
        let short = strip_version(&song.title);
        let (artist, title) = (first_artist(&song.artist), song.title.as_str());
        let search = format!("{}/search", self.lrclib);
        let mut steps = Vec::new();
        if !song.artist.is_empty() && song.duration > 0.0 {
            steps.push((
                format!("{}/get", self.lrclib),
                vec![
                    ("track_name", title),
                    ("artist_name", &song.artist),
                    ("album_name", &song.album),
                    ("duration", &duration),
                ],
            ));
        }
        steps.push((
            search.clone(),
            vec![("track_name", short), ("artist_name", artist)],
        ));
        steps.push((search, vec![("q", short)]));
        for (url, params) in steps {
            let reply = match self.get(&url, &params) {
                Ok(reply) => reply,
                Err(e) => {
                    failure = Some(e);
                    continue;
                }
            };
            let results = match reply {
                Value::Array(items) => items,
                Value::Null => continue,
                single => vec![single],
            };
            let mut results: Vec<_> = results.iter().filter(|r| song.accepts(r)).collect();
            results.sort_by(|a, b| song.distance(a).total_cmp(&song.distance(b)));
            let text = |key: &str| {
                results
                    .iter()
                    .filter_map(|r| r[key].as_str())
                    .find(|t| !t.trim().is_empty())
                    .map(str::to_string)
            };
            if let Some(synced) = text("syncedLyrics") {
                return Ok(Some(synced));
            }
            plain = plain.or_else(|| text("plainLyrics"));
        }
        match (plain, failure) {
            (None, Some(e)) => Err(e),
            (plain, _) => Ok(plain),
        }
    }

    fn search_amll(&self, song: &Query) -> Result<Option<String>, String> {
        let reply = self.get(
            &format!("{}/search", self.amll),
            &[
                ("musicName", strip_version(&song.title)),
                ("artistName", first_artist(&song.artist)),
                ("pageSize", "50"),
            ],
        )?;
        let names = |item: &Value, key: &str| -> Vec<String> {
            let list = item[key].as_array().into_iter().flatten();
            list.filter_map(|n| n.as_str().map(str::to_string))
                .collect()
        };
        let candidates = reply["data"]["items"].as_array().into_iter().flatten();
        let candidates = candidates.filter(|item| {
            names(item, "musicNames")
                .iter()
                .any(|n| title_matches(&song.title, n))
                && artist_matches(&song.artist, &names(item, "artistNames"))
        });
        for item in candidates.take(MAX_CANDIDATES) {
            let id = match &item["id"] {
                Value::String(id) => id.clone(),
                id => id.to_string(),
            };
            let reply = self.get(&format!("{}/get", self.amll), &[("id", &id)])?;
            let parsed = reply["data"]["lyrics"].as_str().and_then(from_ttml);
            if let Some((text, end)) = parsed
                && (song.duration <= 0.0 || end <= song.duration + TOLERANCE)
            {
                return Ok(Some(text));
            }
        }
        Ok(None)
    }
}

impl Query {
    fn distance(&self, result: &Value) -> f64 {
        let duration = result["duration"].as_f64().unwrap_or(0.0);
        if self.duration > 0.0 && duration > 0.0 {
            (duration - self.duration).abs()
        } else {
            f64::MAX
        }
    }

    /// 寧可找不到，也不要顯示別首歌的歌詞
    fn accepts(&self, result: &Value) -> bool {
        let distance = self.distance(result);
        let artist = result["artistName"].as_str().unwrap_or_default();
        let same_artist = !self.artist.is_empty() && artist_matches(&self.artist, &[artist.into()]);
        let known = distance < f64::MAX;
        title_matches(&self.title, result["trackName"].as_str().unwrap_or_default())
            && (!known || distance <= TOLERANCE)
            // 演出者的寫法可能不同（羅馬拼音、譯名），長度幾乎一樣就接受
            && (same_artist || distance <= 2.0)
    }
}

fn normalize(text: &str) -> String {
    text.nfkc()
        .flat_map(char::to_lowercase)
        .filter(|c| c.is_alphanumeric())
        .collect()
}

/// 去掉結尾的「(Live)」「【MV】」之類
fn strip_version(title: &str) -> &str {
    let title = title.trim();
    let pairs = [('(', ')'), ('（', '）'), ('[', ']'), ('【', '】')];
    for (open, close) in pairs {
        if title.ends_with(close)
            && let Some(at) = title.rfind(open)
            && !title[..at].trim().is_empty()
        {
            return title[..at].trim();
        }
    }
    title
}

fn title_matches(a: &str, b: &str) -> bool {
    let (x, y) = (normalize(a), normalize(b));
    !x.is_empty() && (x == y || normalize(strip_version(a)) == normalize(strip_version(b)))
}

const SEPARATORS: [char; 7] = [',', '/', '&', ';', '、', '，', '•'];

fn first_artist(artist: &str) -> &str {
    artist.split(SEPARATORS).next().unwrap_or_default().trim()
}

fn artist_matches(artist: &str, candidates: &[String]) -> bool {
    if artist.is_empty() {
        return true;
    }
    let names: Vec<_> = candidates.iter().map(|c| normalize(c)).collect();
    artist.split(SEPARATORS).map(normalize).any(|part| {
        !part.is_empty()
            && names
                .iter()
                .any(|n| !n.is_empty() && (n.contains(&part) || part.contains(n.as_str())))
    })
}

fn ttml_time(value: &str) -> Option<f64> {
    let value = value.trim();
    if let Some(ms) = value.strip_suffix("ms") {
        return ms.parse::<f64>().ok().map(|v| v / 1000.0);
    }
    let value = value.strip_suffix('s').unwrap_or(value);
    value.split(':').try_fold(0.0, |total, part| {
        Some(total * 60.0 + part.parse::<f64>().ok()?)
    })
}

fn stamp(seconds: f64) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    format!("{:02}:{:02}.{:03}", ms / 60_000, ms / 1000 % 60, ms % 1000)
}

fn text_of(node: Node) -> String {
    let text: String = node
        .descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// 回傳 (enhanced LRC, 最後一句的時間)
fn from_ttml(ttml: &str) -> Option<(String, f64)> {
    // roxmltree 預設就拒絕 DTD，不會有實體展開攻擊
    let document = roxmltree::Document::parse(ttml).ok()?;
    let head_translation = |key: &str| {
        document
            .descendants()
            .filter(|n| n.tag_name().name() == "translation")
            .flat_map(|n| n.children())
            .find(|n| n.attribute("for") == Some(key))
            .map(text_of)
    };
    let mut lines: Vec<(f64, String, Option<String>)> = Vec::new();
    let mut last = 0f64;
    for p in document
        .descendants()
        .filter(|n| n.tag_name().name() == "p")
    {
        let (mut body, mut end) = (String::new(), None);
        let (mut translation, mut first) = (None, None);
        for child in p.children() {
            if let Some(text) = child.text().filter(|_| child.is_text()) {
                // 排版用的換行不是歌詞的一部分
                if text.contains('\n') && text.trim().is_empty() {
                    continue;
                }
                body += text;
                continue;
            }
            match child.attribute((TTM, "role")) {
                Some("x-translation") => {
                    translation = translation.or_else(|| Some(text_of(child)));
                }
                Some(_) => {}
                None => {
                    if let Some(start) = child.attribute("begin").and_then(ttml_time) {
                        first.get_or_insert(start);
                        body += &format!("<{}>", stamp(start));
                        end = child.attribute("end").and_then(ttml_time).or(end);
                    }
                    let text: String = child
                        .descendants()
                        .filter(Node::is_text)
                        .filter_map(|n| n.text())
                        .collect();
                    body += &text;
                }
            }
        }
        let start = p.attribute("begin").and_then(ttml_time).or(first);
        let Some(start) = start.filter(|_| !body.trim().is_empty()) else {
            continue;
        };
        if let Some(end) = end {
            body += &format!("<{}>", stamp(end));
        }
        last = last.max(end.unwrap_or(start));
        let translation = translation
            .or_else(|| head_translation(p.attribute((ITUNES, "key"))?))
            .filter(|t| !t.is_empty());
        lines.push((start, body.replace('\n', " "), translation));
    }
    lines.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = String::new();
    let mut previous = -1f64;
    for (start, body, translation) in &lines {
        // LRC 用相同時間表示翻譯，對唱的兩句要錯開一點
        let start = start.max(previous + 0.02);
        previous = start;
        out += &format!("[{}]{}\n", stamp(start), body.trim());
        if let Some(translation) = translation {
            out += &format!("[{}]{translation}\n", stamp(start));
        }
    }
    (!lines.is_empty()).then_some((out, last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        assert!(title_matches("夜に駆ける (Live)", "夜に駆ける"));
        assert!(title_matches("ＡＢＣ!", "abc"));
        assert!(!title_matches("Hello", "Hello World"));
        assert!(!title_matches("!!!", "???"));
        assert_eq!(strip_version("(Intro)"), "(Intro)");
        assert!(artist_matches("A & Beyond", &["beyond".into()]));
        assert!(!artist_matches("A子", &["B子".into()]));
    }

    #[test]
    fn ttml_becomes_enhanced_lrc() {
        let ttml = r#"<tt xmlns="http://www.w3.org/ns/ttml" xmlns:ttm="http://www.w3.org/ns/ttml#metadata"><body><div>
<p begin="1:02.5" end="1:04"><span begin="1:02.5" end="1:03">Hel</span><span begin="1:03" end="1:03.4">lo</span> <span begin="1:03.4" end="1:04">you</span><span ttm:role="x-translation">你好</span><span ttm:role="x-bg"><span begin="1:03" end="1:04">(ooh)</span></span></p>
<p begin="1:02.5" end="1:05">對唱</p></div></body></tt>"#;
        let (text, end) = from_ttml(ttml).unwrap();
        assert_eq!(
            text,
            "[01:02.500]<01:02.500>Hel<01:03.000>lo <01:03.400>you<01:04.000>\n[01:02.500]你好\n[01:02.520]對唱\n"
        );
        assert_eq!(end, 64.0);
        assert!(from_ttml("<!DOCTYPE a [<!ENTITY x 'y'>]><p begin='1s'>&x;</p>").is_none());
        assert!(from_ttml("not xml").is_none());
    }
}
