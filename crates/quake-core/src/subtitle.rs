// SPDX-License-Identifier: GPL-2.0-or-later
//! Subtitle sidecars.
//! Pure core of `src/text/media-captions.ts` (`subtitlePaths`) and
//! `src/text/captions.ts` (`parseSubtitleText`).

/// Subtitle cue with timing and parsed voice.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptionCue {
    pub id: String,
    pub start_milliseconds: i64,
    pub duration_milliseconds: i64,
    pub text: String,
    pub speaker: Option<String>,
}

/// Language suffix table for sidecar names.
pub fn subtitle_paths(source: &str, language: &str) -> Vec<String> {
    let stem = match source.rfind('.') {
        Some(index) if source[..index].contains('/') || index > 0 => source[..index].to_string(),
        _ => source.to_string(),
    };
    let suffix = match language {
        "french" => Some("fr"),
        "german" => Some("de"),
        "italian" => Some("it"),
        "spanish" => Some("es"),
        "russian" => Some("ru"),
        "polish" => Some("pl"),
        "portuguese" => Some("pt"),
        "japanese" => Some("ja"),
        "korean" => Some("ko"),
        "chinese" => Some("zh"),
        _ => None,
    };
    let mut paths = Vec::new();
    if let Some(suffix) = suffix {
        paths.push(format!("{stem}_{suffix}.srt"));
        paths.push(format!("{stem}_{suffix}.vtt"));
    }
    paths.push(format!("{stem}.srt"));
    paths.push(format!("{stem}.vtt"));
    paths
}

/// Parses one subtitle timestamp (`H:MM:SS,mmm` or `MM:SS.mmm`).
pub fn timestamp_ms(value: &str) -> Result<i64, String> {
    let value = value.trim();
    let (time, fraction) = value
        .split_once([',', '.'])
        .ok_or_else(|| format!("Invalid subtitle timestamp {value}"))?;
    let fraction: i64 = fraction.parse().map_err(|_| format!("Invalid subtitle timestamp {value}"))?;
    if fraction < 0 || fraction > 999 {
        return Err(format!("Invalid subtitle timestamp {value}"));
    }
    let mut parts = time.split(':');
    let (hours, minutes, seconds) = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(h), Some(m), Some(s), None) => (parse_digits(h, 2, value)?, parse_digits(m, 2, value)?, parse_digits(s, 2, value)?),
        (Some(m), Some(s), None, None) => (0, parse_digits(m, 2, value)?, parse_digits(s, 2, value)?),
        _ => return Err(format!("Invalid subtitle timestamp {value}")),
    };
    if minutes >= 60 || seconds >= 60 {
        return Err(format!("Invalid subtitle timestamp {value}"));
    }
    Ok(((hours * 60 + minutes) * 60 + seconds) * 1000 + fraction)
}

fn parse_digits(text: &str, expected: usize, original: &str) -> Result<i64, String> {
    if text.len() != expected || !text.chars().all(|c| c.is_ascii_digit()) {
        return Err(format!("Invalid subtitle timestamp {original}"));
    }
    text.parse().map_err(|_| format!("Invalid subtitle timestamp {original}"))
}

/// Parses SRT/WebVTT text into cues, skipping invalid blocks.
pub fn parse_subtitle_text(text: &str, namespace: &str) -> Vec<CaptionCue> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut cues = Vec::new();
    for block in text.split("\n\n") {
        if block.trim().is_empty() {
            continue;
        }
        if let Ok(Some(cue)) = parse_block(block, namespace, cues.len()) {
            cues.push(cue);
        }
    }
    cues
}

fn parse_block(block: &str, namespace: &str, index: usize) -> Result<Option<CaptionCue>, String> {
    let lines: Vec<&str> = block.split('\n').collect();
    let Some(timing_index) = lines.iter().position(|line| line.contains("-->")) else {
        return Ok(None);
    };
    let timing = lines[timing_index].trim();
    let mut parts = timing.split("-->");
    let start_text = parts.next().ok_or_else(|| "Invalid subtitle cue timing".to_string())?.trim();
    let end_text = parts.next().ok_or_else(|| "Invalid subtitle cue timing".to_string())?.trim();
    if start_text.is_empty() || end_text.is_empty() || start_text.contains(char::is_whitespace) || end_text.contains(char::is_whitespace) {
        return Err("Invalid subtitle cue timing".to_string());
    }
    let start_milliseconds = timestamp_ms(start_text)?;
    let end = timestamp_ms(end_text)?;
    let raw = lines[timing_index + 1..].join("\n");
    let raw = raw.trim_end().to_string();
    let (text, speaker) = parse_voice(&raw);
    let cue = CaptionCue {
        id: format!("{namespace}:{index}"),
        start_milliseconds,
        duration_milliseconds: end - start_milliseconds,
        text,
        speaker,
    };
    if cue.start_milliseconds < 0 || cue.duration_milliseconds < 0 {
        return Err("Invalid caption cue interval".to_string());
    }
    Ok(Some(cue))
}

fn parse_voice(text: &str) -> (String, Option<String>) {
    if text.starts_with("<v ") || text.starts_with("<v\t") {
        if let Some(open_end) = text.find('>') {
            let speaker = text[3..open_end].trim().to_string();
            let body = &text[open_end + 1..];
            let body = body.strip_suffix("</v>").unwrap_or(body);
            return (body.to_string(), Some(speaker));
        }
    }
    (text.to_string(), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths() {
        assert_eq!(
            subtitle_paths("media/cine.bik", "german"),
            vec!["media/cine_de.srt", "media/cine_de.vtt", "media/cine.srt", "media/cine.vtt"]
        );
        assert_eq!(subtitle_paths("a.bik", "english"), vec!["a.srt", "a.vtt"]);
    }

    #[test]
    fn timestamps_and_cues() {
        assert_eq!(timestamp_ms("00:01:02,500").unwrap(), 62500);
        assert_eq!(timestamp_ms("01:02.250").unwrap(), 62250);
        assert!(timestamp_ms("00:99:00,000").is_err());
        let cues = parse_subtitle_text("1\n00:00:01,000 --> 00:00:03,000\nHello\n\n2\n00:00:04,000 --> 00:00:05,000\n<v Announcer>Hi</v>\n", "ns");
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "Hello");
        assert_eq!(cues[0].duration_milliseconds, 2000);
        assert_eq!(cues[1].speaker.as_deref(), Some("Announcer"));
        assert_eq!(cues[1].text, "Hi");
    }
}
