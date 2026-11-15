// SPDX-License-Identifier: GPL-2.0-or-later
//! QC points-only armor grants.
//! Port of `src/content/q1/quakec/armor-points.ts` (`qcEmptyArmor`).

/// Declared QC armor: authored item plus absorption.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QcEmptyArmor {
    pub item: &'static str,
    pub absorption: f32,
}

/// Original id1 armor_touch red tier; other artifacts declare their
/// points-only grant explicitly.
pub const ID1_RED_ARMOR: QcEmptyArmor = QcEmptyArmor {
    item: "q1:item_armorInv",
    absorption: 0.8,
};

/// Q1 armor state produced by a points-only grant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArmorPoints {
    pub item: &'static str,
    pub absorption: f32,
    pub points: f64,
}

fn is_authored_item(item: &str) -> bool {
    matches!(item, "q1:item_armor1" | "q1:item_armor2" | "q1:item_armorInv")
}

/// Resolve the points-only armor source and validate it.
///
/// Returns the authored source, or `None` when no grant applies.
pub fn qc_empty_armor(
    declared: Option<QcEmptyArmor>,
    id1_pinned: bool,
) -> Result<Option<QcEmptyArmor>, String> {
    let source = match declared {
        Some(source) => source,
        None if id1_pinned => ID1_RED_ARMOR,
        None => return Ok(None),
    };
    if !is_authored_item(source.item)
        || !source.absorption.is_finite()
        || source.absorption < 0.0
    {
        return Err(
            "QC points-only armor requires an authored item and finite nonnegative absorption"
                .to_string(),
        );
    }
    Ok(Some(QcEmptyArmor {
        item: source.item,
        absorption: source.absorption as f32,
    }))
}

/// Build the points grant for a resolved source.
pub fn armor_grant(source: QcEmptyArmor) -> impl Fn(f64) -> ArmorPoints {
    move |points| ArmorPoints {
        item: source.item,
        absorption: source.absorption,
        points,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id1_pinned_uses_red_tier() {
        let source = qc_empty_armor(None, true).unwrap().unwrap();
        assert_eq!(source.item, "q1:item_armorInv");
        assert_eq!(source.absorption, 0.8);
        let grant = armor_grant(source);
        let armor = grant(100.0);
        assert_eq!(armor.points, 100.0);
        assert_eq!(armor.absorption, 0.8);
    }

    #[test]
    fn unpinned_without_declared_has_no_grant() {
        assert_eq!(qc_empty_armor(None, false).unwrap(), None);
    }

    #[test]
    fn declared_overrides() {
        let source = qc_empty_armor(
            Some(QcEmptyArmor {
                item: "q1:item_armor1",
                absorption: 0.3,
            }),
            false,
        )
        .unwrap()
        .unwrap();
        assert_eq!(source.item, "q1:item_armor1");
        assert_eq!(source.absorption, 0.3);
    }

    #[test]
    fn rejects_unauthored_items() {
        assert!(qc_empty_armor(
            Some(QcEmptyArmor {
                item: "q1:item_unknown",
                absorption: 0.3,
            }),
            false,
        )
        .is_err());
    }

    #[test]
    fn rejects_bad_absorption() {
        assert!(qc_empty_armor(
            Some(QcEmptyArmor {
                item: "q1:item_armor1",
                absorption: -0.1,
            }),
            false,
        )
        .is_err());
        assert!(qc_empty_armor(
            Some(QcEmptyArmor {
                item: "q1:item_armor1",
                absorption: f32::NAN,
            }),
            false,
        )
        .is_err());
        assert!(qc_empty_armor(
            Some(QcEmptyArmor {
                item: "q1:item_armor1",
                absorption: f32::INFINITY,
            }),
            false,
        )
        .is_err());
    }
}
