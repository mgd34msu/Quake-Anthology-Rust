// SPDX-License-Identifier: GPL-2.0-or-later
//! Demo resource lookup planning.
//! Port of `src/app/bootstrap/demo-playback.ts` (`demoFamily`,
//! `openDemoResource` planning rules).
//!
//! Explicit recording suffixes select the packet family independently of
//! the current world. Q3 candidates try each native protocol.

use quake_content::paths::normalize_resource_path;

/// Demo packet family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DemoFamily {
    Q1,
    Qw,
    Q2,
    Q3,
}

/// Explicit recording suffixes select the packet family.
pub fn demo_family(name: &str, fallback: DemoFamily) -> DemoFamily {
    let lower = name.to_lowercase();
    if lower.ends_with(".qwd") {
        return DemoFamily::Qw;
    }
    if lower.ends_with(".dem") {
        return DemoFamily::Q1;
    }
    if lower.ends_with(".dm2") || lower.ends_with(".mvd") {
        return DemoFamily::Q2;
    }
    if is_q3_demo_suffix(&lower) {
        return DemoFamily::Q3;
    }
    fallback
}

fn is_q3_demo_suffix(lower: &str) -> bool {
    lower.rsplit('.').next().is_some_and(|ext| {
        ext.starts_with("dm_") && ext[3..].chars().all(|c| c.is_ascii_digit()) && ext.len() > 3
    })
}

fn has_extension(path: &str) -> bool {
    match (path.rfind('.'), path.rfind('/')) {
        (Some(dot), Some(slash)) => dot > slash,
        (Some(_), None) => true,
        _ => false,
    }
}

/// A demo resource candidate.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoCandidate {
    pub path: String,
    pub protocol: Option<u8>,
}

/// A demo open plan.
#[derive(Clone, Debug, PartialEq)]
pub struct DemoOpenPlan {
    pub candidates: Vec<DemoCandidate>,
    /// Printed when the requested Q3 protocol is unsupported.
    pub unsupported_protocol: Option<u32>,
}

/// Plan the candidate paths for a demo request.
pub fn plan_demo_resource(name: &str, family: DemoFamily) -> Result<DemoOpenPlan, String> {
    let name = normalize_resource_path(name)?;
    if family != DemoFamily::Q3 {
        let extension = match family {
            DemoFamily::Q1 => ".dem",
            DemoFamily::Qw => ".qwd",
            DemoFamily::Q2 => ".dm2",
            DemoFamily::Q3 => unreachable!(),
        };
        let filename = if has_extension(&name) {
            name.clone()
        } else {
            format!("{name}{extension}")
        };
        let path = if family == DemoFamily::Q2 && !filename.starts_with("demos/") {
            format!("demos/{filename}")
        } else {
            filename
        };
        return Ok(DemoOpenPlan {
            candidates: vec![DemoCandidate {
                path,
                protocol: None,
            }],
            unsupported_protocol: None,
        });
    }
    let filename = name.strip_prefix("demos/").unwrap_or(&name).to_string();
    let (requested_protocol, stem) = match filename.rsplit_once(".dm_") {
        Some((stem, suffix))
            if !suffix.is_empty() && suffix.chars().all(|c| c.is_ascii_digit()) =>
        {
            (Some(suffix.parse::<u32>().unwrap_or(0)), stem.to_string())
        }
        _ => (None, filename.clone()),
    };
    let native_protocols: [u8; 3] = [66, 67, 68];
    let supported = requested_protocol.is_some_and(|p| native_protocols.contains(&(p as u8)));
    let (candidates, unsupported_protocol) = if supported {
        let protocol = requested_protocol.unwrap() as u8;
        (
            vec![DemoCandidate {
                path: format!("demos/{filename}"),
                protocol: Some(protocol),
            }],
            None,
        )
    } else {
        (
            native_protocols
                .iter()
                .map(|protocol| DemoCandidate {
                    path: format!("demos/{stem}.dm_{protocol}"),
                    protocol: Some(*protocol),
                })
                .collect(),
            requested_protocol,
        )
    };
    Ok(DemoOpenPlan {
        candidates,
        unsupported_protocol,
    })
}
