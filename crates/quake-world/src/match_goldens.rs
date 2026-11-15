// Generated from /tmp/match_out.json by /tmp/gen_match.py.
// TS oracle: /tmp/match_golden.ts (mod-match.ts + source-match.ts).

/// One recorded observation (`key`, canonical value).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MatchObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct MatchCase {
    pub name: &'static str,
    pub obs: &'static [MatchObs],
}

pub const MATCH_CASES: &[&MatchCase] = &[
    &MatchCase { name: "player-primary", obs: &[MatchObs { key: "value", value: "test:mod:red:7" }] },
    &MatchCase { name: "player-source-wins", obs: &[MatchObs { key: "value", value: "test:mod:blue:99" }] },
    &MatchCase { name: "player-owner-mismatch", obs: &[MatchObs { key: "error", value: "Match player belongs to another original actor owner" }] },
    &MatchCase { name: "player-dead", obs: &[MatchObs { key: "value", value: "null" }] },
    &MatchCase { name: "player-after-close", obs: &[MatchObs { key: "value", value: "null" }] },
    &MatchCase { name: "bind-source-dup", obs: &[MatchObs { key: "error", value: "Match source test:mod is already bound or closed" }] },
    &MatchCase { name: "bind-source-unbind-rebind", obs: &[MatchObs { key: "value", value: "ok" }] },
    &MatchCase { name: "bind-objective", obs: &[MatchObs { key: "value", value: "start:false:0:0:null" }] },
    &MatchCase { name: "bind-objective-dup", obs: &[MatchObs { key: "error", value: "Objective game:obj is owned by test:mod; test:mod cannot claim it" }] },
    &MatchCase { name: "objective-unbind", obs: &[MatchObs { key: "value", value: "null" }] },
    &MatchCase { name: "change-objective", obs: &[MatchObs { key: "value", value: "end:false:null:null" }] },
    &MatchCase { name: "change-objective-errors", obs: &[MatchObs { key: "missing", value: "{\"error\":Objective game:missing has no admitted source owner}" }, MatchObs { key: "retired", value: "{\"error\":Objective change references a retired actor}" }] },
    &MatchCase { name: "objectives-gates", obs: &[MatchObs { key: "value", value: "{\"objectives\":game:done:end:true;game:pending:start:false, \"gates\":game:done:true}" }] },
    &MatchCase { name: "source-team", obs: &[MatchObs { key: "hit", value: "{\"value\":red}" }, MatchObs { key: "miss", value: "{\"error\":Original team value 9 has no declared shared identity}" }, MatchObs { key: "original", value: "{\"value\":1}" }, MatchObs { key: "originalMiss", value: "{\"error\":Shared team unassigned has no declared original value}" }, MatchObs { key: "originalNull", value: "{\"value\":2}" }] },
    &MatchCase { name: "validate-field", obs: &[MatchObs { key: "dupTeam", value: "{\"error\":Team projection requires distinct original values and shared identities}" }, MatchObs { key: "dupValue", value: "{\"error\":Team projection requires distinct original values and shared identities}" }, MatchObs { key: "emptyTeam", value: "{\"error\":Team projection requires distinct original values and shared identities}" }, MatchObs { key: "emptyValues", value: "{\"error\":Team projection requires distinct original values and shared identities}" }, MatchObs { key: "nanValue", value: "{\"error\":Team projection requires distinct original values and shared identities}" }, MatchObs { key: "negativeZeroDup", value: "{\"error\":Team projection requires distinct original values and shared identities}" }, MatchObs { key: "valid", value: "{}" }] },
    &MatchCase { name: "read-write-field", obs: &[MatchObs { key: "_scores", value: "{}" }, MatchObs { key: "none", value: "{\"error\":Component match fields require destination match services}" }, MatchObs { key: "readBack", value: "{\"value\":7}" }, MatchObs { key: "score", value: "{\"value\":7}" }, MatchObs { key: "team", value: "{\"value\":1}" }, MatchObs { key: "writeNone", value: "{\"error\":Component match mutation requires an admitted destination player}" }, MatchObs { key: "writeScore", value: "{}" }, MatchObs { key: "writeTeam", value: "{}" }, MatchObs { key: "writeTeamMiss", value: "{\"error\":Original team value 9 has no declared shared identity}" }] },
    &MatchCase { name: "team-command", obs: &[MatchObs { key: "hit", value: "{\"value\":[red-args]}" }, MatchObs { key: "miss", value: "{\"error\":The original source has no declared command for team blue}" }, MatchObs { key: "missNull", value: "{\"error\":The original source has no declared command for team unassigned}" }] },
    &MatchCase { name: "source-score", obs: &[MatchObs { key: "frac", value: "{\"error\":Original score requires an int32 value}" }, MatchObs { key: "ok", value: "{\"value\":42}" }, MatchObs { key: "tooBig", value: "{\"error\":Original score requires an int32 value}" }, MatchObs { key: "tooSmall", value: "{\"error\":Original score requires an int32 value}" }] },
];
