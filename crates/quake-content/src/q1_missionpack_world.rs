// SPDX-License-Identifier: GPL-2.0-or-later
//! Q1 missionpack world kernels. Pure core of
//! `src/content/q1/missionpacks/world/rotate-targets.ts`, `finale-text.ts`,
//! and `hipnotic-holes.ts`. Entity wiring stays host-bound.

/// fround every component.
fn f(x: f64) -> f64 {
    (x as f32) as f64
}

/// `normalizeAngles`: `angle - floor(angle / 360) * 360`, frounded.
pub fn normalize_angles(angles: [f64; 3]) -> [f64; 3] {
    angles.map(|angle| f(angle - (angle / 360.0).floor() * 360.0))
}

/// `linkRotateTargets` rotate_type: movewall 1, rotate_object 0, else 2.
pub fn rotate_type(classname: &str) -> i32 {
    if classname == "func_movewall" {
        1
    } else if classname == "rotate_object" {
        0
    } else {
        2
    }
}

/// `rotateTargets` local transform: `forward*x + right*(-y) + up*z`.
pub fn rotate_local(forward: [f64; 3], right: [f64; 3], up: [f64; 3], old: [f64; 3]) -> [f64; 3] {
    [
        forward[0] * old[0] - right[0] * old[1] + up[0] * old[2],
        forward[1] * old[1] - right[1] * old[1] + up[1] * old[2],
        forward[2] * old[2] - right[2] * old[1] + up[2] * old[2],
    ]
}

/// Type-1 (movewall) velocity factor.
pub const ROTATE_WALL_VELOCITY: f64 = 25.0;

/// Classic finale text table (key -> sentence, with `\n` preserved).
pub const FINALE_TEXT: &[(&str, &str)] = &[
    (
        "$qc_finale_r1",
        "Victory! The Overlord's mangled\nremains are the evidence.  His evil\nWrath army?  Cast out to wander\naimlessly throughout time.\n\nAs the Slipgate fog surrounds you,\nthoughts rage into your consciousness:\nHas Quake's oppressive reign ended?\nIs it Salvation, or Damnation, which\nwaits beyond the Vortex?\n\nAnother thought, not quite your own,\nrazors through the haze.  \"Forgiveness\ncan yet be granted; Our Master remains\nto absolve your sins against his Chosen.\nFall down upon your knees-pray for\nQuake's mercy.\"",
    ),
    (
        "$qc_finale_hip1",
        "Deep within the bowels of the\nResearch Facility, you discover the\npassage that the followers of Quake\nhave used to enter our world.\nThe bastards used some type of\ngigantic teleporter to overload\none of our own slipgates!  As long as\nthis portal exists, Earth will never\nbe safe from Quake's cruel minions.",
    ),
    (
        "$qc_finale_hip2",
        "After destroying the power generator,\nyou pass beyond the gate of Mortum's\nKeep.  A wave of nausea suddenly flows\nover you and you find yourself cast\nout into a liquid void.  You float\nlifelessly, yet aware, in a lavender\nsea of energy.",
    ),
    (
        "$qc_finale_hipend",
        "After the last echoes of Armagon's\ndeath yell fade away, you breathe a\nheavy sigh of relief.  With the loss\nof his magic, Armagon's fortress\nbegins to collapse.  The rift he\ncreated to send his grisly troops\nthrough time slowly closes and seals\nitself forever.  In the chaos that\nensues, a wall collapses, revealing\none remaining time portal.  With your\nchances to escape rapidly growing\nslim, you race for the portal,\nmindless of your destination.  In a\nflash of light, you find yourself\nback at Command HQ, safe and sound.",
    ),
    (
        "$qc_finale_hip1m4",
        "If you can find the source of the\nportal's power, you can shut it\ndown--possibly forever!  With only a\nmoment's consideration for your own\nsafety, you re-enter the dark domain,\nknowing Hell would be a better fate\nthan experiencing the reign of Quake.",
    ),
    (
        "$qc_finale_hip2m5",
        "After what seems like an eternity,\nyou feel the presence of a diabolical\nintelligence.  You are held helpless\nfor a moment as your mind is open to\nthat of Armagon--Quake's General and\nmaster of this realm.  Recognizing\nyou as the one who foiled his\nattempt to conquer Earth, a hellish\nhowl fills your mind and blots out\nall consciousness.  When you awake,\nyou find yourself on the shores of\nreality, but in a time and place\nunknown to you.",
    ),
    (
        "$qc_finale_hipend2",
        "Congratulations!  You are victorious!\nThe minions of Quake have once again\nfallen before your mighty hand.\nIs this the last you will see of\nQuake's hellions?\n\nOnly time will tell...",
    ),
    (
        "$qc_finale_coop",
        "You have destroyed Quake's\nTemporal Teleporter. His assault\non Time has been defeated.",
    ),
    (
        "$qc_finale_rogue_end",
        "\nFinally, Quake's Temporal Teleporter\nyields to your assault. A high\npitched scream emits from the\ndevastated device as stressed steel\nblasts outward to rock the cavern.\nThe machine is devoured by molten lava.\n\nThe ground shudders as reality shifts\nback to its predestined path.\n\nYou run to enter the charged time pod,\nscrambling in as the chamber closes.\nYour consciousness fades as you realize\nyou have halted Quake's plans for...\n\nThe Dissolution of Eternity.",
    ),
];

/// `missionFinaleText`: classic returns table text or key; rerelease returns key.
pub fn mission_finale_text(classic: bool, key: &str) -> &str {
    if classic {
        FINALE_TEXT
            .iter()
            .find(|(k, _)| *k == key)
            .map(|(_, v)| *v)
            .unwrap_or(key)
    } else {
        key
    }
}

/// Bullet hole sprite cap (`LIMIT`).
pub const BULLET_HOLE_LIMIT: usize = 10;
/// Bullet hole lifetime (300s).
pub const BULLET_HOLE_LIFETIME: f64 = 300.0;
/// Bullet hole surface offset (forward * 0.2).
pub const BULLET_HOLE_OFFSET: f64 = 0.2;

#[cfg(test)]
mod missionpack_world_tests {
    use super::*;

    #[test]
    fn normalize_cases() {
        assert_eq!(normalize_angles([10.0, 370.0, -10.0]), [10.0, 10.0, 350.0]);
        assert_eq!(normalize_angles([360.0, 720.5, 0.0]), [0.0, 0.5, 0.0]);
        assert_eq!(rotate_type("func_movewall"), 1);
        assert_eq!(rotate_type("rotate_object"), 0);
        assert_eq!(rotate_type("func_wall"), 2);
    }

    #[test]
    fn finale_and_holes() {
        assert!(mission_finale_text(true, "$qc_finale_coop").starts_with("You have destroyed"));
        assert_eq!(mission_finale_text(true, "$missing"), "$missing");
        assert_eq!(
            mission_finale_text(false, "$qc_finale_coop"),
            "$qc_finale_coop"
        );
        assert_eq!(FINALE_TEXT.len(), 9);
        assert_eq!(BULLET_HOLE_LIMIT, 10);
        assert_eq!(BULLET_HOLE_LIFETIME, 300.0);
        assert_eq!(BULLET_HOLE_OFFSET, 0.2);
        assert_eq!(ROTATE_WALL_VELOCITY, 25.0);
        let local = rotate_local(
            [1.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [0.0, 0.0, 1.0],
            [2.0, 3.0, 4.0],
        );
        assert_eq!(local, [2.0, -3.0, 4.0]);
    }
}
