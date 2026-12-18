//! Fetches `<meta property="og:title">` or `<title>` for pasted links (ED-76).

use std::io::Read;
use std::time::Duration;

const MAX_BYTES: usize = 512 * 1024;

pub fn fetch_page_title(url: &str) -> Option<String> {
    if !url.starts_with("http://") && !url.starts_with("https://") {
        return None;
    }

    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::NativeTls)
        .build();
    let agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(6)))
        .build()
        .new_agent();

    let resp = agent
        .get(url)
        .header("User-Agent", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Holocron")
        .header("Accept", "text/html,application/xhtml+xml")
        .call()
        .ok()?;

    let ct = resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/html");
    if !ct.to_ascii_lowercase().contains("html") {
        return None;
    }

    let mut reader = resp.into_body().into_reader().take(MAX_BYTES as u64);
    let mut buf = Vec::new();
    let _ = reader.read_to_end(&mut buf);
    let html = String::from_utf8_lossy(&buf);
    title_from_html(&html)
}

fn title_from_html(html: &str) -> Option<String> {
    let og_re = regex::Regex::new(
        r#"(?i)<meta\b[^>]*\b(?:property|name)\s*=\s*["'](?:og:title|twitter:title)["'][^>]*\bcontent\s*=\s*["']([^"']+)["']"#,
    )
    .ok()?;
    if let Some(caps) = og_re.captures(html) {
        let t = clean_title(&caps[1]);
        if !t.is_empty() {
            return Some(t);
        }
    }

    let title_re = regex::Regex::new(r"(?is)<title\b[^>]*>(.*?)</title>").ok()?;
    if let Some(caps) = title_re.captures(html) {
        let t = clean_title(&caps[1]);
        if !t.is_empty() {
            return Some(t);
        }
    }
    None
}

fn clean_title(raw: &str) -> String {
    let decoded = raw
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
        .replace("&nbsp;", " ");
    let collapsed: String = decoded.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.chars().count() > 200 {
        let mut s: String = collapsed.chars().take(199).collect();
        s.push('…');
        s
    } else {
        collapsed
    }
}
