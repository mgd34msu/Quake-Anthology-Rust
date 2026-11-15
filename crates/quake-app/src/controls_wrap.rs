// SPDX-License-Identifier: GPL-2.0-or-later
//! Word wrapping.
//! Port of `wrapWords` from `src/ui/common/controls.ts`:
//! greedy word wrap at `width` characters; a word longer than
//! the width is split rather than overflowing.

/// Greedy word wrap.
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut rest = word;
        loop {
            let piece = if rest.len() > width {
                &rest[..width]
            } else {
                rest
            };
            let last = rest.len() <= width;
            if !line.is_empty() && line.len() + 1 + piece.len() > width {
                lines.push(std::mem::take(&mut line));
            }
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(piece);
            if last {
                break;
            }
            lines.push(std::mem::take(&mut line));
            rest = &rest[width..];
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wraps_greedily() {
        assert_eq!(
            wrap_words("hello world", 5),
            vec!["hello".to_string(), "world".to_string()]
        );
        assert_eq!(wrap_words("abcdefghij", 4), vec!["abcd", "efgh", "ij"]);
    }

    #[test]
    fn handles_empty_input() {
        assert!(wrap_words("", 10).is_empty());
        assert_eq!(wrap_words("a b", 3), vec!["a b".to_string()]);
    }
}
