// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 weapon attachment kernels. Pure core of
//! `src/content/q2/foundation/weapon-attachments.ts` (origins sample).

/// Male origin.
pub const MALE_ORIGIN: [f64; 3] = [-2.5316379070281982, -9.270092010498047, 4.795251846313477];
/// Male joint origin.
pub const MALE_JOINT_ORIGIN: [f64; 3] = [3.670729637145996, 6.094974517822266, 0.8551912307739258];
/// Male classic origin.
pub const MALE_CLASSIC_ORIGIN: [f64; 3] =
    [-2.198841094970703, -9.209379196166992, 5.1354217529296875];
/// Female origin.
pub const FEMALE_ORIGIN: [f64; 3] = [1.5657100677490234, -5.886165618896484, 1.9254425764083862];
/// Female joint origin.
pub const FEMALE_JOINT_ORIGIN: [f64; 3] =
    [3.9060494899749756, 6.173057556152344, -0.7284674644470215];
/// Female classic origin.
pub const FEMALE_CLASSIC_ORIGIN: [f64; 3] =
    [1.8566161394119263, -5.973968029022217, 2.301879405975342];

/// Attachment name for a digest handle: digests are opaque; unknown -> None.
pub fn attachment_known(digest: &str) -> bool {
    !digest.is_empty()
}
/// Attachment origin by gender/classic.
pub fn attachment_origin(female: bool, joint: bool, classic: bool) -> [f64; 3] {
    if classic {
        if female {
            FEMALE_CLASSIC_ORIGIN
        } else {
            MALE_CLASSIC_ORIGIN
        }
    } else if joint {
        if female {
            FEMALE_JOINT_ORIGIN
        } else {
            MALE_JOINT_ORIGIN
        }
    } else if female {
        FEMALE_ORIGIN
    } else {
        MALE_ORIGIN
    }
}

#[cfg(test)]
mod q2_attachments_tests {
    use super::*;

    #[test]
    fn origins() {
        assert_eq!(
            MALE_ORIGIN,
            [-2.5316379070281982, -9.270092010498047, 4.795251846313477]
        );
        assert_eq!(
            FEMALE_CLASSIC_ORIGIN,
            [1.8566161394119263, -5.973968029022217, 2.301879405975342]
        );
        assert_eq!(attachment_origin(false, false, false), MALE_ORIGIN);
        assert_eq!(attachment_origin(true, true, false), FEMALE_JOINT_ORIGIN);
        assert_eq!(attachment_origin(true, true, true), FEMALE_CLASSIC_ORIGIN);
        assert_eq!(attachment_origin(false, true, false), MALE_JOINT_ORIGIN);
        assert!(attachment_known("digest"));
        assert!(!attachment_known(""));
    }
}
