// SPDX-License-Identifier: GPL-2.0-or-later
//! Content identities and recipe selections.
//! Port of `src/contracts/content.ts` (subset needed by the core).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameFamily {
    Q1,
    Q2,
    Q3,
}

impl GameFamily {
    pub fn as_str(&self) -> &'static str {
        match self {
            GameFamily::Q1 => "q1",
            GameFamily::Q2 => "q2",
            GameFamily::Q3 => "q3",
        }
    }
}

fn valid_identity_part(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'+' | b'-'))
        && value
            .bytes()
            .next()
            .is_some_and(|b| b.is_ascii_alphanumeric())
}

fn identity_part(value: &str) -> &str {
    assert!(
        valid_identity_part(value),
        "Invalid content identity component: {}",
        value
    );
    value
}

pub fn create_content_id(
    family: GameFamily,
    edition: &str,
    package: &str,
    revision: &str,
) -> String {
    format!(
        "{}:{}:{}:{}",
        family.as_str(),
        identity_part(edition),
        identity_part(package),
        identity_part(revision)
    )
}

pub fn is_content_id(value: &str) -> bool {
    let parts: Vec<&str> = value.split(':').collect();
    parts.len() == 4
        && matches!(parts[0], "q1" | "q2" | "q3")
        && parts[1..].iter().all(|p| valid_identity_part(p))
}

pub fn create_recipe_id(namespace: &str, revision: &str) -> String {
    format!(
        "recipe:{}:{}",
        identity_part(namespace),
        identity_part(revision)
    )
}

pub fn create_mount_id(namespace: &str, name: &str) -> String {
    format!("mount:{}:{}", identity_part(namespace), identity_part(name))
}

pub fn create_mount_plan_id(namespace: &str, revision: &str) -> String {
    format!(
        "mount-plan:{}:{}",
        identity_part(namespace),
        identity_part(revision)
    )
}

/// `createMountIdentity` in `contracts/content.ts`.
pub fn create_mount_identity(id: &str, content: &str, generation: i64) -> MountIdentity {
    assert!(generation >= 0, "Mount generation must be a nonnegative safe integer");
    MountIdentity {
        id: id.to_string(),
        content: content.to_string(),
        generation,
    }
}

pub fn create_content_digest(hex: &str) -> String {
    assert!(
        hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()),
        "Expected a SHA-256 digest with 64 hexadecimal digits"
    );
    format!("sha256:{}", hex.to_lowercase())
}

pub fn is_content_digest(value: &str) -> bool {
    value.len() == 71
        && value.starts_with("sha256:")
        && value[7..]
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn resource_path(value: &str) -> &str {
    assert!(
        !value.is_empty()
            && !value.contains('\0')
            && !value.starts_with('/')
            && !value.contains('\\')
            && !value
                .split('/')
                .any(|part| part == "" || part == "." || part == ".."),
        "Expected a relative resource path: {}",
        value
    );
    value
}

/// `encodeURIComponent` for identity segments.
pub fn percent_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'!' | b'~' | b'*' | b'\'' | b'(' | b')' => {
                out.push(byte as char);
            }
            _ => out.push_str(&format!("%{:02X}", byte)),
        }
    }
    out
}

/// A mount identity: content id, mount id, generation.
#[derive(Clone, Debug, PartialEq)]
pub struct MountIdentity {
    pub content: String,
    pub id: String,
    pub generation: i64,
}

/// A resolved resource resolution.
#[derive(Clone, Debug, PartialEq)]
pub enum ResourceResolution {
    DefaultOrder { plan: String, rank: i64 },
    PrefixOrder { plan: String, rank: i64, prefix: String },
    Link { plan: String, source_prefix: String, target_path: String },
}

/// Resource provenance: an archive member or a loose file.
#[derive(Clone, Debug, PartialEq)]
pub enum ResourceProvenance {
    Archive {
        mount: MountIdentity,
        archive_path: String,
        archive_digest: String,
        member_index: i64,
        member_path: String,
    },
    Loose {
        mount: MountIdentity,
        root_path: String,
        member_path: String,
    },
}

fn member_path(provenance: &ResourceProvenance) -> &str {
    match provenance {
        ResourceProvenance::Archive { member_path, .. } => member_path,
        ResourceProvenance::Loose { member_path, .. } => member_path,
    }
}

fn mount_identity(provenance: &ResourceProvenance) -> &MountIdentity {
    match provenance {
        ResourceProvenance::Archive { mount, .. } => mount,
        ResourceProvenance::Loose { mount, .. } => mount,
    }
}

/// The resolution half of a resource identity.
pub fn resolution_key(resolution: &ResourceResolution) -> String {
    match resolution {
        ResourceResolution::DefaultOrder { plan, rank } => format!("{plan}:default:{rank}"),
        ResourceResolution::PrefixOrder { plan, rank, prefix } => {
            format!("{plan}:prefix:{}:{rank}", percent_encode(prefix))
        }
        ResourceResolution::Link { plan, source_prefix, target_path } => format!(
            "{plan}:link:{}:{}",
            percent_encode(source_prefix),
            percent_encode(target_path)
        ),
    }
}

/// Identity includes the chosen archive/root, member, bytes and precedence decision.
pub fn create_resource_id(
    requested_path: &str,
    provenance: &ResourceProvenance,
    digest: &str,
    byte_length: i64,
    resolution: &ResourceResolution,
) -> String {
    resource_path(requested_path);
    resource_path(member_path(provenance));
    assert!(
        byte_length >= 0,
        "Resource byte length must be a nonnegative safe integer"
    );
    match resolution {
        ResourceResolution::DefaultOrder { rank, .. } | ResourceResolution::PrefixOrder { rank, .. } => {
            assert!(*rank >= 0, "Resource precedence rank must be a nonnegative safe integer");
        }
        ResourceResolution::Link { .. } => {}
    }
    if let ResourceProvenance::Archive { member_index, .. } = provenance {
        assert!(
            *member_index >= 0,
            "Archive member index must be a nonnegative safe integer"
        );
    }
    let identity = mount_identity(provenance);
    let source = match provenance {
        ResourceProvenance::Archive { archive_path, archive_digest, member_index, .. } => format!(
            "{}:{}:{}",
            percent_encode(archive_path),
            archive_digest,
            member_index
        ),
        ResourceProvenance::Loose { root_path, .. } => percent_encode(root_path),
    };
    format!(
        "resource:{}:{}:{}:{}:{}:{}:{}",
        identity.content,
        identity.id,
        identity.generation,
        source,
        percent_encode(member_path(provenance)),
        digest,
        resolution_key(resolution)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_validate() {
        assert_eq!(
            create_content_id(GameFamily::Q1, "classic", "id1", "1"),
            "q1:classic:id1:1"
        );
        assert!(is_content_id("q1:classic:id1:1"));
        assert!(!is_content_id("q4:classic:id1:1"));
        assert!(is_content_digest(&create_content_digest(&"ab".repeat(32))));
        resource_path("maps/e1m1.bsp");
    }

    #[test]
    fn resource_ids() {
        assert_eq!(percent_encode("a b:c"), "a%20b%3Ac");
        let mount = MountIdentity {
            content: "q1:classic:id1:1".to_string(),
            id: "mount:q1:id1".to_string(),
            generation: 0,
        };
        let loose = ResourceProvenance::Loose {
            mount,
            root_path: "/games/id1".to_string(),
            member_path: "progs.dat".to_string(),
        };
        let id = create_resource_id(
            "progs.dat",
            &loose,
            &create_content_digest(&"ab".repeat(32)),
            100,
            &ResourceResolution::DefaultOrder {
                plan: "mount-plan:q1:1".to_string(),
                rank: 0,
            },
        );
        assert!(id.starts_with("resource:q1:classic:id1:1:"));
        assert_eq!(resolution_key(&ResourceResolution::Link {
            plan: "p".to_string(),
            source_prefix: "a/b".to_string(),
            target_path: "c/d".to_string(),
        }), "p:link:a%2Fb:c%2Fd");
    }
}
