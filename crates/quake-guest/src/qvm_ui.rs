// SPDX-License-Identifier: GPL-2.0-or-later
//! QVM UI menu numbers.
//! Port of `src/compat/qvm/ui.ts` (`menuNumber`): Q3 menu
//! commands to `QvmUiMenu` numbers.

/// UI menu names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QvmUiMenu {
    None,
    Main,
    Ingame,
    NeedCd,
    BadCdKey,
    Team,
    Postgame,
}

/// Menu command to `QvmUiMenu` number.
pub fn menu_number(menu: &str) -> Option<i32> {
    Some(match menu {
        "none" => 0,
        "main" => 1,
        "ingame" => 2,
        "need-cd" => 3,
        "bad-cd-key" => 4,
        "team" => 5,
        "postgame" => 6,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers() {
        assert_eq!(menu_number("main"), Some(1));
        assert_eq!(menu_number("postgame"), Some(6));
        assert_eq!(menu_number("bogus"), None);
    }
}
