// SPDX-License-Identifier: GPL-2.0-or-later
//! Bot knowledge checkpoints.
//! Port of `src/app/bootstrap/simulation/bot-knowledge-checkpoint.ts`
//! (`botKnowledgePersistence`): handle mapping checks.

/// `BotKnowledgeCheckpoint` source families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KnowledgeSource {
    Q1,
    Q2,
    Q3,
}

impl KnowledgeSource {
    pub fn name(self) -> &'static str {
        match self {
            KnowledgeSource::Q1 => "q1",
            KnowledgeSource::Q2 => "q2",
            KnowledgeSource::Q3 => "q3",
        }
    }
}

/// Handle mapping entry.
#[derive(Clone, Debug, PartialEq)]
pub struct KnowledgeEntry {
    pub saved_handle: i64,
    pub handle: i64,
    pub actor_slot: u32,
}

/// `restoreCheckpoint` handle checks: unique saved and
/// restored handles, non-negative.
pub fn check_handles(entries: &[KnowledgeEntry]) -> Result<Vec<KnowledgeEntry>, String> {
    let mut seen_saved: Vec<i64> = Vec::new();
    let mut seen_handles: Vec<i64> = Vec::new();
    for entry in entries {
        if seen_saved.contains(&entry.saved_handle)
            || entry.handle < 0
            || seen_handles.contains(&entry.handle)
        {
            return Err("invalid or duplicate weapon handle mapping".to_string());
        }
        seen_saved.push(entry.saved_handle);
        seen_handles.push(entry.handle);
    }
    Ok(entries.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knowledge_handles() {
        assert_eq!(KnowledgeSource::Q1.name(), "q1");
        let entries = vec![KnowledgeEntry {
            saved_handle: 1,
            handle: 5,
            actor_slot: 2,
        }];
        assert_eq!(check_handles(&entries).unwrap().len(), 1);
        let duplicate = vec![
            KnowledgeEntry { saved_handle: 1, handle: 5, actor_slot: 2 },
            KnowledgeEntry { saved_handle: 1, handle: 6, actor_slot: 3 },
        ];
        assert!(check_handles(&duplicate).is_err());
        let negative = vec![KnowledgeEntry {
            saved_handle: 1,
            handle: -1,
            actor_slot: 2,
        }];
        assert!(check_handles(&negative).is_err());
    }
}
