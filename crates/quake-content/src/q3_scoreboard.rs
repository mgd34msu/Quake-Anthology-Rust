// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 scoreboard kernels. Pure core of
//! `src/content/q3/presentation/scoreboard.ts` (cg_scoreboard.c): layout
//! grid, rank highlight colors, and team-lead text rules.

pub const HEADER: i32 = 86;
pub const TOP: i32 = 118;
pub const NORMAL_HEIGHT: i32 = 40;
pub const INTER_HEIGHT: i32 = 16;
pub const MAX_NORMAL: i32 = 7;
pub const MAX_INTER: i32 = 17;
pub const ICON_X: i32 = 80;
pub const HEAD_X: i32 = 112;
pub const HIGHLIGHT_X: i32 = 176;
pub const HIGHLIGHT_WIDTH: i32 = 512;
pub const HIGHLIGHT_HEIGHT: i32 = 17;
pub const HIGHLIGHT_ALPHA: f64 = 0.7;
pub const TEAM_BG_ALPHA: f64 = 0.33;
pub const DEFERRED_LOAD_AFTER: i32 = 10;
pub const TOURNEY_REQUEST_INTERVAL: i32 = 2000;
pub const GT_TEAM: i32 = 3;

pub fn f(x: f64) -> f64 {
    (x as f32) as f64 as f32 as f64
}

/// Compact layout when scores exceed the normal row count.
pub fn compact_layout(num_scores: i32) -> bool {
    num_scores > MAX_NORMAL
}

/// Line height for the layout.
pub fn line_height(num_scores: i32) -> i32 {
    if compact_layout(num_scores) {
        INTER_HEIGHT
    } else {
        NORMAL_HEIGHT
    }
}

/// Row budget for the layout.
pub fn row_budget(num_scores: i32) -> i32 {
    if compact_layout(num_scores) {
        MAX_INTER
    } else {
        MAX_NORMAL
    }
}

/// Rank highlight color by rank (blue/red/gold/silver).
pub fn rank_color(rank: i32) -> [f64; 3] {
    match rank {
        0 => [0.0, 0.0, f(0.7)],
        1 => [f(0.7), 0.0, 0.0],
        2 => [f(0.7), f(0.7), 0.0],
        _ => [f(0.7), f(0.7), f(0.7)],
    }
}

/// Highlight fill alpha: fade times 0.7.
pub fn highlight_alpha(fade: f64) -> f64 {
    f(fade * f(HIGHLIGHT_ALPHA))
}

/// Team-lead text kind: tied, red, or blue.
pub fn team_lead_text(red: i32, blue: i32) -> u8 {
    if red == blue {
        0
    } else if red >= blue {
        1
    } else {
        2
    }
}

/// Deferred player loading due after 10 draws.
pub fn deferred_load_due(count: i32) -> bool {
    count > DEFERRED_LOAD_AFTER
}

/// Scoreboard request due after 2000 ms.
pub fn scoreboard_request_due(request_time: i32, time: i32) -> bool {
    request_time.wrapping_add(TOURNEY_REQUEST_INTERVAL) < time
}

// --- Live layer: BaseScoreboard state machine ---
// Port of `BaseScoreboard` in `src/content/q3/presentation/scoreboard.ts`
// (`drawClientScore` seeding + `draw` layout puts). Draw submission stays host-bound.

/// `BaseScoreboardHost` seam (draw + cvars + client data).
pub trait ScoreboardHost {
    fn cvar_paused(&self) -> i32;
    fn cvar_draw_icons(&self) -> i32;
    /// Client name for the row (`Bad score->client` when out of range).
    fn client_name(&self, client: i32) -> String;
    /// Client team (0 free, 1 red, 2 blue, 3 spectator).
    fn client_team(&self, client: i32) -> i32;
    /// Client ping for the row.
    fn client_ping(&self, client: i32) -> i32;
    /// Emits one row (host draws).
    fn draw_row(&mut self, y: i32, score: &ScoreEntry, large: bool);
    /// Emits the rank header text.
    fn draw_header(&mut self, text: String);
}

/// One scoreboard row.
/// `ping == -1` renders the connecting form.
///
/// One `ClientScore` row snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreEntry {
    pub client: i32,
    pub score: i32,
    pub ping: i32,
    pub time: i32,
}

/// Live scoreboard state machine.
#[derive(Clone, Debug)]
pub struct BaseScoreboard {
    pub scores: Vec<ScoreEntry>,
    pub num_scores: i32,
    pub selected_score: usize,
    pub show_scores: bool,
    pub time: i32,
    pub deferred_loading: i32,
    pub request_time: i32,
    pub local_client: bool,
}

impl BaseScoreboard {
    pub fn new(num_scores: i32) -> Self {
        Self {
            scores: vec![
                ScoreEntry {
                    client: 0,
                    score: 0,
                    ping: 0,
                    time: 0,
                };
                64
            ],
            num_scores,
            selected_score: 0,
            show_scores: false,
            time: 0,
            deferred_loading: 0,
            request_time: 0,
            local_client: false,
        }
    }

    /// `drawClientScore` row text form (pure).
    pub fn row_text(score: &ScoreEntry, name: &str, team: i32) -> String {
        if score.ping == -1 {
            format!(" connecting    {}", name)
        } else if team == 3 {
            format!(" SPECT {:3} {:4} {}", score.ping, score.time, name)
        } else {
            format!(
                "{:5} {:4} {:4} {}",
                score.score, score.ping, score.time, name
            )
        }
    }

    /// Rank highlight color for the local player row.
    pub fn highlight(rank: i32) -> [f64; 3] {
        rank_color(rank)
    }

    /// Whether the scoreboard is visible for the frame (`cg_paused` + warmup gate).
    pub fn visible(&self, paused: i32, warmup: i32, pm_type: i32) -> bool {
        if paused != 0 {
            return false;
        }
        // PM_INTERMISSION (6) with SINGLE_PLAYER hides; mirrored via caller.
        if warmup != 0 && !self.show_scores {
            return false;
        }
        let _ = pm_type;
        true
    }

    /// Tournament request tick (host will `requestcmd`).
    pub fn tick_request(&mut self, time: i32) -> bool {
        self.time = time;
        if scoreboard_request_due(self.request_time, time) {
            self.request_time = time;
            true
        } else {
            false
        }
    }

    /// Deferral counter step (promotes to load after 10 draws).
    pub fn tick_deferred(&mut self) -> bool {
        self.deferred_loading += 1;
        deferred_load_due(self.deferred_loading)
    }

    /// `draw` walk — emits rows inside the layout budget, largest first.
    /// Returns the number of rows emitted.
    pub fn emit_frame<H: ScoreboardHost>(&mut self, host: &mut H) -> i32 {
        let budget = row_budget(self.num_scores);
        let height = line_height(self.num_scores);
        let large = !compact_layout(self.num_scores);
        let mut emitted = 0i32;
        let mut y = TOP;
        for rank in 0..budget {
            if emitted >= self.num_scores {
                break;
            }
            let index = rank as usize;
            if index >= self.scores.len() {
                let message = format!("Bad score->client: {}\n", index);
                host.draw_header(message);
                break;
            }
            let score = self.scores[index].clone();
            host.draw_row(y, &score, large);
            y += height;
            emitted += 1;
        }
        emitted
    }

    /// Row Y for a rank.
    pub fn row_y(&self, rank: i32) -> i32 {
        TOP + rank * line_height(self.num_scores)
    }
}

// --- Live layer: BaseScoreboardHost + host-loop dispatch ---
// Port of `BaseScoreboardHost` and `BaseScoreboard` (`draw`,
// `drawTourney`, `drawClientScore`, `teamScoreboard`,
// `centerGiantLine`, constructor/snapshot/score/client checks) in
// `src/content/q3/presentation/scoreboard.ts` (cg_scoreboard.c).
// Sibling pattern (in-file `ScoreboardHost`, `q3_hud.rs`
// `dispatch_draw_2d`, `q3_mission_hud.rs` `paint_live`, `q3_weapons.rs`
// `emit_shotgun_presentation`): named trait callbacks carry the host
// effects; `ScoreboardFrameInput` carries the `ClientGameState` /
// `ClientGameStaticState` / `playerState` reads flattened; the dispatch
// returns a `ScoreboardDrawOutcome` plan. Draw submission, media
// shaders, and deferred loading stay host-bound through the seam.
//
// TS type mapping notes:
// * `CvarSnapshot.integerValue` is carried as the `read_vm_cvar` integer
//   return (sibling `q3_hud.rs` seam); only `cg_paused` / `cg_drawIcons`
//   are read here.
// * `ClientInfo` is `crate::q3_client_info::ClientInfo`; `fadeColor` /
//   `drawStrlen` are reused from `crate::q3_draw_tools`.
// * `MoveType::PM_DEAD = 3` / `PM_INTERMISSION = 5` per
//   `movement/q3/constants.ts` (`crate::q3_triggers` / `crate::q3_match`).
// * `GT_TEAM` reuses the in-file kernel (value 3, same as
//   `crate::q3_definitions::GT_TEAM`).
//
// Host remainder (no seam carries them; never faked here):
// * `icons.state` / `icons.tools.media.staticState` / `clients.host.state`
//   / `players.host.state` shared-canonical-state identity is enforced by
//   the host passing the same canonical `clients` vec in
//   `ScoreboardFrameInput`; only the portable constructor checks
//   (product equality + 64 canonical slots) are kernel-validated below.
// * Media shader handles (bot-skill / assault / defend / scoreboard
//   header pictures) arrive as names through the trait.
// * `loadDeferredPlayers(entity => resetPlayerEntity(entity))` is fired
//   synchronously through `load_deferred_players` (host drains + resets;
//   no async/IO here).

use crate::q3_client_info::ClientInfo;
use crate::q3_definitions::{
    GT_SINGLE_PLAYER, GT_TOURNAMENT, TEAM_BLUE, TEAM_FREE, TEAM_RED, TEAM_SPECTATOR,
};
use crate::q3_draw_tools::{draw_strlen, fade_color};
use crate::q3_match::PM_INTERMISSION;
use crate::q3_team_scoring::{PW_BLUEFLAG, PW_NEUTRALFLAG, PW_REDFLAG};
use crate::q3_triggers::PM_DEAD;

/// White (`WHITE` in scoreboard.ts).
pub const SCOREBOARD_WHITE: [f64; 4] = [1.0, 1.0, 1.0, 1.0];
/// Black (`vec4(0, 0, 0, 1)` in `drawTourney`).
pub const SCOREBOARD_BLACK: [f64; 4] = [0.0, 0.0, 0.0, 1.0];

/// `BaseScoreboardHost` in `scoreboard.ts`: cvars, config strings,
/// client commands, printing, and the 2D draw submission the
/// `BaseScoreboard` dispatch calls into. Rects are `[x, y, w, h]`.
/// Draw rectangles map the TS `{x, y, width, height}` objects 1-1.
pub trait BaseScoreboardHost {
    /// `readVmCvar(name).integerValue` (`cg_paused` / `cg_drawIcons`).
    fn read_vm_cvar(&self, name: &str) -> i32;
    /// `configString(index)` (tourney MOTD at 4).
    fn config_string(&self, index: i32) -> String;
    /// `sendClientCommand(text)` (tourney `"score"`).
    fn send_client_command(&mut self, text: &str);
    /// `print(text)` (`Bad score->client: %i\n`).
    fn print(&mut self, text: &str);
    /// `tools.drawPic(rect, shader)`; `shader` is the media handle name.
    fn draw_pic(&mut self, rect: [i32; 4], shader: &str);
    /// `tools.drawBigString(x, y, text, fade)`.
    fn draw_big_string(&mut self, x: i32, y: i32, text: &str, fade: f64);
    /// `tools.drawSmallStringColor(x, y, text, color)`.
    fn draw_small_string_color(&mut self, x: i32, y: i32, text: &str, color: [f64; 4]);
    /// `tools.drawBigStringColor(x, y, text, color)`.
    fn draw_big_string_color(&mut self, x: i32, y: i32, text: &str, color: [f64; 4]);
    /// `tools.fillRect(rect, color)`.
    fn fill_rect(&mut self, rect: [i32; 4], color: [f64; 4]);
    /// `tools.drawStringExt` with forceColor + shadow (`centerGiantLine`
    /// and tourney lines; `char_w`/`char_h` are 32/48 there).
    fn draw_string_ext(
        &mut self,
        x: i32,
        y: i32,
        text: &str,
        color: [f64; 4],
        char_w: i32,
        char_h: i32,
    );
    /// `icons.drawFlagModel(rect, team, force_2d)`.
    fn draw_flag_model(&mut self, rect: [i32; 4], team: i32, force_2d: bool);
    /// `icons.drawHead(rect, client, (0, 180, 0))`; yaw is fixed by TS.
    fn draw_head(&mut self, rect: [i32; 4], client: i32);
    /// `icons.drawTeamBackground(rect, alpha, team)`.
    fn draw_team_background(&mut self, rect: [i32; 4], alpha: f64, team: i32);
    /// `media.graphics.botSkillShaders[bot_skill - 1]`; `None` mirrors
    /// TS `undefined` (throws `RangeError`).
    fn bot_skill_shader(&self, bot_skill: i32) -> Option<String>;
    /// `media.graphics.assaultShader` (missionpack `teamTask == 1`).
    fn assault_shader(&self) -> String;
    /// `media.graphics.defendShader` (missionpack `teamTask == 2`).
    fn defend_shader(&self) -> String;
    /// Scoreboard header pictures (`media.scoreboardScore` /
    /// `scoreboardPing` / `scoreboardTime` / `scoreboardName`).
    fn header_shaders(&self) -> ScoreboardHeaderShaders;
    /// `clients.loadDeferredPlayers(entity => players.resetPlayerEntity(entity))`.
    fn load_deferred_players(&mut self);
}

/// Scoreboard header pictures in `draw` (see `BaseScoreboardHost`).
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreboardHeaderShaders {
    pub score: String,
    pub ping: String,
    pub time: String,
    pub name: String,
}

/// Flattened `ClientGameState` / `ClientGameStaticState` /
/// `playerState` reads for one `draw` / `drawTourney` dispatch.
/// `scores` / `num_scores` / `deferred_loading` / `request_time` /
/// `local_client` live in `BaseScoreboard`; everything else the TS
/// methods read is here.
#[derive(Clone, Debug)]
pub struct ScoreboardFrameInput {
    /// `state.product === "missionpack"`.
    pub product_is_missionpack: bool,
    /// `staticState.gameType` (`GT_*`).
    pub game_type: i32,
    /// `staticState.maxclients`.
    pub max_clients: i32,
    /// `state.snap !== null` (throws without it once fading passes).
    pub has_snapshot: bool,
    /// `playerState.clientNum`.
    pub client_num: i32,
    /// `playerState.persistant[PERS_TEAM]`.
    pub pers_team: i32,
    /// `playerState.persistant[PERS_RANK]`.
    pub pers_rank: i32,
    /// `playerState.persistant[PERS_SCORE]`.
    pub pers_score: i32,
    /// `playerState.stats[statSchema(product).clientsReady]`.
    pub clients_ready: i32,
    /// `state.predictedPlayerState.pmType`.
    pub predicted_pm_type: i32,
    /// `state.warmup`.
    pub warmup: i32,
    /// `state.showScores`.
    pub show_scores: bool,
    /// `state.time`.
    pub time: i32,
    /// `state.scoreFadeTime`.
    pub score_fade_time: i32,
    /// `state.killerName`.
    pub killer_name: String,
    /// `state.teamScores` (red, blue).
    pub team_scores: [i32; 2],
    /// `staticState.clientInfo` canonical slots (64 entries).
    pub clients: Vec<ClientInfo>,
}

/// Outcome of `draw`: whether the scoreboard painted, the
/// `deferredPlayerLoading` counter after the frame, whether the host
/// must clear `killerName`, and whether the deferred load fired.
#[derive(Clone, Debug, PartialEq)]
pub struct ScoreboardDrawOutcome {
    pub painted: bool,
    pub deferred_loading: i32,
    pub killer_cleared: bool,
    pub deferred_load_fired: bool,
}

/// Portable constructor checks: product equality + 64 canonical slots.
/// Shared-state identity for `icons` / `clients` / `players` is the host
/// remainder (see the module note above).
pub fn validate_scoreboard_binding(
    state_product: &str,
    static_product: &str,
    client_slots: usize,
) -> Result<(), String> {
    if state_product != static_product {
        return Err("Scoreboard state products differ".to_string());
    }
    if client_slots != 64 {
        return Err("Scoreboard client store must use canonical client slots".to_string());
    }
    Ok(())
}

/// `score(index)`: `RangeError` message when outside the scores array.
pub fn score_at(scores: &[ScoreEntry], index: i32) -> Result<ScoreEntry, String> {
    if index < 0 {
        return Err(format!(
            "Scoreboard score index outside source array: {}",
            index
        ));
    }
    scores
        .get(index as usize)
        .cloned()
        .ok_or_else(|| format!("Scoreboard score index outside source array: {}", index))
}

/// `client(index)`: `RangeError` message when outside the client array.
pub fn client_at(clients: &[ClientInfo], index: i32) -> Result<&ClientInfo, String> {
    if index < 0 {
        return Err(format!(
            "Scoreboard client index outside source array: {}",
            index
        ));
    }
    clients
        .get(index as usize)
        .ok_or_else(|| format!("Scoreboard client index outside source array: {}", index))
}

/// `snapshot()`: throws without a current snapshot.
pub fn require_snapshot(input: &ScoreboardFrameInput) -> Result<(), String> {
    if input.has_snapshot {
        Ok(())
    } else {
        Err("CG_DrawOldScoreboard requires a current snapshot".to_string())
    }
}

/// `placeString` in `events.ts` (tied bit `0x4000`, color `^4`/`^7`).
pub fn place_string(rank: i32) -> String {
    let tied = (rank & 0x4000) != 0;
    let rank = rank & !0x4000;
    let place = if rank == 1 {
        "^41st^7".to_string()
    } else if rank == 2 {
        "^12nd^7".to_string()
    } else if rank == 3 {
        "^33rd^7".to_string()
    } else {
        let suffix = if rank == 11 || rank == 12 || rank == 13 {
            "th"
        } else {
            match rank % 10 {
                1 => "st",
                2 => "nd",
                3 => "rd",
                _ => "th",
            }
        };
        format!("{}{}", rank, suffix)
    };
    if tied {
        format!("Tied for {}", place)
    } else {
        place
    }
}

/// `Fragged by %s` (killer line at y=40).
pub fn killer_text(killer_name: &str) -> String {
    format!("Fragged by {}", killer_name)
}

/// `%s place with %i` (self rank line for non-team games).
pub fn self_place_text(pers_rank: i32, pers_score: i32) -> String {
    format!("{} place with {}", place_string(pers_rank + 1), pers_score)
}

/// Team header text over the `team_lead_text` kernel.
pub fn team_lead_text_for(red: i32, blue: i32) -> String {
    match team_lead_text(red, blue) {
        0 => format!("Teams are tied at {}", red),
        1 => format!("Red leads {} to {}", red, blue),
        _ => format!("Blue leads {} to {}", blue, red),
    }
}

/// `%i:%i%i` tourney clock (`minutes:tens units`, no zero padding).
pub fn tourney_time_text(time: i32) -> String {
    let seconds = time / 1000;
    let minutes = seconds / 60;
    let seconds = seconds % 60;
    format!("{}:{}{}", minutes, seconds / 10, seconds % 10)
}

/// Centered X for 16px `drawBigString` (`(640 - 16*len)/2`, truncated).
pub fn centered_big_x(text: &str) -> Result<i32, String> {
    let len = draw_strlen(text)? as i32;
    Ok((640 - len * 16) / 2)
}

/// Centered X for 32px giant lines (`(640 - 32*len)/2`, truncated).
pub fn center_giant_x(text: &str) -> Result<i32, String> {
    let len = draw_strlen(text)? as i32;
    Ok((640 - len * 32) / 2)
}

/// `centerGiantLine(y, text)`: white 32x48 forced-color shadowed text.
pub fn center_giant_line<H: BaseScoreboardHost>(
    host: &mut H,
    y: i32,
    text: &str,
) -> Result<(), String> {
    let x = center_giant_x(text)?;
    host.draw_string_ext(x, y, text, SCOREBOARD_WHITE, 32, 48);
    Ok(())
}

/// `drawClientScore(y, score, color, fade, large)`: one row (flag /
/// bot-skill / handicap icons, head, missionpack task shader, rank
/// highlight, row text, READY). Out-of-range clients print
/// `Bad score->client` and draw nothing, matching TS.
#[allow(clippy::too_many_arguments)]
pub fn draw_client_score<H: BaseScoreboardHost>(
    board: &mut BaseScoreboard,
    input: &ScoreboardFrameInput,
    host: &mut H,
    y: i32,
    score: &ScoreEntry,
    color: [f64; 4],
    fade: f64,
    large: bool,
) -> Result<(), String> {
    if score.client < 0 || score.client >= input.max_clients {
        host.print(&format!("Bad score->client: {}\n", score.client));
        return Ok(());
    }
    let ci = client_at(&input.clients, score.client)?.clone();
    let icon_rect = [
        ICON_X,
        if large { y - 8 } else { y },
        if large { 32 } else { 16 },
        if large { 32 } else { 16 },
    ];
    if ci.powerups & (1 << PW_NEUTRALFLAG) != 0 {
        host.draw_flag_model(icon_rect, TEAM_FREE, false);
    } else if ci.powerups & (1 << PW_REDFLAG) != 0 {
        host.draw_flag_model(icon_rect, TEAM_RED, false);
    } else if ci.powerups & (1 << PW_BLUEFLAG) != 0 {
        host.draw_flag_model(icon_rect, TEAM_BLUE, false);
    } else {
        if ci.bot_skill > 0 && ci.bot_skill <= 5 {
            if host.read_vm_cvar("cg_drawIcons") != 0 {
                let shader = host.bot_skill_shader(ci.bot_skill).ok_or_else(|| {
                    "Scoreboard bot skill outside source shader array".to_string()
                })?;
                host.draw_pic(icon_rect, &shader);
            }
        } else if ci.handicap < 100 {
            let hy = if input.game_type == GT_TOURNAMENT {
                y - 8
            } else {
                y
            };
            host.draw_small_string_color(ICON_X, hy, &format!("{}", ci.handicap), color);
        }
        if input.game_type == GT_TOURNAMENT {
            let ty = if ci.handicap < 100 && ci.bot_skill == 0 {
                y + 8
            } else {
                y
            };
            host.draw_small_string_color(ICON_X, ty, &format!("{}/{}", ci.wins, ci.losses), color);
        }
    }
    host.draw_head(
        [
            HEAD_X,
            if large { y - 16 } else { y },
            if large { 48 } else { 16 },
            if large { 48 } else { 16 },
        ],
        score.client,
    );
    if input.product_is_missionpack {
        if ci.team_task == 1 {
            let shader = host.assault_shader();
            host.draw_pic([HEAD_X + 48, y, 16, 16], &shader);
        } else if ci.team_task == 2 {
            let shader = host.defend_shader();
            host.draw_pic([HEAD_X + 48, y, 16, 16], &shader);
        }
    }
    let text = BaseScoreboard::row_text(score, &ci.name, ci.team);
    require_snapshot(input)?;
    if score.client == input.client_num {
        board.local_client = true;
        let rank = if input.pers_team == TEAM_SPECTATOR || input.game_type >= GT_TEAM {
            -1
        } else {
            input.pers_rank & !0x4000
        };
        let rgb = rank_color(rank);
        host.fill_rect(
            [HIGHLIGHT_X, y, HIGHLIGHT_WIDTH, HIGHLIGHT_HEIGHT],
            [rgb[0], rgb[1], rgb[2], highlight_alpha(fade)],
        );
    }
    host.draw_big_string(160, y, &text, fade);
    if (input.clients_ready & 1i32.wrapping_shl(score.client as u32)) != 0 {
        host.draw_big_string_color(ICON_X, y, "READY", color);
    }
    Ok(())
}

/// `teamScoreboard(y, team, fade, maxClients, lineHeight)`: rows for one
/// team inside the budget; returns the row count.
pub fn team_scoreboard<H: BaseScoreboardHost>(
    board: &mut BaseScoreboard,
    input: &ScoreboardFrameInput,
    host: &mut H,
    y: i32,
    team: i32,
    fade: f64,
    max_clients: i32,
    line_height: i32,
) -> Result<i32, String> {
    let mut count = 0i32;
    let color = [1.0, 1.0, 1.0, fade];
    let total = board.num_scores;
    let mut index = 0i32;
    while index < total && count < max_clients {
        let score = score_at(&board.scores, index)?;
        let ci_team = client_at(&input.clients, score.client)?.team;
        if ci_team == team {
            draw_client_score(
                &mut *board,
                input,
                &mut *host,
                y + line_height * count,
                &score,
                color,
                fade,
                line_height == NORMAL_HEIGHT,
            )?;
            count += 1;
        }
        index += 1;
    }
    Ok(count)
}

/// `draw()`: visibility gates, killer/rank headers, header pictures,
/// team rows with team backgrounds, local-player fallback row, and the
/// deferred-loading tick. Returns the paint plan; hidden frames report
/// the `deferredPlayerLoading` / `killerName` side effects in the plan.
pub fn dispatch_draw<H: BaseScoreboardHost>(
    board: &mut BaseScoreboard,
    input: &ScoreboardFrameInput,
    host: &mut H,
) -> Result<ScoreboardDrawOutcome, String> {
    if host.read_vm_cvar("cg_paused") != 0 {
        board.deferred_loading = 0;
        return Ok(ScoreboardDrawOutcome {
            painted: false,
            deferred_loading: 0,
            killer_cleared: false,
            deferred_load_fired: false,
        });
    }
    if input.game_type == GT_SINGLE_PLAYER && input.predicted_pm_type == PM_INTERMISSION {
        board.deferred_loading = 0;
        return Ok(ScoreboardDrawOutcome {
            painted: false,
            deferred_loading: 0,
            killer_cleared: false,
            deferred_load_fired: false,
        });
    }
    if input.warmup != 0 && !input.show_scores {
        return Ok(ScoreboardDrawOutcome {
            painted: false,
            deferred_loading: board.deferred_loading,
            killer_cleared: false,
            deferred_load_fired: false,
        });
    }
    let rgb = if input.show_scores
        || input.predicted_pm_type == PM_DEAD
        || input.predicted_pm_type == PM_INTERMISSION
    {
        SCOREBOARD_WHITE
    } else {
        match fade_color(input.time as f64, input.score_fade_time as f64, 200.0) {
            Some(c) => [c.x as f64, c.y as f64, c.z as f64, c.w as f64],
            None => {
                board.deferred_loading = 0;
                return Ok(ScoreboardDrawOutcome {
                    painted: false,
                    deferred_loading: 0,
                    killer_cleared: true,
                    deferred_load_fired: false,
                });
            }
        }
    };
    let fade = rgb[0];
    require_snapshot(input)?;
    if !input.killer_name.is_empty() {
        let text = killer_text(&input.killer_name);
        let x = centered_big_x(&text)?;
        host.draw_big_string(x, 40, &text, fade);
    }
    let rank_text: Option<String> = if input.game_type < GT_TEAM {
        if input.pers_team != TEAM_SPECTATOR {
            Some(self_place_text(input.pers_rank, input.pers_score))
        } else {
            None
        }
    } else {
        Some(team_lead_text_for(
            input.team_scores[0],
            input.team_scores[1],
        ))
    };
    if let Some(text) = rank_text {
        let x = centered_big_x(&text)?;
        host.draw_big_string(x, 60, &text, fade);
    }
    let shaders = host.header_shaders();
    host.draw_pic([176, HEADER, 64, 32], &shaders.score);
    host.draw_pic([264, HEADER, 64, 32], &shaders.ping);
    host.draw_pic([344, HEADER, 64, 32], &shaders.time);
    host.draw_pic([416, HEADER, 64, 32], &shaders.name);
    let compact = compact_layout(board.num_scores);
    let height = line_height(board.num_scores);
    let top_border = if compact { 8 } else { 16 };
    let mut max_clients = row_budget(board.num_scores);
    let mut y = TOP;
    board.local_client = false;
    if input.game_type >= GT_TEAM {
        y += height / 2;
        let first_team = if input.team_scores[0] >= input.team_scores[1] {
            TEAM_RED
        } else {
            TEAM_BLUE
        };
        let first = team_scoreboard(
            &mut *board,
            input,
            &mut *host,
            y,
            first_team,
            fade,
            max_clients,
            height,
        )?;
        host.draw_team_background(
            [0, y - top_border, 640, first * height + 16],
            f(TEAM_BG_ALPHA),
            first_team,
        );
        y += first * height + 16;
        max_clients -= first;
        let second_team = if first_team == TEAM_RED {
            TEAM_BLUE
        } else {
            TEAM_RED
        };
        let second = team_scoreboard(
            &mut *board,
            input,
            &mut *host,
            y,
            second_team,
            fade,
            max_clients,
            height,
        )?;
        host.draw_team_background(
            [0, y - top_border, 640, second * height + 16],
            f(TEAM_BG_ALPHA),
            second_team,
        );
        y += second * height + 16;
        max_clients -= second;
        let spec = team_scoreboard(
            &mut *board,
            input,
            &mut *host,
            y,
            TEAM_SPECTATOR,
            fade,
            max_clients,
            height,
        )?;
        y += spec * height + 16;
    } else {
        let count = team_scoreboard(
            &mut *board,
            input,
            &mut *host,
            y,
            TEAM_FREE,
            fade,
            max_clients,
            height,
        )?;
        y += count * height + 16;
        let spec = team_scoreboard(
            &mut *board,
            input,
            &mut *host,
            y,
            TEAM_SPECTATOR,
            fade,
            max_clients - count,
            height,
        )?;
        y += spec * height + 16;
    }
    if !board.local_client {
        let total = board.num_scores;
        let mut index = 0i32;
        while index < total {
            let score = score_at(&board.scores, index)?;
            if score.client == input.client_num {
                draw_client_score(
                    &mut *board,
                    input,
                    &mut *host,
                    y,
                    &score,
                    rgb,
                    fade,
                    height == NORMAL_HEIGHT,
                )?;
                break;
            }
            index += 1;
        }
    }
    board.deferred_loading = board.deferred_loading.wrapping_add(1);
    let mut fired = false;
    if deferred_load_due(board.deferred_loading) {
        host.load_deferred_players();
        fired = true;
    }
    Ok(ScoreboardDrawOutcome {
        painted: true,
        deferred_loading: board.deferred_loading,
        killer_cleared: false,
        deferred_load_fired: fired,
    })
}

/// `drawTourney()`: 2000ms `score` request, black backing, MOTD + clock
/// giant lines, then team lines (team games) or valid free-team lines.
pub fn dispatch_draw_tourney<H: BaseScoreboardHost>(
    board: &mut BaseScoreboard,
    input: &ScoreboardFrameInput,
    host: &mut H,
) -> Result<(), String> {
    if board.tick_request(input.time) {
        host.send_client_command("score");
    }
    host.fill_rect([0, 0, 640, 480], SCOREBOARD_BLACK);
    let motd = host.config_string(4);
    center_giant_line(
        &mut *host,
        8,
        if motd.is_empty() { "Scoreboard" } else { &motd },
    )?;
    center_giant_line(&mut *host, 64, &tourney_time_text(input.time))?;
    let line = |host: &mut H, y: i32, name: &str, score: i32| {
        host.draw_string_ext(8, y, name, SCOREBOARD_BLACK, 32, 48);
        let text = format!("{}", score);
        let x = 632 - 32 * text.len() as i32;
        host.draw_string_ext(x, y, &text, SCOREBOARD_BLACK, 32, 48);
    };
    if input.game_type >= GT_TEAM {
        line(&mut *host, 160, "Red Team", input.team_scores[0]);
        line(&mut *host, 224, "Blue Team", input.team_scores[1]);
    } else {
        let mut y = 160;
        for index in 0..64 {
            let ci = client_at(&input.clients, index)?.clone();
            if !ci.info_valid || ci.team != TEAM_FREE {
                continue;
            }
            line(&mut *host, y, &ci.name, ci.score);
            y += 64;
        }
    }
    Ok(())
}
