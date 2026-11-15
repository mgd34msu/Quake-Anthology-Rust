// SPDX-License-Identifier: GPL-2.0-or-later
//! Golden tests for the bot script-source handle table, generated
//! by the Bun oracle (`/tmp/oracles/sources_golden.ts`) against
//! the real TS sources.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use super::*;
use crate::behavior::library::memory::{BotMemory, BotMemoryOptions};
use crate::legacy_script::token_memory::ScriptToken;

fn text_of(token: &ScriptToken) -> String {
    match token {
        ScriptToken::Primitive { text, .. } => text.clone(),
        ScriptToken::String { text, .. } => text.clone(),
        ScriptToken::Literal { text, .. } => text.clone(),
        ScriptToken::Number { text, .. } => text.clone(),
        ScriptToken::Name { text, .. } => text.clone(),
        ScriptToken::Punctuation { text, .. } => text.clone(),
    }
}

fn build_sources(printed: Rc<RefCell<Vec<String>>>) -> BotScriptSources {
    let files: HashMap<String, Vec<u8>> = [
        (
            "main.ls",
            b"weight \"x\" return 3;\nweight \"y\" { switch(1) { case 2: return 5; default: return 9; } }\n"
                .to_vec(),
        ),
        ("quote.ls", b"A B C\n".to_vec()),
        ("deep.ls", b"DONE\n".to_vec()),
        ("botfiles/root.ls", b"#include \"inc.ls\"\nZ\n".to_vec()),
        ("botfiles/sys.ls", b"#include <inc.ls>\n".to_vec()),
    ]
    .into_iter()
    .map(|(path, text)| (path.to_string(), text))
    .collect();
    let files = Rc::new(files);
    let assets = {
        let files = Rc::clone(&files);
        move |path: &str| files.get(path).cloned()
    };
    let printed_clone = Rc::clone(&printed);
    let print = move |severity: i32, text: &str| {
        printed_clone
            .borrow_mut()
            .push(format!("{severity}|{text}"));
    };
    let printed_clone = Rc::clone(&printed);
    let common_print = move |text: &str| {
        printed_clone.borrow_mut().push(format!("common|{text}"));
    };
    let memory = BotMemory::new(BotMemoryOptions {
        host: None,
        debug: None,
    });
    let globals = ScriptGlobalDefines::new(BotMemory::new(BotMemoryOptions {
        host: None,
        debug: None,
    }));
    BotScriptSources::new(
        Rc::new(assets),
        globals,
        Rc::new(print),
        Rc::new(common_print),
        memory,
        None,
    )
}

#[test]
fn script_sources_match_oracle() {
    let printed = Rc::new(RefCell::new(Vec::new()));
    let mut sources = build_sources(Rc::clone(&printed));

    let handle = sources.load_source_handle("main.ls");
    assert_eq!(handle, 1);
    let mut tokens = Vec::new();
    for _ in 0..30 {
        match sources.read_token_handle(handle) {
            Some(record) => tokens.push(text_of(&record.token)),
            None => break,
        }
    }
    assert_eq!(
        tokens,
        [
            "weight", "\"x\"", "return", "3", ";", "weight", "\"y\"", "{", "switch", "(", "1", ")",
            "{", "case", "2", ":", "return", "5", ";", "default", ":", "return", "9", ";", "}",
            "}"
        ]
    );
    assert_eq!(
        sources.source_file_and_line(handle),
        Some(("main.ls".to_string(), 2))
    );
    assert!(sources.free_source_handle(handle));
    assert!(!sources.free_source_handle(63));
    assert!(!sources.free_source_handle(64));
    assert_eq!(sources.load_source_handle("quote.ls"), 1);
    assert_eq!(
        sources
            .read_token_handle(1)
            .map(|record| text_of(&record.token)),
        Some("A".to_string())
    );
    assert_eq!(sources.read_token_handle(2), None);
    assert_eq!(sources.read_token_handle(64), None);

    let root = sources.resolve_root("root.ls").expect("root.ls");
    assert_eq!(root.text, "#include \"inc.ls\"\nZ");
    let sys = sources.resolve_root("sys.ls").expect("sys.ls");
    assert_eq!(sys.text, "#include <inc.ls>");
    assert!(sources.resolve_root("deep_sub.ls").is_none());

    // Rebuild: base-folder probes need the exact pre-dispose state.
    let common_after = printed.borrow().len();
    sources.set_base_folder("foo%%bar");
    assert_eq!(printed.borrow().len(), common_after);
    let overflow = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        sources.set_base_folder("100%");
    }));
    assert!(overflow.is_err());
    sources.set_base_folder(&"a".repeat(70));
    let nonbytes = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        sources.set_base_folder("ach\u{400}");
    }));
    assert!(nonbytes.is_err());
    assert_eq!(
        printed.borrow().last().map(String::as_str),
        Some("common|Com_sprintf: overflow of 70 in 64\n")
    );

    sources.load_source_handle("deep.ls");
    sources.check_open_source_handles();
    sources.dispose_resources();
    let disposed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        sources.load_source_handle("deep.ls");
    }));
    assert!(disposed.is_err());
}

#[test]
fn sources_checkpoint_round_trip() {
    let printed = Rc::new(RefCell::new(Vec::new()));
    let mut sources = build_sources(Rc::clone(&printed));
    // Globals + one live reader, mirroring a parsed config.
    assert!(sources.globals.add("FOO 3"));
    let handle = sources.load_source_handle("main.ls");
    assert!(handle >= 1);
    let saved = sources.capture_save_state().expect("capture");
    assert_eq!(saved["baseFolder"], "");
    assert_eq!(saved["terminal"], false);
    let files = saved["sourceFiles"].as_array().expect("handles");
    assert_eq!(files.len(), 64);
    assert!(files[0].is_null());
    assert!(files[handle].is_object());
    assert!(files[handle]["memory"].is_object());
    assert!(files[handle]["state"].is_object());
    assert_ne!(saved["globals"]["state"]["first"].as_u64().unwrap_or(0), 0);

    let mut fresh = build_sources(Rc::clone(&printed));
    fresh.restore_save_state(&saved).expect("restore");
    assert_eq!(fresh.globals.first_id(), sources.globals.first_id());
    assert!(fresh.globals.define_ids().len() == 1);
    // Empty-owner rule: a second restore over a live table is rejected.
    assert!(fresh.restore_save_state(&saved).is_err());
    // Tampered base folder is rejected.
    let mut tampered = saved.clone();
    tampered["baseFolder"] = serde_json::json!("x".repeat(64));
    let mut fresh2 = build_sources(Rc::clone(&printed));
    assert!(fresh2.restore_save_state(&tampered).is_err());
    // Terminal tables hold no readers.
    let mut terminal_saved = saved.clone();
    terminal_saved["terminal"] = serde_json::json!(true);
    let mut fresh3 = build_sources(printed);
    assert!(fresh3.restore_save_state(&terminal_saved).is_err());
}
