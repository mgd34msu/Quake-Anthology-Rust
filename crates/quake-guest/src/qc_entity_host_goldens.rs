// Generated from /tmp/qchost_out.json by /tmp/gen_qchost.py.
// TS oracle: /tmp/qchost_golden.ts (entity-host + source-slots, scene-free).

/// One recorded observation (`key`, canonical value).
pub struct HostObs {
    pub key: &'static str,
    pub value: &'static str,
}

pub struct HostCase {
    pub name: &'static str,
    pub obs: &'static [HostObs],
}

pub const HOST_CASES: &[HostCase] = &[
    HostCase { name: "key-lifecycle", obs: &[HostObs { key: "againSlot", value: "2" }, HostObs { key: "count", value: "3" }, HostObs { key: "idChanged", value: "true" }, HostObs { key: "lastRetained", value: "123456" }, HostObs { key: "lastZeroed", value: "0" }, HostObs { key: "liveAfterRemove", value: "false" }, HostObs { key: "origGen", value: "0" }, HostObs { key: "origLive", value: "false" }, HostObs { key: "origSlot", value: "1" }, HostObs { key: "ref1", value: "1024" }, HostObs { key: "refAgain", value: "1024" }, HostObs { key: "slot1", value: "1" }, HostObs { key: "slot2", value: "2" }] },
    HostCase { name: "cooldown-boundary-0.5", obs: &[HostObs { key: "count", value: "3" }, HostObs { key: "slot", value: "2" }] },
    HostCase { name: "cooldown-reuse", obs: &[HostObs { key: "count", value: "2" }, HostObs { key: "sameRef", value: "true" }, HostObs { key: "slot", value: "1" }] },
    HostCase { name: "freed-before-2", obs: &[HostObs { key: "slot", value: "1" }] },
    HostCase { name: "fatal-exhaustion", obs: &[HostObs { key: "error", value: "test:qc: no free source actors" }, HostObs { key: "exhausted", value: "[2]" }, HostObs { key: "slot1", value: "1" }] },
    HostCase { name: "qw-last-slot", obs: &[HostObs { key: "againSlot", value: "2" }, HostObs { key: "count", value: "3" }, HostObs { key: "error", value: "null" }, HostObs { key: "exhausted", value: "[3]" }, HostObs { key: "idChanged", value: "true" }, HostObs { key: "occupantLive", value: "false" }, HostObs { key: "ok", value: "true" }, HostObs { key: "unlinked", value: "[2:0]" }] },
    HostCase { name: "initialize-zeroes", obs: &[HostObs { key: "count", value: "2" }, HostObs { key: "freeAfter", value: "0" }, HostObs { key: "freeBefore", value: "true" }, HostObs { key: "lastAfter", value: "0" }, HostObs { key: "sourceSlot", value: "1" }] },
    HostCase { name: "clearfreed-fields", obs: &[HostObs { key: "angles", value: "{\"x\":0, \"y\":0, \"z\":0}" }, HostObs { key: "cleared", value: "true" }, HostObs { key: "count", value: "2" }, HostObs { key: "freeWord", value: "1" }, HostObs { key: "lastRetained", value: "999" }, HostObs { key: "nextthink", value: "-1" }, HostObs { key: "origin", value: "{\"x\":0, \"y\":0, \"z\":0}" }] },
    HostCase { name: "remove-with-actor", obs: &[HostObs { key: "freeWord", value: "1" }, HostObs { key: "lastRetained", value: "55" }, HostObs { key: "live", value: "false" }, HostObs { key: "model", value: "0" }, HostObs { key: "nextthink", value: "-1" }] },
    HostCase { name: "error-metadata-odd", obs: &[HostObs { key: "error", value: "QC edict metadata must reside in the source prefix" }] },
    HostCase { name: "error-metadata-overrun", obs: &[HostObs { key: "error", value: "QC edict metadata must reside in the source prefix" }] },
    HostCase { name: "error-invalid-range", obs: &[HostObs { key: "error", value: "Invalid source actor slot range" }] },
    HostCase { name: "error-outside-opened", obs: &[HostObs { key: "error", value: "Source slot is outside the opened table" }] },
    HostCase { name: "error-high-water", obs: &[HostObs { key: "error", value: "Invalid source actor high-water count" }] },
    HostCase { name: "error-uses-seconds", obs: &[HostObs { key: "error", value: "Q1/Q2 classic edict lifetime uses seconds" }] },
    HostCase { name: "error-freetime-seconds", obs: &[HostObs { key: "error", value: "QC source free time must use seconds" }] },
    HostCase { name: "error-capacity-disagrees", obs: &[HostObs { key: "error", value: "actor slot capacity disagrees with QC storage" }] },
    HostCase { name: "error-another-machine", obs: &[HostObs { key: "error", value: "actor builtin belongs to another machine" }] },
    HostCase { name: "error-bad-remove-ref", obs: &[HostObs { key: "error", value: "invalid entity slot 9" }] },
    HostCase { name: "error-free-unbound", obs: &[HostObs { key: "error", value: "Actor is outside this source table" }] },
    HostCase { name: "error-free-stale", obs: &[HostObs { key: "error", value: "Stale or foreign actor authority" }] },
    HostCase { name: "missing-field", obs: &[HostObs { key: "error", value: "missing entity field model" }] },
];
