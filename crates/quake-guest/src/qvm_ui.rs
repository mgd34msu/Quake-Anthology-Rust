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


// -----------------------------------------------------------------
// LIVE LAYER: QvmUi (compat/qvm/ui.ts QvmUi class) over host trait.
// Host seam is QvmModule call/command — genuinely host-shaped.
// Init/shutdown/key/mouse/refresh/consoleCommand/drawConnectScreen
// plus fullscreen/menu/cdkey are live with retired + role guards.
// -----------------------------------------------------------------

use quake_contracts::identity::SeatId as _SeatIdUi;

/// UI export numbers (abi.ts QvmUiExport).
pub const UI_INIT: i32 = 1;
pub const UI_SHUTDOWN: i32 = 2;
pub const UI_KEY_EVENT: i32 = 3;
pub const UI_MOUSE_EVENT: i32 = 4;
pub const UI_REFRESH: i32 = 5;
pub const UI_IS_FULLSCREEN: i32 = 6;
pub const UI_SET_ACTIVE_MENU: i32 = 7;
pub const UI_CONSOLE_COMMAND: i32 = 8;
pub const UI_DRAW_CONNECT_SCREEN: i32 = 9;
pub const UI_HAS_UNIQUE_CDKEY: i32 = 10;

/// Host seam for the UI module.
pub trait UiHostTrait {
    fn call(&mut self, words: &[i32], instruction_index: usize) -> Result<i32, String>;
    fn command(&mut self, words: &[i32], arguments: Vec<String>) -> Result<i32, String>;
    fn abi_is_modern(&self) -> bool;
    fn is_retired(&self) -> bool;
    fn role_is_ui(&self) -> bool;
    fn assert_current(&mut self) -> Result<(), String>;
}

/// Live UI wrapper.
pub struct QvmUiLive<H: UiHostTrait> {
    host: H,
    seat: quake_contracts::identity::SeatId,
    retired: bool,
}

impl<H: UiHostTrait> QvmUiLive<H> {
    pub fn new(seat: quake_contracts::identity::SeatId, host: H) -> Result<Self, String> {
        if !host.role_is_ui() { return Err("QvmUi requires a ui artifact".to_string()); }
        let mut s = Self { host, seat, retired: false };
        s.host.assert_current()?;
        Ok(s)
    }
    fn current(&mut self) -> Result<(), String> {
        self.host.assert_current()?;
        if self.retired { return Err("UI module has been retired".to_string()); }
        Ok(())
    }
    fn call(&mut self, words: &[i32]) -> Result<i32, String> {
        self.current()?;
        let result = self.host.call(words, 0)?;
        self.current()?;
        Ok(result)
    }
    pub fn init(&mut self, connecting: bool) -> Result<(), String> { self.call(&[UI_INIT, connecting as i32])?; Ok(()) }
    pub fn shutdown(&mut self) -> Result<(), String> { self.call(&[UI_SHUTDOWN])?; Ok(()) }
    pub fn retire(&mut self) { self.retired = true; }
    pub fn is_retired(&self)->bool{self.retired}
    pub fn key_event(&mut self, key: i32, down: bool) -> Result<(), String> { self.call(&[UI_KEY_EVENT, key, down as i32])?; Ok(()) }
    pub fn mouse_event(&mut self, dx: i32, dy: i32) -> Result<(), String> { self.call(&[UI_MOUSE_EVENT, dx, dy])?; Ok(()) }
    pub fn refresh(&mut self, time: i32) -> Result<(), String> { self.call(&[UI_REFRESH, time])?; Ok(()) }
    pub fn is_fullscreen(&mut self) -> Result<bool, String> { Ok(self.call(&[UI_IS_FULLSCREEN])? != 0) }
    pub fn set_active_menu(&mut self, menu: i32) -> Result<(), String> {
        if !self.host.abi_is_modern() && menu > 4 { return Err(format!("Legacy UI does not implement menu {}", menu)); }
        self.call(&[UI_SET_ACTIVE_MENU, menu])?; Ok(())
    }
    pub fn set_active_menu_name(&mut self, menu: &str) -> Result<(), String> {
        let n = menu_number(menu).ok_or_else(|| format!("unknown menu {menu}"))?;
        self.set_active_menu(n)
    }
    pub fn console_command(&mut self, time: i32, arguments: Vec<String>) -> Result<bool, String> {
        self.current()?;
        let result = self.host.command(&[UI_CONSOLE_COMMAND, time], arguments)?;
        self.current()?;
        Ok(result != 0)
    }
    pub fn draw_connect_screen(&mut self, overlay: bool) -> Result<(), String> { self.call(&[UI_DRAW_CONNECT_SCREEN, overlay as i32])?; Ok(()) }
    pub fn has_unique_cd_key(&mut self) -> Result<bool, String> {
        if !self.host.abi_is_modern() { return Err("Legacy UI does not export UI_HASUNIQUECDKEY".to_string()); }
        Ok(self.call(&[UI_HAS_UNIQUE_CDKEY])? != 0)
    }
    pub fn seat(&self)->&quake_contracts::identity::SeatId{&self.seat}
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

// LIVE LAYER TESTS

#[cfg(test)]
mod live_layer_tests_ui {
    use super::*;
    use quake_contracts::identity::create_identity_owner;
    struct MockHost { calls: Vec<Vec<i32>>, modern: bool, retired: bool, commands: Vec<String> }
    impl UiHostTrait for MockHost {
        fn call(&mut self, words: &[i32], _idx: usize) -> Result<i32, String> { self.calls.push(words.to_vec()); if words.contains(&UI_IS_FULLSCREEN) { Ok(1) } else { Ok(0) } }
        fn command(&mut self, words: &[i32], args: Vec<String>) -> Result<i32, String> { self.calls.push(words.to_vec()); self.commands=args; Ok(1) }
        fn abi_is_modern(&self)->bool{self.modern}
        fn is_retired(&self)->bool{self.retired}
        fn role_is_ui(&self)->bool{true}
        fn assert_current(&mut self)->Result<(),String>{Ok(())}
    }
    fn seat() -> quake_contracts::identity::SeatId { create_identity_owner("ui-live").seat(0) }
    #[test]
    fn init_key_refresh_flow() {
        let host = MockHost{ calls: vec![], modern: true, retired: false, commands: vec![] };
        let mut ui = QvmUiLive::new(seat(), host).unwrap();
        ui.init(true).unwrap();
        ui.key_event(65, true).unwrap();
        ui.mouse_event(1,2).unwrap();
        ui.refresh(123).unwrap();
        assert!(ui.is_fullscreen().unwrap());
        assert!(ui.console_command(5, vec!["a".to_string()]).unwrap());
        ui.draw_connect_screen(true).unwrap();
        ui.shutdown().unwrap();
    }
    #[test]
    fn legacy_menu_guards() {
        let host = MockHost{ calls: vec![], modern: false, retired: false, commands: vec![] };
        let mut ui = QvmUiLive::new(seat(), host).unwrap();
        assert!(ui.set_active_menu(6).is_err());
        assert!(ui.has_unique_cd_key().is_err());
        ui.set_active_menu_name("main").unwrap();
    }
    #[test]
    fn retired_blocks() {
        let host = MockHost{ calls: vec![], modern: true, retired: false, commands: vec![] };
        let mut ui = QvmUiLive::new(seat(), host).unwrap();
        ui.retire();
        assert!(ui.init(true).is_err());
    }
}

