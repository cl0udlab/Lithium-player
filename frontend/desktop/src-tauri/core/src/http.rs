use std::time::Duration;

use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

/// RFC 3986 unreserved
const VALUE: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

pub fn encode(value: &str) -> String {
    utf8_percent_encode(value, VALUE).to_string()
}

pub fn query(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .map(|(k, v)| format!("{}={}", encode(k), encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .http_status_as_error(false)
        .user_agent("LithiumDesktop")
        .timeout_connect(Some(Duration::from_secs(10)))
        // Lithium 後端會先把整首 Subsonic 歌曲快取下來才回應
        .timeout_recv_response(Some(Duration::from_secs(120)))
        .timeout_per_read(Some(Duration::from_secs(30)))
        .build()
        .into()
}

pub fn describe(error: &ureq::Error) -> String {
    match error {
        ureq::Error::Timeout(_) => "連線逾時".into(),
        ureq::Error::HostNotFound => "找不到伺服器，請檢查網址".into(),
        ureq::Error::BadUri(_) => "網址格式不正確".into(),
        other => format!("無法連線到伺服器：{other}"),
    }
}

/// 整理使用者輸入的伺服器網址。帳密只能放在專用欄位，不能夾在網址裡。
pub fn normalize_base(input: &str) -> Result<String, String> {
    let url = input.trim().trim_end_matches('/');
    let url = url.strip_suffix("/rest").unwrap_or(url);
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or("網址必須以 http:// 或 https:// 開頭")?;
    let host = rest.split('/').next().unwrap_or_default();
    if host.is_empty() || host.contains('@') || url.contains(['?', '#', ' ']) {
        return Err("請輸入有效的伺服器網址，不包含帳密或查詢參數".into());
    }
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_urls() {
        assert_eq!(
            normalize_base(" https://a.com/navi/rest/ ").unwrap(),
            "https://a.com/navi"
        );
        assert_eq!(
            normalize_base("http://127.0.0.1:4533").unwrap(),
            "http://127.0.0.1:4533"
        );
        for bad in [
            "a.com",
            "ftp://a",
            "http://",
            "http://u:p@a.com",
            "http://a.com?x=1",
        ] {
            assert!(normalize_base(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn queries_are_encoded() {
        assert_eq!(
            query(&[("q".into(), "a&b 夜".into())]),
            "q=a%26b%20%E5%A4%9C"
        );
    }
}
