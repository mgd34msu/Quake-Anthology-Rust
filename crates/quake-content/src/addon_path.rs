// SPDX-License-Identifier: GPL-2.0-or-later
//! Add-on package install-path mapping.
//! Port of `addonInstallPath` in `content/catalog/addons.ts`.

/// `AddonPackage` mappings in `content/catalog/addons.ts`
/// (only the prefix mapping matters here).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonMapping {
    pub from: String,
    /// `None` drops the member.
    pub to: Option<String>,
}

/// `addonInstallPath` in `content/catalog/addons.ts`: longest
/// matching prefix wins; mapped paths inside well-known content
/// directories are rooted at `id1/`.
pub fn addon_install_path(
    mappings: &[AddonMapping],
    member: &str,
) -> Result<Option<String>, String> {
    quake_foundation::contained_file_parts(member)?;
    let mut sorted: Vec<&AddonMapping> = mappings.iter().collect();
    sorted.sort_by(|a, b| b.from.len().cmp(&a.from.len()));
    let mapping = sorted.iter().find(|mapping| {
        mapping.from.is_empty()
            || mapping.from.ends_with('/')
            && member.starts_with(&mapping.from)
            || member == mapping.from
    });
    let Some(mapping) = mapping else {
        return Ok(None);
    };
    let Some(to) = &mapping.to else {
        return Ok(None);
    };
    let path = format!("{}{}", to, &member[mapping.from.len()..]);
    quake_foundation::contained_file_parts(&path)?;
    let first = path.split('/').next().unwrap_or("");
    if ["maps", "progs", "gfx", "sound", "music", "env", "textures"].contains(&first)
        || !path.contains('/')
    {
        Ok(Some(format!("id1/{path}")))
    } else {
        Ok(Some(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_member() {
        let mappings = [AddonMapping {
            from: "mods/x/".to_owned(),
            to: Some("data/".to_owned()),
        }];
        assert_eq!(
            addon_install_path(&mappings, "mods/x/maps/a.bsp").unwrap(),
            Some("data/maps/a.bsp".to_owned())
        );
    }

    #[test]
    fn longest_prefix_wins() {
        let mappings = [
            AddonMapping {
                from: "a/".to_owned(),
                to: Some("one/".to_owned()),
            },
            AddonMapping {
                from: "a/b/".to_owned(),
                to: Some("two/".to_owned()),
            },
        ];
        assert_eq!(
            addon_install_path(&mappings, "a/b/c.txt").unwrap(),
            Some("two/c.txt".to_owned())
        );
    }

    #[test]
    fn unmapped_and_dropped() {
        assert_eq!(addon_install_path(&[], "a.txt").unwrap(), None);
        let mappings = [AddonMapping {
            from: "a.txt".to_owned(),
            to: None,
        }];
        assert_eq!(addon_install_path(&mappings, "a.txt").unwrap(), None);
    }

    #[test]
    fn bare_member_gets_id1() {
        let mappings = [AddonMapping {
            from: String::new(),
            to: Some(String::new()),
        }];
        assert_eq!(
            addon_install_path(&mappings, "a.txt").unwrap(),
            Some("id1/a.txt".to_owned())
        );
    }
}
