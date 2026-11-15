// SPDX-License-Identifier: GPL-2.0-or-later
//! Greedy word wrapping.
//! Pure core of `src/ui/common/controls.ts` (`wrapWords`): greedy
//! word wrap at `width` characters; a word longer than the width is
//! split rather than overflowing. The button widget itself stays
//! host-side with the UI contract.

/// Wraps `text` greedily at `width` characters (by Unicode scalar).
pub fn wrap_words(text: &str, width: usize) -> Vec<String> {
    if width == 0 {
        return Vec::new();
    }
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let mut rest = word;
        loop {
            let piece = if rest.len() > width {
                let mut end = 0;
                let mut count = 0;
                for (index, _) in rest.char_indices() {
                    if count == width {
                        end = index;
                        break;
                    }
                    count += 1;
                    end = index + rest[index..].chars().next().unwrap().len_utf8();
                }
                &rest[..end]
            } else {
                rest
            };
            let last = rest.len() <= width;
            if !line.is_empty() && line.chars().count() + 1 + piece.chars().count() > width {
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
            rest = &rest[piece.len()..];
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

#[cfg(test)]
mod word_wrap_tests {
    use super::*;

    #[test]
    fn greedy() {
        assert_eq!(wrap_words("hello world", 11), ["hello world"]);
        assert_eq!(wrap_words("hello world", 5), ["hello", "world"]);
        assert_eq!(wrap_words("hello world", 6), ["hello", "world"]);
        assert_eq!(wrap_words("", 10).len(), 0);
    }

    #[test]
    fn splitting() {
        assert_eq!(wrap_words("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(wrap_words("ab cdefgh", 4), ["ab", "cdef", "gh"]);
    }
}
