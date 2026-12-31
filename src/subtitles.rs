//! Subtitle search and saving.
//!
//! Providers:
//! - Gestdown (Addic7ed mirror) for TV episodes, no key required
//! - Subtitle Cat for movies and episodes, no key required
//! - OpenSubtitles REST for both, with a free API key (and optional account for downloads)
//!
//! The search logic follows Maglev's subtitle providers; results are scored by provider, language
//! and how closely the release name matches the file.

#![allow(dead_code)]

use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use regex::Regex;
use serde_json::{json, Value};

use crate::models::{SubtitleResult, sanitize_filename};
use crate::search::decode_entities;
use crate::store::unique_path;

#[derive(Clone, Debug, Default)]
pub struct SourceOutcomes {
    pub provider: String,
    pub provider_name: String,
    pub results: Vec<SubtitleResult>,
    pub error: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MediaName {
    pub title: String,
    pub year: Option<u32>,
    pub season: Option<u32>,
    pub episode: Option<u32>,
    pub is_episode: bool,
}

/// Parse a video filename into a show/movie title, year and episode numbers.
pub fn parse_media_name(filename: &str) -> MediaName {
    let base = Path::new(filename)
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| filename.to_string());
    let stem = Path::new(&base)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or(base);
    // YouTube-style "Title [id]" keeps the title and drops the id bracket.
    let without_brackets = Regex::new(r"\[[^\]]*\]\s*$").unwrap().replace(&stem, " ");
    let clean = Regex::new(r"[._]+").unwrap().replace_all(&without_brackets, " ").to_string();
    let clean = Regex::new(r"\s+").unwrap().replace_all(clean.trim(), " ").to_string();

    let patterns = [
        r"(?i)\bS(\d{1,2})[\s\-]*E(\d{1,3})\b",
        r"(?i)\bSeason[\s\-]*(\d{1,2})[\s\-]*Episode[\s\-]*(\d{1,3})\b",
        r"(?i)(?:^|[\s\-])(\d{1,2})x(\d{2,3})(?:[\s\-]|$)",
    ];
    for pat in patterns {
        if let Ok(re) = Regex::new(pat) {
            if let Some(cap) = re.captures(&clean) {
                let season = cap.get(1).and_then(|m| m.as_str().parse::<u32>().ok());
                let episode = cap.get(2).and_then(|m| m.as_str().parse::<u32>().ok());
                let prefix = &clean[..cap.get(0).map(|m| m.start()).unwrap_or(0)];
                let (title, year) = clean_title_and_year(prefix);
                if !title.is_empty() {
                    return MediaName { title, year, season, episode, is_episode: true };
                }
            }
        }
    }

    // Movie: cut at the first year in parentheses/brackets/space, else strip release tags.
    let year_re = Regex::new(r"(?:^|[\s(\[])((?:19|20)\d{2})(?:$|[\s)\].])").unwrap();
    if let Some(cap) = year_re.captures(&clean) {
        let year = cap.get(1).and_then(|m| m.as_str().parse::<u32>().ok());
        let prefix = &clean[..cap.get(0).map(|m| m.start()).unwrap_or(0)];
        let title = clean_title(prefix);
        if !title.is_empty() {
            return MediaName { title, year, season: None, episode: None, is_episode: false };
        }
    }
    MediaName { title: clean_title(&clean), year: None, season: None, episode: None, is_episode: false }
}

fn clean_title_and_year(prefix: &str) -> (String, Option<u32>) {
    let year_re = Regex::new(r"[\s(\[]*((?:19|20)\d{2})[\s)\]]*$").unwrap();
    if let Some(cap) = year_re.captures(prefix) {
        let year = cap.get(1).and_then(|m| m.as_str().parse::<u32>().ok());
        (clean_title(&prefix[..cap.get(0).map(|m| m.start()).unwrap_or(0)]), year)
    } else {
        (clean_title(prefix), None)
    }
}

fn clean_title(input: &str) -> String {
    let tag_re = Regex::new(r"(?i)\b(2160p|1080p|720p|480p|360p|bluray|blu-ray|brrip|bdrip|webrip|web-dl|webdl|web|hdrip|dvdrip|hdtv|x264|x265|h264|h265|hevc|avc|aac|ac3|dts|10bit|proper|repack|remux|yify|yts|amzn|nf|hulu)\b").unwrap();
    let cut = tag_re.find(input).map(|m| m.start()).unwrap_or(input.len());
    let s = input[..cut].trim().trim_matches(|c: char| !c.is_alphanumeric()).trim();
    s.to_string()
}

fn normalize_title(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn without_year(title: &str) -> String {
    Regex::new(r"\s*[\(\[]?(19|20)\d{2}[\)\]]?\s*$").unwrap().replace(title, "").trim().to_string()
}

fn significant_words(title: &str) -> Vec<String> {
    title
        .to_ascii_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.len() > 1)
        .map(|w| w.to_string())
        .collect()
}

/// Normalize a language code or name to a short code (en, es, fr, ...).
pub fn normalize_language(input: &str) -> Option<String> {
    let l = input.trim().to_ascii_lowercase().replace('_', "-");
    if l.is_empty() {
        return None;
    }
    let base = l.split('-').next().unwrap_or(&l);
    let code = match base {
        "en" | "eng" | "english" => "en",
        "es" | "spa" | "spanish" | "esp" | "español" => "es",
        "fr" | "fre" | "fra" | "french" | "français" => "fr",
        "de" | "ger" | "deu" | "german" | "deutsch" => "de",
        "it" | "ita" | "italian" => "it",
        "pt" | "por" | "pob" | "portuguese" => "pt",
        "nl" | "dut" | "nld" | "dutch" => "nl",
        "pl" | "pol" | "polish" => "pl",
        "ru" | "rus" | "russian" => "ru",
        "ar" | "ara" | "arabic" => "ar",
        "tr" | "tur" | "turkish" => "tr",
        "sv" | "swe" | "swedish" => "sv",
        "no" | "nor" | "norwegian" => "no",
        "da" | "dan" | "danish" => "da",
        "fi" | "fin" | "finnish" => "fi",
        "cs" | "cze" | "ces" | "czech" => "cs",
        "hu" | "hun" | "hungarian" => "hu",
        "ro" | "rum" | "ron" | "romanian" => "ro",
        "el" | "gre" | "ell" | "greek" => "el",
        "he" | "heb" | "hebrew" => "he",
        "uk" | "ukr" | "ukrainian" => "uk",
        "vi" | "vie" | "vietnamese" => "vi",
        "id" | "ind" | "indonesian" => "id",
        "zh" | "chi" | "zho" | "chinese" => "zh",
        "ja" | "jpn" | "japanese" => "ja",
        "ko" | "kor" | "korean" => "ko",
        "hr" | "hrv" | "croatian" => "hr",
        "sr" | "srp" | "serbian" => "sr",
        "sk" | "slo" | "slk" | "slovak" => "sk",
        "sl" | "slv" | "slovenian" => "sl",
        "bg" | "bul" | "bulgarian" => "bg",
        "ca" | "cat" | "catalan" => "ca",
        "fa" | "per" | "fas" | "persian" => "fa",
        "hi" | "hin" | "hindi" => "hi",
        "bn" | "ben" | "bengali" => "bn",
        "th" | "tha" | "thai" => "th",
        "ms" | "may" | "msa" | "malay" => "ms",
        "tl" | "tgl" | "tagalog" => "tl",
        "et" | "est" | "estonian" => "et",
        "lv" | "lav" | "latvian" => "lv",
        "lt" | "lit" | "lithuanian" => "lt",
        "is" | "ice" | "isl" | "icelandic" => "is",
        "sq" | "alb" | "sqi" | "albanian" => "sq",
        "mk" | "mac" | "mkd" | "macedonian" => "mk",
        "bs" | "bos" | "bosnian" => "bs",
        "eu" | "baq" | "eus" | "basque" => "eu",
        "gl" | "glg" | "galician" => "gl",
        "az" | "aze" | "azerbaijani" => "az",
        "hy" | "arm" | "hye" | "armenian" => "hy",
        "af" | "afr" | "afrikaans" => "af",
        "ta" | "tam" | "tamil" => "ta",
        "te" | "tel" | "telugu" => "te",
        _ => return None,
    };
    Some(code.to_string())
}

pub fn language_label(code: &str) -> &'static str {
    match code {
        "en" => "English",
        "es" => "Spanish",
        "fr" => "French",
        "de" => "German",
        "it" => "Italian",
        "pt" => "Portuguese",
        "nl" => "Dutch",
        "pl" => "Polish",
        "ru" => "Russian",
        "ar" => "Arabic",
        "tr" => "Turkish",
        "sv" => "Swedish",
        "no" => "Norwegian",
        "da" => "Danish",
        "fi" => "Finnish",
        "cs" => "Czech",
        "hu" => "Hungarian",
        "ro" => "Romanian",
        "el" => "Greek",
        "he" => "Hebrew",
        "uk" => "Ukrainian",
        "vi" => "Vietnamese",
        "id" => "Indonesian",
        "zh" => "Chinese",
        "ja" => "Japanese",
        "ko" => "Korean",
        "hr" => "Croatian",
        "sr" => "Serbian",
        "sk" => "Slovak",
        "sl" => "Slovenian",
        "bg" => "Bulgarian",
        "ca" => "Catalan",
        "fa" => "Persian",
        "hi" => "Hindi",
        "bn" => "Bengali",
        "th" => "Thai",
        "ms" => "Malay",
        "tl" => "Tagalog",
        "et" => "Estonian",
        "lv" => "Latvian",
        "lt" => "Lithuanian",
        "is" => "Icelandic",
        "sq" => "Albanian",
        "mk" => "Macedonian",
        "bs" => "Bosnian",
        "eu" => "Basque",
        "gl" => "Galician",
        "az" => "Azerbaijani",
        "hy" => "Armenian",
        "af" => "Afrikaans",
        "ta" => "Tamil",
        "te" => "Telugu",
        _ => "Unknown",
    }
}

pub fn parse_languages(input: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in input.split(|c| c == ',' || c == ';' || c == ' ') {
        if let Some(code) = normalize_language(part) {
            if !out.contains(&code) {
                out.push(code);
            }
        }
    }
    if out.is_empty() {
        out.push("en".to_string());
    }
    out
}

// ---------------------------------------------------------------------------------------------
// Gestdown (TV episodes)
// ---------------------------------------------------------------------------------------------

const GESTDOWN_BASE: &str = "https://api.gestdown.info";

fn gestdown_language(code: &str) -> Option<&'static str> {
    Some(match code {
        "ar" => "Arabic", "az" => "Azerbaijani", "bn" => "Bengali", "bs" => "Bosnian", "bg" => "Bulgarian",
        "ca" => "Català", "cs" => "Czech", "da" => "Danish", "de" => "German", "el" => "Greek", "en" => "English",
        "eu" => "Euskera", "fa" => "Persian", "fi" => "Finnish", "fr" => "French", "gl" => "Galego", "he" => "Hebrew",
        "hr" => "Croatian", "hu" => "Hungarian", "hy" => "Armenian", "id" => "Indonesian", "it" => "Italian",
        "ja" => "Japanese", "ko" => "Korean", "mk" => "Macedonian", "ms" => "Malay", "nl" => "Dutch", "no" => "Norwegian",
        "pl" => "Polish", "pt" => "Portuguese", "ro" => "Romanian", "ru" => "Russian", "sk" => "Slovak", "sl" => "Slovenian",
        "es" => "Spanish", "sq" => "Albanian", "sr" => "Serbian", "sv" => "Swedish", "th" => "Thai", "tr" => "Turkish",
        "uk" => "Ukrainian", "vi" => "Vietnamese", "zh" => "Chinese (Simplified)",
        _ => return None,
    })
}

async fn search_gestdown(client: &reqwest::Client, media: &MediaName, langs: &[String]) -> Result<Vec<SubtitleResult>, String> {
    let (Some(season), Some(episode)) = (media.season, media.episode) else {
        return Ok(Vec::new());
    };
    if !media.is_episode || media.title.trim().is_empty() {
        return Ok(Vec::new());
    }
    let url = format!("{GESTDOWN_BASE}/shows/search/{}", percent_encoding::utf8_percent_encode(&media.title, percent_encoding::NON_ALPHANUMERIC));
    let resp = client.get(&url).header(reqwest::header::ACCEPT, "application/json").timeout(Duration::from_secs(12)).send().await.map_err(short_err)?;
    if resp.status().as_u16() == 404 || resp.status().as_u16() == 423 {
        return Ok(Vec::new());
    }
    if !resp.status().is_success() {
        return Err(format!("Gestdown answered HTTP {}.", resp.status().as_u16()));
    }
    let json: Value = resp.json().await.map_err(|e| format!("Gestdown returned something unexpected: {e}"))?;
    let shows = json["shows"].as_array().cloned().unwrap_or_default();
    let wanted_title = normalize_title(&media.title);
    let mut chosen: Vec<(String, String)> = Vec::new();
    for s in &shows {
        let name = s["name"].as_str().unwrap_or("").to_string();
        let id = match &s["id"] {
            Value::String(v) => v.clone(),
            Value::Number(n) => n.to_string(),
            _ => continue,
        };
        if !name.is_empty() && !id.is_empty() {
            chosen.push((id, name));
        }
    }
    let exact: Vec<_> = chosen.iter().filter(|(_, n)| normalize_title(n) == wanted_title || normalize_title(n).starts_with(&wanted_title) && normalize_title(n).len() <= wanted_title.len() + 4).cloned().collect();
    if !exact.is_empty() {
        chosen = exact;
    } else if chosen.len() != 1 {
        chosen.clear();
    }
    // Gestdown language names that the user wants.
    let mut wanted_langs: Vec<(String, &'static str)> = Vec::new();
    for code in langs {
        if let Some(name) = gestdown_language(code) {
            wanted_langs.push((code.clone(), name));
        }
    }
    let mut out: Vec<SubtitleResult> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (show_id, show_name) in chosen.iter().take(3) {
        for (code, lang_name) in &wanted_langs {
            let url = format!(
                "{GESTDOWN_BASE}/subtitles/get/{}/{season}/{episode}/{}",
                percent_encoding::utf8_percent_encode(show_id, percent_encoding::NON_ALPHANUMERIC),
                percent_encoding::utf8_percent_encode(lang_name, percent_encoding::NON_ALPHANUMERIC)
            );
            let resp = match client.get(&url).header(reqwest::header::ACCEPT, "application/json").timeout(Duration::from_secs(12)).send().await {
                Ok(r) => r,
                Err(_) => continue,
            };
            if !resp.status().is_success() {
                continue;
            }
            let Ok(json) = resp.json::<Value>().await else { continue };
            let Some(list) = json["matchingSubtitles"].as_array() else { continue };
            for it in list {
                if it["completed"].as_bool() != Some(true) {
                    continue;
                }
                let id = match &it["subtitleId"] {
                    Value::String(v) => v.clone(),
                    Value::Number(n) => n.to_string(),
                    _ => continue,
                };
                if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) || !seen.insert(id.clone()) {
                    continue;
                }
                let lang = match &it["language"] {
                    Value::String(s) => s.clone(),
                    _ => String::new(),
                };
                let lang_code = normalize_language(&lang).unwrap_or_else(|| code.clone());
                let version = match &it["version"] {
                    Value::String(v) => v.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "),
                    _ => String::new(),
                };
                let release = format!(
                    "{} S{:02}E{:02}{}",
                    show_name,
                    season,
                    episode,
                    if version.is_empty() { String::new() } else { format!(" {version}") }
                );
                out.push(SubtitleResult {
                    provider: "gestdown".to_string(),
                    provider_name: "Gestdown".to_string(),
                    language: lang_code,
                    release_name: release,
                    downloads: it["downloadCount"].as_u64(),
                    id,
                    download_url: None,
                    format: "srt".to_string(),
                    score: 0,
                    note: if it["hearingImpaired"].as_bool().unwrap_or(false) { Some("Hearing impaired".to_string()) } else { None },
                });
            }
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Subtitle Cat (HTML)
// ---------------------------------------------------------------------------------------------

const SUBCAT_BASE: &str = "https://www.subtitlecat.com";

async fn search_subtitlecat(client: &reqwest::Client, media: &MediaName, langs: &[String]) -> Result<Vec<SubtitleResult>, String> {
    let title = without_year(&media.title);
    if title.trim().is_empty() {
        return Ok(Vec::new());
    }
    let mut queries: Vec<String> = Vec::new();
    if media.is_episode {
        if let (Some(s), Some(e)) = (media.season, media.episode) {
            queries.push(format!("{title} S{s:02}E{e:02}"));
        }
    }
    if let Some(y) = media.year {
        if !media.is_episode {
            queries.push(format!("{title} {y}"));
        }
    }
    queries.push(title.clone());

    let mut releases: Vec<(String, String, Option<u64>)> = Vec::new();
    for q in &queries {
        let url = format!("{SUBCAT_BASE}/index.php?search={}", percent_encoding::utf8_percent_encode(q, percent_encoding::NON_ALPHANUMERIC));
        let resp = client.get(&url).header(reqwest::header::ACCEPT, "text/html").timeout(Duration::from_secs(14)).send().await.map_err(short_err)?;
        if !resp.status().is_success() {
            return Err(format!("Subtitle Cat answered HTTP {}.", resp.status().as_u16()));
        }
        let html = resp.text().await.map_err(short_err)?;
        releases = parse_subcat_search(&html);
        if !releases.is_empty() {
            break;
        }
    }
    if releases.is_empty() {
        return Ok(Vec::new());
    }

    // Prefer releases whose title contains the title words and (for episodes) the episode marker.
    let words = significant_words(&title);
    let mut chosen: Vec<(String, String, Option<u64>)> = releases
        .iter()
        .filter(|(_, name, _)| {
            let l = name.to_ascii_lowercase();
            words.iter().all(|w| l.contains(w.as_str()))
        })
        .cloned()
        .collect();
    if media.is_episode {
        if let (Some(s), Some(e)) = (media.season, media.episode) {
            let ep_re = Regex::new(&format!(r"(?i)(s{:02}e{:02}|{}x{:02}|season[\s._-]*{}\s*episode[\s._-]*{})", s, e, s, e, s, e)).unwrap();
            let strict: Vec<_> = chosen.iter().filter(|(_, n, _)| ep_re.is_match(n)).cloned().collect();
            if !strict.is_empty() {
                chosen = strict;
            }
        }
    }
    if chosen.is_empty() {
        chosen = releases.into_iter().take(3).collect();
    }
    chosen.truncate(3);

    let mut out: Vec<SubtitleResult> = Vec::new();
    for (path, release_title, downloads) in chosen {
        let url = format!("{SUBCAT_BASE}{path}");
        let resp = match client.get(&url).header(reqwest::header::ACCEPT, "text/html").timeout(Duration::from_secs(14)).send().await {
            Ok(r) if r.status().is_success() => r,
            _ => continue,
        };
        let Ok(html) = resp.text().await else { continue };
        for dl in parse_subcat_detail(&html) {
            if !langs.is_empty() && !langs.contains(&dl.language) {
                continue;
            }
            out.push(SubtitleResult {
                provider: "subtitlecat".to_string(),
                provider_name: "Subtitle Cat".to_string(),
                language: dl.language,
                release_name: if dl.original { release_title.clone() } else { format!("{release_title} (machine translated)") },
                downloads,
                id: dl.path,
                download_url: None,
                format: "srt".to_string(),
                score: 0,
                note: if dl.original { None } else { Some("Machine translated".to_string()) },
            });
        }
    }
    Ok(out)
}

/// Release rows from a Subtitle Cat search page: (path, title, downloads).
fn parse_subcat_search(html: &str) -> Vec<(String, String, Option<u64>)> {
    let row_re = Regex::new(r"(?is)<tr\b[^>]*>(.*?)</tr>").unwrap();
    let link_re = Regex::new(r#"(?is)<a\b[^>]*href="(/?subs/(\d+)/[^"]+\.html)"[^>]*>(.*?)</a>"#).unwrap();
    let dl_re = Regex::new(r#"(?is)Downloads</span>\s*<span[^>]*>\s*([\d,]+)"#).unwrap();
    let tag_re = Regex::new(r"(?s)<[^>]+>").unwrap();
    let mut out = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for row in row_re.captures_iter(html) {
        let row = row.get(1).map(|m| m.as_str()).unwrap_or("");
        let Some(cap) = link_re.captures(row) else { continue };
        let href = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let id = cap.get(2).map(|m| m.as_str()).unwrap_or("");
        if !seen.insert(id.to_string()) {
            continue;
        }
        let raw_title = cap.get(3).map(|m| m.as_str()).unwrap_or("");
        let title = decode_entities(&tag_re.replace_all(raw_title, " ")).split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            continue;
        }
        let path = format!("/{}", decode_entities(href).trim_start_matches('/'));
        let downloads = dl_re
            .captures(row)
            .and_then(|c| c.get(1))
            .and_then(|m| m.as_str().replace(',', "").parse::<u64>().ok());
        out.push((path, title, downloads));
    }
    out
}

struct CatDownload {
    language: String,
    path: String,
    original: bool,
}

/// Subtitle downloads on a release page.
fn parse_subcat_detail(html: &str) -> Vec<CatDownload> {
    let orig_re = Regex::new(r"(?i)(?:^|[/_.\-'\[|%5B])([a-z]{2,3}(?:-[A-Za-z0-9]{2,4})?)(?:\]|%5D)?-orig\.srt").unwrap();
    let source_lang = orig_re.captures(html).and_then(|c| c.get(1)).and_then(|m| normalize_language(m.as_str()));
    let dl_re = Regex::new(r#"(?is)<a[^>]+id="download_([a-z]{2,3}(?:-[a-z0-9]{2,4})?)"[^>]+href="(/?subs/\d+/[^"]+\.srt)""#).unwrap();
    let mut best: Vec<(String, CatDownload)> = Vec::new();
    for cap in dl_re.captures_iter(html) {
        let raw_lang = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        let Some(language) = normalize_language(raw_lang) else { continue };
        let href = decode_entities(cap.get(2).map(|m| m.as_str()).unwrap_or(""));
        // Only allow simple, safe relative paths.
        let cleaned = href.trim_start_matches('/').replace("..", "");
        let path = format!("/{cleaned}");
        let original = source_lang.as_ref().map(|s| *s == language).unwrap_or(true);
        let dl = CatDownload { language: language.clone(), path, original };
        match best.iter_mut().find(|(l, _)| *l == language) {
            Some((_, existing)) => {
                if !raw_lang.contains('-') {
                    *existing = dl;
                }
            }
            None => best.push((language, dl)),
        }
    }
    best.into_iter().map(|(_, d)| d).collect()
}

// ---------------------------------------------------------------------------------------------
// OpenSubtitles REST
// ---------------------------------------------------------------------------------------------

const OS_BASE: &str = "https://api.opensubtitles.com/api/v1";

async fn search_opensubtitles(client: &reqwest::Client, media: &MediaName, langs: &[String], api_key: &str) -> Result<Vec<SubtitleResult>, String> {
    if api_key.trim().is_empty() {
        return Err("Add a free OpenSubtitles API key in Settings to search here.".to_string());
    }
    let mut url = format!(
        "{OS_BASE}/subtitles?query={}&languages={}&order_by=download_count&order_direction=desc&page=1",
        percent_encoding::utf8_percent_encode(&media.title, percent_encoding::NON_ALPHANUMERIC),
        percent_encoding::utf8_percent_encode(&langs.join(","), percent_encoding::NON_ALPHANUMERIC)
    );
    if media.is_episode {
        if let (Some(s), Some(e)) = (media.season, media.episode) {
            url.push_str(&format!("&season_number={s}&episode_number={e}"));
        }
    } else if let Some(y) = media.year {
        url.push_str(&format!("&year={y}"));
    }
    let resp = client
        .get(&url)
        .header("Api-Key", api_key.trim())
        .header("Accept", "application/json")
        .header(reqwest::header::USER_AGENT, crate::search::user_agent())
        .timeout(Duration::from_secs(15))
        .send()
        .await
        .map_err(short_err)?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Err("OpenSubtitles rejected the API key. Check it in Settings.".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("OpenSubtitles answered HTTP {}.", resp.status().as_u16()));
    }
    let json: Value = resp.json().await.map_err(|e| format!("OpenSubtitles returned something unexpected: {e}"))?;
    let mut out = Vec::new();
    if let Some(data) = json["data"].as_array() {
        for item in data {
            let attrs = &item["attributes"];
            let lang = normalize_language(attrs["language"].as_str().unwrap_or("")).unwrap_or_else(|| "en".to_string());
            let Some(files) = attrs["files"].as_array() else { continue };
            let release = attrs["release"].as_str().unwrap_or("").to_string();
            let feature = attrs["feature_details"]["title"].as_str().unwrap_or(&media.title).to_string();
            let year = attrs["feature_details"]["year"].as_u64().unwrap_or(0);
            let release_name = if release.is_empty() {
                if year > 0 { format!("{feature} ({year})") } else { feature }
            } else {
                release
            };
            for f in files {
                let Some(file_id) = f["file_id"].as_u64() else { continue };
                out.push(SubtitleResult {
                    provider: "opensubtitles".to_string(),
                    provider_name: "OpenSubtitles".to_string(),
                    language: lang.clone(),
                    release_name: release_name.clone(),
                    downloads: attrs["download_count"].as_u64(),
                    id: file_id.to_string(),
                    download_url: None,
                    format: "srt".to_string(),
                    score: 0,
                    note: attrs["hearing_impaired"].as_bool().filter(|b| *b).map(|_| "Hearing impaired".to_string()),
                });
                break;
            }
        }
    }
    Ok(out)
}

async fn opensubtitles_download(client: &reqwest::Client, file_id: &str, api_key: &str, username: &str, password: &str) -> Result<Vec<u8>, String> {
    if api_key.trim().is_empty() {
        return Err("Add a free OpenSubtitles API key in Settings first.".to_string());
    }
    let mut token: Option<String> = None;
    if !username.trim().is_empty() && !password.is_empty() {
        let resp = client
            .post(format!("{OS_BASE}/login"))
            .header("Api-Key", api_key.trim())
            .header("Accept", "application/json")
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .header(reqwest::header::USER_AGENT, crate::search::user_agent())
            .json(&json!({ "username": username.trim(), "password": password }))
            .timeout(Duration::from_secs(15))
            .send()
            .await
            .map_err(short_err)?;
        if !resp.status().is_success() {
            return Err("OpenSubtitles sign-in failed. Check your username and password in Settings.".to_string());
        }
        let json: Value = resp.json().await.map_err(|e| e.to_string())?;
        token = json["token"].as_str().map(|s| s.to_string());
    }
    let id: u64 = file_id.parse().map_err(|_| "This OpenSubtitles entry has no valid file id.".to_string())?;
    let mut req = client
        .post(format!("{OS_BASE}/download"))
        .header("Api-Key", api_key.trim())
        .header("Accept", "application/json")
        .header(reqwest::header::CONTENT_TYPE, "application/json")
        .header(reqwest::header::USER_AGENT, crate::search::user_agent())
        .json(&json!({ "file_id": id }));
    if let Some(t) = &token {
        req = req.header(reqwest::header::AUTHORIZATION, format!("Bearer {t}"));
    }
    let resp = req.timeout(Duration::from_secs(15)).send().await.map_err(short_err)?;
    if resp.status().as_u16() == 401 || resp.status().as_u16() == 403 {
        return Err("OpenSubtitles needs you to sign in with your account before downloading. Add your username and password in Settings.".to_string());
    }
    if resp.status().as_u16() == 406 || resp.status().as_u16() == 429 {
        return Err("OpenSubtitles download limit reached for today. Try again tomorrow or use another provider.".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("OpenSubtitles answered HTTP {} for the download.", resp.status().as_u16()));
    }
    let json: Value = resp.json().await.map_err(|e| e.to_string())?;
    let Some(link) = json["link"].as_str() else {
        return Err("OpenSubtitles did not return a download link.".to_string());
    };
    let file_resp = client.get(link).header(reqwest::header::USER_AGENT, crate::search::user_agent()).timeout(Duration::from_secs(30)).send().await.map_err(short_err)?;
    if !file_resp.status().is_success() {
        return Err(format!("The OpenSubtitles file link answered HTTP {}.", file_resp.status().as_u16()));
    }
    Ok(file_resp.bytes().await.map_err(short_err)?.to_vec())
}

fn short_err(e: reqwest::Error) -> String {
    if e.is_timeout() {
        "the request timed out".to_string()
    } else if e.is_connect() {
        "could not connect".to_string()
    } else {
        e.to_string()
    }
}

// ---------------------------------------------------------------------------------------------
// Public search + download
// ---------------------------------------------------------------------------------------------

pub async fn search(client: &reqwest::Client, filename: &str, languages: &str, api_key: &str) -> (MediaName, Vec<SourceOutcomes>) {
    let media = parse_media_name(filename);
    let langs = parse_languages(languages);
    let (gestdown, subcat, opensub) = tokio::join!(
        timed("Gestdown", search_gestdown(client, &media, &langs)),
        timed("Subtitle Cat", search_subtitlecat(client, &media, &langs)),
        timed("OpenSubtitles", search_opensubtitles(client, &media, &langs, api_key)),
    );
    let mut outcomes = vec![gestdown, subcat, opensub];
    for o in &mut outcomes {
        for r in &mut o.results {
            r.score = score_for(r, &media, &langs);
        }
        o.results.sort_by(|a, b| b.score.cmp(&a.score).then(b.downloads.unwrap_or(0).cmp(&a.downloads.unwrap_or(0))));
    }
    // If Gestdown simply has nothing because this isn't a TV episode, don't show it as an error.
    if !media.is_episode {
        if let Some(g) = outcomes.iter_mut().find(|o| o.provider == "Gestdown") {
            g.error = None;
            if g.results.is_empty() {
                g.provider_name = "Gestdown (TV episodes only)".to_string();
            }
        }
    }
    (media, outcomes)
}

async fn timed(name: &str, fut: impl std::future::Future<Output = Result<Vec<SubtitleResult>, String>>) -> SourceOutcomes {
    let provider = match name { "Gestdown" => "gestdown", "Subtitle Cat" => "subtitlecat", _ => "opensubtitles" };
    match tokio::time::timeout(Duration::from_secs(22), fut).await {
        Ok(Ok(results)) => SourceOutcomes { provider: provider.to_string(), provider_name: name.to_string(), results, error: None },
        Ok(Err(error)) => SourceOutcomes { provider: provider.to_string(), provider_name: name.to_string(), results: Vec::new(), error: Some(error) },
        Err(_) => SourceOutcomes { provider: provider.to_string(), provider_name: name.to_string(), results: Vec::new(), error: Some("The provider took too long to answer.".to_string()) },
    }
}

fn score_for(r: &SubtitleResult, media: &MediaName, langs: &[String]) -> i32 {
    let mut score = 0;
    if let Some(pos) = langs.iter().position(|l| *l == r.language) {
        score += 40 - pos as i32 * 5;
    }
    let release = r.release_name.to_ascii_lowercase();
    let title_words = significant_words(&without_year(&media.title));
    let matched = title_words.iter().filter(|w| release.contains(w.as_str())).count();
    score += matched as i32 * 6;
    if media.is_episode {
        if let (Some(s), Some(e)) = (media.season, media.episode) {
            let pats = [format!("s{s:02}e{e:02}"), format!("s{s}e{e}"), format!("{}x{e:02}", s)];
            if pats.iter().any(|p| release.contains(p)) {
                score += 30;
            }
        }
    } else if let Some(y) = media.year {
        if release.contains(&y.to_string()) {
            score += 12;
        }
    }
    if r.note.as_deref() == Some("Machine translated") {
        score -= 8;
    }
    if r.provider == "opensubtitles" {
        score += 5;
    }
    if r.downloads.unwrap_or(0) > 1000 {
        score += 3;
    }
    score
}

/// Download the chosen subtitle and save it beside the video as `<video name>.<lang>.<ext>`.
pub async fn download(
    client: &reqwest::Client,
    candidate: &SubtitleResult,
    video_path: &Path,
    api_key: &str,
    username: &str,
    password: &str,
) -> Result<PathBuf, String> {
    let bytes: Vec<u8> = match candidate.provider.as_str() {
        "gestdown" => {
            if !candidate.id.chars().all(|c| c.is_ascii_alphanumeric()) || candidate.id.is_empty() {
                return Err("This Gestdown entry has an invalid id.".to_string());
            }
            let url = format!("{GESTDOWN_BASE}/subtitles/download/{}", candidate.id);
            let resp = client.get(&url).header(reqwest::header::USER_AGENT, crate::search::user_agent()).timeout(Duration::from_secs(20)).send().await.map_err(short_err)?;
            if !resp.status().is_success() {
                return Err(format!("Gestdown answered HTTP {} for the download.", resp.status().as_u16()));
            }
            resp.bytes().await.map_err(short_err)?.to_vec()
        }
        "subtitlecat" => {
            let cleaned = candidate.id.trim_start_matches('/').replace("..", "");
            if !cleaned.starts_with("subs/") {
                return Err("This Subtitle Cat entry has an invalid path.".to_string());
            }
            let url = format!("{SUBCAT_BASE}/{cleaned}");
            let resp = client
                .get(&url)
                .header(reqwest::header::USER_AGENT, crate::search::user_agent())
                .header(reqwest::header::REFERER, format!("{SUBCAT_BASE}/"))
                .timeout(Duration::from_secs(20))
                .send()
                .await
                .map_err(short_err)?;
            if !resp.status().is_success() {
                return Err(format!("Subtitle Cat answered HTTP {} for the download.", resp.status().as_u16()));
            }
            resp.bytes().await.map_err(short_err)?.to_vec()
        }
        "opensubtitles" => opensubtitles_download(client, &candidate.id, api_key, username, password).await?,
        other => return Err(format!("Unknown subtitle provider: {other}")),
    };

    let (content, ext) = unpack_subtitle(&bytes, &candidate.format)?;
    let dir = video_path.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("."));
    let stem = video_path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".to_string());
    let safe_stem: String = sanitize_filename(&stem, "video").chars().take(120).collect();
    let lang = if candidate.language.is_empty() { "und".to_string() } else { candidate.language.clone() };
    let target = unique_path(&dir, &format!("{safe_stem}.{lang}.{ext}"));
    std::fs::write(&target, &content).map_err(|e| format!("Could not save the subtitle in {}: {e}", dir.display()))?;
    Ok(target)
}

/// Some providers return a ZIP (or plain subtitle bytes). Extract the best subtitle entry.
pub fn unpack_subtitle(bytes: &[u8], fallback_format: &str) -> Result<(Vec<u8>, String), String> {
    if bytes.is_empty() {
        return Err("The provider sent an empty subtitle file.".to_string());
    }
    let is_zip = bytes.len() > 4 && bytes[0] == b'P' && bytes[1] == b'K' && (bytes[2] == 3 || bytes[2] == 5 || bytes[2] == 7);
    if is_zip {
        let cursor = Cursor::new(bytes);
        let mut archive = zip::ZipArchive::new(cursor).map_err(|e| format!("The subtitle archive could not be opened: {e}"))?;
        let mut best: Option<(usize, usize, String)> = None;
        for i in 0..archive.len() {
            let Ok(file) = archive.by_index_raw(i) else { continue };
            let name = file.name().to_string();
            if name.ends_with('/') {
                continue;
            }
            let ext = Path::new(&name).extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            let rank = match ext.as_str() {
                "srt" => 3,
                "vtt" => 2,
                "ass" | "ssa" => 1,
                _ => 0,
            };
            if rank > 0 {
                let score = rank * 1000 + file.size().min(999) as usize;
                if best.as_ref().map(|(s, _, _)| score > *s).unwrap_or(true) {
                    best = Some((score, i, ext));
                }
            }
        }
        if let Some((_, idx, ext)) = best {
            let mut file = archive.by_index(idx).map_err(|e| format!("Could not read the subtitle archive: {e}"))?;
            let mut content = Vec::new();
            file.read_to_end(&mut content).map_err(|e| format!("Could not extract the subtitle: {e}"))?;
            if content.is_empty() {
                return Err("The subtitle archive had an empty file.".to_string());
            }
            return Ok((content, ext));
        }
        return Err("The archive did not contain a subtitle file.".to_string());
    }
    let ext = match fallback_format.to_ascii_lowercase().as_str() {
        "vtt" | "webvtt" => "vtt",
        "ass" | "ssa" => "ass",
        "sub" => "sub",
        _ => {
            // Sniff WebVTT files that were labeled as srt.
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(32)]);
            if head.trim_start().starts_with("WEBVTT") { "vtt" } else { "srt" }
        }
    };
    Ok((bytes.to_vec(), ext.to_string()))
}

/// Look for subtitle files already sitting next to a video.
pub fn existing_subtitles(video_path: &Path) -> Vec<PathBuf> {
    let Some(dir) = video_path.parent() else { return Vec::new() };
    let stem = video_path.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("").to_ascii_lowercase();
            if !matches!(ext.as_str(), "srt" | "vtt" | "ass" | "ssa" | "sub") {
                continue;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
            if name.starts_with(&stem) && name.len() > stem.len() {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// Compute a map of language -> best result index for quick UI badges.
pub fn best_by_language(results: &[SubtitleResult]) -> HashMap<String, usize> {
    let mut best: HashMap<String, usize> = HashMap::new();
    for (i, r) in results.iter().enumerate() {
        match best.get(&r.language) {
            Some(&prev) if results[prev].score >= r.score => {}
            _ => {
                best.insert(r.language.clone(), i);
            }
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_common_episode_names() {
        let m = parse_media_name("Severance.S02E03.Who.Is.Alive.1080p.WEB-DL.x265.mkv");
        assert_eq!(m.title, "Severance");
        assert_eq!(m.season, Some(2));
        assert_eq!(m.episode, Some(3));
        assert!(m.is_episode);

        let m = parse_media_name("The Office (US) - 3x12 - The Return [720p].mp4");
        assert_eq!(m.season, Some(3));
        assert_eq!(m.episode, Some(12));
        assert!(m.is_episode);

        let m = parse_media_name("Doctor Who Season 4 Episode 10 720p.mp4");
        assert_eq!(m.season, Some(4));
        assert_eq!(m.episode, Some(10));
        assert_eq!(m.title, "Doctor Who");
    }

    #[test]
    fn parses_movie_names() {
        let m = parse_media_name("Dune.Part.Two.2024.1080p.BluRay.x264-GROUP.mkv");
        assert_eq!(m.title, "Dune Part Two");
        assert_eq!(m.year, Some(2024));
        assert!(!m.is_episode);
        let m = parse_media_name("Big Buck Bunny 60fps 4K - Official Blender Foundation Short Film [aqz-KE-bpKQ].mp4");
        assert!(!m.is_episode);
        assert!(m.title.starts_with("Big Buck Bunny"));
    }

    #[test]
    fn languages_normalize() {
        assert_eq!(normalize_language("English").as_deref(), Some("en"));
        assert_eq!(normalize_language("pt-BR").as_deref(), Some("pt"));
        assert_eq!(normalize_language("ger").as_deref(), Some("de"));
        assert_eq!(normalize_language("unknown-language").as_deref(), None);
        assert_eq!(parse_languages("en, es ; fr"), vec!["en", "es", "fr"]);
    }

    #[test]
    fn subcat_search_and_detail_parse() {
        let html = r#"<table><tr><td><a href="/subs/123/dune-part-two-2024.html">Dune Part Two (2024)</a></td><td><span>Downloads</span><span class="x">1,234</span></td></tr></table>"#;
        let rel = parse_subcat_search(html);
        assert_eq!(rel.len(), 1);
        assert_eq!(rel[0].0, "/subs/123/dune-part-two-2024.html");
        assert_eq!(rel[0].2, Some(1234));
        let detail = r#"<a id="download_es" href="/subs/123/dune-part-two-2024-es.srt">ES</a><a id="download_en" href="/subs/123/dune-part-two-2024-en-orig.srt">EN</a>"#;
        let dls = parse_subcat_detail(detail);
        assert_eq!(dls.len(), 2);
        let en = dls.iter().find(|d| d.language == "en").unwrap();
        assert!(en.original);
        assert_eq!(en.path, "/subs/123/dune-part-two-2024-en-orig.srt");
    }

    #[test]
    fn zip_payloads_unpack() {
        use std::io::Write;
        let mut buf = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut buf);
            let opts = zip::write::SimpleFileOptions::default();
            zip.start_file("readme.txt", opts).unwrap();
            zip.write_all(b"ignore me").unwrap();
            zip.start_file("movie.en.srt", opts).unwrap();
            zip.write_all(b"1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap();
            zip.finish().unwrap();
        }
        let bytes = buf.into_inner();
        let (content, ext) = unpack_subtitle(&bytes, "srt").unwrap();
        assert_eq!(ext, "srt");
        assert!(String::from_utf8_lossy(&content).contains("Hello"));
    }

    #[test]
    fn plain_webvtt_sniffing() {
        let (_, ext) = unpack_subtitle(b"WEBVTT\n\n00:00.000 --> 00:01.000\nHi\n", "srt").unwrap();
        assert_eq!(ext, "vtt");
        let (_, ext) = unpack_subtitle(b"1\n00:00:01,000 --> 00:00:02,000\nHi\n", "srt").unwrap();
        assert_eq!(ext, "srt");
    }
}
