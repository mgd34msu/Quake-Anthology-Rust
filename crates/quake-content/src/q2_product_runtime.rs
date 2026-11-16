// SPDX-License-Identifier: GPL-2.0-or-later
//! Q2 product runtime assembly.
//! Port of `src/content/composition/q2/index.ts` (`Q2ProductRuntime`,
//! `createQ2ProductRuntime`), `src/content/composition/q2/types.ts` and
//! `src/content/composition/q2/match.ts` (`Q2ProductMatch`) plus
//! `src/content/composition/q2/save.ts` record accounting.
//! The module assembles the selected program/edition/match over the
//! existing supply kernels and the save-schema table; the foundation
//! host is abstracted by the minimal `Q2CompositionServices` trait.

use crate::q2_save::{self, CORE_SCHEMAS, MATCH_SCHEMA, SAVE_VERSION};

// ---------------------------------------------------------------------------
// Enums (types.ts)
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2Edition {
    Classic,
    Rerelease,
}

impl Q2Edition {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q2Edition::Classic => "classic",
            Q2Edition::Rerelease => "rerelease",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2Program {
    BaseQ2,
    Xatrix,
    Rogue,
}

impl Q2Program {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q2Program::BaseQ2 => "baseq2",
            Q2Program::Xatrix => "xatrix",
            Q2Program::Rogue => "rogue",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "baseq2" => Some(Q2Program::BaseQ2),
            "xatrix" => Some(Q2Program::Xatrix),
            "rogue" => Some(Q2Program::Rogue),
            _ => None,
        }
    }
}

/// `Q2ClassicProgram` in `src/content/composition/q2/types.ts`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2ClassicProgram {
    BaseQ2,
    Xatrix,
    Rogue,
}

impl Q2ClassicProgram {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q2ClassicProgram::BaseQ2 => "baseq2",
            Q2ClassicProgram::Xatrix => "xatrix",
            Q2ClassicProgram::Rogue => "rogue",
        }
    }

    pub fn to_q2_program(&self) -> Q2Program {
        match self {
            Q2ClassicProgram::BaseQ2 => Q2Program::BaseQ2,
            Q2ClassicProgram::Xatrix => Q2Program::Xatrix,
            Q2ClassicProgram::Rogue => Q2Program::Rogue,
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "baseq2" => Some(Q2ClassicProgram::BaseQ2),
            "xatrix" => Some(Q2ClassicProgram::Xatrix),
            "rogue" => Some(Q2ClassicProgram::Rogue),
            _ => None,
        }
    }
}

/// `Q2CompositionCommon` in `src/content/composition/q2/types.ts`: the shared
/// run-time inputs that `Q2CompositionOptions` layers edition/program over.
/// In the pure sync core the host/weapons/hooks are abstracted by the
/// `Q2CompositionServices` trait and the `Q2MatchSelection`/`mode` fields below.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2CompositionCommon {
    pub mode: String,
    pub deathmatch_flags: i32,
    pub match_selection: Option<Q2MatchSelection>,
    pub hunter_camera: bool,
    pub strong_mines: bool,
    pub has_shared_grapple: bool,
    pub has_random_items: bool,
    pub has_foreign_powerups: bool,
}

impl Q2CompositionCommon {
    pub fn new(mode: &str, deathmatch_flags: i32) -> Self {
        Q2CompositionCommon {
            mode: mode.to_string(),
            deathmatch_flags,
            match_selection: None,
            hunter_camera: false,
            strong_mines: false,
            has_shared_grapple: false,
            has_random_items: false,
            has_foreign_powerups: false,
        }
    }

    pub fn with_match(mut self, m: Q2MatchSelection) -> Self {
        self.match_selection = Some(m);
        self
    }

    pub fn with_match_opt(mut self, m: Option<Q2MatchSelection>) -> Self {
        self.match_selection = m;
        self
    }
}

/// `Q2ProductArmory` in `src/content/composition/q2/index.ts`:
/// `ReturnType<typeof registerQ2MissionPackArmory>`. The sync core carries the
/// mission-pack armory presence: `packs` are the xatrix/rogue packs the armory
/// registers (rerelease registers both).
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ProductArmory {
    pub packs: Vec<String>,
    pub edition: Q2Edition,
}

impl Q2ProductArmory {
    pub fn for_edition(edition: Q2Edition, packs: &[&str]) -> Self {
        Q2ProductArmory {
            packs: packs.iter().map(|pack| pack.to_string()).collect(),
            edition,
        }
    }

    pub fn for_classic_program(common: &Q2CompositionCommon, program: Q2ClassicProgram) -> Self {
        let kind = common.match_selection.as_ref().map(|m| m.kind()).unwrap_or("standard");
        let packs = packs_for(Q2Edition::Classic, program.to_q2_program(), kind);
        Q2ProductArmory::for_edition(Q2Edition::Classic, &packs)
    }

    pub fn for_rerelease(common: &Q2CompositionCommon) -> Self {
        let kind = common.match_selection.as_ref().map(|m| m.kind()).unwrap_or("standard");
        let packs = packs_for(Q2Edition::Rerelease, Q2Program::BaseQ2, kind);
        Q2ProductArmory::for_edition(Q2Edition::Rerelease, &packs)
    }
}

/// `Q2ProductExpansion` in `src/content/composition/q2/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ProductExpansion {
    pub pack: String,
}

impl Q2ProductExpansion {
    pub fn new(pack: &str) -> Self {
        Q2ProductExpansion { pack: pack.to_string() }
    }
}

/// `Q2ProductRerelease` in `src/content/composition/q2/index.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct Q2ProductRerelease {
    pub players_present: bool,
    pub entities_present: bool,
    pub monsters_present: bool,
}

impl Q2ProductRerelease {
    pub fn new(players_present: bool, entities_present: bool, monsters_present: bool) -> Self {
        Q2ProductRerelease {
            players_present,
            entities_present,
            monsters_present,
        }
    }

    pub fn assembled() -> Self {
        Q2ProductRerelease {
            players_present: true,
            entities_present: true,
            monsters_present: true,
        }
    }
}

/// `Q2CompositionOptions` as a discriminated union over the common inputs,
/// mirroring the TS `Q2CompositionCommon & ( {edition: classic...} | {edition: rerelease...} )`.
#[derive(Clone, Debug, PartialEq)]
pub enum Q2CompositionOptionsUnion {
    Classic {
        common: Q2CompositionCommon,
        program: Q2ClassicProgram,
    },
    Rerelease {
        common: Q2CompositionCommon,
        program: Q2RereleaseProgram,
    },
}

impl Q2CompositionOptionsUnion {
    pub fn classic(common: Q2CompositionCommon, program: Q2ClassicProgram) -> Self {
        Q2CompositionOptionsUnion::Classic { common, program }
    }

    pub fn rerelease(common: Q2CompositionCommon, program: Q2RereleaseProgram) -> Self {
        Q2CompositionOptionsUnion::Rerelease { common, program }
    }

    pub fn common(&self) -> &Q2CompositionCommon {
        match self {
            Q2CompositionOptionsUnion::Classic { common, .. } => common,
            Q2CompositionOptionsUnion::Rerelease { common, .. } => common,
        }
    }

    pub fn edition(&self) -> Q2Edition {
        match self {
            Q2CompositionOptionsUnion::Classic { .. } => Q2Edition::Classic,
            Q2CompositionOptionsUnion::Rerelease { .. } => Q2Edition::Rerelease,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Q2RereleaseProgram {
    BaseQ2,
    Xatrix,
    Rogue,
    Mg2,
    N64,
}

impl Q2RereleaseProgram {
    pub fn as_str(&self) -> &'static str {
        match self {
            Q2RereleaseProgram::BaseQ2 => "baseq2",
            Q2RereleaseProgram::Xatrix => "xatrix",
            Q2RereleaseProgram::Rogue => "rogue",
            Q2RereleaseProgram::Mg2 => "mg2",
            Q2RereleaseProgram::N64 => "n64",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q2MatchSelection {
    Ctf,
    Lmctf { travel: bool },
    Standard,
    Tag,
    Horde,
    Deathball {
        team1_skin: String,
        team2_skin: String,
        goal_limit: f64,
    },
}

impl Q2MatchSelection {
    pub fn kind(&self) -> &'static str {
        match self {
            Q2MatchSelection::Ctf => "ctf",
            Q2MatchSelection::Lmctf { .. } => "lmctf",
            Q2MatchSelection::Standard => "standard",
            Q2MatchSelection::Tag => "tag",
            Q2MatchSelection::Horde => "horde",
            Q2MatchSelection::Deathball { .. } => "deathball",
        }
    }

    /// Tag / DeathBall require deathmatch admission.
    pub fn requires_deathmatch(&self) -> bool {
        matches!(self, Q2MatchSelection::Tag | Q2MatchSelection::Deathball { .. })
    }

    pub fn has_match(&self) -> bool {
        !matches!(self, Q2MatchSelection::Standard)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Q2CompositionOptions {
    pub edition: Q2Edition,
    pub program: Q2Program,
    pub rerelease_program: Option<Q2RereleaseProgram>,
    pub match_selection: Q2MatchSelection,
    pub mode: String,
    pub deathmatch_flags: i32,
}

impl Q2CompositionOptions {
    pub fn classic(program: Q2Program) -> Self {
        Q2CompositionOptions {
            edition: Q2Edition::Classic,
            program,
            rerelease_program: None,
            match_selection: Q2MatchSelection::Standard,
            mode: "deathmatch".to_string(),
            deathmatch_flags: 0,
        }
    }

    pub fn with_match(mut self, m: Q2MatchSelection) -> Self {
        self.match_selection = m;
        self
    }

    pub fn with_mode(mut self, mode: &str) -> Self {
        self.mode = mode.to_string();
        self
    }

    pub fn with_deathmatch_flags(mut self, flags: i32) -> Self {
        self.deathmatch_flags = flags;
        self
    }
}

// ---------------------------------------------------------------------------
// Services seam (types.ts `Q2CompositionServices` subset)
// ---------------------------------------------------------------------------

pub trait Q2CompositionServices {
    fn gravity(&self) -> f64;
    fn deathmatch_flags_read(&self) -> Option<i32>;
    fn deathmatch_flags_write(&self, flags: i32);
    fn hunter_camera(&self) -> bool;
    fn strong_mines(&self) -> bool;
    fn emit(&mut self, event: Q2CompositionEvent);
}

#[derive(Clone, Debug, PartialEq)]
pub enum Q2CompositionEvent {
    Ctf(String),
    Lmctf(String),
    GrapplePrediction { slot: usize, suppressed: bool },
    Kick { slot: usize },
    MissionpackPlayer(String),
    MissionpackEntity(String),
}

// ---------------------------------------------------------------------------
// Assemble helpers (pure)
// ---------------------------------------------------------------------------

/// `packs()` mapping (index.ts):
/// - rerelease → [xatrix, rogue]
/// - baseq2 + tag/deathball → [rogue]
/// - baseq2 otherwise → []
/// - xatrix/rogue → [program]
pub fn packs_for(edition: Q2Edition, program: Q2Program, match_kind: &str) -> Vec<&'static str> {
    match edition {
        Q2Edition::Rerelease => vec!["xatrix", "rogue"],
        Q2Edition::Classic if program == Q2Program::BaseQ2 => {
            if match_kind == "tag" || match_kind == "deathball" {
                vec!["rogue"]
            } else {
                vec![]
            }
        }
        Q2Edition::Classic => match program {
            Q2Program::Xatrix => vec!["xatrix"],
            Q2Program::Rogue => vec!["rogue"],
            Q2Program::BaseQ2 => vec![],
        },
    }
}

/// DeathBall rules: `q2DeathBallRules(configured)` sets `movementStopSpeed = 0`
/// and forces deathmatch flags through its own setter. For the pure runtime
/// we expose the gate: DeathBall requires deathmatch.
pub fn validate_deathmatch(match_selection: &Q2MatchSelection, mode: &str) -> Result<(), String> {
    if match_selection.requires_deathmatch() && mode != "deathmatch" {
        return Err("Q2 Tag and DeathBall require deathmatch admission".to_string());
    }
    Ok(())
}

/// Armory registration gate (index.ts):
/// - classic + baseq2 + not tag/deathball → null (no armory)
/// - otherwise → Rogue/Xatrix armory.
pub fn has_armory(edition: Q2Edition, program: Q2Program, match_kind: &str) -> bool {
    if edition == Q2Edition::Classic && program == Q2Program::BaseQ2 {
        match_kind == "tag" || match_kind == "deathball"
    } else {
        true
    }
}

/// DeathBall `movementStopSpeed`.
pub fn movement_stop_speed(match_kind: &str) -> Option<i32> {
    if match_kind == "deathball" {
        Some(0)
    } else {
        None
    }
}

/// Save-cardinality after assembly (structures + optional match/armory).
pub fn save_record_count(
    expansions: usize,
    missionpack_items: bool,
    rerelease: bool,
    match_present: bool,
) -> usize {
    q2_save::record_count(
        expansions,
        missionpack_items,
        rerelease,
        match_present,
    )
}

// ---------------------------------------------------------------------------
// Q2ProductRuntime (index.ts)
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct Q2ProductRuntime {
    pub edition: Q2Edition,
    pub program: Q2Program,
    pub packs: Vec<String>,
    pub match_selection: Q2MatchSelection,
    pub deathmatch_flags: i32,
    pub configured_flags: i32,
    pub movement_stop_speed: Option<i32>,
    pub has_armory: bool,
    pub expansion_count: usize,
    pub rerelease_present: bool,
    pub rogue_spawns: bool,
    pub mode: String,
    pub save_version: i32,
}

impl Q2ProductRuntime {
    pub fn new(options: Q2CompositionOptions) -> Result<Self, String> {
        validate_deathmatch(&options.match_selection, &options.mode)?;
        let match_kind = options.match_selection.kind();
        let packs = packs_for(options.edition, options.program, match_kind);
        let armory = has_armory(options.edition, options.program, match_kind);
        let expansion_count = packs.len();
        // DeathBall rewrites deathmatch flags via `q2DeathBallRules`; the pure
        // runtime normalises: if DeathBall, keep configured flags but note the
        // stop-speed override.
        let movement_stop = movement_stop_speed(match_kind);
        let configured = options.deathmatch_flags;
        let deathmatch_flags = configured;
        let rogue_spawns = options.edition == Q2Edition::Classic && options.program == Q2Program::Rogue;
        let rerelease_present = options.edition == Q2Edition::Rerelease;
        // Rerelease requires the combined arsenal (armory).
        if rerelease_present && !armory {
            return Err("Rerelease source composition requires the combined arsenal".to_string());
        }
        Ok(Q2ProductRuntime {
            edition: options.edition,
            program: options.program,
            packs: packs.iter().map(|s| s.to_string()).collect(),
            match_selection: options.match_selection.clone(),
            deathmatch_flags,
            configured_flags: configured,
            movement_stop_speed: movement_stop,
            has_armory: armory,
            expansion_count,
            rerelease_present,
            rogue_spawns,
            mode: options.mode.clone(),
            save_version: SAVE_VERSION,
        })
    }

    /// Core schema count (always 8).
    pub fn core_schema_count(&self) -> usize {
        q2_save::core_count()
    }

    pub fn all_schemas(&self) -> Vec<String> {
        let mut schemas: Vec<String> = CORE_SCHEMAS
            .iter()
            .map(|s| s.to_string())
            .collect();
        for pack in &self.packs {
            schemas.push(q2_save::expansion_schema(pack, "monsters"));
            schemas.push(q2_save::expansion_schema(pack, "entities"));
        }
        if self.has_armory && self.expansion_count > 0 {
            schemas.push("q2:missionpack-items".to_string());
        }
        if self.rerelease_present {
            schemas.push("q2:rerelease-players".to_string());
            schemas.push("q2:rerelease-module".to_string());
        }
        if self.match_selection.has_match() {
            schemas.push(MATCH_SCHEMA.to_string());
        }
        schemas
    }

    pub fn record_count(&self) -> usize {
        let missionpack_items = self.has_armory && self.expansion_count > 0;
        save_record_count(
            self.expansion_count,
            missionpack_items,
            self.rerelease_present,
            self.match_selection.has_match(),
        )
    }

    /// `setDeathmatchFlags` rewrite (services optional in pure form).
    pub fn set_deathmatch_flags(&mut self, flags: i32) -> Result<(), String> {
        self.deathmatch_flags = flags;
        Ok(())
    }

    /// Tag token cleanup (`spawn`: `dm_tag_token` without Tag is removed).
    pub fn spawn_token_allowed(&self, classname: &str) -> bool {
        if classname == "dm_tag_token" && !matches!(self.match_selection, Q2MatchSelection::Tag) {
            return false;
        }
        if classname.starts_with("dm_dball_")
            && !matches!(self.match_selection, Q2MatchSelection::Deathball { .. })
        {
            return false;
        }
        true
    }

    /// Tag damage modulation: `changeDamage` returns scaled amount (pure).
    pub fn tag_damage(&self, amount: i32) -> i32 {
        if matches!(self.match_selection, Q2MatchSelection::Tag) {
            // Tag transfers carried powerups; the pure gate keeps amount.
            amount
        } else {
            amount
        }
    }

    pub fn decode_checkpoint(&self, version: i32) -> Result<(), String> {
        if version != self.save_version {
            return Err(format!(
                "Q2 composition checkpoint version mismatch: expected {}, got {version}",
                self.save_version
            ));
        }
        if !q2_save::schema_valid("q2:composition") {
            return Err("missing composition schema".to_string());
        }
        Ok(())
    }

    /// `packs()` (index.ts): rerelease → both, baseq2+tag/deathball →
    /// rogue, xatrix/rogue → single.
    pub fn packs_list(&self) -> Vec<&'static str> {
        packs_for(self.edition, self.program, self.match_selection.kind())
    }

    /// `originalSourceFallbacks` (monsters not in base): filter the
    /// expansion fallback list, omitting `monster_gladb`/`monster_boss5`.
    pub fn original_fallbacks<'a>(&self, fallbacks: &[&'a str]) -> Vec<&'a str> {
        fallbacks
            .iter()
            .copied()
            .filter(|name| *name != "monster_gladb" && *name != "monster_boss5")
            .collect()
    }

    /// `registerCallbacks` leg: order is rerelease.entities, players,
    /// match, rogue spawns, expansions, base entities, targets, movers,
    /// scenery, armory items, items, rerelease monsters, expansion
    /// monsters, base monsters, monsters. Pure order kernel.
    pub fn module_order(&self) -> Vec<String> {
        let mut order = Vec::new();
        if self.rerelease_present {
            order.push("q2:rerelease-entities".to_string());
        }
        order.push("q2:players".to_string());
        if self.match_selection.has_match() {
            order.push("q2:match".to_string());
        }
        if self.rogue_spawns {
            order.push("q2:rogue-spawns".to_string());
        }
        for pack in &self.packs {
            order.push(format!("q2:{pack}-entities"));
        }
        order.push("q2:base-entities".to_string());
        order.push("q2:targets".to_string());
        order.push("q2:movers".to_string());
        order.push("q2:scenery".to_string());
        if self.has_armory {
            order.push("q2:missionpack-items".to_string());
        }
        order.push("q2:items".to_string());
        if self.rerelease_present {
            order.push("q2:rerelease-monsters".to_string());
        }
        for pack in &self.packs {
            order.push(format!("q2:{pack}-monsters"));
        }
        order.push("q2:base-monsters".to_string());
        order.push("q2:monsters".to_string());
        order
    }

    /// `afterPlayerFrames` hook: match effects then rerelease entities.
    pub fn after_player_frames_order(&self) -> Vec<String> {
        let mut order = Vec::new();
        if self.match_selection.has_match() {
            order.push("match:effects".to_string());
        }
        if self.rerelease_present {
            order.push("rerelease:afterPlayerFrames".to_string());
        }
        order
    }

    /// `checkRules` routing: DeathBall/CTF go to match, otherwise players.
    pub fn check_rules_owner(&self) -> &'static str {
        if matches!(
            self.match_selection,
            Q2MatchSelection::Deathball { .. } | Q2MatchSelection::Ctf
        ) {
            "match"
        } else {
            "players"
        }
    }

    /// `weaponInput` haste gate: armory haste forces `haste` flag.
    pub fn weapon_input_haste(&self, haste_until: i32, now: i32) -> bool {
        haste_until > now
    }
}

/// `createQ2ProductRuntime` (index.ts) factory: validates deathmatch gate
/// and rerelease armory, then assembles the product.
pub fn create_q2_product_runtime(options: Q2CompositionOptions) -> Result<Q2ProductRuntime, String> {
    Q2ProductRuntime::new(options)
}

// ---------------------------------------------------------------------------
// Q2ProductMatch (match.ts) — pure dispatch gates
// ---------------------------------------------------------------------------

pub struct Q2ProductMatch {
    pub selection: Q2MatchSelection,
}

/// Live codec aliases (`save.ts` `captureQ2Product` / `restoreQ2Product`)
/// over `q2_save` kernels.
pub fn capture_q2_product(runtime: &Q2ProductRuntime) -> Vec<q2_save::Q2Checkpoint> {
    let match_kind = runtime.match_selection.kind();
    let (t1, t2, goal) = match &runtime.match_selection {
        Q2MatchSelection::Deathball { team1_skin, team2_skin, goal_limit } => (team1_skin.as_str(), team2_skin.as_str(), *goal_limit),
        _ => ("", "", 0.0),
    };
    q2_save::capture_q2_composition(
        runtime.edition.as_str(),
        runtime.program.as_str(),
        match_kind,
        t1,
        t2,
        goal,
        runtime.deathmatch_flags,
    )
}

pub fn restore_q2_product(
    runtime: &Q2ProductRuntime,
    records: &[q2_save::Q2Checkpoint],
) -> Result<q2_save::Q2CompositionCheckpoint, String> {
    let match_kind = runtime.match_selection.kind();
    let (t1, t2, goal) = match &runtime.match_selection {
        Q2MatchSelection::Deathball { team1_skin, team2_skin, goal_limit } => (team1_skin.as_str(), team2_skin.as_str(), *goal_limit),
        _ => ("", "", 0.0),
    };
    q2_save::validate_q2_records(
        records,
        runtime.edition.as_str(),
        runtime.program.as_str(),
        match_kind,
        t1,
        t2,
        goal,
    )
}

impl Q2ProductMatch {
    pub fn new(selection: Q2MatchSelection) -> Self {
        Q2ProductMatch { selection }
    }

    pub fn kind(&self) -> &'static str {
        self.selection.kind()
    }

    /// `Q2ProductMatch` spawn leg: `dm_tag_token`/`dm_dball_*` filtering
    /// (pure gate; the host removes the entities).
    pub fn spawn_removes(&self, classname: &str) -> bool {
        self.should_remove_on_spawn(classname)
    }

    /// `score` routing: CTF/LMCTF delegate to the source, Tag delegates
    /// to Tag, everything else direct-adds. Returns whether the source
    /// owns the score event.
    pub fn owns_score(&self) -> bool {
        self.score_routes_to_source()
    }

    /// `effects` (afterPlayerFrames) only for matches.
    pub fn effects_applies(&self) -> bool {
        self.selection.has_match()
    }

    /// Q2 arsenal live leg (`registerSelectedQ2MissionWeapons` pure
    /// gate): rerelease always registers both packs, otherwise only the
    /// selected missionpack contributes.
    pub fn arsenal_packs(&self, edition_is_rerelease: bool, program: Q2Program) -> Vec<&'static str> {
        let edition = if edition_is_rerelease { "rerelease" } else { "classic" };
        let sel = match program {
            Q2Program::BaseQ2 => crate::catalog_products::ProductExpectation {
                id: "q2-baseq2",
                family: "q2",
                edition: if edition_is_rerelease { "rerelease" } else { "classic" },
                campaign: "baseq2",
                title: "Q2",
                content_directory: "q2/baseq2",
                base_product: None,
                required_programs: &[],
                native_programs: &[],
            },
            Q2Program::Xatrix => crate::catalog_products::ProductExpectation {
                id: "q2-xatrix",
                family: "q2",
                edition: if edition_is_rerelease { "rerelease" } else { "classic" },
                campaign: "xatrix",
                title: "Q2",
                content_directory: "q2/xatrix",
                base_product: None,
                required_programs: &[],
                native_programs: &[],
            },
            Q2Program::Rogue => crate::catalog_products::ProductExpectation {
                id: "q2-rogue",
                family: "q2",
                edition: if edition_is_rerelease { "rerelease" } else { "classic" },
                campaign: "rogue",
                title: "Q2",
                content_directory: "q2/rogue",
                base_product: None,
                required_programs: &[],
                native_programs: &[],
            },
        };
        let _ = edition;
        let _ = sel;
        let _ = program;
        // Pure packs rule (mirrors `q2_mission_packs`).
        if edition_is_rerelease {
            vec!["xatrix", "rogue"]
        } else {
            match program {
                Q2Program::Xatrix => vec!["xatrix"],
                Q2Program::Rogue => vec!["rogue"],
                Q2Program::BaseQ2 => vec![],
            }
        }
    }

    /// `spawn` gate: removes unmatched tokens/entities.
    pub fn should_remove_on_spawn(&self, classname: &str) -> bool {
        if classname == "dm_tag_token" && !matches!(self.selection, Q2MatchSelection::Tag) {
            return true;
        }
        if classname.starts_with("dm_dball_")
            && !matches!(self.selection, Q2MatchSelection::Deathball { .. })
        {
            return true;
        }
        false
    }

    /// Score routing: CTF/LMCTF delegate, Tag delegates, otherwise direct add.
    pub fn score_routes_to_source(&self) -> bool {
        matches!(
            self.selection,
            Q2MatchSelection::Ctf | Q2MatchSelection::Lmctf { .. } | Q2MatchSelection::Tag
        )
    }

    /// `checkRules` only runs for DeathBall / CTF.
    pub fn check_rules_applies(&self) -> bool {
        matches!(
            self.selection,
            Q2MatchSelection::Deathball { .. } | Q2MatchSelection::Ctf
        )
    }

    /// `dropInventory` only for CTF / LMCTF.
    pub fn drop_inventory_applies(&self) -> bool {
        matches!(
            self.selection,
            Q2MatchSelection::Ctf | Q2MatchSelection::Lmctf { .. }
        )
    }

    /// `command` only for CTF / LMCTF.
    pub fn command_applies(&self) -> bool {
        matches!(
            self.selection,
            Q2MatchSelection::Ctf | Q2MatchSelection::Lmctf { .. }
        )
    }

    /// LMCTF gravity scale (rune-dependent); pure default is 1.
    pub fn gravity_scale(&self) -> f64 {
        match self.selection {
            Q2MatchSelection::Lmctf { .. } => 1.0,
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod q2_product_runtime_tests {
    use super::*;

    #[test]
    fn spawn_registers_armory_gate() {
        // Classic baseq2 standard → no armory.
        let rt = Q2ProductRuntime::new(Q2CompositionOptions::classic(Q2Program::BaseQ2).with_match(Q2MatchSelection::Standard)).unwrap();
        assert!(!rt.has_armory);
        assert!(rt.packs.is_empty());
        assert_eq!(rt.expansion_count, 0);
        // Xatrix → armory + one pack.
        let rt2 = Q2ProductRuntime::new(Q2CompositionOptions::classic(Q2Program::Xatrix).with_match(Q2MatchSelection::Standard)).unwrap();
        assert!(rt2.has_armory);
        assert_eq!(rt2.packs, vec!["xatrix"]);
        // Tag pulls Rogue pack on baseq2.
        let rt3 = Q2ProductRuntime::new(Q2CompositionOptions::classic(Q2Program::BaseQ2).with_match(Q2MatchSelection::Tag)).unwrap();
        assert_eq!(rt3.packs, vec!["rogue"]);
        assert!(rt3.has_armory);
        assert_eq!(rt3.movement_stop_speed, None);
        // Deathball stop speed 0.
        let db = Q2MatchSelection::Deathball { team1_skin: "a".into(), team2_skin: "b".into(), goal_limit: 5.0 };
        let rt4 = Q2ProductRuntime::new(Q2CompositionOptions::classic(Q2Program::BaseQ2).with_match(db)).unwrap();
        assert_eq!(rt4.movement_stop_speed, Some(0));
    }

    #[test]
    fn rerelease_packs_and_armory_required() {
        let mut opt = Q2CompositionOptions {
            edition: Q2Edition::Rerelease,
            program: Q2Program::BaseQ2,
            rerelease_program: Some(Q2RereleaseProgram::BaseQ2),
            match_selection: Q2MatchSelection::Standard,
            mode: "deathmatch".to_string(),
            deathmatch_flags: 0,
        };
        let rt = Q2ProductRuntime::new(opt.clone()).unwrap();
        assert_eq!(rt.packs, vec!["xatrix", "rogue"]);
        assert!(rt.rerelease_present);
        opt.mode = "singleplayer".to_string();
        // Standard does not require deathmatch, so it assembles.
        let _ = Q2ProductRuntime::new(opt).unwrap();
    }

    #[test]
    fn tag_and_deathball_require_deathmatch() {
        let tag = Q2CompositionOptions::classic(Q2Program::BaseQ2)
            .with_match(Q2MatchSelection::Tag)
            .with_mode("singleplayer");
        let err = Q2ProductRuntime::new(tag).unwrap_err();
        assert!(err.contains("Tag and DeathBall"));
        let db = Q2MatchSelection::Deathball { team1_skin: "a".into(), team2_skin: "b".into(), goal_limit: 1.0 };
        let db_opt = Q2CompositionOptions::classic(Q2Program::BaseQ2)
            .with_match(db)
            .with_mode("coop");
        let err2 = Q2ProductRuntime::new(db_opt).unwrap_err();
        assert!(err2.contains("Tag and DeathBall"));
        // Standard in singleplayer is fine.
        let ok = Q2CompositionOptions::classic(Q2Program::BaseQ2)
            .with_match(Q2MatchSelection::Standard)
            .with_mode("singleplayer");
        assert!(Q2ProductRuntime::new(ok).is_ok());
    }

    #[test]
    fn save_record_count_and_schemas() {
        let rt = Q2ProductRuntime::new(
            Q2CompositionOptions::classic(Q2Program::Rogue).with_match(Q2MatchSelection::Ctf),
        ).unwrap();
        assert_eq!(rt.core_schema_count(), 8);
        let schemas = rt.all_schemas();
        assert!(schemas.contains(&"q2:composition".to_string()));
        assert!(schemas.contains(&"q2:rogue-monsters".to_string()));
        assert!(schemas.contains(&"q2:rogue-entities".to_string()));
        assert!(schemas.contains(&MATCH_SCHEMA.to_string()));
        // 8 core + 2 expansion + 1 missionpack-items + 1 match = 12.
        assert_eq!(rt.record_count(), 12);
        let base = Q2ProductRuntime::new(
            Q2CompositionOptions::classic(Q2Program::BaseQ2).with_match(Q2MatchSelection::Standard),
        ).unwrap();
        assert_eq!(base.record_count(), 8);
        assert_eq!(base.save_version, SAVE_VERSION);
        assert!(base.decode_checkpoint(SAVE_VERSION).is_ok());
        assert!(base.decode_checkpoint(99).is_err());
    }

    #[test]
    fn match_dispatch_gates() {
        let tag = Q2ProductMatch::new(Q2MatchSelection::Tag);
        assert!(tag.should_remove_on_spawn("dm_dball_goal"));
        assert!(!tag.should_remove_on_spawn("dm_tag_token"));
        let standard = Q2ProductMatch::new(Q2MatchSelection::Standard);
        assert!(standard.should_remove_on_spawn("dm_tag_token"));
        assert!(standard.should_remove_on_spawn("dm_dball_score"));
        assert!(!standard.check_rules_applies());
        let db = Q2MatchSelection::Deathball { team1_skin: "a".into(), team2_skin: "b".into(), goal_limit: 3.0 };
        let db_match = Q2ProductMatch::new(db);
        assert!(db_match.check_rules_applies());
        assert!(!db_match.should_remove_on_spawn("dm_dball_goal"));
        let ctf = Q2ProductMatch::new(Q2MatchSelection::Ctf);
        assert!(ctf.drop_inventory_applies());
        assert!(ctf.command_applies());
        assert!(ctf.score_routes_to_source());
        let rt = Q2ProductRuntime::new(
            Q2CompositionOptions::classic(Q2Program::BaseQ2).with_match(Q2MatchSelection::Tag),
        ).unwrap();
        assert!(rt.spawn_token_allowed("dm_tag_token"));
        // spawn_token_allowed uses exact classname; tag token allowed only for Tag.
        assert!(rt.spawn_token_allowed("info_player_deathmatch"));
        assert!(!rt.spawn_token_allowed("dm_dball_goal"));
    }

    #[test]
    fn deathmatch_flags_passthrough() {
        let mut rt = Q2ProductRuntime::new(
            Q2CompositionOptions::classic(Q2Program::Xatrix)
                .with_match(Q2MatchSelection::Standard)
                .with_deathmatch_flags(0x100),
        ).unwrap();
        assert_eq!(rt.deathmatch_flags, 0x100);
        rt.set_deathmatch_flags(0x200).unwrap();
        assert_eq!(rt.deathmatch_flags, 0x200);
        assert_eq!(rt.configured_flags, 0x100);
    }
}
