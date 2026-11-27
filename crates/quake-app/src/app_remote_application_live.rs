// NEEDS-LIB-REGISTRATION: pub mod app_remote_application_live; in crates/quake-app/src/lib.rs
// SPDX-License-Identifier: GPL-2.0-or-later
//! Remote application graphical legs.
//! Port of the graphical staging of
//! `src/app/bootstrap/remote-application.ts` (`RemoteApplication`:
//! `openSource` family/address/port derivation, seat and
//! content validation, renderer/transport/browser/configuration
//! staging order, `prepareVideoRestart` guest collection,
//! `finished`/`clientCommandsBlocked` gates, and the `run`
//! graphical loop) over the existing kernels in
//! [`crate::remote_application`] (state shell + unified session),
//! [`crate::bootstrap`] (video-restart decisions), and
//! [`crate::app_host_slice`] (`WindowHost`).
//!
//! Native clients, content mounts, and seat presentations stay
//! host-bound; this module owns the launch facts (family,
//! ports, validation, messages) and the headless graphical
//! loop over the window seam.
//!
//! The constructor family/source-handler derivation, the
//! `recordedSource` gates and completion prints, and the
//! `recordedOptions` / `openGtvBorrowed` option derivations
//! are ported below over [`crate::app_options`] and the
//! catalog kernels in `quake_content`; the retained native
//! presentations they wire stay host-bound.

use crate::app_host_slice::WindowHost;
use crate::app_options::{ApplicationOptions, MatchRules, NetworkConfig, Q2Protocol};
use crate::bootstrap::VideoRestartKind;
use quake_content::catalog_products::EXPECTED_PRODUCTS;
use quake_contracts::content::GameFamily;

// ---------------------------------------------------------------------------
// Family / address / port derivation (`openSource` in
// `remote-application.ts`).
// ---------------------------------------------------------------------------

/// Remote game family (`family` in `openSource`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteFamily {
    Q1,
    Q2,
    Q3,
}

impl RemoteFamily {
    /// TS family string (`q1` / `q2` / `q3`).
    pub fn name(self) -> &'static str {
        match self {
            RemoteFamily::Q1 => "q1",
            RemoteFamily::Q2 => "q2",
            RemoteFamily::Q3 => "q3",
        }
    }

    /// Launch family string (`qw` / `q1` / `q3` / `q2`).
    pub fn launch_name(self, qw: bool) -> &'static str {
        if qw {
            "qw"
        } else {
            self.name()
        }
    }
}

/// Family resolution: `family` drives provider matching and
/// ports, `qw` drives the QuakeWorld content and address legs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FamilyResolution {
    pub family: RemoteFamily,
    pub qw: bool,
}

/// Derive the remote family (`openSource` `selected`/`qw`/`q1`/`q3`
/// legs): `selected` is the recorded/GTV resource kind
/// (`q1`/`qw`/`q2`/`q3`; GTV is `q2`, recorded playback keeps
/// its resource kind, unified reads the product family);
/// without it the network kind decides (`qw-client`,
/// `q1-client`, `q3-client`, else Q2). `qw` keeps the Q1
/// family with the QW flag.
pub fn resolve_family(network_kind: &str, selected: Option<&str>) -> FamilyResolution {
    match selected {
        Some("qw") => FamilyResolution {
            family: RemoteFamily::Q1,
            qw: true,
        },
        Some("q1") => FamilyResolution {
            family: RemoteFamily::Q1,
            qw: false,
        },
        Some("q3") => FamilyResolution {
            family: RemoteFamily::Q3,
            qw: false,
        },
        Some("q2") => FamilyResolution {
            family: RemoteFamily::Q2,
            qw: false,
        },
        Some(_) => FamilyResolution {
            family: RemoteFamily::Q2,
            qw: false,
        },
        None => {
            let qw = network_kind == "qw-client";
            let q1 = network_kind == "q1-client" || qw;
            let q3 = network_kind == "q3-client";
            FamilyResolution {
                family: if q1 {
                    RemoteFamily::Q1
                } else if q3 {
                    RemoteFamily::Q3
                } else {
                    RemoteFamily::Q2
                },
                qw,
            }
        }
    }
}

/// Connect port (`resolveApplicationAddress` default in
/// `openSource`): unified 27960, qw 27500, q1 26000, q3 27960,
/// Q2 KEX 5069, else 27910.
pub fn remote_connect_port(resolution: &FamilyResolution, unified: bool, q2_kex: bool) -> u32 {
    if unified {
        27960
    } else if resolution.qw {
        27500
    } else if resolution.family == RemoteFamily::Q1 {
        26000
    } else if resolution.family == RemoteFamily::Q3 {
        27960
    } else if q2_kex {
        5069
    } else {
        27910
    }
}

/// `beforeFrame`/attach address gate (`resolveApplicationAddress`
/// host for remote: `::` on IPv6 listeners).
pub fn remote_bind_host(is_ipv6: bool) -> &'static str {
    if is_ipv6 {
        "::"
    } else {
        "0.0.0.0"
    }
}

/// Recorded playback needs the retained browser (`openSource`).
pub fn validate_recorded_launch(has_browser: bool) -> Result<(), String> {
    if !has_browser {
        return Err("Recorded playback requires the retained server browser".to_string());
    }
    Ok(())
}

/// Native address gate (`openSource`): a native connect needs a
/// selected family or a client network kind.
pub fn validate_native_address(
    selected_present: bool,
    q1: bool,
    q3: bool,
    network_kind: &str,
) -> Result<(), String> {
    if !selected_present && !q1 && !q3 && network_kind != "q2-client" {
        return Err("RemoteApplication requires a native connect address".to_string());
    }
    Ok(())
}

/// Q2 character gate (`openSource` native passes).
pub fn validate_q2_character(
    family: RemoteFamily,
    unified: bool,
    character_model: &str,
) -> Result<(), String> {
    if family != RemoteFamily::Q2 || unified {
        return Ok(());
    }
    if !["male", "female", "cyborg"].contains(&character_model) {
        return Err(
            "Remote Q2 character selection requires an installed male, female or cyborg player appearance"
                .to_string(),
        );
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Seat and content validation (`openSource` gates plus the
// `GraphicalApplication` seat wiring in `bootstrap.rs`).
// ---------------------------------------------------------------------------

/// Graphical seat gate (`openSource` seats leg): dedicated
/// launches never open graphic seats; native passes need
/// 1-4 seats with matching movement and character providers.
pub fn validate_graphical_seats(
    dedicated: bool,
    seats: i64,
    movement: &str,
    character: &str,
    family: RemoteFamily,
    unified: bool,
) -> Result<(), String> {
    let valid = !dedicated
        && (1..=4).contains(&seats)
        && (unified || (movement == family.name() && character == family.name()));
    if valid {
        Ok(())
    } else {
        Err(format!(
            "Native {} remote play requires one to four graphical seats with matching movement and character providers",
            family.name()
        ))
    }
}

/// Content gate (`openSource` product leg): the catalog product
/// must match the native protocol (family match, rerelease
/// edition only for Q2, live Q1 locked to the Q1 content id
/// unless the QW remote content matches, Q3 to its remote
/// content).
pub fn validate_remote_content(
    product_family: &str,
    product_edition: &str,
    product_id: &str,
    expected_q1: &str,
    remote_qw_product: Option<&str>,
    remote_q3_product: Option<&str>,
    resolution: &FamilyResolution,
    unified: bool,
    recording: bool,
) -> Result<(), String> {
    if unified {
        return Ok(());
    }
    let family = resolution.family;
    let qw = resolution.qw;
    let q1 = family == RemoteFamily::Q1;
    let q3 = family == RemoteFamily::Q3;
    let q1_ok = product_id == expected_q1
        || (qw && remote_qw_product.is_some_and(|expected| expected == product_id));
    let valid = product_family == family.name()
        && !(product_edition == "rerelease" && family != RemoteFamily::Q2)
        && !(!recording && q1 && !q1_ok)
        && !(q3 && remote_q3_product != Some(product_id));
    if valid {
        Ok(())
    } else {
        Err("Remote application requires content matching the selected native protocol".to_string())
    }
}

/// Expected native product for the mode (`expectedProducts` ids
/// in `openSource` content legs).
pub fn expected_native_product(q1: bool, q3: bool) -> &'static str {
    if q1 {
        "q1-classic-id1"
    } else if q3 {
        "q3-baseq3"
    } else {
        "q2-classic-baseq2"
    }
}

// ---------------------------------------------------------------------------
// Launch kinds and the connecting message (`RemoteLaunch` +
// `openSource` `host.print` in `remote-application.ts`).
// ---------------------------------------------------------------------------

/// Remote launch kind (`RemoteLaunch` in `remote-application.ts`).
#[derive(Clone, Debug, PartialEq)]
pub enum RemoteLaunch {
    /// Live connection (transport + address resolved).
    Live {
        unified: bool,
        family: RemoteFamily,
        qw: bool,
    },
    /// Recorded playback.
    Recorded {
        path: String,
        kind: String,
        timedemo: bool,
    },
    /// GTV spectating.
    Gtv { label: String },
}

/// `Missing remote address` gate (`openSource`).
pub fn validate_remote_address(recording: bool, address_present: bool) -> Result<(), String> {
    if !recording && !address_present {
        return Err("Missing remote address".to_string());
    }
    Ok(())
}

/// `Remote transport missing` gate (`openSource`).
pub fn validate_remote_transport(transport_present: bool) -> Result<(), String> {
    if !transport_present {
        return Err("Remote transport missing".to_string());
    }
    Ok(())
}

/// Connecting line (`host.print` at the end of `openSource`).
pub fn connect_message(launch: &RemoteLaunch, address_key: Option<&str>) -> String {
    match launch {
        RemoteLaunch::Live { qw, family, .. } => {
            let game = if *qw {
                "QuakeWorld"
            } else if *family == RemoteFamily::Q1 {
                "Quake"
            } else if *family == RemoteFamily::Q3 {
                "Quake III"
            } else {
                "Quake II"
            };
            format!("Connecting to {game} server {}.", address_key.unwrap_or(""))
        }
        RemoteLaunch::Recorded { path, .. } => format!("Playing {path}."),
        RemoteLaunch::Gtv { label } => format!("Watching GTV {label}."),
    }
}

// ---------------------------------------------------------------------------
// Constructor family and source wiring (`RemoteApplication`
// constructor in `remote-application.ts`): the launch family,
// the presentation family name, the queued source-command
// handlers, and the per-family owner gates. The retained
// presentations and client networks stay host-bound.
// ---------------------------------------------------------------------------

/// Launch family (`this.family` in the constructor): live
/// launches keep their family, GTV is Q2, recorded playback
/// reads the demo resource kind.
pub fn launch_family(launch: &RemoteLaunch) -> FamilyResolution {
    match launch {
        RemoteLaunch::Live { family, qw, .. } => FamilyResolution {
            family: *family,
            qw: *qw,
        },
        RemoteLaunch::Recorded { kind, .. } => resolve_family("", Some(kind)),
        RemoteLaunch::Gtv { .. } => FamilyResolution {
            family: RemoteFamily::Q2,
            qw: false,
        },
    }
}

/// Presentation family name (constructor `family` leg):
/// `q3` / `qw` / `nq` for NetQuake, else `q2`.
pub fn presentation_family(resolution: &FamilyResolution) -> &'static str {
    if resolution.qw {
        "qw"
    } else {
        match resolution.family {
            RemoteFamily::Q3 => "q3",
            RemoteFamily::Q1 => "nq",
            RemoteFamily::Q2 => "q2",
        }
    }
}

/// One queued source-command handler (`sourceHandlers` in
/// the constructor / `recordedSource`): `color` forwards the
/// invocation source, the rest queue without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceCommandHandler {
    pub name: &'static str,
    pub forwards_source: bool,
}

/// QuakeWorld source handlers (constructor `qw` leg):
/// `skins` and `allskins`, plus `color` with its source.
pub fn qw_source_handlers() -> [SourceCommandHandler; 3] {
    [
        SourceCommandHandler {
            name: "skins",
            forwards_source: false,
        },
        SourceCommandHandler {
            name: "allskins",
            forwards_source: false,
        },
        SourceCommandHandler {
            name: "color",
            forwards_source: true,
        },
    ]
}

/// Q2 recorded source handlers (`recordedSource` leg):
/// `follow` and `chase` queue against the recorded source.
pub fn q2_recorded_source_handlers() -> [SourceCommandHandler; 2] {
    [
        SourceCommandHandler {
            name: "follow",
            forwards_source: false,
        },
        SourceCommandHandler {
            name: "chase",
            forwards_source: false,
        },
    ]
}

/// Movement cvar owner (constructor `clientCommandOwner`
/// leg): a unified client reads the profile movement
/// registry, every other launch reads the source cvars.
pub fn movement_uses_profile(network_kind: &str) -> bool {
    network_kind == "unified-client"
}

/// Music controls owner (constructor leg): a borrowed
/// application shares the retained client's controls, an
/// owned one creates its own.
pub fn music_controls_borrowed(borrowed: bool) -> bool {
    borrowed
}

/// Q3 cvar owner gate (constructor Q3 leg).
pub fn validate_q3_cvar_owner(owner_present: bool) -> Result<(), String> {
    if !owner_present {
        return Err("Q3 remote requires its engine cvar owner".to_string());
    }
    Ok(())
}

/// Q3 live address gate (constructor Q3 leg): only IPv4
/// and IPX remotes are admitted.
pub fn validate_q3_live_address(address_kind: &str) -> Result<(), String> {
    if address_kind != "ipv4" && address_kind != "ipx" {
        return Err("Native Q3 remote requires IPv4".to_string());
    }
    Ok(())
}

/// Q2 download policy gate (constructor Q2 leg).
pub fn validate_q2_download_policy(policy_present: bool) -> Result<(), String> {
    if !policy_present {
        return Err("Q2 remote client has no download policy".to_string());
    }
    Ok(())
}

/// Primary input owner gate (constructor tail): the
/// profile must carry mouse settings for the primary seat.
pub fn validate_primary_input_owner(input_settings_present: bool) -> Result<(), String> {
    if !input_settings_present {
        return Err("Remote configuration has no primary input owner".to_string());
    }
    Ok(())
}

/// QW download gate (constructor QW `downloads` leg): a
/// request or receive before serverdata prepares the
/// receiver fails closed.
pub fn validate_qw_downloads(receiver_prepared: bool) -> Result<(), String> {
    if !receiver_prepared {
        return Err("QW download before serverdata".to_string());
    }
    Ok(())
}

/// Q3 download gate (constructor Q3 `downloads` leg).
pub fn validate_q3_download_owner(owner_present: bool) -> Result<(), String> {
    if !owner_present {
        return Err("Q3 download has no content owner".to_string());
    }
    Ok(())
}

/// Unified component-command gate (constructor unified
/// `sendComponentCommand` leg).
pub fn validate_unified_component_channel(unified_network: bool) -> Result<(), String> {
    if !unified_network {
        return Err("Component has no unified channel".to_string());
    }
    Ok(())
}

/// Unified model gate (constructor unified `model` leg):
/// a brush model resolves from the world; a keyed model
/// needs the published frontend.
pub fn validate_unified_model(brush_present: bool, frontend_present: bool) -> Result<(), String> {
    if !brush_present && !frontend_present {
        return Err("Unified model has no published content".to_string());
    }
    Ok(())
}

/// QuakeWorld address gate (`requireQwAddress`): IPX is
/// not a UDP transport.
pub fn require_qw_address(address_kind: &str) -> Result<(), String> {
    if address_kind == "ipx" {
        return Err("QuakeWorld requires UDP".to_string());
    }
    Ok(())
}

/// Q2 rerelease-family protocols (constructor Q2
/// `prepareServerData` and `recordedOptions` base legs):
/// rerelease and both KEX protocols select the rerelease
/// base product.
pub fn q2_rerelease_protocol(protocol_kind: &str) -> bool {
    matches!(protocol_kind, "q2-rerelease" | "q2-kex" | "q2-kex-demo")
}

/// Q2 remote content base for a protocol kind.
pub fn q2_remote_base(protocol_kind: &str) -> &'static str {
    if q2_rerelease_protocol(protocol_kind) {
        "q2-rerelease-baseq2"
    } else {
        "q2-classic-baseq2"
    }
}

// ---------------------------------------------------------------------------
// Recorded source (`recordedSource` in
// `remote-application.ts`): GTV binds the Q2 recorded
// presentation and returns before the command-owner gate;
// a recording needs the retained command owner. Completion
// prints the timedemo summary first, then the truncation
// notice.
// ---------------------------------------------------------------------------

/// Recorded source kind (`recordedSource` return legs).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedSourceKind {
    Gtv,
    Recorded,
}

/// Recorded-source gates in TS order: GTV requires the Q2
/// recorded presentation; a plain recording requires a
/// command owner.
pub fn validate_recorded_source(
    gtv: bool,
    q2_presentation: bool,
    has_command_owner: bool,
) -> Result<RecordedSourceKind, String> {
    if gtv {
        if !q2_presentation {
            return Err("GTV requires the Q2 recorded presentation".to_string());
        }
        return Ok(RecordedSourceKind::Gtv);
    }
    if !has_command_owner {
        return Err("Recording requires a command owner".to_string());
    }
    Ok(RecordedSourceKind::Recorded)
}

/// Completion prints (`RecordedRemoteSource` callback in
/// `recordedSource`): `demoTimingText` for a timedemo,
/// then the truncation notice for a truncated recording.
pub fn recorded_completion_messages(
    truncated: bool,
    timing: Option<(i64, f64)>,
    path: &str,
) -> Vec<String> {
    let mut messages = Vec::new();
    if let Some((frames, elapsed_ms)) = timing {
        messages.push(crate::scores::demo_timing_text(frames, elapsed_ms));
    }
    if truncated {
        messages.push(format!("Demo {path} is truncated.\n"));
    }
    messages
}

// ---------------------------------------------------------------------------
// Recorded and GTV option derivation (`recordedOptions` and
// the `openGtvBorrowed` selection in
// `remote-application.ts`, over the catalog kernels
// `remoteContentSelection` / `remoteExpectation` in
// `content/catalog/index.ts` and `expectedProducts` in
// `content/catalog/products.ts`): playback runs offline
// with one seat, standard rules, and the resource family
// for movement and character.
// ---------------------------------------------------------------------------

/// Remote content selection (`RemoteContentSelection` in
/// `content/catalog/index.ts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteContentSelection {
    pub base: String,
    pub directory: String,
}

impl RemoteContentSelection {
    /// `remoteContentSelection`: lowercases the game
    /// directory and admits only single safe directory
    /// names, with the empty-directory defaults per base.
    pub fn new(base: &str, game_directory: &str) -> Result<Self, String> {
        let (base, directory) =
            quake_content::catalog_index::remote_content_selection(base, game_directory)?;
        Ok(RemoteContentSelection { base, directory })
    }
}

fn content_dirname(path: &str) -> &str {
    match path.rfind('/') {
        Some(index) => &path[..index],
        None => ".",
    }
}

/// Remote content product (`remoteExpectation` +
/// `remoteContentProduct` over `expectedProducts`): a
/// known product on the selected directory must inherit
/// the base; an unknown directory synthesizes the
/// `{base}-mod-{directory}` product id.
pub fn remote_content_product(selection: &RemoteContentSelection) -> Result<String, String> {
    let context = RemoteContentSelection::new(&selection.base, &selection.directory)?;
    let base = EXPECTED_PRODUCTS
        .iter()
        .find(|product| product.id == context.base)
        .ok_or_else(|| format!("Missing remote base product {}", context.base))?;
    let directory = format!(
        "{}/{}",
        content_dirname(base.content_directory),
        context.directory
    );
    let known = EXPECTED_PRODUCTS.iter().find(|product| {
        product.content_directory.eq_ignore_ascii_case(&directory)
            && product.family == base.family
            && product.edition == base.edition
    });
    match known {
        Some(known) => {
            let mut visited: Vec<&str> = Vec::new();
            let mut current = Some(known);
            while let Some(entry) = current {
                if visited.contains(&entry.id) {
                    break;
                }
                if entry.id == base.id {
                    return Ok(known.id.to_string());
                }
                visited.push(entry.id);
                current = entry
                    .base_product
                    .and_then(|id| EXPECTED_PRODUCTS.iter().find(|product| product.id == id));
            }
            Err(format!(
                "Remote product {} does not inherit {}",
                known.id, base.id
            ))
        }
        None => Ok(format!("{}-mod-{}", base.id, context.directory)),
    }
}

/// Recorded playback family (`recordedOptions` `family`
/// leg): QuakeWorld recordings run as Q1.
pub fn recorded_family(resource_kind: &str) -> &'static str {
    match resource_kind {
        "qw" | "q1" => "q1",
        "q3" => "q3",
        _ => "q2",
    }
}

/// NetQuake recorded product (`recordedOptions`
/// `netQuakeProduct` leg): the current product survives
/// only as a classic Q1 expectation.
pub fn netquake_product(current_product: &str) -> String {
    let selected = EXPECTED_PRODUCTS
        .iter()
        .find(|product| product.id == current_product);
    match selected {
        Some(product) if product.family == "q1" && product.edition == "classic" => {
            product.id.to_string()
        }
        _ => "q1-classic-id1".to_string(),
    }
}

/// Recorded content base (`recordedOptions` `base` leg):
/// QW selects the QuakeWorld base, Q2 reads its playback
/// protocol, everything else the Q3 base (unused for Q1,
/// whose selection is null).
pub fn recorded_base(resource_kind: &str, q2_protocol_kind: Option<&str>) -> &'static str {
    match resource_kind {
        "qw" => "q1-quakeworld",
        "q2" => q2_remote_base(q2_protocol_kind.unwrap_or("")),
        _ => "q3-baseq3",
    }
}

/// Recorded content selection (`recordedOptions`
/// `selection` leg): Q1 recordings carry no remote
/// selection; a prior selection on the same base is
/// retained, otherwise the stock directory is selected.
pub fn recorded_selection(
    resource_kind: &str,
    q2_protocol_kind: Option<&str>,
    prior: Option<&RemoteContentSelection>,
) -> Result<Option<RemoteContentSelection>, String> {
    if resource_kind == "q1" {
        return Ok(None);
    }
    let base = recorded_base(resource_kind, q2_protocol_kind);
    if let Some(prior) = prior.filter(|prior| prior.base == base) {
        return Ok(Some(prior.clone()));
    }
    let directory = match resource_kind {
        "qw" => "qw",
        "q2" => "baseq2",
        _ => "baseq3",
    };
    Ok(Some(RemoteContentSelection::new(base, directory)?))
}

/// Recorded character model (`recordedOptions`
/// `characterModel` leg): the current model survives a
/// matching character provider, otherwise the family
/// stock model applies.
pub fn recorded_character_model(
    current_character: &str,
    current_model: &str,
    family: &str,
) -> String {
    if current_character == family {
        current_model.to_string()
    } else {
        match family {
            "q1" => "player".to_string(),
            "q2" => "male".to_string(),
            _ => "sarge".to_string(),
        }
    }
}

fn game_family(family: &str) -> GameFamily {
    match family {
        "q1" => GameFamily::Q1,
        "q3" => GameFamily::Q3,
        _ => GameFamily::Q2,
    }
}

/// Recorded playback options (`recordedOptions`): drops
/// the movement product, remote selection, QuakeC
/// program, both protocol overrides and bot skill, then
/// pins offline single-seat playback on the resource
/// family. The selection is returned beside the options;
/// its encoding into the Rust options stays host-bound.
pub fn recorded_options(
    options: &ApplicationOptions,
    resource_kind: &str,
    q2_protocol_kind: Option<&str>,
    prior_selection: Option<&RemoteContentSelection>,
) -> Result<(ApplicationOptions, Option<RemoteContentSelection>), String> {
    let family = recorded_family(resource_kind);
    let selection = recorded_selection(resource_kind, q2_protocol_kind, prior_selection)?;
    let product = match &selection {
        None => netquake_product(&options.product),
        Some(selection) => remote_content_product(selection)?,
    };
    let mut recorded = options.clone();
    recorded.movement_product = None;
    recorded.remote_content = None;
    recorded.quake_c_program = None;
    recorded.q1_protocol = None;
    recorded.q2_protocol = None;
    recorded.bot_skill = None;
    recorded.network = NetworkConfig::Offline;
    recorded.seats = 1;
    recorded.dedicated = false;
    recorded.rules = Some(MatchRules::Standard);
    recorded.movement = game_family(family);
    recorded.character_model =
        recorded_character_model(options.character.as_str(), &options.character_model, family);
    recorded.character = game_family(family);
    recorded.product = product;
    Ok((recorded, selection))
}

/// GTV protocol gate (`openGtvBorrowed` header leg): the
/// KEX single-view demo protocol cannot feed an MVD watch.
pub fn validate_gtv_protocol(protocol_kind: &str) -> Result<(), String> {
    if protocol_kind == "q2-kex-demo" {
        return Err("GTV MVD cannot use the KEX single-view demo protocol".to_string());
    }
    Ok(())
}

/// GTV label (`openGtvBorrowed` `label` leg).
pub fn gtv_label(host: &str, port: u16) -> String {
    format!("{host}:{port}")
}

/// GTV watch options (`openGtvBorrowed` `selected` leg):
/// drops the movement product, QuakeC program, Q1
/// protocol and bot skill, then pins offline single-seat
/// Q2 spectating on the header protocol and game
/// directory, rerelease headers on the rerelease base.
pub fn gtv_options(
    options: &ApplicationOptions,
    protocol_kind: &str,
    rerelease: bool,
    gamedir: &str,
    protocol: Q2Protocol,
) -> Result<(ApplicationOptions, RemoteContentSelection), String> {
    validate_gtv_protocol(protocol_kind)?;
    let selection = RemoteContentSelection::new(
        if rerelease {
            "q2-rerelease-baseq2"
        } else {
            "q2-classic-baseq2"
        },
        gamedir,
    )?;
    let mut selected = options.clone();
    selected.movement_product = None;
    selected.quake_c_program = None;
    selected.q1_protocol = None;
    selected.bot_skill = None;
    selected.network = NetworkConfig::Offline;
    selected.seats = 1;
    selected.dedicated = false;
    selected.rules = Some(MatchRules::Standard);
    selected.movement = GameFamily::Q2;
    selected.character_model =
        recorded_character_model(options.character.as_str(), &options.character_model, "q2");
    selected.character = GameFamily::Q2;
    selected.product = remote_content_product(&selection)?;
    selected.q2_protocol = Some(protocol);
    Ok((selected, selection))
}

// ---------------------------------------------------------------------------
// Video-restart leg (`ApplicationVideoRestart` in
// `video-restart.ts` over the `bootstrap.rs` kernels; the owned
// branch of `openSource` only).
// ---------------------------------------------------------------------------

/// One presentation with a QVM client (`prepareVideoRestart`
/// guest leg in `remote-application.ts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VideoGuest {
    pub presentation: u64,
    pub qvm: bool,
}

/// Collect video guests (`prepareVideoRestart` in TS): only
/// QVM-client presentations re-attach across a restart; a
/// guest-free session needs no restart.
pub fn video_guests(presentations: &[VideoGuest]) -> Vec<u64> {
    presentations
        .iter()
        .filter(|guest| guest.qvm)
        .map(|guest| guest.presentation)
        .collect()
}

/// Whether a video restart is needed (empty guest list = null).
pub fn video_restart_needed(presentations: &[VideoGuest]) -> bool {
    !video_guests(presentations).is_empty()
}

/// Video-restart owner state (`ApplicationVideoRestart` subset).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RemoteVideoRestart {
    pending: bool,
    render_worker: bool,
}

impl RemoteVideoRestart {
    pub fn new(render_worker: bool) -> Self {
        RemoteVideoRestart {
            pending: false,
            render_worker,
        }
    }

    pub fn is_pending(&self) -> bool {
        self.pending
    }

    pub fn render_worker(&self) -> bool {
        self.render_worker
    }

    /// Queue a restart (`ApplicationVideoRestart.request`).
    pub fn request(&mut self, kind: VideoRestartKind) {
        let _ = kind;
        self.pending = true;
    }

    /// Drain the restart (`ApplicationVideoRestart.drain`).
    pub fn drain(&mut self) -> bool {
        std::mem::take(&mut self.pending)
    }
}

/// `clientCommandsBlocked` (`capture?.pendingReadback || videoRestart?.pending`).
pub fn client_commands_blocked(pending_readback: bool, video_pending: bool) -> bool {
    pending_readback || video_pending
}

/// `finished` (`stopping || closed || frames >= frameLimit`).
pub fn remote_finished(
    stopping: bool,
    closed: bool,
    frame_limit: Option<u64>,
    frames: u64,
) -> bool {
    stopping || closed || frame_limit.is_some_and(|limit| frames >= limit)
}

// ---------------------------------------------------------------------------
// Graphical run loop (`run` in `remote-application.ts` over the
// `WindowHost` seam): open the window, step frames until quit or
// the frame limit, then close. The session step stays
// host-bound; this owns the loop facts.
// ---------------------------------------------------------------------------

/// Run the remote graphical shell to completion (headless bound:
/// frame limit when set, first tick when clear).
pub fn run_remote_graphical<H, F>(
    host: &mut H,
    frame_limit: Option<u64>,
    mut on_frame: F,
) -> Result<u64, String>
where
    H: WindowHost,
    F: FnMut(u64),
{
    let request = crate::app_host_slice::WindowRequest {
        title: "Quake Anthology".to_string(),
        width: 960,
        height: 600,
        backend: crate::app_host_slice::WindowBackend::Gl,
        hidden: false,
        fullscreen: false,
        display_index: -1,
        gamma: 1.0,
    };
    host.open(&request)?;
    let mut frames: u64 = 0;
    loop {
        if remote_finished(false, false, frame_limit, frames) {
            break;
        }
        let mut quit = false;
        for event in host.poll_events() {
            if event.kind == "quit" {
                quit = true;
            }
        }
        if quit {
            break;
        }
        on_frame(frames);
        host.present()?;
        frames += 1;
        if frame_limit.is_none() {
            break;
        }
    }
    host.close();
    Ok(frames)
}
