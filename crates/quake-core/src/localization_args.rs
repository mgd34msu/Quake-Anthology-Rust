// SPDX-License-Identifier: GPL-2.0-or-later
//! Localization argument parsing.
//! Pure core of `Loc_Parse` in `src/text/localization.ts`:
//! sequential/positional `{k}` groups with `{{` escapes and the
//! 8-argument cap.

pub const MAX_LOC_ARGS: usize = 8;

/// One parsed `{k}` group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocArg {
    pub arg_index: u32,
    pub start: usize,
    pub end: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum LocParse {
    Ok(Vec<LocArg>),
    Err(String),
}

/// `Loc_Parse`: positional (`{0}`) or sequential (`{}`) groups,
/// never mixed.
pub fn loc_parse(format: &str) -> LocParse {
    let bytes = format.as_bytes();
    let len = bytes.len();
    let mut args: Vec<LocArg> = Vec::new();
    // -2 = undecided, -1 = positional seen, >=0 = sequential count
    let mut state: i64 = -2;
    let mut rover = 0usize;
    loop {
        if rover >= len || bytes[rover] == 0 {
            break;
        }
        if bytes[rover] == b'{' {
            let arg_start = rover;
            rover += 1;
            if rover < len && bytes[rover] == b'{' {
                rover += 1;
                continue;
            }
            if args.len() == MAX_LOC_ARGS {
                return LocParse::Err("too many arguments".to_string());
            }
            let mut arg = LocArg {
                arg_index: 0,
                start: arg_start,
                end: 0,
            };
            let rest = &format[rover..];
            let digits_len = rest.bytes().take_while(|b| b.is_ascii_digit()).count();
            if digits_len == 0 {
                if state == -1 {
                    return LocParse::Err(
                        "encountered sequential argument, but has positional args".to_string(),
                    );
                }
                if state == -2 {
                    state = 0;
                }
                arg.arg_index = (state as u32) & 0xff;
                state += 1;
            } else {
                if state > 0 {
                    return LocParse::Err(
                        "encountered positional argument, but has sequential args".to_string(),
                    );
                }
                arg.arg_index = rest[..digits_len].parse::<u32>().unwrap_or(0) & 0xff;
                state = -1;
            }
            args.push(arg);
            let mut rover = rover + digits_len - 1;
            let index = args.len() - 1;
            loop {
                if rover >= len || bytes[rover] == 0 {
                    return LocParse::Err("EOF before end of argument found".to_string());
                }
                rover += 1;
                if rover >= len || bytes[rover] != b'}' {
                    continue;
                }
                let arg_end = rover;
                rover += 1;
                if rover < len && bytes[rover] == b'}' {
                    continue;
                }
                args[index].end = arg_end + 1;
                break;
            }
            continue;
        }
        rover += 1;
    }
    args.sort_by_key(|a| a.start);
    LocParse::Ok(args)
}
