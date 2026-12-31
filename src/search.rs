//! Multi-source torrent search. Each source is an independent JSON/RSS/HTML endpoint, ported
//! from Maglev's TypeScript search providers. One source being down never hides the others.

#![allow(dead_code)]

use std::time::Duration;

use regex::Regex;
use serde_json::Value;

use crate::models::{TorrentResult, now_secs};

pub const SOURCES: [&str; 6] = ["The Pirate Bay", "Nyaa", "YTS", "Torrents-CSV", "BitSearch", "EZTV"];

#[derive(Clone, Debug)]
pub struct SourceOutcome {
    pub source: String,
    pub results: Vec<TorrentResult>,
    pub error: Option<String>,
}

pub fn user_agent() -> String {
    format!("MaglevDesktop/{} (+https://github.com/Kaos599/Maglev)", env!("CARGO_PKG_VERSION"))
}

pub async fn search_all(client: &reqwest::Client, query: &str) -> Vec<SourceOutcome> {
    let q = query.trim().to_string();
    if q.is_empty() {
        return Vec::new();
    }
    let (tpb, nyaa, yts, csv, bitsearch, eztv) = tokio::join!(
        run_source("The Pirate Bay", search_tpb(client, &q)),
        run_source("Nyaa", search_nyaa(client, &q)),
        run_source("YTS", search_yts(client, &q)),
        run_source("Torrents-CSV", search_torrentscsv(client, &q)),
        run_source("BitSearch", search_bitsearch(client, &q)),
        run_source("EZTV", search_eztv(client, &q)),
    );
    vec![tpb, nyaa, yts, csv, bitsearch, eztv]
}

async fn run_source(source: &str, fut: impl std::future::Future<Output = Result<Vec<TorrentResult>, String>>) -> SourceOutcome {
    match tokio::time::timeout(Duration::from_secs(18), fut).await {
        Ok(Ok(results)) => SourceOutcome { source: source.to_string(), results, error: None },
        Ok(Err(error)) => SourceOutcome { source: source.to_string(), results: Vec::new(), error: Some(error) },
        Err(_) => SourceOutcome { source: source.to_string(), results: Vec::new(), error: Some("The source took too long to answer.".to_string()) },
    }
}

async fn get_text(client: &reqwest::Client, url: &str, accept: &str) -> Result<String, String> {
    let resp = client
        .get(url)
        .header(reqwest::header::USER_AGENT, user_agent())
        .header(reqwest::header::ACCEPT, accept)
        .timeout(Duration::from_secs(14))
        .send()
        .await
        .map_err(|e| format!("Could not reach the source: {}", short_err(&e)))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("The source answered HTTP {}.", status.as_u16()));
    }
    resp.text().await.map_err(|e| format!("Could not read the answer: {}", short_err(&e)))
}

fn short_err(e: &reqwest::Error) -> String {
    if e.is_timeout() { "timed out".to_string() } else if e.is_connect() { "connection failed".to_string() } else { e.to_string() }
}

fn normalize_hash(input: &str) -> Option<String> {
    let s = input.trim();
    if s.len() == 40 && s.chars().all(|c| c.is_ascii_hexdigit()) {
        return Some(s.to_ascii_uppercase());
    }
    if s.len() == 32 {
        // Base32 info hash.
        const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let bytes = s.to_ascii_uppercase().into_bytes();
        let mut out = Vec::with_capacity(20);
        let mut buffer: u32 = 0;
        let mut bits = 0;
        for b in bytes {
            let val = ALPHABET.iter().position(|c| *c == b)? as u32;
            buffer = (buffer << 5) | val;
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                out.push(((buffer >> bits) & 0xFF) as u8);
            }
        }
        if out.len() == 20 {
            return Some(out.iter().map(|b| format!("{b:02X}")).collect());
        }
    }
    None
}

fn infohash_from_magnet(magnet: &str) -> Option<String> {
    let lower = magnet.to_ascii_lowercase();
    let idx = lower.find("btih:")?;
    let rest = &magnet[idx + 5..];
    let hash: String = rest.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    normalize_hash(&hash)
}

fn pct(input: &str) -> String {
    percent_encoding::utf8_percent_encode(input, percent_encoding::NON_ALPHANUMERIC).to_string()
}

pub fn build_magnet(hash: &str, name: &str, trackers: &[&str]) -> String {
    let mut url = format!("magnet:?xt=urn:btih:{hash}&dn={}", pct(name));
    for tr in trackers {
        url.push_str("&tr=");
        url.push_str(&pct(tr));
    }
    if trackers.is_empty() {
        for tr in [
            "udp://tracker.opentrackr.org:1337/announce",
            "udp://open.stealth.si:80/announce",
            "udp://tracker.torrent.eu.org:451/announce",
            "udp://exodus.desync.com:6969/announce",
        ] {
            url.push_str("&tr=");
            url.push_str(&pct(tr));
        }
    }
    url
}

pub fn decode_entities(input: &str) -> String {
    html_escape::decode_html_entities(input).to_string()
}

fn strip_tags(input: &str) -> String {
    let re = Regex::new(r"(?s)<[^>]+>").unwrap();
    decode_entities(&re.replace_all(input, " ")).split_whitespace().collect::<Vec<_>>().join(" ")
}

fn to_u64(v: &Value) -> u64 {
    match v {
        Value::Number(n) => n.as_u64().or_else(|| n.as_f64().map(|f| f.max(0.0) as u64)).unwrap_or(0),
        Value::String(s) => s.trim().replace(',', "").parse::<u64>().unwrap_or(0),
        _ => 0,
    }
}

fn to_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => String::new(),
    }
}

// ---------------------------------------------------------------------------------------------
// The Pirate Bay (apibay JSON)
// ---------------------------------------------------------------------------------------------

pub async fn search_tpb(client: &reqwest::Client, q: &str) -> Result<Vec<TorrentResult>, String> {
    let url = format!("https://apibay.org/q.php?q={}&cat=0", percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC));
    let body = get_text(client, &url, "application/json").await?;
    parse_tpb(&body)
}

pub fn parse_tpb(body: &str) -> Result<Vec<TorrentResult>, String> {
    let rows: Vec<Value> = serde_json::from_str(body).map_err(|_| "The source returned an unexpected answer.".to_string())?;
    let mut out = Vec::new();
    for r in rows {
        if to_str(&r["id"]) == "0" {
            continue;
        }
        let Some(hash) = normalize_hash(&to_str(&r["info_hash"])) else { continue };
        let name = decode_entities(&to_str(&r["name"]));
        if name.is_empty() {
            continue;
        }
        let cat = to_u64(&r["category"]);
        let category = match cat / 100 {
            1 => "Music",
            2 => {
                if cat == 205 || cat == 208 { "TV" } else { "Movies" }
            }
            3 => "Apps",
            4 => "Games",
            5 => "Adult",
            _ => {
                if cat == 601 { "Books" } else { "Other" }
            }
        };
        let added = to_u64(&r["added"]) as i64;
        let id = to_str(&r["id"]);
        out.push(TorrentResult {
            source: "The Pirate Bay".to_string(),
            name: name.clone(),
            magnet: build_magnet(&hash, &name, &[]),
            info_hash: hash,
            size_bytes: to_u64(&r["size"]),
            seeders: to_u64(&r["seeders"]) as u32,
            leechers: to_u64(&r["leechers"]) as u32,
            category: category.to_string(),
            published_at: if added > 0 { Some(added) } else { None },
            detail_url: Some(format!("https://thepiratebay.org/description.php?id={id}")),
            torrent_url: None,
        });
        if out.len() >= 35 {
            break;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Nyaa (RSS)
// ---------------------------------------------------------------------------------------------

pub async fn search_nyaa(client: &reqwest::Client, q: &str) -> Result<Vec<TorrentResult>, String> {
    let url = format!(
        "https://nyaa.si/?page=rss&f=0&c=0_0&q={}&p=1",
        percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC)
    );
    let body = get_text(client, &url, "application/rss+xml, application/xml, text/xml").await?;
    parse_nyaa(&body)
}

fn rss_tag(block: &str, tag: &str) -> Option<String> {
    let pattern = format!(r"(?s)<{tag}(?:\s[^>]*)?>(.*?)</{tag}>");
    let re = Regex::new(&pattern).ok()?;
    let m = re.captures(block)?;
    let raw = m.get(1)?.as_str().trim();
    let cleaned = raw.strip_prefix("<![CDATA[").and_then(|s| s.strip_suffix("]]>")).unwrap_or(raw);
    Some(decode_entities(cleaned.trim()))
}

pub fn parse_nyaa(body: &str) -> Result<Vec<TorrentResult>, String> {
    if !body.contains("<rss") && !body.contains("<channel") {
        return Err("The source returned an unexpected answer.".to_string());
    }
    let item_re = Regex::new(r"(?s)<item>(.*?)</item>").unwrap();
    let mut out = Vec::new();
    for cap in item_re.captures_iter(body) {
        let item = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let name = rss_tag(item, "title").unwrap_or_default();
        let hash = normalize_hash(&rss_tag(item, "nyaa:infoHash").unwrap_or_default()).unwrap_or_default();
        if name.is_empty() || hash.is_empty() {
            continue;
        }
        let link = rss_tag(item, "link").unwrap_or_default();
        let category_id = rss_tag(item, "nyaa:categoryId").unwrap_or_default();
        let category = if category_id.starts_with("1_") {
            "Anime"
        } else if category_id.starts_with("2_") {
            "Music"
        } else if category_id.starts_with("3_") {
            "Books"
        } else if category_id == "6_2" {
            "Games"
        } else if category_id.starts_with("6_") {
            "Apps"
        } else {
            "Other"
        };
        let published = rss_tag(item, "pubDate").and_then(|d| parse_date_secs(&d));
        out.push(TorrentResult {
            source: "Nyaa".to_string(),
            name: name.clone(),
            magnet: build_magnet(&hash, &name, &["http://nyaa.tracker.wf:7777/announce"]),
            info_hash: hash,
            size_bytes: parse_size(&rss_tag(item, "nyaa:size").unwrap_or_default()),
            seeders: rss_tag(item, "nyaa:seeders").and_then(|s| s.replace(',', "").parse().ok()).unwrap_or(0),
            leechers: rss_tag(item, "nyaa:leechers").and_then(|s| s.replace(',', "").parse().ok()).unwrap_or(0),
            category: category.to_string(),
            published_at: published,
            detail_url: rss_tag(item, "guid"),
            torrent_url: if link.starts_with("https://") && link.ends_with(".torrent") { Some(link) } else { None },
        });
        if out.len() >= 35 {
            break;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// YTS (JSON API)
// ---------------------------------------------------------------------------------------------

pub async fn search_yts(client: &reqwest::Client, q: &str) -> Result<Vec<TorrentResult>, String> {
    let url = format!(
        "https://movies-api.accel.li/api/v2/list_movies.json?query_term={}&limit=20&page=1",
        percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC)
    );
    let body = get_text(client, &url, "application/json").await?;
    parse_yts(&body)
}

pub fn parse_yts(body: &str) -> Result<Vec<TorrentResult>, String> {
    let json: Value = serde_json::from_str(body).map_err(|_| "The source returned an unexpected answer.".to_string())?;
    if json["status"].as_str().map(|s| s != "ok").unwrap_or(false) {
        return Err("The source reported an error.".to_string());
    }
    let mut out = Vec::new();
    let Some(movies) = json["data"]["movies"].as_array() else { return Ok(out) };
    for m in movies {
        let title = m["title_long"].as_str().or_else(|| m["title"].as_str()).unwrap_or("").to_string();
        if title.is_empty() {
            continue;
        }
        let Some(torrents) = m["torrents"].as_array() else { continue };
        // Note when more than one row has the same quality, so the source type is shown.
        let mut quality_count = std::collections::HashMap::<String, u32>::new();
        for t in torrents {
            *quality_count.entry(t["quality"].as_str().unwrap_or("").to_string()).or_default() += 1;
        }
        for t in torrents {
            let Some(hash) = normalize_hash(t["hash"].as_str().unwrap_or("")) else { continue };
            let quality = t["quality"].as_str().unwrap_or("");
            let kind = t["type"].as_str().unwrap_or("");
            let type_note = if *quality_count.get(quality).unwrap_or(&0) > 1 && !kind.is_empty() {
                format!(" {kind}")
            } else {
                String::new()
            };
            let name = format!("{title} {quality}{type_note}");
            let uploaded = to_u64(&t["date_uploaded_unix"]) as i64;
            out.push(TorrentResult {
                source: "YTS".to_string(),
                name: name.clone(),
                magnet: build_magnet(&hash, &name, &["udp://glotorrents.pw:6969/announce"]),
                info_hash: hash,
                size_bytes: to_u64(&t["size_bytes"]),
                seeders: to_u64(&t["seeds"]) as u32,
                leechers: to_u64(&t["peers"]) as u32,
                category: "Movies".to_string(),
                published_at: if uploaded > 0 { Some(uploaded) } else { None },
                detail_url: m["url"].as_str().map(|s| s.to_string()),
                torrent_url: t["url"].as_str().filter(|u| u.starts_with("https://")).map(|s| s.to_string()),
            });
            if out.len() >= 35 {
                return Ok(out);
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Torrents-CSV (JSON API)
// ---------------------------------------------------------------------------------------------

pub async fn search_torrentscsv(client: &reqwest::Client, q: &str) -> Result<Vec<TorrentResult>, String> {
    let url = format!(
        "https://torrents-csv.com/service/search?q={}&size=25",
        percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC)
    );
    let body = get_text(client, &url, "application/json").await?;
    parse_torrentscsv(&body)
}

pub fn parse_torrentscsv(body: &str) -> Result<Vec<TorrentResult>, String> {
    let json: Value = serde_json::from_str(body).map_err(|_| "The source returned an unexpected answer.".to_string())?;
    let rows = json["torrents"].as_array().ok_or_else(|| "The source returned an unexpected answer.".to_string())?;
    let mut out = Vec::new();
    for r in rows {
        let Some(hash) = normalize_hash(r["infohash"].as_str().unwrap_or("")) else { continue };
        let name = r["name"].as_str().unwrap_or("").trim().to_string();
        if name.is_empty() {
            continue;
        }
        let created = to_u64(&r["created_unix"]) as i64;
        out.push(TorrentResult {
            source: "Torrents-CSV".to_string(),
            name: name.clone(),
            magnet: build_magnet(&hash, &name, &[]),
            info_hash: hash,
            size_bytes: to_u64(&r["size_bytes"]),
            seeders: to_u64(&r["seeders"]) as u32,
            leechers: to_u64(&r["leechers"]) as u32,
            category: "Other".to_string(),
            published_at: if created > 0 { Some(created) } else { None },
            detail_url: None,
            torrent_url: None,
        });
        if out.len() >= 35 {
            break;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// BitSearch (HTML)
// ---------------------------------------------------------------------------------------------

pub async fn search_bitsearch(client: &reqwest::Client, q: &str) -> Result<Vec<TorrentResult>, String> {
    let url = format!(
        "https://bitsearch.eu/search?q={}&sort=seeders&page=1",
        percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC)
    );
    let body = get_text(client, &url, "text/html").await?;
    parse_bitsearch(&body)
}

pub fn parse_bitsearch(body: &str) -> Result<Vec<TorrentResult>, String> {
    if !body.contains("<html") && !body.contains("<div") && !body.contains("<body") {
        return Err("The source returned an unexpected answer.".to_string());
    }
    let title_re = Regex::new(r#"(?is)<h3[^>]*>\s*<a\s+href="([^"]*)"[^>]*>([\s\S]*?)</a>"#).unwrap();
    let magnet_re = Regex::new(r#"(?i)href="(magnet:[^"]+)""#).unwrap();
    let size_re = Regex::new(r#"(?is)fa-download"></i>\s*<span>\s*([\d.,]+\s*[KMGT]i?B)\s*</span>"#).unwrap();
    let cat_re = Regex::new(r#"(?is)fa-download text-green-500"></i>\s*<span>\s*([^<]+?)\s*</span>"#).unwrap();
    let date_re = Regex::new(r#"(?is)fa-calendar"></i>\s*<span>\s*([^<]+?)\s*</span>"#).unwrap();
    let seed_re = Regex::new(r#"(?is)data-swarm-field="seeders"[^>]*>\s*([\d,]+)\s*<"#).unwrap();
    let leech_re = Regex::new(r#"(?is)data-swarm-field="leechers"[^>]*>\s*([\d,]+)\s*<"#).unwrap();
    // Each result card starts at an <h3> heading. Split there by hand (the regex crate has no
    // look-ahead). ASCII-lowercasing preserves byte offsets, so the indices slice `body` safely.
    let lower = body.to_ascii_lowercase();
    let lbytes = lower.as_bytes();
    let mut starts: Vec<usize> = Vec::new();
    let mut pos = 0usize;
    while pos + 3 <= lbytes.len() {
        if &lbytes[pos..pos + 3] == b"<h3" {
            let next = lbytes.get(pos + 3).copied().unwrap_or(b'>');
            if next == b' ' || next == b'>' || next == b'\t' || next == b'\n' || next == b'\r' {
                starts.push(pos);
            }
        }
        pos += 1;
    }
    let mut out = Vec::new();
    for (n, start) in starts.iter().enumerate() {
        let end = starts.get(n + 1).copied().unwrap_or(body.len());
        let chunk = &body[*start..end];
        let Some(tm) = title_re.captures(chunk) else { continue };
        let Some(mm) = magnet_re.captures(chunk) else { continue };
        let magnet = decode_entities(mm.get(1).map(|m| m.as_str()).unwrap_or(""));
        let Some(hash) = infohash_from_magnet(&magnet) else { continue };
        let name = strip_tags(tm.get(2).map(|m| m.as_str()).unwrap_or(""));
        if name.is_empty() {
            continue;
        }
        let href = tm.get(1).map(|m| m.as_str()).unwrap_or("");
        let category = cat_re
            .captures(chunk)
            .map(|c| c.get(1).unwrap().as_str().trim().to_string())
            .map(|label| map_category(&label))
            .unwrap_or_else(|| "Other".to_string());
        out.push(TorrentResult {
            source: "BitSearch".to_string(),
            name: name.clone(),
            magnet: if magnet.starts_with("magnet:?") { magnet } else { build_magnet(&hash, &name, &[]) },
            info_hash: hash,
            size_bytes: size_re.captures(chunk).map(|c| parse_size(c.get(1).unwrap().as_str())).unwrap_or(0),
            seeders: seed_re.captures(chunk).and_then(|c| c.get(1).and_then(|m| m.as_str().replace(',', "").parse().ok())).unwrap_or(0),
            leechers: leech_re.captures(chunk).and_then(|c| c.get(1).and_then(|m| m.as_str().replace(',', "").parse().ok())).unwrap_or(0),
            category,
            published_at: date_re.captures(chunk).and_then(|c| parse_date_secs(c.get(1).unwrap().as_str())),
            detail_url: if href.starts_with('/') { Some(format!("https://bitsearch.eu{href}")) } else { None },
            torrent_url: None,
        });
        if out.len() >= 35 {
            break;
        }
    }
    Ok(out)
}

fn map_category(label: &str) -> String {
    let l = label.to_ascii_lowercase();
    if l.contains("movie") || l.contains("video") && !l.contains("tv") && !l.contains("music") {
        "Movies"
    } else if l.contains("tv") || l.contains("series") {
        "TV"
    } else if l.contains("anime") {
        "Anime"
    } else if l.contains("audio") || l.contains("music") {
        "Music"
    } else if l.contains("software") || l.contains("app") {
        "Apps"
    } else if l.contains("game") {
        "Games"
    } else if l.contains("book") || l.contains("ebook") {
        "Books"
    } else if l.contains("adult") || l.contains("xxx") {
        "Adult"
    } else {
        "Other"
    }
    .to_string()
}

// ---------------------------------------------------------------------------------------------
// EZTV (JSON API; needs IMDb suggestion first)
// ---------------------------------------------------------------------------------------------

pub async fn search_eztv(client: &reqwest::Client, q: &str) -> Result<Vec<TorrentResult>, String> {
    let term = q.trim().to_ascii_lowercase();
    if term.is_empty() {
        return Ok(Vec::new());
    }
    let first = term.chars().next().filter(|c| c.is_ascii_alphanumeric()).unwrap_or('x');
    let suggest_url = format!(
        "https://v2.sg.media-imdb.com/suggestion/{first}/{}.json",
        percent_encoding::utf8_percent_encode(&term, percent_encoding::NON_ALPHANUMERIC)
    );
    let suggest = get_text(client, &suggest_url, "application/json").await?;
    let Some(imdb) = parse_imdb_suggestion(&suggest) else { return Ok(Vec::new()) };
    let url = format!("https://eztvx.to/api/get-torrents?imdb_id={imdb}&limit=30&page=1");
    let body = get_text(client, &url, "application/json").await?;
    parse_eztv(&body)
}

fn parse_imdb_suggestion(body: &str) -> Option<String> {
    let json: Value = serde_json::from_str(body).ok()?;
    for r in json["d"].as_array()? {
        let qid = r["qid"].as_str().unwrap_or("");
        let id = r["id"].as_str().unwrap_or("");
        if (qid == "tvSeries" || qid == "tvMiniSeries") && id.starts_with("tt") && id[2..].chars().all(|c| c.is_ascii_digit()) {
            return Some(id[2..].to_string());
        }
    }
    None
}

pub fn parse_eztv(body: &str) -> Result<Vec<TorrentResult>, String> {
    let json: Value = serde_json::from_str(body).map_err(|_| "The source returned an unexpected answer.".to_string())?;
    let rows = json["torrents"].as_array().cloned().unwrap_or_default();
    let mut out = Vec::new();
    for t in rows {
        let Some(hash) = normalize_hash(t["hash"].as_str().unwrap_or("")) else { continue };
        let mut name = String::new();
        if let Some(magnet) = t["magnet_url"].as_str() {
            if let Some(dn) = magnet.split("&dn=").nth(1).and_then(|s| s.split('&').next()) {
                let decoded = percent_encoding::percent_decode_str(dn).decode_utf8_lossy().to_string();
                let clean = Regex::new(r"(?i)\[ez[^\]]*\]\s*$").unwrap().replace(&decoded, "").trim().to_string();
                if !clean.is_empty() {
                    name = clean;
                }
            }
        }
        if name.is_empty() {
            let title = t["title"].as_str().unwrap_or("").trim();
            let stripped = Regex::new(r"(?i)\s+EZTV$").unwrap().replace(title, "").trim().to_string();
            if stripped.is_empty() {
                continue;
            }
            name = stripped;
        }
        let date = to_u64(&t["date_released_unix"]) as i64;
        out.push(TorrentResult {
            source: "EZTV".to_string(),
            name: name.clone(),
            magnet: t["magnet_url"].as_str().filter(|m| m.starts_with("magnet:")).map(|s| s.to_string()).unwrap_or_else(|| build_magnet(&hash, &name, &[])),
            info_hash: hash,
            size_bytes: to_u64(&t["size_bytes"]),
            seeders: to_u64(&t["seeds"]) as u32,
            leechers: to_u64(&t["peers"]) as u32,
            category: "TV".to_string(),
            published_at: if date > 0 { Some(date) } else { None },
            detail_url: t["episode_url"].as_str().filter(|u| u.starts_with("http")).map(|s| s.to_string()),
            torrent_url: t["torrent_url"].as_str().filter(|u| u.starts_with("https://")).map(|s| s.to_string()),
        });
        if out.len() >= 35 {
            break;
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------------------------

/// Parse strings like "624.0 MiB", "1.4 GB", "900 KB" into bytes.
pub fn parse_size(input: &str) -> u64 {
    let cleaned = input.trim().replace(',', "");
    // Word boundary after the unit: "900 bytes" is not "900 B".
    let re = Regex::new(r"(?i)([\d.]+)\s*([KMGT]i?B|[KMGT]?B)\b").unwrap();
    let Some(cap) = re.captures(&cleaned) else { return 0 };
    let value: f64 = cap.get(1).and_then(|m| m.as_str().parse().ok()).unwrap_or(0.0);
    let unit = cap.get(2).map(|m| m.as_str().to_ascii_uppercase()).unwrap_or_default();
    let mult = match unit.as_str() {
        "KB" => 1024.0,
        "MB" | "MIB" => 1024.0 * 1024.0,
        "GB" | "GIB" => 1024.0 * 1024.0 * 1024.0,
        "TB" | "TIB" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => 1.0,
    };
    (value * mult) as u64
}

/// Parse the date formats search sources use into unix seconds.
pub fn parse_date_secs(input: &str) -> Option<i64> {
    let raw = input.trim();
    if raw.is_empty() {
        return None;
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc2822(raw) {
        return Some(dt.timestamp());
    }
    if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
        return Some(dt.timestamp());
    }
    for fmt in ["%m/%d/%Y", "%m/%d/%Y %H:%M", "%d-%m-%Y", "%Y-%m-%d", "%b %d, %Y", "%d %b %Y", "%d %B %Y", "%Y.%m.%d"] {
        if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(raw, fmt) {
            return Some(dt.and_utc().timestamp());
        }
        if let Ok(d) = chrono::NaiveDate::parse_from_str(raw, fmt) {
            return Some(d.and_hms_opt(0, 0, 0)?.and_utc().timestamp());
        }
    }
    // Relative ages like "3 days ago", "2 hours".
    let lower = raw.to_ascii_lowercase();
    let num: Option<i64> = lower.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty()).and_then(|s| s.parse().ok());
    if let Some(n) = num {
        let unit_secs = if lower.contains("year") {
            31_536_000
        } else if lower.contains("month") {
            2_592_000
        } else if lower.contains("week") {
            604_800
        } else if lower.contains("day") {
            86_400
        } else if lower.contains("hour") {
            3_600
        } else if lower.contains("min") {
            60
        } else {
            0
        };
        if unit_secs > 0 {
            return Some(now_secs() - n * unit_secs);
        }
    }
    None
}

pub fn total_size(results: &[TorrentResult]) -> u64 {
    results.iter().map(|r| r.size_bytes).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn apibay_parsing_skips_sentinel_and_builds_magnets() {
        let body = r#"[{"id":"0","name":"No results returned","info_hash":"0000000000000000000000000000000000000000","leechers":"0","seeders":"0","size":"0","added":"0","category":"0"},
            {"id":"123","name":"Ubuntu &amp; Friends","info_hash":"2C6B6858D61DA9543D4231A71DB4B1C9264B0685","leechers":"11","seeders":"42","size":"123456","added":"1700000000","category":"303"}]"#;
        let out = parse_tpb(body).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].name, "Ubuntu & Friends");
        assert_eq!(out[0].seeders, 42);
        assert_eq!(out[0].category, "Apps");
        assert!(out[0].magnet.starts_with("magnet:?xt=urn:btih:2C6B6858D61DA9543D4231A71DB4B1C9264B0685"));
    }

    #[test]
    fn nyaa_rss_parsing() {
        let body = r#"<rss xmlns:nyaa="https://nyaa.si/xmlns/nyaa"><channel><item>
            <title>Some Anime - 01 [1080p]</title><link>https://nyaa.si/download/1.torrent</link>
            <guid>https://nyaa.si/view/1</guid><pubDate>Tue, 03 Nov 2009 07:03:00 -0000</pubDate>
            <nyaa:seeders>7</nyaa:seeders><nyaa:leechers>2</nyaa:leechers>
            <nyaa:infoHash>45008e48c8800b7d7643337b2e70a634e4c69f6a</nyaa:infoHash>
            <nyaa:categoryId>1_2</nyaa:categoryId><nyaa:size>624.0 MiB</nyaa:size></item></channel></rss>"#;
        let out = parse_nyaa(body).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].category, "Anime");
        assert_eq!(out[0].seeders, 7);
        assert_eq!(out[0].size_bytes, 624 * 1024 * 1024);
        assert!(out[0].published_at.is_some());
        assert!(out[0].torrent_url.is_some());
    }

    #[test]
    fn yts_parsing() {
        let body = r#"{"status":"ok","data":{"movies":[{"title_long":"The Matrix (1999)","url":"https://yts.mx/movies/the-matrix-1999","torrents":[
            {"hash":"ABCDEF0123456789ABCDEF0123456789ABCDEF01","quality":"1080p","type":"bluray","size_bytes":2000000000,"seeds":100,"peers":10,"date_uploaded_unix":1700000000},
            {"hash":"BBBBEF0123456789ABCDEF0123456789ABCDEF01","quality":"1080p","type":"web","size_bytes":1500000000,"seeds":50,"peers":5,"date_uploaded_unix":1700000001}]}]}}"#;
        let out = parse_yts(body).unwrap();
        assert_eq!(out.len(), 2);
        assert!(out[0].name.contains("bluray"));
        assert!(out[1].name.contains("web"));
        assert_eq!(out[0].size_bytes, 2_000_000_000);
    }

    #[test]
    fn sizes_and_dates() {
        assert_eq!(parse_size("624.0 MiB"), 624 * 1024 * 1024);
        assert_eq!(parse_size("1.5 GB"), 1_610_612_736); // 1.5 * 1024^3
        assert_eq!(parse_size("900 bytes"), 0);
        assert!(parse_date_secs("Tue, 03 Nov 2009 07:03:00 -0000").is_some());
        assert!(parse_date_secs("5/1/2025").is_some());
        assert!(parse_date_secs("not a date").is_none());
    }

    #[test]
    fn magnet_hash_extraction() {
        let m = "magnet:?xt=urn:btih:611f70899d4e1d6a9c39cfc925f103dfef630328&dn=test";
        assert_eq!(infohash_from_magnet(m).as_deref(), Some("611F70899D4E1D6A9C39CFC925F103DFEF630328"));
    }

    #[test]
    fn bitsearch_card_parsing() {
        let body = r##"<html><body><h3><a href="/torrent/abc">Ubuntu ISO</a></h3>
            <i class="fas fa-download text-green-500"></i><span>Softwares/Linux</span>
            <i class="fas fa-download"></i><span>5.91 GB</span>
            <i class="fas fa-calendar"></i><span>5/1/2025</span>
            <span data-swarm-field="seeders">163</span><span data-swarm-field="leechers">12</span>
            <a href="magnet:?xt=urn:btih:611f70899d4e1d6a9c39cfc925f103dfef630328&amp;dn=ubuntu">Magnet</a></body></html>"##;
        let out = parse_bitsearch(body).unwrap();
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].seeders, 163);
        assert_eq!(out[0].category, "Apps");
        assert!(out[0].published_at.is_some());
    }
}
