// ---------------------------------------------------------------------------
// Catalog archive ordering
// ---------------------------------------------------------------------------
//
// Port of `orderGameArchives` plus the `sourceCompare`/`compareQ2Archives`/
// `q3PathKey` helpers (`content/catalog/index.ts`): highest priority first.

/// `archiveFormat`: by lower-cased extension (with or without dot).
pub fn archive_format(name: &str) -> Option<&'static str> {
    let lower = name.to_ascii_lowercase();
    let extension = lower.strip_prefix('.').unwrap_or(&lower);
    match extension {
        "pak" => Some("pak"),
        "pk3" => Some("pk3"),
        "kpf" => Some("kpf"),
        "zip" | "pkz" => Some("zip"),
        _ => None,
    }
}

/// Catalog archive (path + format).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogArchive {
    pub path: String,
    pub format: String,
}

/// `basename`: after the last `/`.
pub fn archive_basename(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// `sourceCompare`: plain string ordering.
pub fn source_compare(left: &str, right: &str) -> std::cmp::Ordering {
    left.cmp(right)
}

/// `q3PathKey`: `FS_PathCmp` folding (upper-case, `/` separators).
pub fn q3_path_key(name: &str) -> String {
    name.chars()
        .map(|c| match c {
            'a'..='z' => c.to_ascii_uppercase(),
            '\\' | ':' => '/',
            _ => c,
        })
        .collect()
}

/// `compareQ2Archives` (q2repro files.c pakcmp): numeric pak prefixes
/// first, then case-insensitive names.
pub fn compare_q2_archives(left: &CatalogArchive, right: &CatalogArchive) -> std::cmp::Ordering {
    let first = archive_basename(&left.path).to_ascii_lowercase();
    let second = archive_basename(&right.path).to_ascii_lowercase();
    let first_pak = first.starts_with("pak");
    let second_pak = second.starts_with("pak");
    if !first_pak || !second_pak {
        return match (first_pak, second_pak) {
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            _ => source_compare(&first, &second),
        };
    }
    fn pak_number(name: &str) -> (u64, &str) {
        let tail = &name[3..];
        let start = tail
            .chars()
            .take_while(|c| [' ', '\t', '\n', '\r', '\x0c', '\x0b'].contains(c))
            .count();
        let rest = &tail[start..];
        let (negative, digits) = match rest.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, rest.strip_prefix('+').unwrap_or(rest)),
        };
        let digit_len = digits.chars().take_while(|c| c.is_ascii_digit()).count();
        if digit_len == 0 {
            return (0, tail);
        }
        let digits_str = &digits[..digit_len];
        let value: u64 = digits_str.parse().unwrap_or(u64::MAX);
        let signed = if negative {
            value.wrapping_neg()
        } else {
            value
        };
        let suffix = &digits[digit_len..];
        (if digit_len >= 18 { u64::MAX } else { signed }, suffix)
    }
    let (first_number, first_suffix) = pak_number(&first);
    let (second_number, second_suffix) = pak_number(&second);
    first_number
        .cmp(&second_number)
        .then_with(|| source_compare(first_suffix, second_suffix))
}

/// `orderGameArchives`: q3 keeps pk3 files by path key; q2 keeps pak/pkz
/// files by pakcmp; q1 takes pak0.. in order then pk3/kpf extras. All
/// reversed so highest priority comes first.
pub fn order_game_archives(family: &str, archives: &[CatalogArchive]) -> Vec<CatalogArchive> {
    let mut sorted: Vec<CatalogArchive> = archives.to_vec();
    sorted.sort_by(|left, right| {
        source_compare(archive_basename(&left.path), archive_basename(&right.path))
    });
    match family {
        "q3" => {
            let mut pk3: Vec<CatalogArchive> = sorted
                .into_iter()
                .filter(|archive| archive.format == "pk3")
                .collect();
            pk3.sort_by(|left, right| {
                source_compare(
                    &q3_path_key(archive_basename(&left.path)),
                    &q3_path_key(archive_basename(&right.path)),
                )
            });
            pk3.reverse();
            pk3.truncate(1024);
            pk3
        }
        "q2" => {
            let mut filtered: Vec<CatalogArchive> = archives
                .iter()
                .filter(|archive| {
                    archive.format == "pak"
                        || (archive.format == "zip"
                            && archive.path.to_ascii_lowercase().ends_with(".pkz"))
                })
                .cloned()
                .collect();
            filtered.sort_by(compare_q2_archives);
            filtered.reverse();
            filtered
        }
        _ => {
            let mut numbered: Vec<CatalogArchive> = Vec::new();
            let limit = archives.len() + 1;
            for index in 0..limit {
                let want = format!("pak{index}.pak");
                match sorted.iter().find(|candidate| {
                    archive_basename(&candidate.path).to_ascii_lowercase() == want
                }) {
                    Some(archive) => numbered.push(archive.clone()),
                    None => break,
                }
            }
            let extra: Vec<CatalogArchive> = sorted
                .iter()
                .filter(|archive| archive.format == "pk3" || archive.format == "kpf")
                .cloned()
                .collect();
            let mut out = numbered;
            out.extend(extra);
            out.reverse();
            out
        }
    }
}
