// SPDX-License-Identifier: GPL-2.0-or-later
//! Caption command layout.
//! Pure core of `captionCommands` from `src/ui/common/captions.ts`:
//! word-wrapped caption lines inside a caller-owned safe region,
//! rendered with the same text command renderer as menus and HUD.

/// Rect.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Active caption.
#[derive(Clone, Debug, PartialEq)]
pub struct ActiveCaption {
    pub speaker: Option<String>,
    pub text: String,
}

/// Draw command.
#[derive(Clone, Debug, PartialEq)]
pub enum DrawCommand {
    Fill { rect: Rect },
    Text { text: String, origin: (f64, f64) },
}

/// `captionCommands`: layout only; the `measure` closure stands in for
/// the text renderer.
pub fn caption_commands(
    captions: &[ActiveCaption],
    area: &Rect,
    scale: f64,
    measure: &impl Fn(&str, f64) -> f64,
    cap_ink: (f64, f64),
) -> Vec<DrawCommand> {
    if captions.is_empty() || area.width < 16.0 || area.height < 12.0 {
        return vec![];
    }
    let padding = 4.0;
    let width = area.width - padding * 2.0;
    let line_height = (cap_ink.1 * scale).ceil() + 4.0;
    if line_height + padding * 2.0 > area.height {
        return vec![];
    }
    let mut lines: Vec<String> = Vec::new();
    for caption in captions {
        let text = match &caption.speaker {
            Some(speaker) => format!("{speaker}: {}", caption.text),
            None => caption.text.clone(),
        };
        for paragraph in text.split('\n') {
            let mut line = String::new();
            for (end, word) in split_words_inclusive(paragraph) {
                let candidate = format!("{line}{word}");
                if measure(&candidate, scale) <= width {
                    line = candidate;
                    continue;
                }
                if !line.trim().is_empty() {
                    lines.push(line.trim_end().to_string());
                    line = String::new();
                }
                for character in word.trim_start().chars() {
                    if !line.is_empty() && measure(&format!("{line}{character}"), scale) > width {
                        lines.push(line.clone());
                        line = String::new();
                    }
                    line.push(character);
                }
                let _ = end;
            }
            lines.push(line.trim_end().to_string());
        }
    }
    let visible_count = ((area.height - padding * 2.0) / line_height)
        .floor()
        .max(1.0) as usize;
    let visible_start = lines.len().saturating_sub(visible_count);
    let visible = &lines[visible_start..];
    let height = visible.len() as f64 * line_height + padding * 2.0;
    let y = area.y + area.height - height;
    let mut commands = vec![DrawCommand::Fill {
        rect: Rect {
            x: area.x,
            y,
            width: area.width,
            height,
        },
    }];
    for (index, line) in visible.iter().enumerate() {
        commands.push(DrawCommand::Text {
            text: line.clone(),
            origin: (
                area.x + area.width / 2.0,
                y + padding + index as f64 * line_height - cap_ink.0 * scale,
            ),
        });
    }
    commands
}

/// Split keeping whitespace runs attached to the preceding word.
fn split_words_inclusive(paragraph: &str) -> Vec<(usize, String)> {
    let mut words = Vec::new();
    let mut start = 0usize;
    let bytes = paragraph.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index].is_ascii_whitespace() {
            // extend past the whitespace run
            let mut end = index;
            while end < bytes.len() && bytes[end].is_ascii_whitespace() {
                end += 1;
            }
            words.push((start, paragraph[start..end].to_string()));
            start = end;
            index = end;
        } else {
            index += 1;
        }
    }
    if start < paragraph.len() {
        words.push((start, paragraph[start..].to_string()));
    }
    words
}
