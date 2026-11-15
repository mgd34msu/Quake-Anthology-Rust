// SPDX-License-Identifier: GPL-2.0-or-later
//! Common text compression.
//! Pure core of `compressCommonText` from `src/core/common-parse.ts`:
//! `COM_Compress` collapses whitespace runs, strips comments, and
//! preserves string literals verbatim.

/// `compressCommonText`.
pub fn compress_common_text(source: &str) -> String {
    let bytes = source.as_bytes();
    let signed = |index: usize| -> i64 {
        if index >= bytes.len() {
            0
        } else {
            bytes[index] as i64
        }
    };
    let mut offset = 0usize;
    let mut output = String::new();
    let mut newline = false;
    let mut whitespace = false;
    loop {
        let byte = signed(offset);
        if byte == 0 {
            break;
        }
        if byte == 47 && signed(offset + 1) == 47 {
            // line comment
            while signed(offset) != 0 && signed(offset) != 10 {
                offset += 1;
            }
        } else if byte == 47 && signed(offset + 1) == 42 {
            // block comment
            while signed(offset) != 0 && (signed(offset) != 42 || signed(offset + 1) != 47) {
                offset += 1;
            }
            if signed(offset) != 0 {
                offset += 2;
            }
        } else if byte == 10 || byte == 13 {
            newline = true;
            offset += 1;
        } else if byte == 32 || byte == 9 {
            whitespace = true;
            offset += 1;
        } else {
            if newline {
                output.push('\n');
                newline = false;
                whitespace = false;
            }
            if whitespace {
                output.push(' ');
                whitespace = false;
            }
            output.push(source[offset..].chars().next().unwrap());
            offset += 1;
            if byte == 34 {
                while signed(offset) != 0 && signed(offset) != 34 {
                    output.push(source[offset..].chars().next().unwrap());
                    offset += 1;
                }
                if signed(offset) == 34 {
                    output.push('"');
                    offset += 1;
                }
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collapses_whitespace_runs() {
        // leading whitespace emits one space before the first real character
        assert_eq!(compress_common_text("  hello   world  "), " hello world");
        assert_eq!(compress_common_text(""), "");
    }

    #[test]
    fn newlines_and_tabs_fold() {
        assert_eq!(compress_common_text("a\n\nb\rc\r\nd"), "a\nb\nc\nd");
    }

    #[test]
    fn comments_are_stripped() {
        assert_eq!(compress_common_text("a // trailing\nb"), "a\nb");
        assert_eq!(compress_common_text("a /* gone */ b"), "a b");
    }

    #[test]
    fn strings_keep_whitespace_verbatim() {
        assert_eq!(compress_common_text("msg \"keep  spaces\" end"), "msg \"keep  spaces\" end");
    }
}
