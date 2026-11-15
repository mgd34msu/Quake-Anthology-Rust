// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM client cinematic trap layout.
//! Pure argument layout of
//! `src/compat/qvm/client-cinematic-syscalls.ts`
//! (`qvmClientCinematicSyscall`).

/// QVM role.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicRole {
    Cgame,
    Ui,
}

/// Cinematic action.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CinematicAction {
    Play,
    Stop,
    Run,
    Draw,
    SetExtents,
}

/// Play trap base for a role (ui 75, cgame 74).
pub fn play_base(role: CinematicRole) -> i32 {
    match role {
        CinematicRole::Ui => 75,
        CinematicRole::Cgame => 74,
    }
}

/// Classify a trap word into a cinematic action, if any.
pub fn cinematic_action(role: CinematicRole, trap: i32) -> Option<CinematicAction> {
    let base = play_base(role);
    match trap - base {
        0 => Some(CinematicAction::Play),
        1 => Some(CinematicAction::Stop),
        2 => Some(CinematicAction::Run),
        3 => Some(CinematicAction::Draw),
        4 => Some(CinematicAction::SetExtents),
        _ => None,
    }
}

/// Rect word indices (x, y, width, height); path is word 1, bits word 6.
pub const RECT_WORDS: [usize; 4] = [2, 3, 4, 5];

/// Resolve a rect from trap words.
pub fn cinematic_rect(words: &[i32]) -> (i32, i32, i32, i32) {
    (
        words[RECT_WORDS[0]],
        words[RECT_WORDS[1]],
        words[RECT_WORDS[2]],
        words[RECT_WORDS[3]],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_bases() {
        assert_eq!(play_base(CinematicRole::Ui), 75);
        assert_eq!(play_base(CinematicRole::Cgame), 74);
    }

    #[test]
    fn classifies_range() {
        assert_eq!(
            cinematic_action(CinematicRole::Ui, 75),
            Some(CinematicAction::Play)
        );
        assert_eq!(
            cinematic_action(CinematicRole::Ui, 76),
            Some(CinematicAction::Stop)
        );
        assert_eq!(
            cinematic_action(CinematicRole::Ui, 79),
            Some(CinematicAction::SetExtents)
        );
        assert_eq!(cinematic_action(CinematicRole::Ui, 80), None);
        assert_eq!(cinematic_action(CinematicRole::Ui, 74), None);
        assert_eq!(
            cinematic_action(CinematicRole::Cgame, 77),
            Some(CinematicAction::Draw)
        );
    }

    #[test]
    fn rect_layout() {
        // words: [trap, path, x, y, width, height, bits]
        let words = [75, 100, 10, 20, 320, 240, 3];
        assert_eq!(cinematic_rect(&words), (10, 20, 320, 240));
    }
}
