//! RSS and Atom: parsing a feed into episodes and deciding which ones are new.

#![allow(dead_code)]

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::models::{FeedEpisode, now_secs};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParsedFeed {
    pub title: String,
    pub description: String,
    pub site_url: String,
    pub episodes: Vec<ParsedEpisode>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParsedEpisode {
    /// Stable id from the feed (guid / atom id / link).
    pub id: String,
    pub title: String,
    /// Page or media URL to hand to the downloader.
    pub url: String,
    /// Direct enclosure URL when the feed has one.
    pub enclosure: Option<String>,
    pub enclosure_type: Option<String>,
    pub published_at: Option<i64>,
}

pub fn parse_feed(bytes: &[u8]) -> Result<ParsedFeed, String> {
    let parsed = feed_rs::parser::parse(bytes).map_err(|e| format!("This does not look like a valid RSS or Atom feed: {e}"))?;
    let title = parsed.title.map(|t| t.content.trim().to_string()).unwrap_or_default();
    let description = parsed
        .description
        .map(|t| strip_html(&t.content))
        .unwrap_or_default();
    let site_url = parsed
        .links
        .iter()
        .find(|l| l.rel.as_deref().map(|r| r == "alternate").unwrap_or(true))
        .or_else(|| parsed.links.first())
        .map(|l| l.href.clone())
        .unwrap_or_default();

    let mut episodes: Vec<ParsedEpisode> = Vec::new();
    for entry in parsed.entries {
        let entry_title = entry
            .title
            .map(|t| t.content.trim().replace('\n', " "))
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| "Untitled".to_string());

        let mut page_url = String::new();
        let mut enclosure: Option<String> = None;
        let mut enclosure_type: Option<String> = None;

        for link in &entry.links {
            let is_enclosure = link.rel.as_deref() == Some("enclosure");
            if is_enclosure {
                if enclosure.is_none() {
                    enclosure = Some(link.href.clone());
                    enclosure_type = link.media_type.clone();
                }
            } else if page_url.is_empty() {
                page_url = link.href.clone();
            }
        }
        // feed-rs models RSS <enclosure> (and Media RSS <media:content>) as media objects.
        if enclosure.is_none() {
            'media: for media in &entry.media {
                for content in &media.content {
                    if let Some(u) = &content.url {
                        let s = u.to_string();
                        if !s.trim().is_empty() {
                            enclosure = Some(s);
                            enclosure_type = content.content_type.as_ref().map(|t| t.to_string());
                            break 'media;
                        }
                    }
                }
            }
        }
        // Some feeds put an audio/video URL in a normal link rather than an enclosure.
        let looks_media = |u: &str| {
            let lower = u.split('?').next().unwrap_or(u).to_ascii_lowercase();
            [".mp3", ".m4a", ".mp4", ".m4v", ".mkv", ".webm", ".ogg", ".opus", ".flac", ".wav", ".mov", ".m3u8"]
                .iter()
                .any(|ext| lower.ends_with(ext))
        };
        if enclosure.is_none() && !page_url.is_empty() && looks_media(&page_url) {
            enclosure = Some(page_url.clone());
        }
        let url = if !page_url.is_empty() { page_url.clone() } else { enclosure.clone().unwrap_or_default() };
        if url.is_empty() {
            continue;
        }
        // Stable id: prefer guid, then the URL.
        let mut id = entry.id.trim().to_string();
        if id.is_empty() {
            id = url.clone();
        }

        let published_at = entry
            .published
            .or(entry.updated)
            .map(|d| d.with_timezone(&Utc).timestamp())
            .filter(|t| *t > 0)
            .or_else(|| {
                // YouTube feeds carry a yt:videoId and no reliable date in some parsers; fall back to now.
                let _ = now_secs();
                None
            });

        if episodes.iter().any(|e| e.id == id) {
            continue;
        }
        episodes.push(ParsedEpisode { id, title: entry_title, url, enclosure, enclosure_type, published_at });
    }

    // Newest first when dates exist; undated items keep feed order at the end.
    episodes.sort_by(|a, b| b.published_at.unwrap_or(0).cmp(&a.published_at.unwrap_or(0)));
    episodes.truncate(200);

    let title = if title.is_empty() {
        parsed.id.trim().trim_end_matches('/').rsplit('/').next().unwrap_or("Feed").to_string()
    } else {
        title
    };
    Ok(ParsedFeed { title, description, site_url, episodes })
}

/// Convert parsed episodes to stored episodes, preserving `downloaded` flags already known.
pub fn merge_episodes(existing: &[FeedEpisode], parsed: &[ParsedEpisode]) -> Vec<FeedEpisode> {
    parsed
        .iter()
        .map(|p| {
            if let Some(old) = existing.iter().find(|e| e.id == p.id) {
                let mut kept = old.clone();
                // Older state may not have stored the enclosure; fill it in when the feed has one.
                if kept.enclosure.is_none() && p.enclosure.is_some() {
                    kept.enclosure = p.enclosure.clone();
                    kept.enclosure_type = p.enclosure_type.clone();
                }
                kept
            } else {
                FeedEpisode {
                    id: p.id.clone(),
                    title: p.title.clone(),
                    url: p.url.clone(),
                    enclosure: p.enclosure.clone(),
                    enclosure_type: p.enclosure_type.clone(),
                    published_at: p.published_at,
                    downloaded: false,
                    download_id: None,
                }
            }
        })
        .collect()
}

/// Episodes in `parsed` whose ids are not in `seen`, and that pass the feed's keyword filter.
pub fn new_episodes(seen: &[String], parsed: &[ParsedEpisode], include_words: &str) -> Vec<ParsedEpisode> {
    let words: Vec<String> = include_words
        .split(|c| c == ',' || c == ';' || c == '\n')
        .map(|w| w.trim().to_ascii_lowercase())
        .filter(|w| !w.is_empty())
        .collect();
    parsed
        .iter()
        .filter(|p| !seen.contains(&p.id))
        .filter(|p| {
            if words.is_empty() {
                return true;
            }
            let lower = p.title.to_ascii_lowercase();
            words.iter().any(|w| lower.contains(w.as_str()))
        })
        .cloned()
        .collect()
}

/// What the downloader should do with an episode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EpisodeTarget {
    /// A media file the HTTP downloader can fetch directly.
    Media { url: String, audio: bool },
    /// A page URL that needs yt-dlp or link resolution.
    Page { url: String },
}

pub fn episode_target(ep: &ParsedEpisode) -> EpisodeTarget {
    let lower_type = ep.enclosure_type.as_deref().unwrap_or("").to_ascii_lowercase();
    if let Some(enc) = &ep.enclosure {
        let is_feed_page = lower_type.contains("html") || lower_type.contains("xml");
        if !is_feed_page {
            let audio = lower_type.starts_with("audio") || looks_audio(&ep.title) || looks_audio(enc);
            return EpisodeTarget::Media { url: enc.clone(), audio };
        }
    }
    let audio = lower_type.starts_with("audio") || looks_audio(&ep.title) || looks_audio(&ep.url);
    if looks_direct_media(&ep.url) || lower_type.starts_with("audio") || lower_type.starts_with("video") {
        EpisodeTarget::Media { url: ep.url.clone(), audio }
    } else {
        EpisodeTarget::Page { url: ep.url.clone() }
    }
}

fn looks_audio(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.contains("podcast") || l.contains("audio") || l.contains(".mp3") || l.contains(".m4a")
}

fn looks_direct_media(url: &str) -> bool {
    let lower = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
    [".mp3", ".m4a", ".aac", ".ogg", ".opus", ".flac", ".wav", ".mp4", ".m4v", ".mkv", ".webm", ".mov", ".m3u8", ".mpd"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

fn strip_html(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    html_escape::decode_html_entities(out.trim()).to_string()
}

pub fn rfc2822_or_now(value: Option<&str>) -> Option<i64> {
    let raw = value?.trim();
    DateTime::parse_from_rfc2822(raw).ok().map(|d| d.timestamp()).or_else(|| {
        DateTime::parse_from_rfc3339(raw).ok().map(|d| d.timestamp())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const RSS: &str = r#"<?xml version="1.0"?>
    <rss version="2.0"><channel>
      <title>Test Podcast</title><link>https://example.com/</link><description>Hello &amp; welcome</description>
      <item><title>Episode One</title><guid>ep-1</guid><link>https://example.com/ep1</link>
        <enclosure url="https://cdn.example.com/ep1.mp3" type="audio/mpeg" length="1234"/></item>
      <item><title>Episode Two</title><guid>ep-2</guid><link>https://example.com/ep2</link></item>
    </channel></rss>"#;

    #[test]
    fn parses_rss_and_enclosures() {
        let feed = parse_feed(RSS.as_bytes()).unwrap();
        assert_eq!(feed.title, "Test Podcast");
        assert_eq!(feed.episodes.len(), 2);
        let ep = feed.episodes.iter().find(|e| e.id == "ep-1").unwrap();
        assert_eq!(ep.enclosure.as_deref(), Some("https://cdn.example.com/ep1.mp3"));
        assert!(matches!(episode_target(ep), EpisodeTarget::Media { audio: true, .. }));
        let ep2 = feed.episodes.iter().find(|e| e.id == "ep-2").unwrap();
        assert!(matches!(episode_target(ep2), EpisodeTarget::Page { .. }));
    }

    #[test]
    fn new_episode_detection_respects_seen_and_words() {
        let parsed = vec![
            ParsedEpisode { id: "a".into(), title: "Rust Weekly 12".into(), url: "https://x/a".into(), enclosure: None, enclosure_type: None, published_at: None },
            ParsedEpisode { id: "b".into(), title: "Other Show".into(), url: "https://x/b".into(), enclosure: None, enclosure_type: None, published_at: None },
        ];
        let fresh = new_episodes(&["a".to_string()], &parsed, "");
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0].id, "b");
        assert!(new_episodes(&[], &parsed, "rust, python").iter().all(|e| e.id == "a"));
    }

    #[test]
    fn merge_keeps_enclosure_and_download_progress() {
        // State written by an older build had no enclosure fields.
        let old = FeedEpisode {
            id: "ep-1".into(),
            title: "Old title".into(),
            url: "https://example.com/ep1".into(),
            downloaded: true,
            download_id: Some("dl-1".into()),
            ..Default::default()
        };
        let parsed = vec![
            ParsedEpisode {
                id: "ep-1".into(),
                title: "Renamed in feed".into(),
                url: "https://example.com/ep1".into(),
                enclosure: Some("https://cdn.example.com/ep1.mp3".into()),
                enclosure_type: Some("audio/mpeg".into()),
                published_at: None,
            },
            ParsedEpisode {
                id: "ep-2".into(),
                title: "Fresh".into(),
                url: "https://example.com/ep2".into(),
                enclosure: Some("https://cdn.example.com/ep2.mp3".into()),
                enclosure_type: Some("audio/mpeg".into()),
                published_at: None,
            },
        ];
        let merged = merge_episodes(&[old], &parsed);
        assert_eq!(merged.len(), 2);
        // Progress is kept, and the enclosure is filled in from the feed.
        assert!(merged[0].downloaded);
        assert_eq!(merged[0].download_id.as_deref(), Some("dl-1"));
        assert_eq!(merged[0].enclosure.as_deref(), Some("https://cdn.example.com/ep1.mp3"));
        assert!(matches!(episode_target(&parsed[0]), EpisodeTarget::Media { audio: true, .. }));
        // New episodes carry their own enclosure so manual and automatic downloads skip page resolution.
        assert_eq!(merged[1].enclosure.as_deref(), Some("https://cdn.example.com/ep2.mp3"));
        assert_eq!(merged[1].enclosure_type.as_deref(), Some("audio/mpeg"));
        assert!(!merged[1].downloaded);

        // An enclosure survives a JSON round trip in state.json.
        let json = serde_json::to_string(&merged[1]).unwrap();
        let back: FeedEpisode = serde_json::from_str(&json).unwrap();
        assert_eq!(back.enclosure.as_deref(), Some("https://cdn.example.com/ep2.mp3"));
        // Old JSON without the fields still loads.
        let legacy = r#"{"id":"x","title":"X","url":"https://example.com/x","downloaded":false}"#;
        let old_ep: FeedEpisode = serde_json::from_str(legacy).unwrap();
        assert!(old_ep.enclosure.is_none());
    }

    #[test]
    fn atom_feeds_parse() {
        let atom = br#"<?xml version="1.0" encoding="utf-8"?><feed xmlns="http://www.w3.org/2005/Atom">
          <title>Atom Test</title><link href="https://example.org/"/><updated>2026-01-01T00:00:00Z</updated><id>urn:test</id>
          <entry><title>Hi</title><link href="https://example.org/hi"/><id>urn:hi</id><updated>2026-01-02T00:00:00Z</updated></entry>
        </feed>"#;
        let f = parse_feed(atom).unwrap();
        assert_eq!(f.title, "Atom Test");
        assert_eq!(f.episodes.len(), 1);
        assert_eq!(f.episodes[0].url, "https://example.org/hi");
    }
}
