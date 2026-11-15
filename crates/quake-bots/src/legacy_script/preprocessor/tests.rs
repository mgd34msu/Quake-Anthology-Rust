// SPDX-License-Identifier: GPL-2.0-or-later
//! Oracle goldens for the preprocessor (`preprocessor.ts`).
//! Expected values captured from the TypeScript implementation
//! with Bun (`/tmp/oracles/precomp_golden2.ts` and `dbg*.ts`);
//! comparisons exact.

use super::*;
use crate::legacy_script::memory::{ScriptMemory, ScriptMemoryAllocation};
use crate::legacy_script::token_memory::ScriptTokenRecord;

struct VecMemory {
    next: u32,
    blocks: Vec<(u32, Vec<u8>)>,
}

impl ScriptMemory for VecMemory {
    fn allocate(&mut self, size: usize, clear: bool) -> Result<ScriptMemoryAllocation, String> {
        let id = self.next;
        self.next += 1;
        let bytes = if clear {
            vec![0u8; size]
        } else {
            vec![0xAAu8; size]
        };
        self.blocks.push((id, bytes));
        Ok(ScriptMemoryAllocation(
            crate::behavior::library::memory::BotMemoryAllocation { id: id as usize },
        ))
    }

    fn free(&mut self, allocation: ScriptMemoryAllocation) {
        let id = allocation.0.id as u32;
        self.blocks.retain(|(block_id, _)| *block_id != id);
    }

    fn bytes(&self, allocation: ScriptMemoryAllocation) -> &[u8] {
        let id = allocation.0.id as u32;
        self.blocks
            .iter()
            .find(|(block_id, _)| *block_id == id)
            .map(|(_, bytes)| bytes.as_slice())
            .expect("allocation live")
    }

    fn bytes_mut(&mut self, allocation: ScriptMemoryAllocation) -> &mut [u8] {
        let id = allocation.0.id as u32;
        self.blocks
            .iter_mut()
            .find(|(block_id, _)| *block_id == id)
            .map(|(_, bytes)| bytes.as_mut_slice())
            .expect("allocation live")
    }
}

struct FilesResolver(std::collections::HashMap<String, String>);

impl IncludeResolver for FilesResolver {
    fn resolve(&self, request: &IncludeRequest) -> Option<ScriptSource> {
        let key = match request {
            IncludeRequest::Quoted { requested_path, .. } => requested_path.clone(),
            IncludeRequest::System { requested_path, .. } => requested_path.clone(),
        };
        self.0.get(&key).map(|text| ScriptSource {
            path: key.clone(),
            text: text.clone(),
        })
    }
}

pub fn drain(
    text: &str,
    files: &[(&str, &str)],
    mut configure: impl FnMut(&mut PreprocessorOptions),
) -> (Vec<String>, Vec<String>, String) {
    let mut memory_vec = VecMemory {
        next: 0,
        blocks: Vec::new(),
    };
    let resolver = FilesResolver(
        files
            .iter()
            .map(|(path, text)| (path.to_string(), text.to_string()))
            .collect(),
    );
    let mut options = PreprocessorOptions::new();
    options.memory = Some(&mut memory_vec);
    configure(&mut options);
    let mut engine = PreprocessorEngine::new(
        ScriptSource {
            path: "main.ls".to_string(),
            text: text.to_string(),
        },
        resolver,
        options,
    )
    .unwrap_or_else(|message| panic!("engine: {message}"));
    let mut tokens = Vec::new();
    let mut error = String::new();
    loop {
        match engine.next_token() {
            Ok(Some(token)) => tokens.push(token.token_text()),
            Ok(None) => break,
            Err(failure) => {
                error = failure.diagnostic.message.clone();
                break;
            }
        }
    }
    let diagnostics = engine
        .diagnostics()
        .iter()
        .map(|diagnostic| diagnostic.message.clone())
        .collect();
    (tokens, diagnostics, error)
}

pub fn plain(text: &str) -> (Vec<String>, Vec<String>, String) {
    drain(text, &[], |_| {})
}

#[test]
fn defines_golden() {
    let (tokens, diagnostics, error) = plain("#define FOO 42\nFOO FOO");
    assert_eq!(tokens, vec!["42", "42"]);
    assert!(diagnostics.is_empty());
    assert!(error.is_empty());
    let (tokens, diagnostics, error) = plain("#define ADD(a,b) a+b\nADD(1,2) ADD(x,y)");
    assert_eq!(tokens, vec!["1", "+", "2", "x", "+", "y"]);
    assert!(diagnostics.is_empty());
    assert!(error.is_empty());
    let (tokens, _, _) = plain("#define G ( 1 + 2 )\nG");
    assert_eq!(tokens, vec!["(", "1", "+", "2", ")"]);
    let (tokens, _, _) = plain("#define S(x) #x\nS(hi)");
    assert_eq!(tokens, vec!["\"hi\""]);
    let (tokens, _, _) = plain("#define S(x) #x\nS(hi!)");
    assert_eq!(tokens, vec!["\"hi!\""]);
}

#[test]
fn conditionals_golden() {
    let (tokens, _, _) = plain("#if 1\nyes\n#else\nno\n#endif");
    assert_eq!(tokens, vec!["yes"]);
    let (tokens, _, _) = plain("#if 0\nhidden\n#endif\nseen");
    assert_eq!(tokens, vec!["seen"]);
    let (tokens, _, _) = plain("#define X 1\n#ifdef X\nx\n#endif");
    assert_eq!(tokens, vec!["x"]);
    let (tokens, _, _) = plain("#ifndef X\ny\n#endif");
    assert_eq!(tokens, vec!["y"]);
    let (tokens, _, _) = plain("#if 0\na\n#elif 0\nb\n#elif 1\nc\n#else\nd\n#endif");
    assert_eq!(tokens, vec!["c"]);
    let (tokens, diagnostics, error) = plain("#elif 1");
    assert_eq!(tokens, Vec::<String>::new());
    assert_eq!(error, "misplaced #elif");
    assert_eq!(diagnostics, vec!["misplaced #elif".to_string()]);
}

#[test]
fn includes_golden() {
    let (tokens, _, error) = drain("#include \"inc.ls\"\nmain", &[("inc.ls", "inc")], |_| {});
    assert!(error.is_empty());
    assert_eq!(tokens, vec!["inc", "main"]);
    let (tokens, _, error) = drain(
        "#include \"a.ls\"",
        &[("a.ls", "#include \"b.ls\"\na"), ("b.ls", "b")],
        |_| {},
    );
    assert!(error.is_empty());
    assert_eq!(tokens, vec!["b", "a"]);
    let (tokens, diagnostics, error) = drain("x\n#include \"no.ls\"\ny", &[], |_| {});
    assert_eq!(tokens, vec!["x"]);
    assert_eq!(error, "file no.ls not found");
    assert_eq!(diagnostics, vec!["file no.ls not found".to_string()]);
    let (tokens, _, error) = drain("#include <a.ls>\nx", &[("a.ls", "sys")], |_| {});
    assert!(error.is_empty(), "error: {error}");
    assert_eq!(tokens, vec!["sys", "x"]);
    let (_, diagnostics, error) = drain(
        "#include \"a.ls\"",
        &[("a.ls", "#include \"a.ls\"\na")],
        |_| {},
    );
    assert!(error.is_empty());
    assert!(diagnostics.contains(&"a.ls recursively included".to_string()));
}

#[test]
fn eval_golden() {
    let (tokens, diagnostics, error) = plain("#eval 1 + 2 * 3\n#evalfloat 1.5 + 0.25");
    assert!(error.is_empty());
    assert_eq!(tokens, vec!["7", "1.75"]);
    let (tokens, _, _) = plain("start $evalint (1+2) end");
    assert_eq!(tokens, vec!["start", "3", "end"]);
    let (tokens, _, _) = plain("#if (2 + 3) * 4 >= 20\nbig\n#endif");
    assert_eq!(tokens, vec!["big"]);
}

#[test]
fn undef_golden() {
    let (tokens, diagnostics, error) = plain("#define A 1\nA\n#undef A\nA");
    assert!(error.is_empty());
    assert_eq!(tokens, vec!["1", "A"]);
    let (tokens, diagnostics, error) = plain("#undef NOPE");
    assert!(error.is_empty());
    assert!(diagnostics.is_empty());
    assert_eq!(tokens, Vec::<String>::new());
    let (_, diagnostics, error) = plain("#undef 5");
    assert_eq!(error, "expected name, found 5");
    assert_eq!(diagnostics, vec!["expected name, found 5".to_string()]);
}

#[test]
fn errors_golden() {
    let (_, diagnostics, error) = plain("#frobnicate");
    assert_eq!(error, "unknown precompiler directive frobnicate");
    assert_eq!(
        diagnostics,
        vec!["unknown precompiler directive frobnicate".to_string()]
    );
    let (_, diagnostics, error) = plain("#if GONE\nx\n#endif");
    assert_eq!(error, "can't evaluate GONE, not defined");
    assert_eq!(
        diagnostics,
        vec!["can't evaluate GONE, not defined".to_string()]
    );
    let (tokens, diagnostics, error) = plain("#pragma once\nx");
    assert_eq!(tokens, vec!["x"]);
    assert_eq!(
        diagnostics,
        vec!["#pragma directive not supported".to_string()]
    );
    assert!(error.is_empty());
    let (tokens, diagnostics, error) = plain("#define A A\nA");
    assert_eq!(tokens, Vec::<String>::new());
    assert!(diagnostics.contains(&"recursive define (removed recursion)".to_string()));
    let (_, diagnostics, error) = plain("#define F(x) [x]\nF(F(1))");
    assert_eq!(error, "define F missing parms");
}

#[test]
fn builtins_golden() {
    let (tokens, diagnostics, error) =
        drain("__LINE__", &[], |options| options.install_builtins = true);
    assert!(error.is_empty());
    assert_eq!(tokens, vec!["1"]);
    let (tokens, _, _) = drain("__FILE__", &[], |options| options.install_builtins = true);
    assert_eq!(tokens, vec!["main.ls"]);
    let (tokens, _, _) = drain("V", &[], |options| {
        options.initial_defines = vec!["V 99".to_string()]
    });
    assert_eq!(tokens, vec!["99"]);
}

#[test]
fn reader_checkpoint_round_trip() {
    use crate::behavior::library::memory::{BotMemory, BotMemoryOptions};
    let arena: &'static mut BotMemory<'static> =
        Box::leak(Box::new(BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        })));
    let mut options = PreprocessorOptions::new();
    options.memory = Some(arena as &mut dyn ScriptMemory);
    let mut engine = PreprocessorEngine::new(
        ScriptSource {
            path: "main.ls".to_string(),
            text: "FOO 3\nBAR".to_string(),
        },
        FilesResolver(std::collections::HashMap::new()),
        options,
    )
    .expect("engine");
    let first = engine.next_token().expect("token").expect("some");
    assert_eq!(first.token_text(), "FOO");
    let capture = engine
        .memory
        .as_deref()
        .expect("memory")
        .checkpoint()
        .expect("memory checkpoint");
    let image = capture.image.clone();
    let saved = engine.capture_save_state(&capture).expect("capture");
    assert_eq!(saved["lifetime"], "source");
    assert_eq!(saved["nextFrame"], 2);
    assert_eq!(saved["rootFrame"], 1);
    assert_eq!(saved["frames"].as_array().expect("frames").len(), 1);
    assert_eq!(saved["frames"][0]["id"], 1);
    let fresh_arena: &'static mut BotMemory<'static> =
        Box::leak(Box::new(BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        })));
    let restore_set = fresh_arena.restore(&image).expect("memory restore");
    let mut options2: PreprocessorOptions<'static> = PreprocessorOptions::new();
    options2.memory = Some(fresh_arena as &mut dyn ScriptMemory);
    let mut restored = PreprocessorEngine::restore_save_state(
        &saved,
        FilesResolver(std::collections::HashMap::new()),
        options2,
        &restore_set,
    )
    .expect("restore");
    let second = restored.next_token().expect("token").expect("some");
    assert_eq!(second.token_text(), "3");
    let third = restored.next_token().expect("token").expect("some");
    assert_eq!(third.token_text(), "BAR");
    assert!(restored.next_token().expect("token").is_none());
    // A tampered frame identity is rejected.
    let mut tampered = saved.clone();
    tampered["frames"][0]["id"] = serde_json::json!(99);
    let fresh_arena2: &'static mut BotMemory<'static> =
        Box::leak(Box::new(BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        })));
    let restore_set2 = fresh_arena2.restore(&image).expect("memory restore");
    let mut options3: PreprocessorOptions<'static> = PreprocessorOptions::new();
    options3.memory = Some(fresh_arena2 as &mut dyn ScriptMemory);
    assert!(PreprocessorEngine::restore_save_state(
        &tampered,
        FilesResolver(std::collections::HashMap::new()),
        options3,
        &restore_set2,
    )
    .is_err());
}

#[test]
fn globals_checkpoint_round_trip() {
    use crate::behavior::library::memory::{BotMemory, BotMemoryOptions};
    fn globals() -> ScriptGlobalDefines {
        ScriptGlobalDefines::new(BotMemory::new(BotMemoryOptions {
            host: None,
            debug: None,
        }))
    }
    let mut original = globals();
    assert!(original.add("FOO 3"));
    assert!(original.add("BAR 7"));
    let first = original.first_id();
    assert_ne!(first, 0);
    let ids = original.define_ids();
    assert_eq!(ids.len(), 2);
    let capture = original.memory.checkpoint().expect("memory checkpoint");
    let image = capture.image.clone();
    let saved = original
        .capture_save_state(&|allocation| capture.reference(allocation.0))
        .expect("capture");
    assert_eq!(saved["first"], first as i64);
    assert!(saved["heap"].is_object());
    assert!(saved["reported"].is_array());
    let mut fresh = globals();
    let restore_set = fresh.memory.restore(&image).expect("memory restore");
    fresh
        .restore_save_state(&saved, &|reference| {
            restore_set
                .allocation(reference)
                .map(ScriptMemoryAllocation)
        })
        .expect("restore");
    assert_eq!(fresh.first_id(), first);
    assert_eq!(fresh.define_ids(), ids);
    // A tampered allocation reference is rejected.
    let mut tampered = saved.clone();
    tampered["heap"]["tokens"][0]["allocation"] = serde_json::json!(4242);
    let mut fresh2 = globals();
    let restore_set2 = fresh2.memory.restore(&image).expect("memory restore");
    assert!(fresh2
        .restore_save_state(&tampered, &|reference| {
            restore_set2
                .allocation(reference)
                .map(ScriptMemoryAllocation)
        })
        .is_err());
}
