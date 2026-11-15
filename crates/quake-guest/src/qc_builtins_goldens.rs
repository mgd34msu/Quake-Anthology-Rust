// Golden corpus generated from the TypeScript oracle (compat/qc/builtins.ts
// `createQcBuiltins` + `QcMachine.execute` over a 128-word store).
// Each case: a built-in function (numbered, named, or a call-through
// main), seed words, program strings, host kind, RNG seed, extensions.
// Expected per run: fault (message, statement, functionIndex) or the
// return words 1..3 and trace flag; plus the final globals and the
// resolved engine-string text for ftos/vtos.

pub(crate) struct QcRunExpected {
    // (message, statement, function_index); None when the run succeeded.
    pub fault: Option<(&'static str, usize, usize)>,
    pub w1: u32,
    pub w2: u32,
    pub w3: u32,
    pub trace: bool,
}

pub(crate) struct QcBuiltinCase {
    pub numbered: Option<i32>,
    pub named: bool,
    pub name: &'static str,
    pub argc: usize,
    pub words: &'static [(usize, u32)],
    pub strings: &'static str,
    pub quakeworld: bool,
    pub seed: Option<i32>,
    pub extensions: &'static [&'static str],
    pub runs: usize,
    pub call: bool,
    pub done_copy: usize,
    pub expected_runs: &'static [QcRunExpected],
    pub expected_words: &'static [u32; 128],
    pub expected_text: Option<&'static str>,
}


static CASE_0_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_0_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1065353216, 0, 2147483648, 0, 3212836864, 2147483648, 0, 0, 1065353216, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_1_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_1_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 1119092736, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 613232946, 1065353216, 2147483648, 1065353216, 2760716594, 2147483648, 0, 0, 1065353216, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_2_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_2_WORDS: &[u32; 128] = &[0, 0, 0, 0, 1119092736, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 613232946, 0, 3212836864, 0, 3212836864, 2147483648, 1065353216, 0, 613232946, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_3_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_3_WORDS: &[u32; 128] = &[0, 0, 0, 0, 1106247680, 1110704128, 1114636288, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1058849904, 1058849904, 3204448256, 1027736598, 3207128242, 3208642560, 1061815725, 3202287207, 1054716887, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_4_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1058642330, w2: 1061997773, w3: 0, trace: false },
];
static CASE_4_WORDS: &[u32; 128] = &[0, 1058642330, 1061997773, 0, 1077936128, 1082130432, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_5_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_5_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_6_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1051372203, w2: 1059760811, w3: 1059760811, trace: false },
];
static CASE_6_WORDS: &[u32; 128] = &[0, 1051372203, 1059760811, 1059760811, 1065353216, 1073741824, 1073741824, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_7_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1084227584, w2: 0, w3: 0, trace: false },
];
static CASE_7_WORDS: &[u32; 128] = &[0, 1084227584, 0, 0, 1077936128, 1082130432, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_8_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1095761920, w2: 0, w3: 0, trace: false },
];
static CASE_8_WORDS: &[u32; 128] = &[0, 1095761920, 0, 0, 3225419776, 1082130432, 1094713344, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_9_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1110704128, w2: 0, w3: 0, trace: false },
];
static CASE_9_WORDS: &[u32; 128] = &[0, 1110704128, 0, 0, 1065353216, 1065353216, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_10_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1134395392, w2: 0, w3: 0, trace: false },
];
static CASE_10_WORDS: &[u32; 128] = &[0, 1134395392, 0, 0, 1065353216, 3212836864, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_11_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1119092736, w2: 0, w3: 0, trace: false },
];
static CASE_11_WORDS: &[u32; 128] = &[0, 1119092736, 0, 0, 0, 1065353216, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_12_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_12_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 1084227584, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_13_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1049245972, w2: 0, w3: 0, trace: false },
        QcRunExpected { fault: None, w1: 1061384071, w2: 0, w3: 0, trace: false },
        QcRunExpected { fault: None, w1: 1034469714, w2: 0, w3: 0, trace: false },
];
static CASE_13_WORDS: &[u32; 128] = &[0, 1034469714, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_14_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_14_WORDS: &[u32; 128] = &[0, 0, 0, 0, 1109917696, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_15_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_15_WORDS: &[u32; 128] = &[0, 0, 0, 0, 1078523331, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_16_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_16_WORDS: &[u32; 128] = &[0, 0, 0, 0, 3222274048, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_17_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_17_WORDS: &[u32; 128] = &[0, 0, 0, 0, 2147483648, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_18_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_18_WORDS: &[u32; 128] = &[0, 0, 0, 0, 1028443341, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_19_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_19_WORDS: &[u32; 128] = &[0, 0, 0, 0, 1065353216, 3221225472, 1080033280, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_20_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: Some(("Hello, world!", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_20_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_21_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: Some(("OBJECT ERROR in builtins0: boom", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_21_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_22_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1077936128, w2: 0, w3: 0, trace: false },
];
static CASE_22_WORDS: &[u32; 128] = &[0, 1077936128, 0, 0, 1075838976, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_23_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 3225419776, w2: 0, w3: 0, trace: false },
];
static CASE_23_WORDS: &[u32; 128] = &[0, 3225419776, 0, 0, 3223322624, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_24_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 2147483648, w2: 0, w3: 0, trace: false },
];
static CASE_24_WORDS: &[u32; 128] = &[0, 2147483648, 0, 0, 3201092813, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_25_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 3221225472, w2: 0, w3: 0, trace: false },
];
static CASE_25_WORDS: &[u32; 128] = &[0, 3221225472, 0, 0, 3217031168, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_26_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1065353216, w2: 0, w3: 0, trace: false },
];
static CASE_26_WORDS: &[u32; 128] = &[0, 1065353216, 0, 0, 1069547520, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_27_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 3212836864, w2: 0, w3: 0, trace: false },
];
static CASE_27_WORDS: &[u32; 128] = &[0, 3212836864, 0, 0, 3217031168, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_28_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1073741824, w2: 0, w3: 0, trace: false },
];
static CASE_28_WORDS: &[u32; 128] = &[0, 1073741824, 0, 0, 1069547520, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_29_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1080033280, w2: 0, w3: 0, trace: false },
];
static CASE_29_WORDS: &[u32; 128] = &[0, 1080033280, 0, 0, 3227516928, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_30_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1119092736, w2: 0, w3: 0, trace: false },
];
static CASE_30_WORDS: &[u32; 128] = &[0, 1119092736, 0, 0, 0, 0, 1084227584, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_31_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1132920832, w2: 0, w3: 0, trace: false },
];
static CASE_31_WORDS: &[u32; 128] = &[0, 1132920832, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_32_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 1110704128, w3: 0, trace: false },
];
static CASE_32_WORDS: &[u32; 128] = &[0, 0, 1110704128, 0, 1065353216, 1065353216, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_33_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1134395392, w2: 0, w3: 0, trace: false },
];
static CASE_33_WORDS: &[u32; 128] = &[0, 1134395392, 0, 0, 1065353216, 0, 3212836864, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_34_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_34_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_35_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_35_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_36_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_36_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_37_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: true },
];
static CASE_37_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_38_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_38_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_39_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: true },
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: true },
];
static CASE_39_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_40_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1123477094, w2: 0, w3: 0, trace: false },
];
static CASE_40_WORDS: &[u32; 128] = &[0, 1123477094, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_41_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 3279552512, w2: 0, w3: 0, trace: false },
];
static CASE_41_WORDS: &[u32; 128] = &[0, 3279552512, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_42_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_42_WORDS: &[u32; 128] = &[0, 0, 0, 0, 16, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_43_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: Some(("unbound builtin atof (81)", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_43_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_44_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1065353216, w2: 0, w3: 0, trace: false },
];
static CASE_44_WORDS: &[u32; 128] = &[0, 1065353216, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_45_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_45_WORDS: &[u32; 128] = &[0, 0, 0, 0, 6, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_46_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: Some(("unbound builtin setorigin (2)", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_46_WORDS: &[u32; 128] = &[0, 0, 0, 0, 5, 0, 0, 1065353216, 1073741824, 1077936128, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_47_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: Some(("unbound builtin ex_centerprint (named)", 0, 0)), w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_47_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_48_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 4294967295, w2: 0, w3: 0, trace: false },
];
static CASE_48_WORDS: &[u32; 128] = &[0, 4294967295, 0, 0, 1089470464, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_49_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 1058642330, w2: 1061997773, w3: 0, trace: false },
];
static CASE_49_WORDS: &[u32; 128] = &[0, 1058642330, 1061997773, 0, 1077936128, 1082130432, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_50_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_50_WORDS: &[u32; 128] = &[0, 0, 0, 0, 1077936128, 1082130432, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
static CASE_51_RUNS: &[QcRunExpected] = &[
        QcRunExpected { fault: None, w1: 0, w2: 0, w3: 0, trace: false },
];
static CASE_51_WORDS: &[u32; 128] = &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];

pub(crate) const QC_CASES: &[QcBuiltinCase] = &[
    QcBuiltinCase { numbered: Some(1), named: false, name: "makevectors", argc: 1, words: &[(4, 0), (5, 0), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_0_RUNS, expected_words: CASE_0_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(1), named: false, name: "makevectors", argc: 1, words: &[(4, 0), (5, 1119092736), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_1_RUNS, expected_words: CASE_1_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(1), named: false, name: "makevectors", argc: 1, words: &[(4, 1119092736), (5, 0), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_2_RUNS, expected_words: CASE_2_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(1), named: false, name: "makevectors", argc: 1, words: &[(4, 1106247680), (5, 1110704128), (6, 1114636288)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_3_RUNS, expected_words: CASE_3_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(9), named: false, name: "normalize", argc: 1, words: &[(4, 1077936128), (5, 1082130432), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_4_RUNS, expected_words: CASE_4_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(9), named: false, name: "normalize", argc: 1, words: &[(4, 0), (5, 0), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_5_RUNS, expected_words: CASE_5_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(9), named: false, name: "normalize", argc: 1, words: &[(4, 1065353216), (5, 1073741824), (6, 1073741824)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_6_RUNS, expected_words: CASE_6_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(12), named: false, name: "length", argc: 1, words: &[(4, 1077936128), (5, 1082130432), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_7_RUNS, expected_words: CASE_7_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(12), named: false, name: "length", argc: 1, words: &[(4, 3225419776), (5, 1082130432), (6, 1094713344)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_8_RUNS, expected_words: CASE_8_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(13), named: false, name: "yaw", argc: 1, words: &[(4, 1065353216), (5, 1065353216), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_9_RUNS, expected_words: CASE_9_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(13), named: false, name: "yaw", argc: 1, words: &[(4, 1065353216), (5, 3212836864), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_10_RUNS, expected_words: CASE_10_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(13), named: false, name: "yaw", argc: 1, words: &[(4, 0), (5, 1065353216), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_11_RUNS, expected_words: CASE_11_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(13), named: false, name: "yaw", argc: 1, words: &[(4, 0), (5, 0), (6, 1084227584)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_12_RUNS, expected_words: CASE_12_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(7), named: false, name: "random", argc: 0, words: &[], strings: "", quakeworld: false, seed: Some(20260801), extensions: &[], runs: 3, call: false, done_copy: 1, expected_runs: CASE_13_RUNS, expected_words: CASE_13_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(26), named: false, name: "ftos", argc: 1, words: &[(4, 1109917696)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_14_RUNS, expected_words: CASE_14_WORDS, expected_text: Some("42") },
    QcBuiltinCase { numbered: Some(26), named: false, name: "ftos", argc: 1, words: &[(4, 1078523331)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_15_RUNS, expected_words: CASE_15_WORDS, expected_text: Some("  3.1") },
    QcBuiltinCase { numbered: Some(26), named: false, name: "ftos", argc: 1, words: &[(4, 3222274048)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_16_RUNS, expected_words: CASE_16_WORDS, expected_text: Some(" -2.3") },
    QcBuiltinCase { numbered: Some(26), named: false, name: "ftos", argc: 1, words: &[(4, 2147483648)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_17_RUNS, expected_words: CASE_17_WORDS, expected_text: Some("0") },
    QcBuiltinCase { numbered: Some(26), named: false, name: "ftos", argc: 1, words: &[(4, 1028443341)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_18_RUNS, expected_words: CASE_18_WORDS, expected_text: Some("  0.1") },
    QcBuiltinCase { numbered: Some(27), named: false, name: "vtos", argc: 1, words: &[(4, 1065353216), (5, 3221225472), (6, 1080033280)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_19_RUNS, expected_words: CASE_19_WORDS, expected_text: Some("'  1.0  -2.0   3.5'") },
    QcBuiltinCase { numbered: Some(10), named: false, name: "fail", argc: 2, words: &[(4, 0), (7, 8)], strings: "Hello, \0world!", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_20_RUNS, expected_words: CASE_20_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(11), named: false, name: "objerror", argc: 1, words: &[(4, 0)], strings: "boom", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_21_RUNS, expected_words: CASE_21_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(36), named: false, name: "round", argc: 1, words: &[(4, 1075838976)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_22_RUNS, expected_words: CASE_22_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(36), named: false, name: "round", argc: 1, words: &[(4, 3223322624)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_23_RUNS, expected_words: CASE_23_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(36), named: false, name: "round", argc: 1, words: &[(4, 3201092813)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_24_RUNS, expected_words: CASE_24_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(37), named: false, name: "floor", argc: 1, words: &[(4, 3217031168)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_25_RUNS, expected_words: CASE_25_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(37), named: false, name: "floor", argc: 1, words: &[(4, 1069547520)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_26_RUNS, expected_words: CASE_26_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(38), named: false, name: "ceil", argc: 1, words: &[(4, 3217031168)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_27_RUNS, expected_words: CASE_27_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(38), named: false, name: "ceil", argc: 1, words: &[(4, 1069547520)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_28_RUNS, expected_words: CASE_28_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(43), named: false, name: "abs", argc: 1, words: &[(4, 3227516928)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_29_RUNS, expected_words: CASE_29_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(51), named: false, name: "angles", argc: 1, words: &[(4, 0), (5, 0), (6, 1084227584)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_30_RUNS, expected_words: CASE_30_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(51), named: false, name: "angles", argc: 1, words: &[(4, 0), (5, 0), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_31_RUNS, expected_words: CASE_31_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(51), named: false, name: "angles", argc: 1, words: &[(4, 1065353216), (5, 1065353216), (6, 0)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_32_RUNS, expected_words: CASE_32_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(51), named: false, name: "angles", argc: 1, words: &[(4, 1065353216), (5, 0), (6, 3212836864)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_33_RUNS, expected_words: CASE_33_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(6), named: false, name: "break", argc: 0, words: &[], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_34_RUNS, expected_words: CASE_34_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(28), named: false, name: "coredump", argc: 0, words: &[], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_35_RUNS, expected_words: CASE_35_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(31), named: false, name: "eprint", argc: 0, words: &[], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_36_RUNS, expected_words: CASE_36_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(29), named: false, name: "traceenable", argc: 0, words: &[], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_37_RUNS, expected_words: CASE_37_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(30), named: false, name: "tracedisable", argc: 0, words: &[], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_38_RUNS, expected_words: CASE_38_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(29), named: false, name: "traceenable", argc: 0, words: &[], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 2, call: false, done_copy: 1, expected_runs: CASE_39_RUNS, expected_words: CASE_39_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(81), named: false, name: "atof", argc: 1, words: &[(4, 0)], strings: "123.45\0  -2.5e2x\0abc", quakeworld: true, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_40_RUNS, expected_words: CASE_40_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(81), named: false, name: "atof", argc: 1, words: &[(4, 7)], strings: "123.45\0  -2.5e2x\0abc", quakeworld: true, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_41_RUNS, expected_words: CASE_41_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(81), named: false, name: "atof", argc: 1, words: &[(4, 16)], strings: "123.45\0  -2.5e2x\0abc", quakeworld: true, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_42_RUNS, expected_words: CASE_42_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(81), named: false, name: "atof", argc: 1, words: &[(4, 0)], strings: "123.45", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_43_RUNS, expected_words: CASE_43_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(99), named: false, name: "extension", argc: 1, words: &[(4, 0)], strings: "myext", quakeworld: false, seed: None, extensions: &["myext"], runs: 1, call: false, done_copy: 1, expected_runs: CASE_44_RUNS, expected_words: CASE_44_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(99), named: false, name: "extension", argc: 1, words: &[(4, 6)], strings: "myext\0other", quakeworld: false, seed: None, extensions: &["myext"], runs: 1, call: false, done_copy: 1, expected_runs: CASE_45_RUNS, expected_words: CASE_45_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(2), named: false, name: "setorigin", argc: 2, words: &[(4, 5), (7, 1065353216), (8, 1073741824), (9, 1077936128)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_46_RUNS, expected_words: CASE_46_WORDS, expected_text: None },
    QcBuiltinCase { numbered: None, named: true, name: "ex_centerprint", argc: 1, words: &[(4, 0)], strings: "hi", quakeworld: false, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_47_RUNS, expected_words: CASE_47_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(26), named: false, name: "ftos", argc: 1, words: &[(4, 1089470464)], strings: "", quakeworld: true, seed: None, extensions: &[], runs: 1, call: false, done_copy: 1, expected_runs: CASE_48_RUNS, expected_words: CASE_48_WORDS, expected_text: Some("  7.5") },
    QcBuiltinCase { numbered: Some(9), named: false, name: "normalize", argc: 1, words: &[(4, 1077936128), (5, 1082130432), (6, 0), (10, 2)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: true, done_copy: 1, expected_runs: CASE_49_RUNS, expected_words: CASE_49_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(9), named: false, name: "normalize", argc: 1, words: &[(4, 1077936128), (5, 1082130432), (6, 0), (10, 2)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: true, done_copy: 20, expected_runs: CASE_50_RUNS, expected_words: CASE_50_WORDS, expected_text: None },
    QcBuiltinCase { numbered: Some(9), named: false, name: "normalize", argc: 1, words: &[(4, 0), (5, 0), (6, 0), (10, 2)], strings: "", quakeworld: false, seed: None, extensions: &[], runs: 1, call: true, done_copy: 1, expected_runs: CASE_51_RUNS, expected_words: CASE_51_WORDS, expected_text: None },
];
