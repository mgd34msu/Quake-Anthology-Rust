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
    matches!(
        item,
        "q1:item_armor1" | "q1:item_armor2" | "q1:item_armorInv"
    )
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
    if !is_authored_item(source.item) || !source.absorption.is_finite() || source.absorption < 0.0 {
        return Err(
            "QC points-only armor requires an authored item and finite nonnegative absorption"
                .to_string(),
        );
    }
    Ok(Some(QcEmptyArmor {
        item: source.item,
        absorption: source.absorption,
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
