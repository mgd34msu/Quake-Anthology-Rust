// Golden corpus generated from the TypeScript oracle (compat/qc/builtins.ts
// `find`/`next` over a fixed 4-row entity store: stride 1024, 256 field
// words, targetname at field offset 3; program strings
// "\0door0\0door1\0other", refs 1/7/13).
// Each case: seed words, entity targetname string refs, the free-slot set.
// Expected per run: fault (message, statement, functionIndex) or the return
// word, trace flag, and prepareEntities hook call count.

pub(crate) struct FindRun {
    // (message, statement, function_index); None when the run succeeded.
    pub fault: Option<(&'static str, usize, usize)>,
    pub w1: u32,
    pub w2: u32,
    pub w3: u32,
    pub trace: bool,
    pub prepare_calls: usize,
}

pub(crate) struct FindCase {
    pub number: i32,
    pub name: &'static str,
    pub argc: usize,
    pub words: &'static [(usize, u32)],
    pub slots: &'static [(usize, i32)],
    pub free: &'static [usize],
    pub runs: usize,
    pub expected_runs: &'static [FindRun],
}


static CASE_0_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 1024, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_1_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 3072, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_2_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 0, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_3_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 2048, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_4_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 0, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_5_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 1024, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_6_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 3072, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_7_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 0, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_8_RUNS: &[FindRun] = &[
        FindRun { fault: Some(("find requires a source string field", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_9_RUNS: &[FindRun] = &[
        FindRun { fault: Some(("find requires a source string field", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_10_RUNS: &[FindRun] = &[
        FindRun { fault: Some(("invalid entity reference 1025", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_11_RUNS: &[FindRun] = &[
        FindRun { fault: Some(("invalid entity slot 4", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];
static CASE_12_RUNS: &[FindRun] = &[
        FindRun { fault: None, w1: 1024, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
        FindRun { fault: None, w1: 1024, w2: 0, w3: 0, trace: false, prepare_calls: 1 },
];

pub(crate) const FIND_CASES: &[FindCase] = &[
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 0), (7, 3), (10, 1)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_0_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 1024), (7, 3), (10, 1)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_1_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 0), (7, 3), (10, 0)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_2_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 0), (7, 3), (10, 7)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[1], runs: 1, expected_runs: CASE_3_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 0), (7, 3), (10, 7)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[1, 2], runs: 1, expected_runs: CASE_4_RUNS },
    FindCase { number: 47, name: "next", argc: 1, words: &[(4, 0)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_5_RUNS },
    FindCase { number: 47, name: "next", argc: 1, words: &[(4, 1024)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_6_RUNS },
    FindCase { number: 47, name: "next", argc: 1, words: &[(4, 3072)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_7_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 0), (7, 5), (10, 1)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_8_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 0), (7, 999), (10, 1)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_9_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 1025), (7, 3), (10, 1)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_10_RUNS },
    FindCase { number: 18, name: "find", argc: 3, words: &[(4, 4096), (7, 3), (10, 1)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 1, expected_runs: CASE_11_RUNS },
    FindCase { number: 47, name: "next", argc: 1, words: &[(4, 0)], slots: &[(0, 0), (1, 1), (2, 7), (3, 1)], free: &[2], runs: 2, expected_runs: CASE_12_RUNS },
];
