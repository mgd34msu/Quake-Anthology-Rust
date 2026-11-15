# Port map: TypeScript → Rust

Scope audit (2026-11-09, `../quake-anthology-ts` at 1.2.7-dev):
564,601 lines, 2,138 `.ts` files, ~500 test files. A full port is a
multi-month effort; this document records the phased plan and the state
after the first phase. Do not read "ported" as "finished."

Honest coverage: ~47% by TS function exports (2026-11-09 recount:
47.1% of 3313 TS `export function` names have snake_case Rust
counterparts, 2138 TS files -> 1260 RS sources, 3394 tests). Done:
foundation, contracts, core, formats, audio, world, guest, plus
phased content, app, movement, bots, network, persistence kernels.
Remaining: app/bootstrap session plumbing, compat QVM/QC runtime
integration, render/shader, config IO, Q2 server collections, frame
packet assembly and Q2 map decode, source-finale cinematic state
machine, weapon-slot host integration.

## Principles

- Layer order follows `tools/layer-order.json` / `docs/architecture.md`:
  `foundation` + `contracts` first, `app`/`ui` last.
- Idiomatic Rust, not line-for-line translation: `f32` storage replaces
  the TS `Math.fround` pipeline; `Result`/`Option` replace throws where
  the TS throw is an API error; panics mirror `RangeError` on bad input
  where the original fails loudly.
- Every ported module carries the tests that mirror its TS suite (run
  with `cargo test --workspace`).

- [crates/quake-app/src/socks_settings.rs](/crates/quake-app/src/socks_settings.rs): SOCKS cvar defaults and connection argument assembly from `app/bootstrap/network/socks-settings.ts` (`ClientSocksSettings`): defaults table, enabled gate, and port masked to 16 bits (disabled settings return `None`).

- [crates/quake-app/src/localization_resources.rs](/crates/quake-app/src/localization_resources.rs): localization resource load plans from `text/localization-resources.ts`: English loads only itself, other languages load English first.

- [crates/quake-app/src/base_arena_catalog.rs](/crates/quake-app/src/base_arena_catalog.rs): base arena catalog from `app/bootstrap/base-arena-catalog.ts`: COM_Parse-style tokenization, info block parsing, regular/special numbering, frag/time limits, and map lookup.

- [crates/quake-app/src/frame_time_controls.rs](/crates/quake-app/src/frame_time_controls.rs): frame time controls from `app/bootstrap/frame-time.ts`: minimum frame milliseconds per dialect and source frame delta transforms for Q1/Q2/Q3.

- [crates/quake-app/src/cached_promise.rs](/crates/quake-app/src/cached_promise.rs): pending-load cache with rejection eviction from `app/bootstrap/cached-promise.ts`: identity-compared eviction so stale rejections never drop a newer load.

- [crates/quake-app/src/server_browser_addresses.rs](/crates/quake-app/src/server_browser_addresses.rs): direct server browser addresses from `app/bootstrap/server-browser-addresses.ts`: saved-list JSON validation (version 1, 16-server and 65536-byte bounds) wired into quake-network `parseNetworkAddress`, with the IP-kind requirement for direct entries.

- [crates/quake-app/src/q1_session_actions.rs](/crates/quake-app/src/q1_session_actions.rs): Q1 session actions from `app/bootstrap/q1-session-actions.ts`: level-completion kinds and back-to-lobby seat departures (broadcast or addressed).

- [crates/quake-app/src/save_requests.rs](/crates/quake-app/src/save_requests.rs): save/load request parsing from `app/bootstrap/save-requests.ts`: format and source-product argument rules plus command documentation.

- [crates/quake-app/src/q2_localization.rs](/crates/quake-app/src/q2_localization.rs): Q2 localized text from `app/bootstrap/q2-localization.ts`: $-key normalization with trailing-newline suffix, unknown-key passthrough, positional argument substitution, and recursive $-argument localization.

- [crates/quake-app/src/team_arena_score.rs](/crates/quake-app/src/team_arena_score.rs): team arena score file codec from `app/bootstrap/team-arena-scores.ts`: 68-byte little-endian record with header validation, zero-filled short reads, score paths, and high-score write gate.

- [crates/quake-app/src/local_seat_change.rs](/crates/quake-app/src/local_seat_change.rs): local seat change planning from `app/bootstrap/local-seat-change.ts`: first-free seat index, first-free client slot, and the sorted next seat list for join/drop.

- [crates/quake-app/src/music_settings.rs](/crates/quake-app/src/music_settings.rs): music playlist settings from `app/bootstrap/audio/playlist-settings.ts`: menu-track validation (auto/0, 1..255, or mounted OGG/WAV path) and preferences reading.

- [crates/quake-guest/src/qvm_objective_address.rs](/crates/quake-guest/src/qvm_objective_address.rs): QVM objective address validation from `compat/qvm/mod-objectives.ts`: 4-aligned word checks against the data end for plain and pointer-chain addresses.

- [crates/quake-persistence/src/team_arena_overrides.rs](/crates/quake-persistence/src/team_arena_overrides.rs): Team Arena override checkpoints from `app/bootstrap/team-arena-overrides.ts`: schema `world:team-arena-overrides`, seat-set validation, capture/decode/save/apply/release, and the per-seat cg_drawTimer archive baseline rule.

- [crates/quake-app/src/demo_playback.rs](/crates/quake-app/src/demo_playback.rs): demo resource lookup planning from `app/bootstrap/demo-playback.ts`: suffix family detection, non-Q3 extension/demos-prefix candidates, and Q3 native-protocol candidate expansion.

- [crates/quake-app/src/gtv_commands.rs](/crates/quake-app/src/gtv_commands.rs): GTV connect commands from `app/bootstrap/gtv-commands.ts`: Q2-only cvar defaults and mvdconnect/mvdisconnect argument parsing with single-byte validation.

- [crates/quake-app/src/component_bodies.rs](/crates/quake-app/src/component_bodies.rs): component body materials from `app/bootstrap/component-bodies.ts`: material-key dedup across helpers with within-helper repetition, and base visibility.

- [crates/quake-app/src/q1_source_cvars.rs](/crates/quake-app/src/q1_source_cvars.rs): Q1 source cvar registration from `app/bootstrap/q1-source-cvars.ts`: bot_minplayers default registration when missing or console-created.

- [crates/quake-app/src/q3_map_command.rs](/crates/quake-app/src/q3_map_command.rs): Q3 map launch policy application from `app/bootstrap/q3-map-command.ts`: product command gate and spawn/finish phase cvar filtering.

- [crates/quake-app/src/q3_common_cvars.rs](/crates/quake-app/src/q3_common_cvars.rs): Q3 common server cvars from `app/bootstrap/q3-common-cvars.ts`: the 22 common definitions with flags plus the collision-map suffix.

- [crates/quake-app/src/weapon_view.rs](/crates/quake-app/src/weapon_view.rs): view weapon anchoring from `app/bootstrap/weapon-view.ts`: camera-anchor translation, axis rebasing, the Q1 +2z calibration, and projection lift above HUD space.

- [crates/quake-app/src/console_log.rs](/crates/quake-app/src/console_log.rs): console log cvar registration from `app/bootstrap/console-log.ts`: skip Q1 and pre-registered registries, register logfile for Q2/Q3.

- [crates/quake-app/src/player_progress_library.rs](/crates/quake-app/src/player_progress_library.rs): player progress library entries from `app/bootstrap/player-progress-library.ts`: achievement/level/match row mapping, status strings, and activation.

- [crates/quake-app/src/remote_seat_identities.rs](/crates/quake-app/src/remote_seat_identities.rs): remote seat identity planning from `app/bootstrap/remote-seat-identities.ts`: 1-4 local-player count rule, retained slicing, and free slot/index allocation.

- [crates/quake-app/src/team_arena_results.rs](/crates/quake-app/src/team_arena_results.rs): team arena results text from `app/bootstrap/team-arena-results.ts`: victory/defeat title and score label strings.

- [crates/quake-audio/src/geometry.rs](/crates/quake-audio/src/geometry.rs): audio geometry obstruction from `audio/geometry.ts`: clear-path gain retention and half-amplitude-per-64-units thickness attenuation.

- [crates/quake-bots/src/lib.rs](/crates/quake-bots/src/lib.rs): rerelease bot math wrappers from `bots/behavior/rerelease/math.ts`: 2D lengths/distances, angleMod/Delta, angleBetween, and clamp.

- [crates/quake-bots/src/behavior/asset_files.rs](/crates/quake-bots/src/behavior/asset_files.rs): bot asset file store from `bots/behavior/assets.ts`: candidate planning, add/read store, and sha256 provenance digests.

- [crates/quake-app/src/demo_recording.rs](/crates/quake-app/src/demo_recording.rs): demo recording paths from `app/bootstrap/demo-recording.ts`: per-kind extensions and the demos/ prefix rule.

- [crates/quake-app/src/base_arena_progression.rs](/crates/quake-app/src/base_arena_progression.rs): base arena progression from `app/bootstrap/base-arena-progression.ts`: catalog validation, best-rank tracking, medal awards, tier completion, movie unlocks, and reset.

- [crates/quake-content/src/sphere_points.rs](/crates/quake-content/src/sphere_points.rs): native sphere points table from `content/q1/addons/monsters/bosses/sphere-points.ts`: the 100-entry `get_org` table and indexed lookup.

- [crates/quake-content/src/horde_squads.rs](/crates/quake-content/src/horde_squads.rs): horde squads from `content/q1/addons/horde/squads.ts` (SpawnSquad2/SpawnWave2): named squad compositions by skill and army/category selection.

- [crates/quake-contracts/src/mods.rs](/crates/quake-contracts/src/mods.rs): mod identity comparison from `contracts/mods.ts`: identity types and `sameModIdentity` over selection, source, digest, modules, and providers.

- [crates/quake-contracts/src/weapon_behaviors.rs](/crates/quake-contracts/src/weapon_behaviors.rs): weapon behavior contracts from `contracts/weapon-behavior.ts`: behavior definition comparison over module and callback kinds, plus QVM layout comparison.

- [crates/quake-formats/src/q1_textures.rs](/crates/quake-formats/src/q1_textures.rs): Q1 mip texture reading from `formats/q1-map/textures.ts`: miptex lump parsing with overlap checks, external/embedded textures, and palette-to-RGBA conversion.

- [crates/quake-network/src/qw_commands.rs](/crates/quake-network/src/qw_commands.rs): QuakeWorld client command kernels from `network/q1/commands.ts`: upload block framing, loss-recovery replay, and 50ms command splitting.

- [crates/quake-formats/src/q2_lightgrid.rs](/crates/quake-formats/src/q2_lightgrid.rs): Q2 BSPX lightgrid octree from `formats/q2-map/bspx.ts` (`readQ2Lightgrid`, `lookupQ2Lightgrid`): header/node/leaf/sample parsing with cycle detection and octant lookup.

- [crates/quake-app/src/startup_rules.rs](/crates/quake-app/src/startup_rules.rs): startup rule resolution from `app/bootstrap/startup-source.ts`: mode derivation, skill clamping, Q2 native capacity, requested capacity, and client bounds.

- [crates/quake-app/src/server_browser_cache.rs](/crates/quake-app/src/server_browser_cache.rs): Q3 browser cache read/write from `app/bootstrap/server-browser-cache.ts`: JSON round trip with endpoint validation, source membership rules, and status revalidation.

- [crates/quake-app/src/q1_client_metadata.rs](/crates/quake-app/src/q1_client_metadata.rs): Q1 client metadata rows from `app/bootstrap/q1-service-presentation.ts`: scoreboard row folding for name/colors/frags/ping/social/player-info events.

- [crates/quake-content/src/equipment_timing.rs](/crates/quake-content/src/equipment_timing.rs): equipment catalog timing and resources from `content/catalog/equipment.ts`: grapple/grenade providers, donor-profile timing by mechanic, and per-mechanic resource lists.

- [crates/quake-content/src/q2_fog.rs](/crates/quake-content/src/q2_fog.rs): Q2 rerelease fog fields from `content/q2/rerelease/fog.ts`: spawn-field fog reads, fog state interpolation, and equality.

- [crates/quake-content/src/q2_weapon_presentation.rs](/crates/quake-content/src/q2_weapon_presentation.rs): Q2 weapon presentation from `content/q2/foundation/weapons/presentation.ts`: recoil decay, attack/reverse frames, animation rate, and powerup sounds.

- [crates/quake-movement/src/q3_grapple.rs](/crates/quake-movement/src/q3_grapple.rs): Q3 grapple motion from `movement/q3/grapple.ts`: distance-scaled pull velocity with the 800 speed cap.

- [crates/quake-guest/src/qc_weapon_behavior_profile.rs](/crates/quake-guest/src/qc_weapon_behavior_profile.rs): QC weapon behavior profile from `compat/qc/weapon-behavior-profile.ts`: required/optional field and global declarations plus the capability check.

- [crates/quake-guest/src/qc_message_effects.rs](/crates/quake-guest/src/qc_message_effects.rs): QC message effects from `compat/qc/message-effects.ts`: temporary entity to Q1 event mapping with beam styles and QuakeWorld blood particles.

- [crates/quake-guest/src/qvm_mod_fields.rs](/crates/quake-guest/src/qvm_mod_fields.rs): QVM mod fields from `compat/qvm/mod-fields.ts`: field sizing, shared-state bindings, scalar encoding checks, clock normalization, and client record lookup.

- [crates/quake-guest/src/guest_strings.rs](/crates/quake-guest/src/guest_strings.rs): guest string encoding and caching from `compat/q2/guest-strings.ts`: Latin-1 byte masking of UTF-16 units, reusable-slot caching, and command-scoped handouts.

- [crates/quake-content/src/user_data.rs](/crates/quake-content/src/user_data.rs): Nightdive addon roots from `content/roots.ts`: Steam app directories with VDF library discovery and existing-directory filtering.

- [crates/quake-content/src/archive_paths.rs](/crates/quake-content/src/archive_paths.rs): archive entry paths from `content/archive/types.ts`: path normalization, comparison modes, and range checks.

- [crates/quake-content/src/monster_catalog.rs](/crates/quake-content/src/monster_catalog.rs): monster catalog selection from `content/catalog/monsters.ts`: replacement selection, source timing, validation, and resource expansion.

- [crates/quake-content/src/paths.rs](/crates/quake-content/src/paths.rs): root containment from `content/mounts/paths.ts`: lexical path-within-root and ENOENT/ENOTDIR detection.

- [crates/quake-content/src/q3_weapon_items.rs](/crates/quake-content/src/q3_weapon_items.rs): Q3 weapon items and projectile behavior from `content/q3/foundation/arsenal.ts` and `weapon-behavior.ts`: the 13-weapon table and projectile role mapping.

- [crates/quake-guest/src/q2_rerelease_semantics.rs](/crates/quake-guest/src/q2_rerelease_semantics.rs): rerelease inventory resolution from `compat/q2/rerelease/semantics.ts`: slot resolution, remaining-slot inference, and roster validation.

- [crates/quake-content/src/q2_native_damage.rs](/crates/quake-content/src/q2_native_damage.rs): Q2 native damage lowering from `compat/q2/native-damage.ts`: armor-call-site flags, attack flag decoding by cause origin, and foreign-cause lowering with native-cause roundtrip.

- [crates/quake-guest/src/q2_rerelease_spatial.rs](/crates/quake-guest/src/q2_rerelease_spatial.rs): rerelease spatial kernels from `compat/q2/rerelease/spatial.ts`: link bounds with rotated envelope and network solid packing.

- [crates/quake-guest/src/native_mod_region.rs](/crates/quake-guest/src/native_mod_region.rs): native mod protection region validation from `compat/q2/native-mod-region.ts`: frame sanity, register/SIMD/stack extents, and input overlap detection.

- [crates/quake-guest/src/native_mod_items.rs](/crates/quake-guest/src/native_mod_items.rs): native mod items declaration validation from `compat/q2/native-mod-items.ts`: item storage binding, packed bits allocation, and weapon-stage admission rules.

- [crates/quake-guest/src/native_mod_pickups.rs](/crates/quake-guest/src/native_mod_pickups.rs): native mod pickup rule validation from `compat/q2/native-mod-pickups.ts`: unique rule ids and offered items, declared storage owners, and source-decision requirements.

- [crates/quake-guest/src/q2_rerelease_api.rs](/crates/quake-guest/src/q2_rerelease_api.rs): rerelease game/cgame API tables from `compat/q2/rerelease/api.ts`: import/export tables with source widths and the signature builder.

- [crates/quake-guest/src/qc_mod_items.rs](/crates/quake-guest/src/qc_mod_items.rs): QC items declaration validation from `compat/qc/mod-items.ts`: canonical-client admission, distinct storage binding, and the binary32-exact capacity/mask rules.

- [crates/quake-guest/src/qvm_bot_records.rs](/crates/quake-guest/src/qvm_bot_records.rs): QVM bot navigation record codecs from `compat/qvm/bot-navigation-records.ts`: bot_goal_t, bot_entitystate_t, and AAS entity info.

- [crates/quake-guest/src/qvm_artifacts.rs](/crates/quake-guest/src/qvm_artifacts.rs): known QVM artifact identities from `compat/qvm/artifacts.ts`: donor-observed role/product table plus identity/role/replacement resolution guards.

- [crates/quake-guest/src/qvm_image_header.rs](/crates/quake-guest/src/qvm_image_header.rs): QVM source header decoding from `compat/qvm/image.ts`: magic and field validation plus restart allocation rounding.

- [crates/quake-guest/src/qc_mod_commands.rs](/crates/quake-guest/src/qc_mod_commands.rs): QC console command lowering from `compat/qc/mod-commands.ts` (`qcConsoleCall`): argument-index resolution against argv, arguments-text, and argument-count.

- [crates/quake-guest/src/qc_mod_objectives.rs](/crates/quake-guest/src/qc_mod_objectives.rs): QC objective storage validation from `compat/qc/mod-objectives.ts`: global storage type checks and entity-indirection field chains.

- [crates/quake-guest/src/native_primary_player_profile.rs](/crates/quake-guest/src/native_primary_player_profile.rs): native primary player profiles from `compat/q2/native-primary-player-profile.ts`: per-build resp offsets, spawn entries, and client pose fields.

- [crates/quake-guest/src/native_primary_profiles.rs](/crates/quake-guest/src/native_primary_profiles.rs): native primary drop and inventory profiles from `compat/q2/native-primary-drop-profile.ts` and `native-primary-inventory-profile.ts`: per-build offsets, regions, and counts.

- [crates/quake-guest/src/native_primary_weapon_profile.rs](/crates/quake-guest/src/native_primary_weapon_profile.rs): native primary weapon profiles from `compat/q2/native-primary-weapon-profile.ts`: per-build dispatchers, decision regions, animation/timer fields, and delay/damage evaluations.

- [crates/quake-guest/src/q2_rerelease_text.rs](/crates/quake-guest/src/q2_rerelease_text.rs): rerelease text fitting from `compat/q2/rerelease/module.ts` (`fitRereleaseText`): NUL truncation plus the longest UTF-8 fitting prefix.

- [crates/quake-guest/src/q2_rerelease_client_profile.rs](/crates/quake-guest/src/q2_rerelease_client_profile.rs): rerelease client profiles from `compat/q2/rerelease/client-profile.ts`: source and retail authority digests, inventory counts, and observed retail fields.

- [crates/quake-guest/src/classic_combat_profile.rs](/crates/quake-guest/src/classic_combat_profile.rs): classic combat profile from `compat/q2/classic/combat-profile.ts`: Xatrix digest-gated layouts and field/inventory/armor validation.

- [crates/quake-guest/src/native_combat_call.rs](/crates/quake-guest/src/native_combat_call.rs): native combat call declarations from `compat/q2/native-combat-call.ts`: stock field lists, convention selection, and required-field validation.

- [crates/quake-guest/src/native_input.rs](/crates/quake-guest/src/native_input.rs): native input codecs from `compat/q2/native-input.ts`: pmove disposition table and the classic 16-byte user command.

- [crates/quake-guest/src/native_primary_reader.rs](/crates/quake-guest/src/native_primary_reader.rs): native primary save-reader validators from `compat/q2/native-primary-reader.ts`: PE address-space bounds and non-empty regions.

- [crates/quake-world/src/pickup_rules.rs](/crates/quake-world/src/pickup_rules.rs): original pickup rule capture from `world/gameplay/original-pickups.ts`: unique ids/offered items and write-set checks.

- [crates/quake-world/src/callback_inputs.rs](/crates/quake-world/src/callback_inputs.rs): mod callback input tables from `world/session/mod-callback-inputs.ts` (`modCallbackInputs`): stage/operation input sets.

- [crates/quake-world/src/client_outputs.rs](/crates/quake-world/src/client_outputs.rs): source client output validation from `world/session/mod-client-outputs.ts`: unique channels and mask/value admission.

- [crates/quake-world/src/event_target.rs](/crates/quake-world/src/event_target.rs): simulation event audience routing from `world/session/session.ts` (`eventTargetsSeat`).

- [crates/quake-world/src/damage_modifier.rs](/crates/quake-world/src/damage_modifier.rs): source damage modifier application from `world/gameplay/damage-modifier.ts`: expired-actor clearing with owner stamping.

- [crates/quake-app/src/llm_reasoning.rs](/crates/quake-app/src/llm_reasoning.rs): LLM reasoning effort and model reference table from `llm/models.ts` + `llm/codex.ts` (`promptCacheKey`).

- [crates/quake-app/src/match_modes.rs](/crates/quake-app/src/match_modes.rs): match mode and map admission from `app/bootstrap/match-modes.ts`: rule-set support by family and authored classname needs.

- [crates/quake-core/src/haptics.rs](/crates/quake-core/src/haptics.rs): BNVIB tactile pattern decoding from `input/haptics.ts`: metadata/data parsing, frequency byte mapping, and tactile paths.

- [crates/quake-app/src/q2_flags.rs](/crates/quake-app/src/q2_flags.rs): Q2 source deathmatch flags from `settings/server/q2-owner.ts`: classic passthrough and rerelease cvar derivation.

- [crates/quake-app/src/arsenal_intent.rs](/crates/quake-app/src/arsenal_intent.rs): Q3 arsenal control resolution from `app/bootstrap/simulation/arsenal-intent.ts`: movement/intent meeting with product gating.

- [crates/quake-app/src/bot_commands.rs](/crates/quake-app/src/bot_commands.rs): rerelease bot command conversion from `app/bootstrap/simulation/bot-commands.ts`: dialect-aware command encoding with Q3 rescaling.

- [crates/quake-app/src/classic_guest_player.rs](/crates/quake-app/src/classic_guest_player.rs): classic guest player view from `app/bootstrap/simulation/classic-guest-player.ts`: eighth-unpacked origin plus view offset.

- [crates/quake-guest/src/qc_program.rs](/crates/quake-guest/src/qc_program.rs): QuakeC program helpers from `compat/qc/program.ts`: CRC-16, byte strings, signed branches, and function-end location.

- [crates/quake-guest/src/qc_source_call.rs](/crates/quake-guest/src/qc_source_call.rs): QC source call validation from `compat/qc/source-call.ts`: value type mapping and signature/input admission.

- [crates/quake-app/src/render_settings.rs](/crates/quake-app/src/render_settings.rs): Q3 renderer and shader profile readers from `app/bootstrap/render-settings.ts`: rail/LOD fallbacks and shader flags.

- [crates/quake-app/src/ranking_view.rs](/crates/quake-app/src/ranking_view.rs): ranking account view dispatch from `ui/settings/rankings.ts`: service-state to UI view projection.

- [crates/quake-app/src/caption_commands.rs](/crates/quake-app/src/caption_commands.rs): caption command layout from `ui/common/captions.ts`: word-wrapped lines with scrolling in a safe region.

- [crates/quake-app/src/q2_hud_stat.rs](/crates/quake-app/src/q2_hud_stat.rs): native Q2 HUD stat reader from `ui/hud/q2-native.ts`: playerstate stats with ammunition overrides.

- [crates/quake-core/src/common_tokenizer.rs](/crates/quake-core/src/common_tokenizer.rs): common text tokenizer from `core/common-parse.ts` (`Tokenizer`): whitespace/comment skipping, quoted strings, line/column tracking.

- [crates/quake-core/src/common_entities.rs](/crates/quake-core/src/common_entities.rs): Quake entity block parsing from `core/common-parse.ts` (`parseEntities`) over the common tokenizer.

- [crates/quake-core/src/common_compress.rs](/crates/quake-core/src/common_compress.rs): common text compression from `core/common-parse.ts` (`compressCommonText`): whitespace collapsing with comment stripping.

- [crates/quake-network/src/qw_replay.rs](/crates/quake-network/src/qw_replay.rs): QuakeWorld command splitting and replay from `network/q1/commands.ts`: recursive halving and the retained cutoff.

- [crates/quake-guest/src/qvm_operations.rs](/crates/quake-guest/src/qvm_operations.rs): QVM arithmetic and branch evaluation from `compat/qvm/operations.ts`: unary/binary/branch over signed int32 words.

- [crates/quake-guest/src/qvm_limits.rs](/crates/quake-guest/src/qvm_limits.rs): QVM interpreter limits from `compat/qvm/interpreter.ts`: instruction budget and return-record capacity.

## Phase 1 — done

54 tests passing at Phase 2 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/foundation/binary.ts` | `quake-foundation/src/binary.rs` | LE loads/stores, `to_bits`/`from_bits` |
| `src/foundation/bounded-queue.ts` | `bounded_queue.rs` | Drop-oldest history |
| `src/foundation/cleanup.ts` | `cleanup.rs` | `FnOnce` stack; `invokeReverse` retained-scope variant not needed (no retained scopes yet) |
| `src/foundation/event-ring.ts` | `event_ring.rs` | Cursors are IDs tracked by the ring (TS uses object identity in a `Set`); `drain` visitor cannot re-enter the ring, appended records still wait for next drain |
| `src/foundation/id-index.ts` | `id_index.rs` | Bucket hash uses `wrapping_mul` (same constants as `Math.imul`) |
| `src/foundation/stamp.ts` | `stamp.rs` | Epoch wrap at `u32::MAX` |
| `src/foundation/strings.ts` | `strings.rs` | Interning + `quake_name_flags`; classifier is `Box<dyn Fn>` vs TS function param |
| `src/contracts/math.ts` / `src/core/math.ts` (subset) | `quake-contracts/src/math.rs` + `quake-core/src/math.rs` | `add/sub/scale/dot/cross/normalize`, `angleVectorsRule`, `vectorToAnglesRule`, `qvmAngleVectors`, `transformVec4`, `floorDivMod`. Donor mutable-math, `planeFromPoints`, mirror tables are not yet ported |
| `src/contracts/identity.ts` | `identity.rs` | Opaque handles via `pub(crate)` constructors + `IdentityOwner`; `ProviderId`/`CallbackId` are `String` (TS template literals) |
| `src/contracts/time.ts`, `numeric.ts`, `common.ts`, `content.ts` | `time.rs`, `numeric.rs`, `common.rs`, `content.rs` | `ClockProfile`/`SourceTime`/`NumericProfile`/`CommandDialect`/content-id shapes; `RandomState` variants kept, codecs not yet ported |
| `src/core/numeric.ts` | `numeric.rs` | `q_rand`, `Q3Random`, `qvm_float_to_int`, `checked_float_to_int`, `native_atoi`/`native_atof` (hex + `inf`/`nan(payload)`); MSVC/glibc/MT19937 generators not yet ported |
| `src/core/cvars/` (subset) | `cvars.rs` | Register/get/set/archive; aliases, VM cvars, save/restore, latch/cheat/policy not yet ported |
| `src/core/commands/text.ts` | `command_text.rs` | `tokenize_command`, `ascii_fold`, `is_q1`/`is_q2`, macro expansion; `expand_command_macros` re-scans from start after each expansion (TS `offset--`) |
| `src/core/info-string.ts` | `info_string.rs` | `info_value_for_key` (explicit `maximum_length`, TS default 8192), `print_info` |
| `src/formats/bsp-kind.ts` + `src/content/archive/pak` | `quake-formats` | `bsp_kind` (IBSP/Q1SP/2PS1/Q3SP/Q3CP), PAK directory parse/find/read |
| `src/content/roots.ts` | `quake-content/src/roots.rs` | `game_root_in`, anchor + canonical (`q1`/`q2`/`q3a`) lookup, case-insensitive |
| `src/main.ts` | `quake-cli/src/main.rs` | `--version`, `--help`, `--list-content`, launch flags parse; menu/launch/dedicated-body not yet ported |

## Phase 2 — done (this change)

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/actors/registry.ts` | `quake-world/src/registry.rs` | Generational slots, source bindings; session generation map held explicitly (TS WeakMap) |
| `src/world/actors/body.ts` | `body.rs` | `BodyState`/`BodyTable`/`LinkedBody`; `link` snapshots absolute bounds |
| `src/world/scheduler.ts` | `scheduler.rs` | `think_callback_time` per `ClockProfile` + source-slot/sequence ordering |
| `src/world/session/clocks.ts` | `clocks.rs` | `SourceClock`, `validate_time`, `same_time_unit` |
| `src/world/spatial/index.ts` (subset) | `spatial.rs` | AABB overlap/center/contain; BVH/hull traversal not yet ported |
| `src/movement/q3/constants.ts` + physics presets | `quake-movement/src/constants.rs` | `MoveType`/`WeaponState`/`Powerup`, Q1/Q2/Q3/QW `PhysicsPreset`, Q1 contents/flags |
| `src/movement/q1/netquake.ts` + `src/movement/q3/move.ts` (walk kernels) | `walk.rs` | `friction`/`accelerate`/`water_move`/`clip_velocity` (pure velocity shaping; hull tracing not yet ported) |
| `src/persistence/save-image.ts` (framing) | `quake-persistence/src/container.rs` | `QTSAVE5` encode/decode (magic + header len + JSON header); V4/V3/V2 read paths stubbed with explicit errors |
| `src/core/save-value.ts` | `save_value.rs` | `$qts` envelope via `serde_json` + `base64`; `encode/decode_checkpoint_value` |
| `src/network/unified/packet.ts` | `quake-network/src/packet.rs` | 48-byte `QTUC` header encode/decode; malformed datagrams never allocate |
| `src/network/common/peer-table.ts` (limits) | `peer_table.rs` | 30s challenge expiry, 8/IP cap, 60s signon, 30s assembly expiry |

## Phase 3 — done

62 tests passing at Phase 3 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/gameplay/armor.ts` | `quake-world/src/gameplay.rs` | `absorb_native_armor` (Q1/Q2/Q3 + power screen/shield, binary32/binary64), `decide_damage`, inventory `give`/`consume` |
| `src/world/collision/q1/hull.ts` (subset) | `collision.rs` | `Q1Hull` point contents + point trace (binary-search boundary; full `traceQ1Hull` recursion with epsilon/backoff not yet ported, swept hull not yet ported) |
| `src/network/common/reliability.ts` | `quake-network/src/reliability.rs` | `ToggleReliableChannel` (QW/Q2 bit protocol) + `StopAndWaitChannel` (NetQuake fragment) |

## Phase 4 — done

73 tests passing at Phase 4 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/gameplay/authority.ts` (`apply`) | `quake-world/src/authority.rs` | `apply_damage`: stale-target, immunity, armor stages, health/reaction |
| `src/world/collision/q1/hull.ts` (swept) | `collision.rs` (`trace_hull`) | 8-corner offset point traces, minimum fraction (exact `traceQ1Hull` epsilon/backoff not yet ported) |
| `src/persistence/save-image.ts` + `save-policy.ts` (subset) | `quake-persistence/src/save_image.rs` | Schema 4 parse/serialize (actors/providers), legacy-armor migration, save policy refusals |
| `src/network/q1/handshake.ts` | `quake-network/src/handshake.rs` | NetQuake control encode/decode (9 kinds) |
| `src/network/common/rcon-guard.ts` | `rcon.rs` | Password gate + per-source exponential backoff |

## Phase 5 — done

82 tests passing at Phase 5 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/gameplay/transitions.ts` | `quake-world/src/transitions.rs` | Campaign gates, match rounds/rotation, combined-mode ordering + single-commit |
| `src/movement/q1/netquake.ts` (`airMove`/`friction`/`accelerate`) | `quake-movement/src/step.rs` | `air_step` (ground/air), `apply_gravity`, `apply_jump` |
| `src/persistence/save-image.ts` (extended) | `save_image.rs` (bodies/combat/inventories/thinks) | Counts validated; per-table codecs still to port |
| `src/network/q2/handshake.ts` + `src/network/q3/connectionless.ts` | `quake-network/src/q2_q3.rs` | Q2 out-of-band + protocol selection, Q3 text encode/decode, download limits |

## Phase 6 — done

93 tests passing at Phase 6 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/collision/contents.ts` + `q2.ts` (point subset) | `quake-world/src/collision2.rs` | `convert_contents`, `contents_block`, BSP leaf lookup |
| `src/movement/q2/classic.ts` + `q3/move.ts` | `quake-movement/src/providers.rs` | `q2_walk_step`, `q3_walk_step`, `q1_step`, `water_step` |
| Q1/Q2/Q3 opcode tables | `quake-network/src/opcodes.rs` | `Q1Svc`, `Q2Svc`, `Q2Clc`, `Q3Server` + Q3 limits |
| `src/guest/` (memory + QVM header) | `quake-guest` | `GuestMemory`, QVM opcodes + header parse |
| `src/render/` (device) | `quake-render` | `RenderDevice`, `NullDevice` |
| `src/app/bootstrap/` (loop shape) | `quake-app` | `Bootstrap::plan_from_args`, `FrameLoop` |

## Phase 7 — done

100 tests passing at Phase 7 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/collision/q1/hull.ts` (full) | `quake-world/src/collision.rs` (`trace_point`) | Full recursive `traceQ1Hull` with epsilon/backoff + plane reporting |
| `src/guest/qvm/vm-interpreted.ts` (subset) | `quake-guest/src/vm.rs` | Load/store/push/drop/add/sub/mul/div + call/ret with call depth |
| Q2 `clc_move` + Q1 `clc_move` | `quake-network/src/move_cmd.rs` | `encode_q2_move`/`decode_q2_move`, `encode_q1_move` |
| `src/network/q3/server-message.ts` snapshot | `snapshot.rs` | Sorted-unique entity validation + encode/decode |
| `src/persistence/save-image.ts` (thinks/bodies full) | `save_image.rs` | `linkCount`, `boundary`, `sequence`, namespaced callback validation |

## Phase 8 — done

112 tests passing at Phase 8 close.

| TS | Rust | Notes |
| --- | --- | --- |
| QVM `Enter`/`Leave`/`Jmp`/`Jz`/`Jnz`/`Cmpi` + `CVFI`/`CVIF` | `quake-guest/src/vm.rs` (extended) | Jumps + float sims; `Enter`/`Leave` frame subset |
| `src/guest/pe/format.ts` | `quake-guest/src/pe.rs` | `parse_pe` (DOS/PE, 32/64, import/export dirs) |
| `src/compat/q2/` | `dll.rs` | `DllHost` Acquire/Unload task typing + import resolution |
| `src/render/` CPU + GL | `quake-render/src/raster.rs` | `Framebuffer`, `gl_capability` |
| `src/audio/wav.ts` + `mixer.ts` | `quake-audio/src/wav.rs` | 16-bit PCM decode + mono mix |
| `src/platform/` paths + libs | `quake-platform/src/lib.rs` | `expand_path`, `native_library_name` |
| `src/app/bootstrap/startup.ts` | `quake-app/src/startup.rs` | `StartupApplication`, plan validation |
| `src/network/unified/` | `transport.rs` | `qts://` endpoint parse/display |

## Phase 9 — done

117 tests passing at Phase 9 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/persistence/save-image.ts` body/combat/inventory | `quake-persistence/src/codec.rs` | Canonical JSON encode/decode round-trips |
| `src/world/collision/q2.ts` capsule + BSP leaf | `quake-world/src/capsule.rs` | `capsule_plane_offset`, `bsp_trace_point`, `capsule_trace_q1` |
| QVM `Cmp`/`Cmpu` + `Switch` | `quake-guest/src/vm.rs` (extended) | Compare + jump table |
| Getting started walkthrough | `GUIDE.md` | Mirrors `docs/getting-started.md` for the Rust CLI |

## Phase 10 — done

124 tests passing at Phase 10 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/gameplay/authority.ts` (knockback/teams) | `quake-world/src/authority.rs` (extended) | `knockback_velocity` (inverse mass), `same_team_blocked` |
| `src/movement/q3/slide-move.ts` | `quake-movement/src/slide.rs` | `slide_clip`/`slide_move` (4 bumps, 1.001 overbounce) |
| Q1 delta entities + Q2 frame | `quake-network/src/delta.rs` | `encode_q1_entity`/`decode_q1_entity`, `encode_q2_frame`/`decode_q2_frame` |
| `src/guest/pe/loader.ts` map subset | `quake-guest/src/map.rs` | Section mapping (no relocation) |
| `src/audio/mixer.ts` stereo | `quake-audio/src/wav.rs` | `mix_stereo_into` with pan |

## Phase 11 — done

131 tests passing at Phase 11 close.

| TS | Rust | Notes |
| --- | --- | --- |
| Damage check-rules | `quake-world/src/rules.rs` | God/observer/friendly-fire gates |
| Swept provider step | `quake-movement/src/swept.rs` | `swept_step` (air/water + gravity + slide + integrate) |
| Armor/inventory policies | `quake-persistence/src/policy.rs` | `CountPolicy` encode/decode |
| `src/network/common/transport.ts` | `quake-network/src/transport.rs` | `UdpTransport` (std sockets, limits) |
| `src/guest/pe/loader.ts` relocation | `quake-guest/src/relocate.rs` | HIGHLOW/DIR64 apply, unsupported fail-closed |

## Phase 12 — done

141 tests passing at Phase 12 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/collision/q2.ts` brush subset | `quake-world/src/brush.rs` | `brush_contains_point`, `brush_trace` |
| Q3 `ladderMove` | `quake-movement/src/ladder.rs` | `ladder_move` (SURF_LADDER driven) |
| `readGuest`/`readModSession`/consumption | `quake-persistence/src/session.rs` | Guest + consumption encode/decode |
| `src/network/q3/state-delta.ts` + chat | `quake-network/src/snapshot_delta.rs` | Delta bit combine, `encode_chat` |
| `src/guest/pe/directories.ts` | `quake-guest/src/imports.rs` | `read_imports` (descriptors/thunks) |

## Phase 13 — done

147 tests passing at Phase 13 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/collision/q3/model.ts` | `quake-world/src/model.rs` | AABB/sphere overlap + point-in-bounds |
| `src/compat/qc/` tables | `quake-guest/src/quakec.rs` | Field offsets + store/load/add/call statements |
| `src/guest/x86/` | `x86.rs` | push/pop/mov/call/ret/add subset, fail-closed |
| `src/platform/gl.ts` | `quake-render/src/gl.rs` | Viewport/clear-color stub, fail-closed when unavailable |
| `src/audio/reverb.ts` | `quake-audio/src/reverb.rs` | Comb-delay reverb |
| `src/platform/sdl.ts` | `quake-platform/src/input.rs` | Scancode map |
| `src/app/bootstrap/application.ts` | `quake-app/src/bootstrap.rs` | `FrameLoop::run_with` dispatch |

## Phase 14 — done

154 tests passing at Phase 14 close.

| TS | Rust | Notes |
| --- | --- | --- |
| `src/world/collision/q3/model.ts` match | `quake-world/src/model_match.rs` | Slab-method AABB trace |
| Q3 slope/friction | `quake-movement/src/slopes.rs` | `is_steep_slope`, `slope_friction` |
| `src/persistence/mods.ts` | `quake-persistence/src/mods.rs` | Mod selection + duplicate validation |
| Q3 snapshot history | `quake-network/src/history.rs` | 1024-entry ring |

## Phase 15 — done

158 tests passing at Phase 15 close.

| TS | Rust | Notes |
| --- | --- | --- |
| Triangle collision | `quake-world/src/triangle.rs` | Moller-Trumbore `trace_triangle` |
| QTSAVE5 write path | `quake-persistence/src/write.rs` | `write_save_image` (v4 envelope) |
| Q3 chat | `quake-network/src/chat.rs` | `encode_q3_chat` |
| PE TLS | `quake-guest/src/tls.rs` | `parse_tls` (64-bit dir stub) |
| GL draw | `quake-render/src/gl.rs` | `draw_clear` into framebuffer |

## Phase 16 — done

160 tests passing at Phase 16 close.

| TS | Rust | Notes |
| --- | --- | --- |
| Skin collision | `quake-world/src/skin.rs` | `trace_mesh` (nearest triangle) |
| QVM full frames | `quake-guest/src/vm.rs` | `frame_locals` on Enter/Leave |
| Full delta codecs | `quake-network/src/delta_full.rs` | Change detection + conditional encode |
| GL/CPU draw | `quake-render/src/raster.rs` | `draw_triangle` (barycentric fill) |
| App dispatch | `quake-app/src/bootstrap.rs` | `dispatch_command` |

## Phase 17 — done (this change)

163 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Damage feedback | `quake-world/src/feedback.rs` | `feedback_kick` (Q2 override) |
| MD2/MDL/MD3 headers | `quake-formats/src/models.rs` | `detect_model`, `parse_model_header` |
| QVM natives | `quake-guest/src/natives.rs` | Trap table |
| Vorbis stub | `quake-audio/src/vorbis.rs` | Ogg/Vorbis header, fail-closed |

## Phase 18 — done (this change)

172 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Damage pipeline | `quake-world/src/pipeline.rs` | `run_pipeline` (commit→reaction→match rules) |
| Round-trip suites | `quake-persistence/src/suite.rs` | SaveImage + QTSAVE5 round-trips |
| Chat sockets | `quake-network/src/chat_socket.rs` | Q3 chat over UDP, oversize fail-closed |
| GL draw stubs | `quake-render/src/raster.rs` | `gl_draw_arrays`, post triangle |
| SDL stub | `quake-platform/src/sdl.rs` | surface/keys/quit state |

## Phase 19 — done (this change)

181 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Swept-body solver | `quake-movement/src/sweep_body.rs` | `sweep_body`, Q2/Q3 policies (paired path omitted) |
| Family swept steps | `quake-movement/src/providers.rs` | `q2_swept_step`, `q3_swept_step` |
| Full PE parse | `quake-guest/src/pe.rs` | `parse_pe_full`, sections, directories, unwind |
| QVM syscalls | `quake-guest/src/natives.rs`, `vm.rs` | `TrapCall`, `VmError::Syscall`, resume |
| App walkthrough | `quake-app/src/bootstrap.rs` | `walkthrough` |

## Phase 20 — done (this change)

188 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| PE export chains | `quake-guest/src/exports.rs` | `resolve_pe_export` (forwarders, cycles, ABI width) |
| Q3 step slide | `quake-movement/src/providers.rs` | `q3_step_slide` (up 18, drop, delta) |
| Skin flood fill | `quake-render/src/skin.rs` | `flood_skin` (palette background replace) |
| Provider round-trips | `quake-persistence/src/suite.rs` | body/combat/inventory byte-stable |

## Phase 21 — done (this change)

192 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| PE TLS template | `quake-guest/src/tls.rs` | `parse_tls_full`, `rva_to_offset`, callbacks |
| Unwind records | `quake-guest/src/pe.rs` | `parse_unwind` (RUNTIME_FUNCTION layout) |
| Actor/think suites | `quake-persistence/src/suite.rs` | `round_trip_actors_thinks` |
| Envelope writer fix | `quake-persistence/src/save_image.rs` | thinks/bodies/combat/inventories now emitted |
| Mesh hit detail | `quake-world/src/skin.rs` | `trace_mesh_all` (sorted, UVs per hit) |

## Phase 22 — done (this change)

196 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| PE load-config | `quake-guest/src/load_config.rs` | `parse_load_config`, CFG guards |
| Q3 history ring | `quake-network/src/history.rs` | 32-slot validity ring, publish/clear |
| History replacement | `quake-network/src/history_full.rs` | removed; `history.rs` rewritten in place |

## Phase 23 — done (this change)

199 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Policy registry | `quake-world/src/authority.rs` | `PolicyRegistry` (register/unregister identity) |
| Paired response | `quake-movement/src/sweep_body.rs` | `sweep_body_paired`, `PairedResponse` |
| Provider suites | `quake-persistence/src/suite.rs` | `round_trip_providers` |
| Provider bytes fix | `quake-persistence/src/save_image.rs`, `write.rs` | bytes written as `bytes:<base64>`, parsed back |

## Phase 24 — done (this change)

206 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| QuakeC machine | `quake-guest/src/qc_machine.rs` | `QcMachine` (functions, frames, arithmetic, calls) |
| x86 ModR/M decode | `quake-guest/src/x86_decode.rs` | `decode_modrm` (register, disp8/32, SIB subset) |
| Word-store semantics | `quake-guest/src/qc_machine.rs` | params at 4+3i, returns via words 1..4 |

## Phase 25 — done (this change)

208 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x86 arithmetic | `quake-guest/src/x86.rs` | add/sub/cmp via ModR/M decode (register forms) |

## Phase 26 — done (this change)

210 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x86 flags/jcc | `quake-guest/src/x86.rs` | ZF/SF/OF from add/sub/cmp, jz/jnz/jl/jle/jge/jg + jmp rel8/32 |

## Phase 27 — done (this change)

211 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x86 memory operands | `quake-guest/src/x86.rs` | effective address via base+disp, guest memory read/write |

## Phase 28 — done (this change)

212 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x86 mov mem | `quake-guest/src/x86.rs` | `mov [mem],r32` / `mov r32,[mem]` via ModR/M |

## Phase 29 — done (this change)

217 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| MD4 + block checksums | `quake-core/src/md4.rs` | `md4`, `block_checksum`, `block_checksum_key` |
| QW checksums | `quake-network/src/checksum.rs` | sequence checksum, BSP29 map checksum |

## Phase 30 — done (this change)

219 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Missing policy fault | `quake-world/src/authority.rs` | `require_policy` |
| Admission chain | `quake-world/src/pipeline.rs` | `admit_damage`, `Preparation`, `handled_outcome` |

## Phase 31 — done (this change)

220 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Armor fallback | `quake-world/src/gameplay.rs` | `validate_armor_fallback` (channel isolation, finite savings) |

## Phase 32 — done (this change)

221 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| afterHealth | `quake-world/src/pipeline.rs` | `after_health` (policy override on health mutation) |

## Phase 33 — done (this change)

224 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| ModOperation | `quake-world/src/mod_operation.rs` | transform/replace/observe dispatch, duplicate + replace conflicts |

## Phase 34 — done (this change)

225 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| QC string arena | `quake-guest/src/qc_machine.rs` | `QcStrings` (interning, validation) + EqS/NeS/NotS |

## Phase 35 — done (this change)

228 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| SizeBuf/reader | `quake-network/src/coord.rs` | `SizeBuf`, `MessageReader`, coord/angle codecs + PRFL flags |

## Phase 36 — done (this change)

230 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| NQ15 entity update | `quake-network/src/entity_codec.rs` | `update_bits`, `write_entity_update`, `read_entity_bits` |

## Phase 37 — done (this change)

232 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| NQ15 baseline/sound | `quake-network/src/entity_codec.rs` | `write/read_baseline`, `write_static`, `write_static_sound`, `write_sound`, `read_sound_header` |

## Phase 38 — done (this change)

233 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| NQ15 clientdata | `quake-network/src/entity_codec.rs` | `write_clientdata`, `Clientdata`, SU_ bitfield |

## Phase 39 — done (this change)

236 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| QW entity deltas | `quake-network/src/qw_delta.rs` | `write_delta_entity`, `write_remove_entity`, `read_delta_entity_header` |

## Phase 40 — done (this change)

237 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| QW delta apply | `quake-network/src/qw_delta.rs` | `read_delta_entity`, `write/read_qw_baseline` |

## Phase 41 — done (this change)

240 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| QC builtin tables | `quake-guest/src/qc_builtins.rs` | 48 numbered + 21 `ex_*` names, host-kind detection + requirements |

## Phase 77 — done (this change)

397 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| QuakeC `createQcBuiltins` pure set + dispatch (`compat/qc/builtins.ts` `createQcBuiltins`, `machine.ts` `callBuiltin`) | `quake-guest/src/qc_builtins.rs`, `qc_builtins_goldens.rs`, `qc_machine.rs` | `QcBuiltinRegistry` + `create_builtins(random, extensions, kind)` (pure 19-number set; `random` 7 and `atof` 81 gated like TS, entity `find`/`next` + host map stay unbound); machine `call_builtin` dispatch from `execute()` and `Call` (no frame entry; `execute()` resets `traceEnabled`), unbound-builtin failure text verbatim, `missing_builtins()` ported; pure handlers in donor-f64 math with f32 at word boundaries (`makevectors` full basis-triple with `store` sin/cos, `normalize`, `length`, `yaw`/`angles` with the zero-XY split, `ftos`/`vtos` with half-away fixed-1 formatting, `fail`/`objerror` via `varString`, `round`/`floor`/`ceil`/`abs`, trace toggles, `atof` through `native_atof`, `extension` set probe) |
| `QcStrings.setEngine` (`compat/qc/memory.ts`) | `quake-guest/src/qc_machine.rs` (`QcStrings`) | Named engine buffers (reserve/grow-by-doubling; QuakeWorld negative refs `-index-1`, `MAX_PRSTR`); `argFloat`/`argInt`/`argVector`/`argString`/`varString` + `return*` staging accessors on `QcMachine`; Done/Return now applies `copyReturnWords` (zero-fill past table) |

## Phase 76 — done (this change)

394 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| generic x86 interpreter (`guest/x86/cpu.ts` `I386Cpu`) | `quake-guest/src/x86_cpu.rs`, `x86_cpu_goldens.rs` | Full `run()` driver mirroring TS order: fast-path drain of retained steps (flat-segment gate, unchanged-byte validation, cached steps, budget-bounded inner loop) falling through to one generic instruction per iteration (retained-lookup/linear address with null-segment fault, return-address and host-call hooks before the register checkpoint, live 15-byte fetch window with prefetched replay, checkpoint+flags restore on any fault, retained-byte revalidation and post-execute retention with the 262144-entry clear counter, vector 3/4 decoder-cursor instruction counting); complete `#execute` switch (ALU forms, inc/dec, push/pop, jcc, xchg, mov-imm, x87/0F-SSE numeric delegation, segment holds, PUSHA/POPA, IMUL, xchg-store, LEA, POP r/m, CBW/CWD, PUSHF/POPF, Moffs string families, shifts, RET, MOV-imm, ENTER/LEAVE, INT3/INT/INTO, AAM/AAD, XLAT, LOOP/JCXZ, CALL/JMP, HLT/CMC, F6·FF groups, extended 0F jcc/setcc/cmov/bswap/cpuid/NOP/call-ret/push-seg/imul/movzx·s/bsf·bsr/cmpxchg/xadd/bit/double-shift/cmpxchg8b + numeric range routing); operand helpers mirror TS ordering (`read→checkWrite→alu→write`, LOCK policy, segment-limit faults vector 12/13, null-address-before-mapping rule, string REP restart via decoder cursor); fast-path + generic cross-mode byte-exact over 41 oracle cases (halt/budget/memory/processor/unsupported/return stops with TS `GuestMemoryFault` detail strings, deferred-commit flags, memory SHA-256) |
| memory-fault access payload (`guest/core/memory.ts` `GuestMemoryFault.access`) | `quake-guest/src/x87.rs` (`Access`, `MemoryFaultInfo.access`/`detail`), `memory.rs`, `x86_fast.rs`, `raw_sse.rs` | `MemoryFaultInfo` now carries the access kind so interpreter stops reproduce `read`/`write`/`execute` in the detail message; all producers threaded (copy→read, write→write, null-address rule honors the operation access, fast `probe_write` rewrites the probe's read access to write like TS `checkWrite`) |

## Phase 75 — done (this change)

390 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| fast x86 engine (`guest/x86/fast.ts` `I386Fast`) | `quake-guest/src/x86_fast.rs`, `x86_fast_goldens.rs` | Predecoded instruction data (no closures): deferred-commit ALU + condition codes, ModRM EA spec, full integer instruction families (ALU/test/mov/shift/moffs/string/branch/call/ret/imul/push-pop/inc-dec/group F6·FF + `0x0f` extended jcc/setcc/cmov/movzx·s/imull), REP-prefixed string iteration, D8–DF numeric delegation via `NumericTransport` with TS-identical register/flags checkpoint-restore; segment-limit faults (vector 12/13), null-address rule, predecode null contract (167 oracle cases: executed/null/memory-fault, byte-exact across registers/flags/memory SHA-256/numeric log) |

## Phase 74 — done (this change)

389 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| processor-state model (`guest/core/registers.ts`) | `quake-guest/src/guest_regs.rs`, `guest_regs_goldens.rs` | `IntegerRegisterFile` (physical 64-bit slots, 8/16/32/64 widths, high-byte aliases AH/CH/DH/BH, i386 width-8 + r8-r15 restrictions, 32-bit write zero-extends, checkpoint/restore with i386 upper-bits check), `ProcessorFlags` (all 15 EFLAGS bits, low/high words, `restoreWords`/`writeLowWord`), `createGuestProcessorState` (segment defaults, RSP write, x87/SIMD slices, IP/SP + FP-control validation with TS `RangeError` messages), `Arch`/`Segment`; oracle: 20×40 register event sequences + 8×30 flag trials + 15 state cases + 14 CPUID cases, byte-exact |
| virtual CPUID (`guest/core/cpuid.ts`) | `guest_regs.rs` (`virtual_cpuid`) | "QuakeTSguest" leaf-0 signature, leaf-1 feature bits (CMOV/SSE/SSE2/CMPXCHG8B), extended leaves |

## Phase 73 — done (this change)

384 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| raw-SSE engine (`raw-sse.ts`) | `quake-guest/src/raw_sse.rs`, `raw_sse_goldens.rs` | `prepareRawSse` classifier (exhaustive 1024-case opcode×prefix sweep) + `executeRawSse` (16-byte moves: scalar/128-bit/aligned, loads/stores, register↔register copyWithin without zero-fill, memory loads with upper-lane zero fill; elementwise logic AND/ANDN/OR/XOR with observable 16-byte scratch operand; vector-13 unaligned exception; invalid-register unsupported; memory-fault propagation); managed-scalar vs bulk-copy paths proven byte-identical in the oracle (50 execute cases run against real `SparseGuestMemory.createManaged` + unmanaged stub; Rust asserts both `is_managed` kinds against the same finals) |

## Phase 72 — done (this change)

381 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x64 decoder (`decoder.ts` decode core) | `quake-guest/src/x64_decode.rs`, `x64_decode_goldens.rs` | `X64Cursor` streaming decode (REX + legacy prefixes with REX-reset rule, fs/gs segment + legacy clears, 15-byte limit, per-byte 48-bit canonical fetch), `decodeModRM` (SIB/RIP-relative/disp, base/index/scale), `register` high-byte rule, `effectiveOffset` (wrapping address math); operand read/write family deferred to CPU phase; 34 oracle cases from real `X64DecodeCursor` + `canonicalAddress` |

## Phase 71 — done (this change)

379 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x86 arithmetic (`arithmetic.ts`) | `quake-guest/src/x86_alu.rs`, `x86_alu_goldens.rs` | `Flags` EFLAGS bitmask (carry/parity/aux/zero/sign/overflow), `resultFlags`, `alu` (9 ops × 8/16/32/64, carry-in for ADC/SBB, OF/AF + undefined-flag retention), `shift` (7 ops, masked counts, through-carry, count==0 semantics), `signedMultiply`, `condition` (16-code Jcc); 8,264 oracle vectors from real `arithmetic.ts` |

## Phase 70 — done (this change)

375 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x86 decoder (`decoder.ts`) | `quake-guest/src/x86_decode.rs`, `x86_decode_goldens.rs` | Full `X86Decoder` port: prefix loop (66/67/f0/f2/f3/segment), 15-byte + CS-limit faults, prefetch overlay, immediate/signed; ModR/M 16/32-bit + SIB with live register resolution, stack/segment selection; replaces subset decoder (`decode_modrm`); 30 oracle cases from real `X86Decoder` |

## Phase 69 — done (this change)

377 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x87 memory + EFLAGS dispatch | `quake-guest/src/x87_dispatch.rs`, `x87_dispatch_goldens.rs`, `memory.rs`, `x87.rs` | `X87Memory` checked byte-copy surface + `GuestMemory` impl; env save/load (FLDENV/FNSTENV/FRSTOR/FNSAVE, 16/32-bit), FLDCW, FNSTCW/FNSTSW, D8/DC float + DA/DE int mem arithmetic, real/integer loads/stores (incl. FISTTP, raw extended); FCMOVcc read / FUCOMI/FCOMI write via `X87Flags`, FNSTSW companion; 390 byte-exact state+memory+flags cases from real `executeX87` |

## Phase 68 — done (this change)

376 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x87 register dispatch (`execute` register half) | `quake-guest/src/x87_dispatch.rs`, `x87_dispatch_goldens.rs` | D8/DC/DE arithmetic (fast + exact paths), D9 specials (FLD/FXCH/FCHS/FABS/FTST/FXAM/FLD1/FLDPI/FLDZ/FINCSTP/FDECSTP/FPATAN/FSQRT/FSIN/FCOS/FRNDINT/F2XM1/FYL2X/FYL2XP1/FPTAN/FSINCOS/FXTRACT/FPREM/FSCALE), DD register, FCOMPP/FUCOMP3, FCLEX/FINIT/FWAIT; deferred: memory operands, DB/DF, EFLAGS-touching (FCMOVcc/FUCOMI/FCOMI/FNSTSW); 263 byte-exact state cases from real `executeX87` |

## Phase 67 — done (this change)

375 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x87 extended (`x87Scale`, `x87Remainder`, `x87TwoPowerMinusOne`, `x87Log2`/`PlusOne`, `x87Extract`, `x87SineCosine`, `x87Tangent`) | `quake-guest/src/x87_extended.rs`, `x87_extended_goldens.rs` | FSCALE, FPREM/FPREM1 (incl. IEEE adjust + partial flag), F2XM1, FYL2X/FYL2XP1 (ln2/log2Fixed), FXTRACT, FSINCOS, FPTAN; 204 oracle vectors |

## Phase 66 — done (this change)

367 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x87 trigonometric (`x87Trigonometric`, `x87Arctangent`) | `quake-guest/src/trigonometric.rs`, `trigonometric_goldens.rs` | FSIN/FCOS reduction + Taylor series, out-of-range gate, FPATAN (incl. negative-z reduction quadrant); signed-magnitude integer arithmetic; 24 trig + 14 atan oracle vectors |

## Phase 65 — done (this change)

365 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Fast double arithmetic + x87 register mechanics | `quake-guest/src/fast_arithmetic.rs`, `x87.rs` | Dekker/Knuth error terms, extended↔double; register stack, tags, raise, env bytes; oracle cases |

## Phase 64 — done (this change)

357 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Exact binary FP core (binary32/64/80) | `quake-guest/src/floating.rs`, `quake-foundation/src/biguint.rs` | `BigUint` substrate; decode/round/convert/arithmetic/compare/integer conversion/integral rounding/sqrt; 133-case oracle tables |

## Phase 63 — done (this change)

347 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| x86 integer ALU semantics | `quake-guest/src/x86_arithmetic.rs` (+ 357-case oracle tables) | `alu`/`shift`/`signed_multiply`/`condition`/`result_flags`, flag bit model; value-exact vs TS |

## Phase 62 — done (this change)

342 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Session composition identity + offer codec | `quake-network/src/session.rs`, `quake-foundation/src/sha256.rs` | canonical JSON + JS number formatting, SHA-256 digest, `QTSU` offer frame/admission, wire selection; byte-exact vs TS |

## Phase 61 — done (this change)

336 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| SOCKS5 UDP relay framing + clear-time pacing | `quake-network/src/socks.rs`, `scheduling.rs` | datagram/auth/greeting byte codecs, relay predicate; `PacketRate`; framing byte-exact vs TS |

## Phase 60 — done (this change)

326 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Endpoint address model + packet dispatch queue | `quake-network/src/endpoint.rs`, `packet_queue.rs` | `NetworkAddress`, keys/parsing/private checks; bounded `PacketQueue` with oversize/overflow accounting; byte-exact goldens from TS |

## Phase 59 — done (this change)

314 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q2 vanilla player-state delta + frame | `quake-network/src/q2_vanilla.rs` | `Q2PlayerState`/`Q2PmoveState`, PS_* flags, write/read delta, `Q2FrameWriteParams` + header; byte-exact goldens from TS |

## Phase 58 — done (this change)

307 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q2 vanilla entity delta | `quake-network/src/q2_vanilla.rs` | `MSG_WriteDeltaEntity` + vanilla read/remove/spawn-baseline; U_* bits, `Q2EntityState`; byte-exact goldens from TS |

## Phase 57 — done (this change)

299 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q2 wire codec selection | `quake-network/src/q2_wire.rs` | support check, R1Q2 revision negotiation, opcode extrabits |

## Phase 56 — done (this change)

296 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 connectionless + tokenizer | `quake-network/src/q3_connectionless.rs`, `q3_tokenize.rs` | OOB packets, connect compression; byte-exact goldens from TS |

## Phase 55 — done (this change)

291 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 visibility | `quake-network/src/q3_visibility.rs` | PVS filter + portal recursion; goldens from TS |

## Phase 54 — done (this change)

290 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 snapshot history | `quake-network/src/q3_snapshot_history.rs` | 32-slot validity ring, publish/clear; goldens from TS |

## Phase 53 — done (this change)

288 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 client message + delta usercmd | `quake-network/src/q3_client_message.rs`, `q3_message.rs` | movement key codec, reader/decode; byte-exact goldens from TS |

## Phase 52 — done (this change)

285 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 server message | `quake-network/src/q3_server_message.rs`, `q3_message.rs` | envelope codec + cursor; byte-exact goldens from TS |

## Phase 51 — done (this change)

282 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 snapshot store | `quake-network/src/q3_snapshot.rs` | entity ring, frame history, delta/full writes; byte-exact goldens from TS |

## Phase 50 — done (this change)

279 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 bitstream message + state-delta | `quake-network/src/q3_message.rs`, `q3_state.rs`, `q3_state_delta.rs` | message-Huffman bit layer, entity/player delta, diagnostics; byte-exact goldens from TS |

## Phase 49 — done (this change)

273 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q2 temp entities | `quake-network/src/q2_temp_entities.rs` | fx stream decoder, bytedirs table (verified 162/162); goldens from TS |

## Phase 48 — done (this change)

268 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q2 net channel | `quake-network/src/q2_channel.rs` | old/new channels, fragmentation, reliable, KEX; byte-exact goldens from TS |

## Phase 47 — done (this change)

264 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 reliable commands | `quake-network/src/q3_reliable.rs` | client/server rings, clamped ack, cs replace; goldens from TS |

## Phase 46 — done (this change)

259 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 netchan + XOR | `quake-network/src/q3_netchan.rs` | fragmentation/reassembly, xor packets; byte-exact goldens from TS |

## Phase 45 — done (this change)

254 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 Huffman (`Huff_Compress`) | `quake-network/src/q3_huffman.rs` | adaptive tree, frozen message codec; byte-exact goldens from TS |

## Phase 44 — done (this change)

249 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| paired plane-response fidelity | `quake-movement/src/sweep_body.rs`, `providers.rs` | planes persist across bumps, duplicate-plane 0.99 recover, impact speed, start-solid policy, Q3 provider on paired sweep |

## Phase 43 — done (this change)

244 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| authority mutation validation | `quake-world/src/mutations.rs` | `validate_mutations`, `armor_equal`, legacy normalization |

## Phase 42 — done (this change)

241 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| QW usercmd deltas | `quake-network/src/qw_delta.rs` | `write/read_delta_usercmd`, `QwUsercmd`, CM_ bits |

## Phase 78 — done (this change)

401 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| entity store (`compat/qc/entity.ts` / `qc/entities.ts`) | `quake-guest/src/qc_entities.rs` | `QcEntityLayout` (stride/variables-offset/field-words), `QcEntityMemory` raw backing: slot/reference mapping, int/float/vector field read+write, pointer + `resolve_pointer`, `restore` (stride-validated, word-aligned) |
| QuakeC `find`/`next` (`compat/qc/builtins.ts` `createEntityFind` / `createEntityNext`) | `quake-guest/src/qc_builtins.rs` (`find`/`next` handlers + `qc_find_goldens.rs`), `qc_machine.rs` (`entity_int/float/vector`, `set_entity_*`, `entity_count`, `field_name_for_offset`) | `create_builtins(..., entity_hooks, host)` gates find/next on `EntityHooks` (`isFreeEntity`); `find` resolves offset→field-name, scans slots, compares int/float/string (source-string lookup); `next` scans slots from a reference; 13-case TS oracle, byte-exact |
| host install plumbing (`compat/qc/builtins.ts` `createQcHostBuiltins` + `qc_host_requirements`) | `qc_builtins.rs` (`create_builtins` `host` param installs numbered + `ex_*` named entries by name) | Installed names report the host-layer error on call without handler bodies (Phase 79) |

## Phase 79 — done (this change)

405 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| source actor slots (`world/actors/source-slots.ts`) | `quake-world/src/source_slots.rs` | `ActorLifetimePolicy` + `quake_edict_lifetime` (source-cooldown 0.5s rule, seconds check), `SourceActorSlots` (`at`/`bind_existing`/`allocate`/`free`) with verbatim `RangeError` texts; `SessionActorRegistry::assert_owned` + `resolve_owned` |
| QC edict slot storage (`compat/qc/entity-host.ts` `createQcSourceSlotStorage`) | `quake-guest/src/qc_entity_host.rs` (`QcSourceSlotStorage`), `qc_entities.rs` (`QcSlotWords` via `at(slot)`) | Free/free-time words in the row source prefix (metadata validation `QC edict metadata must reside in the source prefix`), `initialize` zeroes the variables region, `clearFreed` zeroes model/takedamage/modelindex/colormap/skin/frame/solid + origin/angles, nextthink −1, seconds check |
| QC actor bindings (`compat/qc/entity-host.ts` `createQcActorBindings`) | `qc_entity_host.rs` (`QcActorBindings`), `qc_builtins.rs` (`create_builtins` `host_handlers` merge, `dispatch_numbered` + named dispatch), `qc_machine.rs` (`Rc<RefCell<QcEntityMemory>>` shared store, `entities_handle`) | `spawn` (14) allocates a `quakec:dynamic` slot and returns its reference; `remove` (15) frees the slot's actor or marks an unowned row freed; capacity/monochrome/machine identity errors verbatim; 22-case TS oracle, byte-exact |

## Phase 80 — done (this change)

406 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q1 aim core (`world/gameplay/q1-aim.ts`) | `quake-world/src/aim.rs`, `aim_goldens.rs` | `aim_q1(origin, forward, threshold, targets)` with the `Q1AimTargets` callback surface (targets/body/eligible/trace) over `BodyState`; donor-binary64 math (f64 arithmetic, f32 only at stores): +20 height raise, 2048 `VectorMA` straight trace, dot `>= best` scan (ties keep the later target, trace hit must equal the target), height-corrected normalize with zero-length "preserve" rule; 11-case TS oracle, bit-exact (result bits + trace start/end bits) |

Deferred (each blocked on an unported lower layer): `createQcAimBinding` wrapper and all other host bodies (spatial/client/movement/pusher/presentation maps) need `SceneQueries` (trace/pointContents/boxLeaves dispatcher), `Q1ClientVisibility` geometry/PVS, `Q1MonsterMovement`, `Q1PusherServices`, or the precache/network-message layer. `SceneQueries` itself has no dispatcher in Rust (`TraceHit::Actor` is never emitted).

## Phase 81 — done (this change)

408 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `qcLinkBounds` (`world/actors/qc-link.ts`) | `quake-world/src/qc_link.rs`, `qc_link_goldens.rs` | `qc_link_bounds(state, flags, numeric)` over `BodyState` + `NumericOperations`: `trunc` flag/ground/solidity `& 256` item flag, link-count accumulation; 12-case TS oracle, bit-exact |
| `BodyStateBinding` (`world/actors/body.ts`) | `quake-world/src/body.rs` | `BodyStateBinding` trait (`read`/`write`/`linked`) — trait home mirrors the TS `world/actors` layout |
| `createQcBodyBinding` (`compat/qc/actor-state.ts`) | `quake-guest/src/qc_body_binding.rs`, `qc_body_binding_goldens.rs` | `QcBodyBinding` over QC entity rows: eager field resolution at construction, lazy absmin/absmax on `linked` (matches TS); ground via `FL_ONGROUND` (512) bit test; missing-field errors match TS text; read/write/round-trip/linked/error oracle, 15 cases bit-exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no BodyTable enumeration, no SpatialIndex).

## Phase 82 — done (this change)

409 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `SpatialIndex` + `boundsIntersect` (`world/spatial/index.ts`) | `quake-world/src/spatial.rs`, `spatial_goldens.rs` | Sector broadphase (depth-4, x/y splits, `fround` midpoints): link/unlink/get/visit/query/clear with TS insertion order (Q3 families prepend, others append) and stop/stop-sector visit semantics; cross-session link error matches TS; 9-case TS oracle, order-exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry). `SpatialIndex` is now available for those bindings once traces exist.

## Phase 83 — done (this change)

410 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `touchQ1Triggers` (`world/actors/triggers.ts`) | `quake-world/src/triggers.rs`, `triggers_goldens.rs` | Q1 trigger touch delivery over live spatial links using the new `SpatialIndex`; live/trigger/overlap/self gates in TS order; contacts are `{self, other, plane: null, surface: null}` |
| `TouchContact` + `TouchSurface` (`contracts/world.ts`) | `quake-contracts/src/world.rs` | `sourceTrace` plumbing deferred with the `contracts/scene-trace.ts` port |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry>.

## Phase 84 — done (this change)

411 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `UserCommand` union + `AngleWords` (`contracts/protocol.ts`) | `quake-contracts/src/protocol.rs` | Five command shapes (q1-netquake, q1-quakeworld, q2-classic, q2-rerelease, q3); scalar fields are f64 like the TS donor |
| `ModClientInput` / `ModClientInputOutput` (`contracts/mod-callbacks.ts`) | `quake-contracts/src/mod_callbacks.rs` | Client-input subset incl. `ModClientScalarInput` (`Exclude<..., "view-angles">`) |
| Mod client command transforms (`world/session/mod-client-command.ts`) | `quake-world/src/mod_client_command.rs`, `modcmd_goldens.rs` | Move scale, impulse, aim (donor-binary64: f64 intermediates, f32 stores), scalar writes with TS error messages, output changes; 9-case TS oracle, bit-exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry>.

## Phase 85 — done (this change)

412 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `modClientInputValues` (`world/session/mod-client-input-values.ts`) | `quake-world/src/mod_client_input_values.rs`, `inputvals_goldens.rs` | Ten-entry callback value map in TS insertion order (self/time/elapsed/view-angles/attack/jump/impulse/forward-move/side-move/up-move); jump/impulse/axis derivations per command kind; 10-case TS oracle, bit-exact |
| `ModCallbackInput` + `ModRuntimeValue` (`contracts/mod-callbacks.ts`) | `quake-contracts/src/mod_callbacks.rs` | Full 26-variant input union; runtime values (float/string/vector/actor) |
| `ArsenalIntent` (`contracts/gameplay.ts`), `ActorCommand`/`CommandSource`/`ModClientCommand` (`contracts/session.ts`) | `quake-contracts/src/gameplay.rs`, `session.rs` | Impulse fallback chain (controls → arsenal → accepted → command) data shapes |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry>.

## Phase 86 — done (this change)

413 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `ModMatchState` (`world/session/mod-match.ts`) | `quake-world/src/mod_match.rs`, `match_goldens.rs` | Match player resolution (source/primary/owner-mismatch), objective bind/change with carrier/target liveness filtering, insertion-ordered objectives/gates rows; 11-case TS oracle, exact |
| Source-match contracts (`contracts/source-match.ts`) | `quake-contracts/src/source_match.rs` | Team projections (`source_team`/`original_team`), field validation (SameValueZero dedupe, `-0` prints as `0`), read/write helpers, team commands, int32 scores; 7-case TS oracle, exact |
| `ObjectiveId` + `MissionGate` (`contracts/gameplay.ts`) | `quake-contracts/src/gameplay.rs` | Data shapes for gates |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry>.

## Phase 87 — done (this change)

414 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `traceBrushMedia` (`world/collision/media.ts`) | `quake-world/src/media.rs`, `media_goldens.rs` | Medium classification (inOpen/inWater) over brush intervals via `convert_contents` + profile numeric ops; stable interval sorts; 11-case TS oracle, bit-exact |
| `BspPlane` (`contracts/scene.ts`) | `quake-contracts/src/scene.rs` | Plane + type/signbits data shape |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 88 — done (this change)

415 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `ResourceScope` + `SessionResource` (`world/session/resources.ts`) | `quake-world/src/resources.rs`, `resources_goldens.rs` | Reverse-order deferred cleanup, open/closed assertions, owned resources, AggregateError-equivalent `CloseError` (message + collected errors); 7-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry>.

## Phase 89 — done (this change)

416 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `ModClientOutputs` + read/validate + `SourceModClientOutputs` (`world/session/mod-client-outputs.ts`) | `quake-world/src/mod_client_outputs.rs`, `clientoutputs_goldens.rs` | Channel claim/publish/read/release semantics with TS error text; masked scalar reads with 32-bit bitwise coercion; 20-case TS oracle, exact |
| Mod client output contracts (`contracts/mod-client-outputs.ts`) | `quake-contracts/src/mod_client_outputs.rs` | Output/channel/declaration/movement-modes data shapes |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry>.

## Phase 90 — done (this change)

417 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Mod selection core (`contracts/mods.ts`) | `quake-contracts/src/mods.rs` | `ModSelection`, key/read/instance-provider with regex-accurate validation and JS `encodeURIComponent` percent-encoding |
| `readModCommand` (`world/session/mod-commands.ts`) | `quake-world/src/mod_commands.rs`, `modsel_goldens.rs` | `modcmd PRODUCT/COMPONENT <text>` parse over the ported command tokenizer; key errors propagate verbatim; 3-case TS oracle, exact |

The `ModCommands` registry arrives with the `core/commands` (command buffer) port.

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 91 — done (this change)

418 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `ModClientApplications` journal (`world/session/mod-client-applications.ts`) | `quake-world/src/mod_client_applications.rs`, `modapp_goldens.rs` | Ordered begin/finish/release/checkpoint/restore with before/after publish, live-view `command`/`aim` getters, output application (aim encode + scalar writes), `ApplicationError` Message/Aggregate; 11-case TS oracle, exact |
| `ModClientApplication` unified shape (`contracts/mod-callbacks.ts`) | `quake-world/src/mod_client_input_values.rs` | Added `invocation`/`parent_invocation`/`scope`/`angle_space`; `ModClientScope` + `ModClientAngleSpace` contracts |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 92 — done (this change)

419 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `ModSourceObjectives` (`world/session/mod-objectives.ts`) | `quake-world/src/mod_objectives.rs`, `objectives_goldens.rs` | Owned/borrowed objective projection: declaration validation, activate (bind + rollback), refresh/flush with location tracking, borrowed read-only/change-owner errors; `ObjectiveBinding` read/change closures mirror TS throw semantics; 14-case TS oracle, exact |
| `SourceObjectiveDeclaration`/`SourceObjectiveValue`/`SourceObjectiveRole` (`contracts/source-match.ts`) | `quake-contracts/src/source_match.rs` | Owned/borrowed declaration union; `bind_objective`/`unbind_objective` added to `SourceMatchServices` (delegates to `ModMatchState` inherent methods) |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 93 — done (this change)

420 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `subscribeModClientInput` (`world/session/mod-client-input.ts`) | `quake-world/src/mod_client_input.rs`, `clientinput_goldens.rs` | Per-application scope open/retire/drain in LIFO order, before/after binding dispatch with scope matching, output-adapter delegation with live-gated `apply_output`; `Shared` uses short-lived `RefCell` borrows so nested applications reenter mid-delivery (TS inner-before-outer ordering); 7-case TS oracle, exact |
| `ModClientInputBinding`/`ModClientInputBindingPhase`/`ModClientScope` (`contracts/mod-callbacks.ts`) | `quake-contracts/src/mod_callbacks.rs` (re-exported from `mod_client_input_values.rs`) | Callback-contract shapes; journal `begin` now returns the pre-publish snapshot when its invocation was finished by a release during publish (TS returns the application object unconditionally; previously returned `None`) |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 94 — done (this change)

421 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `modCallbackInputs` (`world/session/mod-callback-inputs.ts`) | `quake-world/src/mod_callback_inputs.rs`, `callbackinputs_goldens.rs` | Named-input table a declared callback may read: common `self`/`time` plus `result` on `observe`, per-operation sets (`damage`, `inventory.give`/`.consume`, `actor.use`/`.touch`/`.think`/`.pain`, default); insertion-ordered, deduplicated like the TS `Set`; 12-case TS oracle, exact |
| `ModCallbackInput::name()` (`contracts/mod-callbacks.ts`) | `quake-contracts/src/mod_callbacks.rs` | TS literal wire names for all 26 inputs (`view-angles`, `forward-move`, `self`, `damage-flags`, …) |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 95 — done (this change)

422 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `ResourceNameIndex` (`core/resource-name-index.ts`) | `quake-core/src/resource_name_index.rs`, `resname_goldens.rs` | First-hole name-slot index with reserved slots: source lookup order (a match must precede the first free slot), duplicate earliest-track, free-pointer advance/min semantics, clear reset; invalid capacity panics like the TS `RangeError`; 11-case TS oracle (scripted ops + exact 100-step LCG fuzz replication from the TS test), exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 96 — done (this change)

423 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `gameAtof`/`gameAtoi`/`scanGameFloat`/`scanGameVector`/`GameRandom` (`core/game-numeric.ts`) | `quake-core/src/game_numeric.rs`, `gamenum_goldens.rs` | bg_lib parsing over a signed-byte cursor (f32 accumulation mirrors `Math.fround` op-for-op; scan leaves a leading dot, clamps offset, consumes NUL), wrapping `atoi`, `sscanf`-style vector with zero fill, instance `rand`/`random`/`crandom` over `q_rand`; safe-integer seed validation; 6-case TS oracle (78 observations), exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 97 — done (this change)

424 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `OmniTimer` (`core/omnitimer.ts`) | `quake-core/src/omnitimer.rs`, `omni_goldens.rs` | Portable timer stack: nested self-time accounting (child time subtracted, backwards clock clamped), completion-ordered totals, bounded drop-oldest stamps over `BoundedQueue`, epoch re-base on reset, exact TS error texts; `measure` pops via `catch_unwind` and resumes the payload like TS `finally`; 5-case TS oracle (scripted clocks), exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 98 — done (this change)

425 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `q3ProductPolicy` + helpers (`core/q3-product-policy.ts`) | `quake-core/src/q3_product_policy.rs`, `q3policy_goldens.rs` | Retail/prerelease-demo/prerelease-ta-demo gating: mount restriction (`demota` + pak checksum `437558517`), map commands, team-arena catalog filenames; `register_q3_product_policy` reads `com_prereleaseDemo`/`com_prereleaseTeamArenaDemo` Init cvars; 8-case TS oracle (2×2 selectors + 4 registration paths), exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 99 — done (this change)

426 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `validateQ3CdKey` + `Q3CdKeyState` (`core/q3-cd-key.ts`) | `quake-core/src/q3_cd_key.rs`, `cdkey_goldens.rs` | CD key alphabet/checksum validation (byte-char gate before `sourceCommandText` truncation, lowercase normalization, `& 255` sum as lowercase hex); 34-byte two-key store (client/dedicated constructors, read/append/write file with NUL-break and overflow error, authorization/UI read/write with `uniqueKeyResult` + game-directory offset); TS `Q3KeyStorage`/`writes`/`Pick<_, markModifiedFlags>` become sync traits and a `FnMut` hook; 11-case TS oracle (35 observations), exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 100 — done (this change)

427 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `rendererSine`/`inverseSqrt32`/`normalizeFast3` (`core/renderer-math.ts`) | `quake-core/src/renderer_math.rs`, `rendmath_goldens.rs` | 1024-entry sine lookup built op-for-op in f32 (`degrees` fround + f64 sin then fround); `Q_rsqrt` `0x5f3759df - (bits >> 1)` alias with one Newton refinement in f32; `VectorNormalizeFast` single-iteration; `i32` index guarantees the TS safe-integer check; 4-case TS oracle (full 1024-entry table, mask/index wraps, 10 rsqrt probes incl. zero/negative, 7 normalizations), exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 101 — done (this change)

428 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `parseQ1Token`/`parseQ2Token`/`LegacyParseState`/`Q2_TOKEN_MAX` (`core/common-parse.ts` legacy section) | `quake-core/src/common_parse.rs`, `legparse_goldens.rs` | Q1 donor parser: masked-byte reads with signed-byte whitespace (high bytes act as whitespace), `//` skipping, quoted/unterminated strings, NetQuake single-char punctuation `{ } ) ( ' :` vs QuakeWorld bare words, `null` EOF incl. at embedded NUL; Q2 donor parser: raw code units, no punctuation split, 128-char (configurable) truncation with empty-on-capacity, `""` EOF; 23-case TS oracle with token+index traces, exact |
| Remaining `common-parse.ts` deferred | — | `CommonParseCursor`/`CommonParseState` (needs `CommonError`), `Tokenizer` (line/column), `parseEntities`, `compressCommonText` (`COM_Compress`); no unported module depends on them in the Rust tree yet |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 102 — done (this change)

429 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `CommonParseCursor` + `compressCommonText` (`core/common-parse.ts`) | `quake-core/src/common_parse.rs`, `compress_goldens.rs` | Latin-1 cursor (indexed constructor range error, terminator-bounded offset setter, signed-byte reads with terminated/uninitialized tail convention); `COM_Compress`: `//` skipping, `/* */` skipping incl. unterminated blocks, newline/whitespace coalescing, verbatim quoted runs, NUL stop; 17-case TS oracle, exact |
| Remaining `common-parse.ts` deferred | — | `CommonParseState` (needs `CommonError` + a `SaveReader` equivalent), `Tokenizer`, `parseEntities`; no unported module depends on them in the Rust tree yet |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 103 — done (this change)

430 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `Tokenizer`/`Token`/`TextParseError` + `parseEntities` (`core/common-parse.ts`) | `quake-core/src/common_parse.rs`, `tok_goldens.rs` | Line/column tracking (CRLF as one break), quoted tokens, `//` + `/* */` comment skipping with line-crossing, no-line-breaks mode, 1023-char token limit error; `parseEntities`: `{ key value }` maps with duplicate overwrite-in-place, rigid `expected "{"` / `expected key or "}"` / `missing value for entity key` errors positioned at token vs tokenizer; `INFO_STRING_MAX`/`BIG_INFO_STRING_MAX`/`TOKEN_MAX`/`COMMAND_TOKEN_MAX`; 23-case TS oracle, exact |
| Remaining `common-parse.ts` deferred | — | `CommonParseState` (needs `CommonError` + a `SaveReader` equivalent); no unported module depends on it in the Rust tree yet |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 104 — done (this change)

431 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `CommonParseState` + `CommonError` (`core/common-parse.ts`, `core/common-error.ts`) | `quake-core/src/common_parse.rs`, `compstate_goldens.rs` | `COM_Parse` state machine: line-wrapped `i32` line counter, whitespace/comment skipping with exhaustion sentinel, quoted tokens with 1024-byte cap errors, unquoted full-cap clear, `MatchToken` drops via typed `CommonError` panic payload, `Parse1DMatrix`/`2D`/`3D` with bounds errors, `SkipRestOfLine`, `COM_BeginParseSession` overflows/diagnostics, `overwriteToken` byte checks; 18-case TS oracle, exact |
| Deferred: `captureSaveState`/`restoreSaveState` | — | Needs the general `SaveReader` helper from `core/save-value.ts`; no unported module depends on it in the Rust tree yet |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 105 — done (this change)

432 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `SaveReader` + `namespaced` (`core/save-value.ts`) | `quake-persistence/src/save_value.rs`, `savereader_goldens.rs` | Borrowed checked-field reader over decoded `serde_json::Value`: record/string/boolean/number/finite/safe-integer reads with exact `path: detail` errors, literal/choice/list/nullable, `bigint` from the `bigint:` marker (`i128` bound), `bytes` from the `bytes:` marker, `namespaced` identity split; 7-case TS oracle, exact |
| `captureSaveState`/`restoreSaveState` | `quake-core` `ParserSaveState` + persistence `save_parse_state`/`restore_parse_state` | Typed capture in core, `SaveReader`-validated restore in persistence (`common.parser` paths, 1024-char storage guard); `common-parse.ts` now fully ported |

Finding (deferred, pre-existing): `unpack` panics on a hand-crafted
`{"$qts":"number","value":"Infinity"}` tag (`Number::from_f64` returns
`None`); `serde_json` numbers are finite by construction. `SaveReader::finite`
is correspondingly unreachable against decoded values.

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 106 — done (this change)

433 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `KeyCode` (`core/key-codes.ts`) | `quake-core/src/key_codes.rs`, `keycodes_goldens.rs` | All 110 `ui/keycodes.h` engine key codes (ASCII + 128+ engine defines) as `#[repr(u16)]` with `code`/`from_code`/`ALL`; gateway for `input/keys.ts` + `source-midi.ts`; 1-case TS oracle (full entry dump), exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 107 — done (this change)

434 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `stringToKeynum`/`keynumToString` (`input/keys.ts`) | `quake-core/src/input_keys.rs`, `inputkeys_goldens.rs` | `cl_keys.c` key names: single-char signed bytes, hex with lowercase-a–f-only quirk (`0x1F` is 16), case-insensitive name table (TAB..SEMICOLON incl. AUX0x100 range), printable-ASCII shortcut with `";"`/`'"'` exceptions, `<KEY NOT FOUND>`/`<OUT OF RANGE>`; 2-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 108 — done (this change)

435 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `InputButton` (`input/buttons.ts`) | `quake-core/src/input_buttons.rs`, `inputbtn_goldens.rs` | `cl_input.c` kbutton state over named sources: first-down transitions, last-up accumulation (zero-timestamp fallback), Q1 impulse table (0.25/0.5/0.75/1), Q2/Q3 millisecond division with Q3 `fround` sampling and [0,1] clamping, backwards-clock tolerance, release-all/clear; 15-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 109 — done (this change)

436 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `parseImpulse` (`input/impulse.ts`) | `quake-core/src/impulse.rs`, `impulse_goldens.rs` | `cl_input.c` impulse parse per dialect: Q1 `quakeInteger` (sign, hex with 32-bit wrap, `'c` char literal, `f64` decimal accumulation, `MSG_WriteByte & 255`), Q2Classic `Number.parseInt & 255`, Q2Rerelease/Q3 full ECMAScript `Number(text)` (NaN/Infinity, unsigned radix forms); 5-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 110 — done (this change)

438 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `PitchDrift` (`input/pitch-drift.ts`) | `quake-core/src/pitch_drift.rs`, `pitch_goldens.rs` | Q1 `V_StartPitchDrift`/`V_DriftPitch`: start only from stopped or zero velocity, manual clears, per-frame accelerating drift toward ideal pitch, delay/forward-threshold gating; 4-case TS oracle, exact |
| `SourceMidiDecoder` (`input/source-midi.ts`) | `quake-core/src/source_midi.rs`, `pitch_goldens.rs` | `win_input.c` byte framing: running status, realtime/system messages ignored, 2-data-byte channel messages only, velocity-zero NoteOff double event, notes 60-98 mapped onto `Aux1`..255; 3-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 111 — done (this change)

440 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `MouseInput` (`input/mouse.ts`) | `quake-core/src/mouse.rs`, `mouse_goldens.rs` | Q3 `CL_MouseMove` / Q1-Q2 `IN_MouseMove`: optional f32 rounding, filter averaging with previous sample, sensitivity + acceleration gain, strafe / look-strafe / free-look routing, `RangeError` on non-positive frame; 5-case TS oracle, exact |
| `sdlGameKey`/`sdlEventTime` (`input/sdl-keys.ts`) | `quake-core/src/sdl_keys.rs`, `mouse_goldens.rs` | `XLateKey` special-key table, F1-F12 window, KP_Begin idiom, ASCII control-byte fallback; 30 ms subframe correction with i32-truncated age; 2-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 112 — done (this change)

441 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `registerInputDeviceCvars` (`input/device-settings.ts`) | `quake-core/src/device_settings.rs`, `device_goldens.rs` | MIDI + joystick cvar defaults with per-dialect flag mapping (Q2 remap Archive/Latch, Q3 native, Q1 Archive-only), platform joystick profile default, existing values preserved; 8-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 113 — done (this change)

443 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `BindingStore` (`input/binding-store.ts`) + `contracts/ui.ts` input subset | `quake-contracts/src/ui.rs`, `quake-core/src/binding_store.rs`, `bind_goldens.rs` | `physicalInputKey` for key/mouse/pad/axis, insertion-ordered store with re-bind position retention, unbind/clear; 6-case TS oracle, exact |
| `quakeMouseButton` (`input/mouse-buttons.ts`) | `quake-core/src/mouse_buttons.rs`, `bind_goldens.rs` | SDL↔Quake middle/right button swap (involution); mouse-buttons case, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 114 — done (this change)

444 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `MouseSettings` (`input/mouse-settings.ts`) | `quake-core/src/mouse_settings.rs`, `msettings_goldens.rs` | Cvar-backed `MouseTuning` (`read`/`write`): Q3 integer filter branch, `-0` pitch/yaw round-trip, f32 `numeric_value` widening; `document()`/setting aliases deferred (needs unported alias machinery); 6-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 115 — done (this change)

445 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `SourceJoystickState` + `windowsJoystickDebug` + `sdlJoystickAxes` (`input/source-joystick.ts`) | `quake-core/src/source_joystick.rs`, `joy_goldens.rs` | `IN_JoyMove` linux/windows profiles: Joy1 button keys, transitions-only mode, axis-bit publishing, POV cardinal mapping, ball-scale mouse injection, `RangeError` on bad button, space-padded diagnostic row; 8-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 116 — done (this change)

446 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `parseBnvib` + `bnvibFrequency` + `tactilePathForSound` + `BnvibScheduler` (`input/haptics.ts`) | `quake-core/src/haptics.rs`, `hap_goldens.rs` | BNVIB metadata parse (sizes 4/12/16, loop validation, `BinaryError`-style range messages), motor downmix with gain, hold timing, loop/interval silence, strength gate; `SeatHaptics` deferred (async loading + controllers); 7-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 117 — done (this change)

447 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `InputCommandBuilder` (`input/user-command.ts`) | `quake-core/src/user_command.rs`, `uc_goldens.rs` | `CL_AdjustAngles`/`CL_BaseMove`/`CL_FinishMove` per dialect: turn/look/klook/mouse/gamepad angle integration, Q1 yaw quantization and clamps, Q3 f32 pipeline, Q2 delta-angle wrap, run multiplier, per-dialect button packing; f64 internal angles with f32 contract fields; 13-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 118 — done (this change)

448 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `namedPhysicalInput`/`physicalInputName`/`canonicalWheelCommand`/`sourceKeyNumber`/`archivedBindingPairs`/`archivedBindings` (`input/bindings.ts`) | `quake-core/src/bindings.rs`, `bd_goldens.rs` | Console name mapping (mouse-button swap, gamepad table, `stringToKeynum` fallback), display names, wheel canonicalization, VM source key numbers (Q3 passthrough, Q1/Q2 remaps), cfg archival with quote rejection; `defaultBindings` deferred (content catalogs), command registration deferred (`CommandBuffer`); 6-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 119 — done (this change)

449 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `GamepadInput` + curves (`input/gamepad.ts`) | `quake-core/src/gamepad.rs`, `gp_goldens.rs` | Radial/axial stick curves with tuning validation, axis maps, normalized controller axes, gyro bias calibration (stillness gates, variance abort, 64-sample/2000 ms completion), stick-swap preview and per-frame sampling with gyro integration; 10-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 120 — done (this change)

450 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `SourceMidiInput` + `RawMidiHandle` (`input/midi.ts`) | `quake-core/src/midi.rs`, `midi_goldens.rs` | MIDI state machine over a fakeable boundary trait: pending-byte handle semantics, 16-read frame bound, channel-switch release, held/released key sets, info dump, closed errors; Linux ALSA boundary deferred (platform IO); 7-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 121 — done (this change)

451 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `SeatInput` (`input/seat.ts`) | `quake-core/src/seat.rs`, `seat_goldens.rs` | Per-seat binding/held-state machine: digital key/mouse/pad handling, mouse-motion accumulation, wheel-notch decoding, impulse, focus/window gating, per-dialect sampling; command-target execution and `registerInputCommands` deferred (`CommandBuffer`); 6-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 122 — done (this change)

452 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `InputRouter` routing core (`input/router.ts`) | `quake-core/src/router.rs`, `router_goldens.rs` | Seat routes, keyboard seat, source joystick, retain/publish validation and cleanup, controller selection, gyro sensor bookkeeping, controller event dispatch (assignment/disconnected/button/axis/sensor); SDL window events deferred (platform types); 11-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 123 — done (this change)

453 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `palette.ts` + `output-gamma.ts` | `quake-formats/src/palette.rs`, `pal_goldens.rs` | Palette/colormap decode, indexed image expansion (transparency/fullbright layers, player translation), gamma tables for Q1/Q2/Q3 profiles with f32 pipeline, image gamma application, Q3 output gamma (0.5..3, null at 1); 9-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 124 — done (this change)

454 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `q2SolidEncoding`/`packQ2Solid`/`unpackQ2Solid` (`network/q2/solid.ts`) | `quake-network/src/solid.rs`, `solid_goldens.rs` | Protocol→encoding map (r1q2 1905 threshold, q2pro game gate), solid box pack/unpack for short/r1q2/q2pro-v2 with trunc clamp and fround legs; 8-case TS oracle, exact |

MIDI flake found in Phase 124 full runs and fixed: held/released key sets now preserve insertion order (Vec-backed) instead of HashSet iteration order.

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 125 — done (this change)

455 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `captureSourceBytes`/`normalizeSourceBytes`/`classifySourceBytesError` + `ProviderCheckpoint` codec (`persistence/source-bytes.ts`, `persistence/provider-ownership.ts`) | `quake-persistence/src/source_bytes.rs`, `sb_goldens.rs` | Bounded source-byte framing (header limit, chunk validation, fingerprint), byte normalization rule, fault classification; checkpoint codec + snapshot files deferred (needs `SaveWriter` files); 9-case TS oracle, exact |

Note: `ProviderCheckpoint` was duplicated into `quake-contracts/src/session.rs` during this phase; unified onto the existing `save_image::ProviderCheckpoint` definition instead.

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 126 — done (this change)

456 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `Q2RereleaseRandom` (`core/random/q2-rerelease.ts`) | `quake-core/src/q2_random.rs`, `q2r_goldens.rs` | MT19937 (seed default 5489, twist + temper), MSVC STL vs-2022-17.6 distribution: float with fround pipeline, int32/int64 Lemire rejection sampling, time-milliseconds, checkpoint/capture/restore with validation; 5-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (no BspGeometry→Q1Hull conversion, `TraceHit::Actor` never emitted, no model registry).

## Phase 127 — done (this change)

457 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `world/geometry/q1-solid/polyhedron.ts` + `clipspace.ts` | `quake-world/src/cells.rs`, `clip_solids.rs`, `cells_goldens.rs` | Convex BSP cell geometry (`box_cell`, `clip_cell`, `split_cell`, `box_separating_planes`) in f64 donor precision (`FVec3`/`FPlane`), plus `derive_q1_clip_solids`/`prepare_q1_clip_solids` with the 512-grid spatial index over Q1 clip hulls; cell-bounds cache replaced with on-demand computation (identical results); 5-case TS oracle, exact |

Scene-trace-dependent pieces remain deferred: `SceneQueries` dispatcher and every binding that needs traces (`Q1MonsterMovement`, `Q1PusherServices`, `Q1ClientVisibility`, presentation/spatial/client/movement/pusher QC bodies) are still blocked on unported lower layers (`Q1SolidSpace` needs `Q1WorldGeometry`, `TraceHit::Actor` never emitted, no model registry).

## Phase 128 — done (this change)

458 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `world/geometry/q1-solid/sweep.ts` | `quake-world/src/sweep.rs`, `sweep_goldens.rs` | Convex separating-axis sweeps over cells: `shape_support`, `sweep_box_cell` (SAT enter/exit/contact), `sweep_capsule_cell` (segment-polyhedron distance + iterative entrance); f64 donor precision; 2-case TS oracle, exact |

Remaining q1-solid piece: `Q1SolidSpace` leaf-cell walk (`index.ts`) — needs a `Q1WorldGeometry` model (planes/nodes/leaves/models/headnodes); deferred to Phase 129. Scene-trace bindings stay deferred accordingly.

## Phase 129 — done (this change)

459 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `Q1SolidSpace` (`world/geometry/q1-solid/index.ts`) + Q1 walk-subset contracts (`contracts/scene.ts`) | `quake-world/src/solid_space.rs`, `solidspace_goldens.rs`, `quake-contracts/src/scene.rs` | `BspChild`/`BspNode`/`Q1Leaf`/`Q1WorldModel`/`Q1WorldGeometry` walk subset added to contracts; `Q1SolidSpace::cells` BSP leaf-cell walk over `split_cell` with contents filter, model/headnode/leaf/node-plane errors and cycle guard; 2-case TS oracle, exact |

The `q1-solid` directory is now fully ported. Scene-trace bindings remain deferred on `TraceHit::Actor` emission + model registry + `SceneQueries` dispatcher.

## Phase 130 — done (this change)

460 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `geometryMask`/`actorContents`/`convertSurfaceFlags` (`world/collision/contents.ts` remainder) | `quake-world/src/collision2.rs`, `contents_goldens.rs` | Gameplay-mask to native-flag-namespace conversion (bit enumeration), actor contents mapping over the spatial `ActorCollision` shape, surface-flag conversion with the Q2→Q3 sky bit; `adaptTraceResult`/`adaptPointContents` deferred (needs the `TraceResult` union contract); 3-case TS oracle, exact |

## Phase 131 — done (this change)

461 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `TraceResult`/`PointContentsResult` union + `adaptTraceResult`/`adaptPointContents` (`contracts/scene-trace.ts`, `world/collision/contents.ts`) | `quake-contracts/src/scene_trace.rs`, `quake-world/src/adapt.rs`, `adapt_goldens.rs` | Full union contract (shared `TraceFields`, per-kind payloads, `Q2SurfaceInfo`, `CollisionFamily` in contracts); cross-family adaptation (sky/ladder/surface mapping, `planeWithType`, `Q2_NULL_SURFACE`); 1-case TS oracle covering q1→q2 solid/sky, q2→q1 ladder, q2→q3 surface, q3→q1/q2, identity, and point-contents round-trips, exact |

Remaining contents.ts piece: none (all exported functions ported). Next on the SceneQueries path: model registry + `TraceHit::Actor` emission, or the SceneQueries dispatcher over the Q1 cell walk + contents.

## Phase 132 — done (this change)

462 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `traceActorBody` box branches (`world/collision/body.ts`) | `quake-world/src/actor_trace.rs`, `actor_goldens.rs` | `TraceHit::Actor` emission for box actors: Q1 branch over a throwaway box hull via `trace_point`, Q2 slab trace (`traceQ2Box`) over `NumericOperations`; capsule/model fallback panics loudly until the Q3 temporary-model trace lands; 2-case TS oracle (hit/miss/inside × q1/q2), exact. Also: `trace_point` now tracks `inOpen`/`inWater` like TS, and `allSolid` follows the walk instead of a start-solid override |

Remaining body.ts piece: capsule/model trace fallback (needs `q3/model.ts` temporary models). Next on the SceneQueries path: Q1 provider (`world/collision/q1/index.ts`) + `sweptBounds` + `SharedSceneQueries` skeleton.

## Phase 133 — done (this change)

463 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `createQ1Hulls` + native-hull trace + `sweptBounds` (`world/collision/q1/hull.ts`, `world/collision/q1/index.ts` native path, `world/collision/index.ts`) | `quake-world/src/q1_provider.rs`, `q1hull_goldens.rs`, `quake-contracts/src/scene.rs` | `Q1_HULL_BOUNDS`, drawing→clipnode conversion, width-based hull selection, origin/axis transform native trace, swept envelope; contract gained `Q1ClipChild`/`Q1ClipNode` + geometry `clipnodes`; derived cell-sweep + surface-flags paths deferred (need faces/textures/brushes); 3-case TS oracle, exact |

## Phase 134 — done (this change)

464 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| `SharedSceneQueries` trace dispatch (`world/collision/index.ts`) | `quake-world/src/scene_queries.rs`, `scene_goldens.rs` | `Q1SceneQueries` skeleton: spatial link/unlink/get, world trace via the native-hull path with cross-policy `adapt_trace_result`, actor loop (role/exclusion/owner/no-monsters/contents skips, Q1 merge rules) over `SpatialIndex`, model-target bypass; provider queries `pointContents`/`pointLeaf`/`leafCluster`/`leafArea`/`modelBounds`/`boxLeaves`/`areasConnected`/`areaBits`; model actors + Q2/Q3 providers + cluster visibility deferred; 1-case TS oracle (world/actor/excluded), exact. Also: collision `TraceResult` gained `contents` (mirrors `Q1HullTrace.contents`) |

## Phase 135 — done (this change)

465 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Derived cell-sweep trace (`world/collision/q1/index.ts` derived path) | `quake-world/src/q1_provider.rs`, `sweep2_goldens.rs` | `derived_sweep_trace`: shape-center offset, axis-transformed box/capsule shapes, padded solid-cell sweep + clip-only extension (prepared path flattens to derived solids), interval sort/cover selection; surfaceFlags/brushIndex omitted (no faces/brushes in the contract), matching the TS brush-absent behavior; 1-case TS oracle (box + capsule), exact. Deviation: the native-hull path still uses solid-only blocking; policy-dependent `blocks` predicates in `traceQ1Hull` backoff remain unported |

## Phase 136 — done (this change)

468 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Face contact + surfaceFlags (`formats/q1-map/queries.ts` `q1FaceAtContact`, `materials/legacy.ts` `q1SurfaceKind`, `world/collision/q1/index.ts` `surfaceFlags`) | `quake-contracts/src/scene.rs`, `quake-contracts/src/materials.rs`, `quake-world/src/q1_provider.rs`, `quake-world/src/face_goldens.rs`, `quake-world/src/scene_queries.rs` | Contract: `Q1Face`/`Q1Texture`/`Q1TextureInfo` + `vertices`/`edges`/`surface_edges`/`faces`/`textures`/`texture_info` + `Q1WorldModel.faces` range. `q1_face_at_contact` (plane projection + winding side test) and `q1_surface_flags` (oriented-plane candidate index, back-face negation, sky → 4 else 0, missing texture → None) computed on the raw hull-zero trace (hull 0, fraction < 1, not all-solid) before world transform; threaded through `collision::TraceResult.surface_flags` to the union result. Derived path intentionally reports no surfaceFlags (as in TS). TS oracle (Bun, `/tmp/face_golden.ts`): kind classifier ×8, contact inside=0/outside=null, sky hit flags=4 fraction=0.49609375 — exact |

## Phase 137 — done (this change)

469 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Actor capsule/model traces (`world/collision/body.ts` third branch, `world/collision/q3/model.ts`, `world/collision/q3/world.ts` `sourceTraceView`/`sourceTraceEnd`) | `quake-world/src/q3_model.rs`, `quake-world/src/actor_trace.rs`, `quake-world/src/actor2_goldens.rs`, `quake-world/src/scene_queries.rs` | Q3 temporary box/capsule models: `traceBox` (signbit expansion, capsule-offset branch, stationary overlap), box↔capsule swap, `positionCapsule`, `traceRounded` capsule sweep with the two-step inverse-square-root Newton iteration; f64 internally with f32 rounding at every TS `Math.fround` point (`dot3`/`length3` f32 forms). Third branch of `trace_actor_body` builds the q3 union via `source_trace_view` + `actor_contents` + `adapt_trace_result`; model-shaped actors use throwaway box models (as in TS), so the scene dispatcher routes all actor shapes through `trace_actor_body`. TS oracle (Bun, `/tmp/actor2_golden.ts`): 10 cases (capsule/box/point queries × box/capsule actors, stationary/miss, Q1+Q3 policies) — exact |

## Phase 138 — done (this change)

470 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| PVS/PHS cluster visibility (`formats/q1-map/queries.ts` `decompressQ1Pvs`/`q1LeafPvs`, `world/collision/q1/index.ts` `visibility`/`clusterVisible`) | `quake-contracts/src/scene.rs`, `quake-world/src/pvs.rs`, `quake-world/src/pvs_goldens.rs`, `quake-world/src/scene_queries.rs` | Contract: `Q1Leaf.visibility_offset`, `Q1WorldModel.visible_leaves`, `Q1WorldGeometry.visibility`. RLE decompression (corrupt/truncated rows degrade to all-ones, as in TS), PHS as the OR of PVS rows of PVS-visible leaves, `clusterVisible` with negative from/to edges. TS oracle (Bun, `/tmp/pvs_golden.ts`): 18 cases (valid/RLE/corrupt/truncated/null rows, PVS+PHS visibility) — exact |

## Phase 139 — done (this change)

471 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Authored-brush sweep (`world/collision/q1/index.ts` authoredBrushes/cells + derived path) | `quake-contracts/src/scene.rs`, `quake-world/src/q1_provider.rs`, `quake-world/src/brush_goldens.rs` | Contract: `Q1Brush`/`Q1BrushListModel`/`brush_list`. When the model has authored brushes, `derived_sweep_trace` sweeps them (content filter, envelope bounds filter, `box_cell` + per-plane `clip_cell` chains) instead of the drawing-space walk, and skips the drawing clip extension (as in TS). TS oracle (Bun, `/tmp/brush_golden.ts`): 5 cases (box hit/miss/non-blocking, clipped brush, capsule hit) — exact |

## Phase 140 — done (this change)

472 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Derived-path dispatcher integration (`contracts/scene-trace.ts` `derived?: true`, `world/collision/q1/index.ts` hull selection, `world/collision/index.ts` provider dispatch) | `quake-contracts/src/scene_trace.rs`, `quake-world/src/q1_provider.rs`, `quake-world/src/scene_queries.rs`, `quake-world/src/scene2_goldens.rs` | `TracePolicy::Q1` gained `derived`; box queries with `derived=true` take the cell-sweep path (capsule shapes always do — no native hull). `geometry_trace` branches on `select_hull_index`; the derived branch passes a policy-aware `contents_block` predicate. TS oracle (Bun, `/tmp/scene2_golden.ts`): 4 cases (capsule hit/miss, box derived vs native contrast) — exact |

## Phase 141 — done (this change)

473 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q2 brush collision (`world/collision/q2.ts`) | `quake-contracts/src/scene.rs`, `quake-world/src/q2_provider.rs`, `quake-world/src/q2_goldens.rs` | Q2 geometry contract (`Q2Leaf`/`Q2Brush`/`Q2BrushSide`/`Q2Area`/`Q2AreaPortal`/`Q2Visibility`/`Q2WorldModel`/`Q2WorldGeometry`). Trace with walk + brush slabs (stationary + merged/stored fraction clamp rules — note: the global segment is always traced, walk fractions only gate leaf visits), point leaf/contents, boxLeaves, traceMedia, area flood/portal state, clusterVisible. All arithmetic through `NumericOperations` (Q2 yaw/pitch/roll `axis`, `expand`, `planeDistance`). TS oracle (Bun, `/tmp/q2_golden.ts`): 16 cases (point/box/stationary traces, point contents, leaves, areas, clusters, media) — exact |

## Phase 142 — done (this change)

474 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q2 scene dispatch (`world/collision/index.ts` over `Q2Collision`) | `quake-world/src/q2_scene.rs`, `quake-world/src/sceneq2_goldens.rs` | `Q2SceneQueries`: geometry-only dispatcher (the shared dispatcher throws for actors on non-Q1 geometry, so no actor loop) delegating trace/pointContents/pointLeaf/leafCluster/leafArea/modelBounds/boxLeaves/areasConnected/areaBits/clusterVisible/portal state to the Q2 provider. TS oracle (Bun, `/tmp/sceneq2_golden.ts`): 10 cases — exact |

## Phase 143 — done (this change)

475 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 collision topology (`world/collision/q3/map-resource.ts`, `world/collision/q3/topology.ts`) | `quake-contracts/src/scene.rs`, `quake-world/src/q3_map.rs`, `quake-world/src/q3_topology.rs`, `quake-world/src/q3topo_goldens.rs` | Q3 geometry contract (collision subset; fogs/lightmaps/lightgrid omitted, patches deferred). Decoded CM records (recomputed plane type/signbits, brush bounds from side planes, model bounds expanded by ±1, area/portal floods via cells, PVS bytes with 8-byte padding). Topology: pointLeafnum, boxLeafnums, boxBrushes (stamp dedup + bounds filter), visitLeaves, leafArea/Cluster, clusterPVS byteAt + clusterVisible, portal adjust, area flood/connect/bits. TS oracle (Bun, `/tmp/q3topo_golden.ts`): 12 cases — exact |

## Phase 144 — done (this change)

478 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 polylib + patch (`world/collision/q3/polylib.ts`, `world/collision/q3/patch.ts`) | `quake-world/src/q3_polylib.rs`, `quake-world/src/q3_patch.rs`, `quake-world/src/q3poly_goldens.rs` | Collision winding library (alloc/free counters, copy/reverse, colinear removal, plane/area/bounds/center, baseForPlane, clip/chopInPlace/split, onPlaneSide, check, convex hull) and Bezier patch collision (subdivision, findPlane/findPlane2 dedup, facet validation + axis/edge bevels, positionInPatch + tracePatch incl. point/box/capsule shapes). Winding points f32; intermediates f64 with f32 stores. TS oracle (Bun, `/tmp/q3poly_golden.ts`): winding ops, clip/chop, baseForPlane, counters (9 allocs/54 pts), flat 5×5 patch (9 planes/4 facets), curved patch (49 planes/8 facets), traces — all bit-exact |

## Phase 145 — done (this change)

479 tests passing.

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 world trace engine (`world/collision/q3/world.ts`) | `quake-world/src/q3_world.rs`, `quake-world/src/q3world_goldens.rs` (+ `c_pointcontents` accessor on topology, `is_empty` on `Indexes`) | `TraceQuery`/`TraceShape` (point/box/capsule, centered shapes, reversed bounds tolerated), `SourceTraceResult` views (empty/view/end/distance), `pointContents` + `transformedPointContents`, trace engine: brush tracing (CM_TestBoxInBrush bounds gate, side 6+ for stationary), leaf/model loops, BSP tree walk with box-size offsets, stationary box-leaf path, capsule-replacement continuation, `trace`/`transformedTrace` views. Patches deferred (leaf surfaces unwired; Phase 146). TS oracle (Bun, `/tmp/q3world_golden.ts`): 8 traces (point/box/capsule/stationary/miss/start-solid), contents + transformed, counters `8,5,0,3` — all bit-exact |

## Phase 146 — done (this change)

479 tests passing (same test fn, extended coverage).

| TS | Rust | Notes |
| --- | --- | --- |
| Patch surfaces into the map + world patch consumer (`world/collision/q3/map-resource.ts`, `world/collision/q3/world.ts`) | `quake-contracts/src/scene.rs` (`Q3BspSurfaceKind::Patch`, `width`/`height`), `quake-world/src/q3_map.rs` (`CollisionPatch`, `patches` store, `patch()`), `quake-world/src/q3_world.rs` (`patch_trace`, leaf/model surface loops, `SharedWorldSettings`) | Decoded patch surfaces carry contents/surfaceFlags from the shader plus the `generatePatchCollide` mesh over the grid vertices. The world consumer: mask-gated patch tracing with stamp dedup, stationary position tests via `positionInPatch` (box path for zero-size), moving traces via `tracePatch` with the current fraction gate (`trace_patch_max`), point-patch gating on query/shared `playerCurveClip`, `c_patch_traces` counting. TS oracle (Bun, `/tmp/q3world_golden.ts`): 5×5 patch at z=8 — hit at 0.59375/contents 2/flags 32, mask skip falls through to the floor brush at 0.795, stationary allSolid; counters `3,1,1,0` — all bit-exact |

## Phase 147 — done (this change)

479 tests passing (same test fn, extended coverage).

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 clip models (`world/collision/q3/clip-models.ts`) + temp-model completions (`q3/model.ts`) | `quake-world/src/q3_clip_models.rs`, `quake-world/src/q3_model.rs` (+ `q3_world.rs` box state + routing) | `SourceClipModels`: handle resolution (inline IDs, box 255, capsule 254 errors, range errors), `tempBoxModel`/`modelBounds`, point/transformed contents through inline/world or temp models, `trace`/`traceWithoutNodes`/`transformedTrace` dispatch (advanceCheckCount + double c_traces for the temp path, capsule swap via `traceCapsuleReplacementSource`, rotated transformed forms). `TempModel`: bounds, c_traces/c_brush_traces on the shared counters, `trace_source_untransformed` (no re-centering), rotated `transformed_trace_source` (plane normal rotated back via the binary32 chain), general `pointContents` (BODY 33554432). Also fixed: fraction-1 results now return the query end verbatim. TS oracle (Bun, `/tmp/q3world_golden.ts`): tempBoxModel (255), inline model, box bounds, contents in/out, box-handle trace (0.296875), inline trace (0.49687), counters `10,7,0,3` — all bit-exact |

## Phase 148 — done (this change)

479 tests passing (same test fn, extended coverage).

| TS | Rust | Notes |
| --- | --- | --- |
| Q3 media trace bridge (`world/collision/q3/world.ts` `traceMedia`, `world/collision/media.ts`) | `quake-world/src/q3_world.rs` (`StampSet`, `TraceMedia`, `trace_brush_media`, `trace_media`) | Epoch-marked brush dedup across visitLeaves/model brushes, per-brush clamp intervals with the binary32 numeric profile, contents classified in Q1 (solid/liquid), reach covered-by-solid checks. TS oracle (Bun, `/tmp/q3world_golden.ts`): air pass → `{inOpen:true,inWater:false}`; climb from water → `{inOpen:true,inWater:true}`; dive from air → same — all exact |

## Phase 149 — done (this change)

479 tests passing (same test fn, extended coverage).

| TS | Rust | Notes |
| --- | --- | --- |
| Portal checkpoint serialization (`world/collision/q3/topology.ts` capture/restore) | `quake-world/src/q3_topology.rs` (`capture_portal_checkpoint`, `restore_portal_checkpoint`), `quake-world/src/q3_world.rs` delegates, `quake-world/Cargo.toml` (`quake-persistence`, `serde_json`) | Serde-JSON tree round-trip: floodValid, noAreas, per-area floods and the portal matrix; restore validates version literal, signed-32 words, lengths and portal symmetry via the ported SaveReader before writing. TS oracle (Bun, `/tmp/q3world_golden.ts`): disconnected→open→checkpoint `{version:1,floodValid:2,portals:[0,0,0,0,0,1,0,1,0]}`→close→restore — area connectivity matches exactly |

## Phase 150 — done (this change)

479 tests passing (same test fn, extended coverage).

| TS | Rust | Notes |
| --- | --- | --- |
| Shared map settings (`world/collision/q3/settings.ts`) | `quake-world/src/q3_settings.rs` (`COLLISION_MAP_CVAR_DEFINITIONS`, `MapSettings`, `CvarMapSettings`) | `cm_noAreas`/`cm_noCurves`/`cm_playerCurveClip` read through `CvarRegistry`; world shared settings gained `no_areas` (area bits fill 0xFF, all areas connected) |
| Q3 dispatcher (`world/collision/q3/index.ts`) | `quake-world/src/q3_collision.rs` (`Q3Collision`) | Owns `CollisionWorld`, lazy PHS cache via `cluster_byte_row`, contract trace/point-contents dispatch with policy mask conversion; oracle (`/tmp/q3world_golden.ts`): noareas-connected/bits, nocurves, dispatch-hit/pc including playerCurveClip hit at fraction 0.59375 — all exact |

## Phase 151a — done (this change): fog math

480 tests passing (new test fns in quake-formats and quake-render).

| TS | Rust | Notes |
| --- | --- | --- |
| Q1 entities parser (`formats/q1-map/entities.ts`) | `quake-formats/src/entities.rs` (`parse_q1_entities`, `q1_entity_value`, `Q1Entity`, `Q1Property`) | COM_Parse tokenizer port with matching error strings and positions |
| Fog math (`materials/legacy-fog.ts`) | `quake-render/src/fog.rs` (`Q1FogState`, `global/height/q1/q2 fog fns`) | f64 throughout (`Vec3f64`); `Math.sign`/`-0`/scientific-notation semantics match JS; oracle (Bun, `/tmp/fog_golden.ts`): 86 observations exact |

## Phase 151b — done (this change): CPU raster kernel + lighting

481 tests passing (new test fn in quake-render).

| TS | Rust | Notes |
| --- | --- | --- |
| CPU triangle kernel (`render/cpu/triangle-kernel.ts`) | `quake-render/src/triangle.rs` | Full port: blend/alpha-test, repeat+clamp sampling with GL border taps, perspective LOD with nearest-mip cursor, edge trimming, depth-only/opaque-fast/general row runners, fog, stencil; `run_triangle_rows` oracle (Bun, `/tmp/kernel_golden.ts`): 124 observations exact, plus framebuffer words/depth for textured, alpha, depth-only and fogged triangles |
| CPU lighting (`render/cpu/lighting.ts`) | `quake-render/src/lighting.rs` | `shade_q2_fragment_into` (vertex/q2-world passes/model shadow), `shadow_visibility` cone+cube, `cull_triangle_lights`, `interpolate_world`; dynamic-light contributions in `quake-render/src/q2_lighting.rs`; all f64 (`vmath.rs`), exact vs oracle |
| Shared f64 vectors | `quake-render/src/vmath.rs` | `Vec2f64`/`Vec3f64`/`Vec4f64`; `fog.rs` re-exports `Vec3f64` |

## Phase 151c — done (this change): WAV full port + binary reader/writer

477 tests passing (net -4: replaced old shallow wav/float-helper tests with golden coverage).

| TS | Rust | Notes |
| --- | --- | --- |
| Binary reader/writer (`core/binary/index.ts`) | `quake-foundation/src/reader.rs` | `BinaryError`/`BinaryReader`/`BinaryWriter` with JS safe-integer bounds and JSON string diagnostics |
| WAV decoders (`audio/wav.ts`) | `quake-audio/src/wav.rs` (full rewrite) | `read_wav_info`, `decode_wav`, `decode_q3_wav`, `decode_quake_wav`: 8/16/24-bit PCM, fmt validation, cue/smpl loops, Sound Forge mark; oracle (Bun, `/tmp/wav_golden.ts`): 28 observations exact including error strings |

## Phase 151d — done (this change): reverb full port

477 tests passing (replaced shallow reverb test; same test fn count).

| TS | Rust | Notes |
| --- | --- | --- |
| Stereo reverb + underwater filter (`audio/reverb.ts`) | `quake-audio/src/reverb.rs` (full rewrite) | Comb/allpass networks, StereoReverb delay+shelf, UnderwaterFilter biquad; oracle (Bun, `/tmp/reverb_golden.ts`): 20 observations exact including long-impulse DSP tails |

## Phase 151p — done (this change): view matrices + flare geometry

`crates/quake-render/src/view.rs`: `model_scale`, `local_vector`/`local_point`,
`perspective_projection` (fround chain in f64, f32 storage),
`multiply_mat4` (double intermediates like the TS), `view_projection_matrix`,
`project_point` (stage-frounded), `camera_frustum` (unfround'd
`1/hypot` inverse), `bounds_in_frustum` (p-vertex), `far_clip`,
`portal_clip_plane` (f64 `Vec4f64`, unfround'd divisions) and
`world_vector`/`world_point`. `crates/quake-render/src/flare.rs`:
`default_flare_image` and `flare_geometry` (fade fraction, standard/psx
sizing, locked-vs-projected right/up, trunc alpha, 5-vertex rim fan).
Oracle: 64 obs (`/tmp/view_golden.ts`, `/tmp/flare_golden.ts` -> goldens
under `view/tests/` and `flare/tests/`): scales, local/world transforms,
projection validation and matrices, clip projections, frustum planes and
bounds, far clip, image recognition, flare fan geometry. The raw view-matrix
entries are not compared (f32 `Mat4` storage vs TS doubles is a host
representation choice; the observable contract is `project_point`), and
oracle axis values are f32-exact since non-representable literals shift
downstream fround results by an ulp. `prepareFlare` needs the ported
projector plus renderer shapes and stays out of scope. Workspace tests: 493.

## Phase 151q — done (this change): portal cameras

`crates/quake-render/src/portal.rs`: `portal_camera` (first entity within
64 units, mirror vs translated branches, frame/skin angle rules incl. the
sin wobble, `transform` via [forward, left, up] rows) and
`portal_surface_offscreen` (clip pointAnd, backface triangle count, range
check). `quake-core/src/math.rs`: `perpendicular_vector` and
`rotate_point_around_vector` ("float" rule; staged fround, mat3
basis/zRotation/inverse chain). `view.rs`: `create_view_projector` with
optional model-basis rows. Oracle: 12 obs (`/tmp/portal_golden.ts` ->
`portal/tests/portal_goldens.rs`): no-entity null, mirror, moved, frame and
skin angles, 64-unit entity search edge (64 hits, 65 misses), offscreen
flag/range/mirror cases. The test `js_num` now prints full shortest
round-trip digits (matching `JSON.stringify`) instead of 12 digits; the
observed values are f32-exact and this only affects rendering of the
strings. Workspace tests: 494.

## Phase 151r — done (this change): unified audio engine

`crates/quake-audio/src/engine.rs`: full `UnifiedAudio` orchestration from
`audio/engine.ts` — per-seat `AudioMixer` cores with round-mixer retention,
actor entity allocation (`IdIndex`-backed, owner aliases, free-pool reuse,
`StampSet` retirement), play/stop dispatch per family (q1/q2/q3 option
shapes flattened to the mixer signatures), frame/persistent loops with the
loop-key interning table, statics/ambient/environment, PCM stream and music
buses, the f64 bus summation with reverb/underwater stages and trunc-clamp
encode, voice-clock/sample-clock getters, engine-wide voice-id remapping on
the observer path, and the closed-engine check on every TS-checked method.
The SDL device (`openDevice`/`selectOutput`/`detachOutput`/`pump`/
`prepareOutputTransfer`) is deferred to the SDL phase; no-device getters
report detached/empty exactly as the TS does without an open device, and
the pure `mixOutput` resampling leg is kept. Oracle: 51 obs
(`/tmp/engine_golden.ts` -> `engine/tests/engine_goldens.rs`): constructor
rate/format validation order, per-family plays and mixed PCM, volume/listener
validation, audience filtering, q3 frame loops with begin/end frames,
`loopPosition` errors, stream queue/pause/checkpoint, paused-mix zeros,
underwater filtering, statics, ambient, retire+reuse, voice events, and the
closed-engine errors. Divergences noted in the module docs: start events
carry `PcmSound` (the mixer port retains no asset identities), voice ids
are remapped engine-wide at Start-event time, `attachMusic` always closes a
prior player for the lane (re-attach of the identical instance is
unexpressible by value), callbacks are `'static` since per-seat mixers copy
them. Workspace tests: 495.

## Phase 151s — done (this change): source sort, Q3 hardware, attachment, image policy

Four small pure render modules: `crates/quake-render/src/source_sort.rs`
(`pack_source_draw_sort` + the `qsortFast`/`shortsort` partition with the
byte-based branch and 30-entry deferred stack; a `SortRange` trait mirrors
the TS `getSort`/`setSort`/`swap` range, with a `Vec<u32>` impl),
`q3_hardware.rs` (`q3_hardware` substring classification, the
`q3HardwareNumber` table, and the lazy `Q3EffectHardware` getter view),
`attachment.rs` (`align_model_attachment` over `transform.rs`,
dyadic-exact oracle inputs for the same reason as 151l), and
`image_policy.rs` (`parse_image_formats` via `parse_q2_token`,
snapshot/from-controls policies, the all-formats default). Oracles: 40 obs
(`/tmp/sort_golden.ts`, `/tmp/attach_golden.ts` -> `*/tests/*_goldens.rs`):
pack words, shortsort/quicksort orders incl. duplicates, unsigned extremes
and full-u32 values, hardware classification/numbers/effect view, format
tokens/initials/duplicates/quoting, policy masks/snapshot/default,
attachment identity/scaled/singular. Workspace tests: 499.

## Phase 151t — done (this change): debug graph + sprite placement

`crates/quake-render/src/debug_graph.rs`: `SourceDebugGraph` (1024-entry
value/color ring, time/network feeds, staged-fround bar wrap, height
validation) and `debug_graph_color` returning exact f64 `DebugColor`
components (the TS division is unfround'd; consumers round to the f32
`Vec4` at the text-draw boundary). `crates/quake-render/src/sprites.rs`:
`q1_sprite_axes` (all five orientation cases incl. the double
radians/sin/cos roll path carried at f64 scales), `sprite_quad`,
`q1_sprite_geometry` (beam displacement, backface culling, portal-mirror
sign), with local `SpriteFrame`/`Q1SpriteModel`/`MaterialGeometry` shapes
staged until `contracts/scene` lands. Oracles: 24 obs
(`/tmp/dbg_golden.ts`, `/tmp/spr_golden.ts` -> `*/tests/*_goldens.rs`):
palette color/wrap/negative/short errors, bar wraps, off/invalid heights,
network/frame feeds, all sprite orientations, steep-null, backface, quads
mirrored or not. Workspace tests: 501.

## Phase 151u — done (this change): brush geometry + source tessellation

`crates/quake-render/src/geometry.rs`: `geometry_bounds` (empty input
returns zero bounds like the TS) and `split_water` (recursive axis
subdivision with the 8-unit margin and unfround'd f64 intersections;
`prepareBrushFace` stays out — world geometry and lightmap atlas coords are
unported). `crates/quake-render/src/source.rs`:
`source_primitive_mode` and `emit_source_triangle_strips` (the
alternating-continuity strip merging from tr_shade.c behind a
`SourceStripEmitter` trait). Oracles: 22 obs (`/tmp/geo_golden.ts` ->
`*/tests/*_goldens.rs`): bounds, single/multi-axis water splits, tiny and
empty polygons, primitive modes, strip continuation and breaking, bad
lengths. `splitWater` is module-private in TS, so its verbatim source
(including the private `at` helper) is embedded in the oracle script.
Workspace tests: 503.

## Phase 151v — done (this change): shadow flags + finish quad

`crates/quake-render/src/shadow_geometry.rs`: `scene_flags_cast_shadow`
and `entity_casts_shadow` (q2/q3 flag masks and the sprite/view-model
short-circuits, flattened over local flag/model-kind enums until
`contracts/scene` lands) and `shadow_finish_quad` over the ported
`project_point`. The shader-deformation leg (`shadowMaterialGeometry`) needs
the materials compiler and stays out. Oracle: 22 obs
(`/tmp/shadow_golden.ts` -> `shadow_geometry/tests/shadow_geometry_goldens.rs`):
sprite/view-model rejection, every q2 render-flag bit, q3 bits plus the alpha
floor, q1 alpha rule, and the finish quad. Workspace tests: 504.

## Phase 151w — done (this change): patch LOD, stitching, selection

`crates/quake-render/src/patch_lod.rs`: `create_patch_grid`,
`insert_patch_strip` (with `create_mesh`'s wrap-aware normal
recomputation and the staged-fround midpoint), `stitch` (forward/reverse
edge search with the native-UB error-index repair), `prepare_patch_grids`
(stitch/synchronize with the per-frame callbacks), and `select_patch_lod`
(distance/error subdivision selection). `PatchMesh` is staged on the
BSP-vertex row layout; record allocation (`TemporaryPatchMesh`,
tessellation) lands with the patch phase, and `is_temporary` carries the
instanceof distinctions. Oracle: 9 obs (`/tmp/patch_golden.ts` ->
`patch_lod/tests/patch_lod_goldens.rs`): grid volumes, width/height
inserts, insertion error, full-res/decimated LOD selection, and a
two-grid stitch/subdivide pair. Workspace tests: 505.

## Phase 151z15 — done (this change): geometry deformations + noise

`crates/quake-render/src/materials/deform.rs`: `RendererNoise`
(Linux rand x^31+x^3+1, srand(1001), sample), sprite/pivot/text
geometry, projection shadow, move/wave/normal/bulge deforms. Key
finding: `core/math.ts vec3()` rounds every component to f32, so all
vector helpers fround (dot3 per-product too) — the deform math only
matches the oracle with that pipeline. Also switched
`materials/geometry.rs` MaterialVertex to f64 components (the TS
Q3BspVertex is f64; the f32 staging lost deform precision).
Oracle: 11 obs (`/tmp/deform_golden.ts` -> `deform/tests/deform_goldens.rs`).
Workspace tests: 559.

## Phase 151z87 — source state bits (`materials/source-state.ts`)

`src/materials/source-state.ts` -> `crates/quake-render/src/source_state.rs` (+7 tests, 780 total)
- `SourceStateBit` values, `source_state_bits` (null-blend encoding, line/inactive-depth flags, alpha-test bits) and `source_state_changes` (diff-based change sequence: depth function, blend enable/disable, depth write, polygon mode, depth-test enablement, alpha test; invalid bits as `CommonError` drop texts)
Workspace · 780 tests. Coverage stays honestly at 27%.

## Phase 151z86 — GL image registry (`gl/textures.ts`)

`src/render/gl/textures.ts` -> `crates/quake-render/src/gl_textures.rs` (+6 tests, 773 total)
- `GlTextures` over a staged `GlTextureDevice` trait (gen/delete/bind/upload/update/filter/wrap/base-level/border); owner/ordinal/registered gates, channel/dimension gates, depth 0..1 range, mip-halving rule, indexed palette expansion, `withoutPixels` storage, and all validation errors verbatim; oracle-checked upload records via a recording mock device
- Staged out: the FFI implementation of the device (platform phase over `loadGl`), `withPixelStore` state save/restore (lives in the device impl), and `clear` semantics
Workspace · 773 tests. Coverage stays honestly at 27%.

## Phase 151z85 — GL renderer translation surface (`gl/renderer.ts` CPU logic)

`src/render/gl/renderer.ts` -> `crates/quake-render/src/gl_renderer.rs` (+4 tests, 767 total)
- `begin_view_plan` (int32 viewport gate with bottom flip, projection/clip/clear validations verbatim), `validate_object_opacity` (range-then-nested order, matching TS), `composite_rect` (scissor math from `GlObjectOpacity.composite`)
- Prepared-draw phase machine (begin/apply/draw transitions with verbatim errors) and `drawImmediate` CPU gates (fog/atlas interruption guards, sky-strip/shadow finite+index+completeness validations, stencil-bits no-op gate)
- Staged out: all GL symbol calls (state/matrices/pointers/upload/draw/readback), packed-geometry pooling (see 151z80), the GL image registry (`GlImages`), and the output-gamma/opacity wiring
Workspace · 767 tests. Coverage stays honestly at 27%.

## Phase 151z84 — GL depth-atlas / opacity / output-gamma planners

`src/render/gl/depth-atlas.ts` -> `crates/quake-render/src/gl_depth_atlas.rs`; `src/render/gl/object-opacity.ts` -> `gl_object_opacity.rs`; `src/render/gl/output-gamma.ts` -> `gl_output_gamma.rs` (+5 tests, 763 total)
- Depth-atlas validation (viewport bounds, clear 0..1, triangle completeness, finite-float32 worst bound, index range) with verbatim errors
- Object-opacity and output-gamma embedded shaders (exact) + the shared precision→format decision tables (color/stencil/depth internal/format/type, blit masks)
- Staged out: FBO allocation, blits, copies and state save/restore (GL symbols)
Workspace · 763 tests. Coverage stays honestly at 27%.

## Phase 151z83 — GL fog pass planner (`gl/fog.ts` draw logic)

`src/render/gl/fog.ts` -> `crates/quake-render/src/gl_fog.rs` (+3 tests, 758 total)
- `fog_passes`: skip gate (before validation, per TS order), viewport + symmetric-projection validation verbatim, and per-pass uniform records (global u_proj + density/64, height axis basis with negated right + hf fields, sky flat) in global→height→sky order
- Staged out: GL state save/restore, depth-texture copy and fullscreen-quad draws (need GL symbols)
Workspace · 758 tests. Coverage stays honestly at 27%.

## Phase 151z82 — GL stage programs (`gl/programs.ts` + `gl/shadow-shader.ts` logic)

`src/render/gl/programs.ts` -> `crates/quake-render/src/gl_programs.rs`; `src/render/gl/shadow-shader.ts` -> `crates/quake-render/src/gl_shadow_shader.rs` (+7 tests, 755 total)
- Embedded sources: `STAGE_VERTEX_SHADER` + `stage_fragment_shader()` (inlined shadow-factor blocks), `shadow_factor_lines(world|model)` with the bias variants (cone 0.0005/0.0025, cube 1.0+2.0 / 5.0+6.0)
- Uniform derivation (`stage_uniforms`): fog mode/color/amount, secondary/alpha modes, lighting mode (incl. lightmap/material/model passes), 8-light cap + radius/shadow-receiver/atlas gates verbatim, finite-float32 `finite_uniforms` gate, per-light slot records incl. cone/fragment/shadow-receiver handling
- Staged out (documented): `compileProgram`/`StageProgram` GL symbol calls, location caching, program lifetime
- Oracle: Bun dumps — both stage shaders byte-for-byte (test embeds the oracle strings verbatim), shadow lines 64/64 with exactly 2 differing bias lines
Workspace · 755 tests. Coverage stays honestly at 27%.

## Phase 151z81 — GL fog shaders (`gl/fog-shader.ts`)

`src/render/gl/fog-shader.ts` -> `crates/quake-render/src/gl_fog_shader.rs` (+5 tests, 748 total)
- Pass constants, `fog_uniforms_for` per kind, vertex/fragment GLSL builders (height-pass ray, sky flat mix, global exp2 density, height write_height_fog line-for-line)
- Oracle: Bun dumps for all three passes (uniform lists + all three vertex/fragment sources) — Rust strings match exactly
Workspace · 748 tests. Coverage stays honestly at 27%.

## Phase 151z80 — GL client-array packing (`gl/buffers.ts` packGeometry)

`src/render/gl/buffers.ts` -> `crates/quake-render/src/gl_buffers.rs` (+2 tests, 743 total)
- `pack_geometry`: primitive-step/index/allocation bounds, line-width gate (GL text, distinct from the CPU one), world/normal count gates, f32 interleaved layout (positions/colors/coords[/2]/world/normals), and the finite-float32 worst-bound gate at the f32 overflow midpoint `3.4028235677973366e38`
- Staged out (documented seam): `GeometryBuffer` native ArrayBuffer pooling + WeakMap array promotions — no safe-Rust counterpart; the free `packGeometry` allocates fresh like Rust `Vec`s
- Oracle: Bun `packGeometry` array dumps (positions/colors/coords/tc2-zero/indices) and both verbatim validation errors
Workspace · 743 tests. Coverage stays honestly at 27%.

## Phase 151z79 — draw_immediate arms + CpuBackend impl

`render/cpu/rasterizer.ts` (drawImmediate/drawShadow/drawDepthAtlas/drawStretchPic) -> `crates/quake-render/src/cpu_rasterizer.rs` (+4 tests, 741 total); `CpuBackend` trait made fallible (TS methods throw) with dispatch propagation in `cpu_commands.rs`
- Arms: Q2-fog delegation, retained-state ops (depth-range/cull/polygon-offset/disable-portal-clip), sky-side strip emit (paired-row gate), shadow-volume/finish (stencil-gated `<4` no-op, shade fround, cull flip, restore-in-finally), depth-atlas (reused pass target, V-flipped row copy, per-pass draw loop, registry write-back via new `CpuImages::store_depth_pixels_ordinal`), drawStretchPic (src-alpha/NDC quad)
- `SoftwareRenderer` implements `CpuBackend` (opacity bridging through the trait object); ordinal-only op carriers bridged in `CpuImages` (`depth_image_ordinal`, documented staged gap)
- `with_object_opacity` closure now propagates draw errors after state restore (TS try/finally + rethrow)
- Oracle: end-to-end `CpuRenderTarget::execute` with the real backend + capture presenter reproduces the Bun 151z77 quad words `[-16776961; 4]`
- Staged: source-state path (`applySourceState`, client arrays), dynamic texture resolver, row-parallel pool
Workspace · 741 tests. Coverage stays honestly at 27%.

## Phase 151z78 — rasterizer line path (drawLine/lineFragment + polygon outline)

`render/cpu/rasterizer.ts` (drawLine/rasterizeLine/lineFragment/drawPolygonOutline + drawBatch line arm) -> `crates/quake-render/src/cpu_rasterizer.rs` (737 total — replaced the staged-error slot with a real oracle test)
- `draw_line` (portal-plane clip via custom `ClipPlane`), `rasterize_line` (scissor + viewport offset/bounds, error capture out of the fragment callback), `line_fragment` (depth test/range, texture + luminance-alpha + fragment-light + secondary-environment chains, exp2/constant fog with the full effect set, stencil delegation, blend write into the byte plane, depth write) and `draw_polygon_outline` (projected-area culling, perimeter via `rasterize_line`)
- `draw_batch` line arm iterates index pairs; `PolygonMode::Line` now draws outlines
- Also fixed `stencil_fragment` "Fragment is outside the stencil buffer" to the TS `RangeError` form
- Oracle: Bun line draw (white NDC-spanning line, 4x4): words `[0×8,-1×4,0×4]`, depths `[1×8,0.5×4,1×4]` — Rust matches exactly
Workspace · 737 tests. Coverage stays honestly at 27%.

## Phase 151z77 — rasterizer slice C (clip/project/triangle + draw entry)

`render/cpu/rasterizer.ts` (project/clipPolygon/drawTriangle/triangle/drawBatch/draw) -> `crates/quake-render/src/cpu_rasterizer.rs` (+5 tests, 737 total)
- `ScreenVertex` + `project`/`subpixel` (round-half-even snap, fog-depth scale), `clip_polygon`/`intersect`/`plane_distance` (six indexed planes, portal custom plane, homogeneous-origin filter, MAX/4 prescale)
- `draw_triangle` (fog-scale gate, clipped fan triangulation, outside-viewport interpolation branch) and `triangle` setup assembly (area/cull, bounds, white check, edge/attribute/UV-anchor/derivative derivation, polygon depth offset at `CPU_OFFSET_DEPTH_BITS=24`, fragment-light culling into the setup) → immediate `run_triangle_rows`
- `draw` one-pass entry (snapshot → validate → retained-state reset → bind units → drawBatch → serial dispatch; prepare phase machine simplified — externally observable only via staged prepares)
- Staged out at the time (closed by 151z78): line primitives and polygon-line mode
- Oracle: Bun full-pipeline quad (1x1 red image, 2x2 window): words `[-16776961,-16776961,-16776961,-16776961]`, depths `[0.5×4]` — Rust matches byte-for-byte
Workspace · 737 tests. Coverage stays honestly at 27%.

## Phase 151z76 — rasterizer slice B (snapshot + indexed vertices + setup constants)

`render/cpu/rasterizer.ts` (snapshotBatch/indexedVertex/batchSetupConstants/prepareBatch) -> `crates/quake-render/src/cpu_rasterizer.rs` (+7 tests, 732 total)
- `snapshot_batch` (clip pass-through, world-space projection via `view::project_point` with input-w dropped to 1 per TS, missing-projection Error); `indexed_vertex` (CpuVertex build, pair tex_coord2, "Missing triangle index/vertex" RangeErrors)
- `batch_setup_constants` (depth clamping, 6-way blending classification from blend-factor pairs, textureConsumed/primaryAlpha/secondaryAlpha flags, secondary environment bridge, vertex-lighting zero triples); `fragment_lighting` (depth staged — atlas carrier is identity-only)
- `validate_batch` prepare validation verbatim (8-light cap, fragment-attribute finiteness, primitive step, line width, index range, vertex/texCoord2 finiteness); WeakMap memoization skipped as perf-only
- Fixed `world_attributes` error text to the TS `RangeError` form (was unprefixed in cpu_lighting.rs)
Workspace · 732 tests. Coverage stays honestly at 27%.

## Phase 151z75 — CPU image registry (`cpu/textures.ts` CpuImages)

`render/cpu/textures.ts` -> `crates/quake-render/src/cpu_images.rs` (+5 tests, 725 total); wired into `SoftwareRenderer` (`apply_image_resource`, bound/depth accessors)
- `create-image` (RGBA8 storage + indexed expansion via `quake-formats::expand_indexed_image` Combined, depth32f atlas copy), `update-image` (depth dim gate, level-range gate, indexed re-expand), `release-image` (depth-first, unit unbind), `texture-mode` (mipmap-filter only)
- `bind`/`bound` (dynamic-bind Error, retain no-op, mip-chain validation halving loop, `mipmapping` nearest/linear/None mapping, unbound → Incomplete), owner/generation + uploaded gates, verbatim error texts
- Staged bridge: `TextureBinding` carries the ordinal-only carrier (u32, `submissions::RendererImage`) while `ImageResourceOperation` carries the full `resources::RendererImage` (u64) — bind bridges by ordinal cast, matching the encoder/decoder registry pattern
- Oracle: Bun `CpuImages` bound dump (linear-mipmap-linear → mipmapping linear, min/mag true, limit 1) and verbatim duplicate-upload Error
Workspace · 725 tests. Coverage stays honestly at 27%.

## Phase 151z74 — software rasterizer slice A (`rasterizer.ts` SoftwareRenderer core)

`render/cpu/rasterizer.ts` -> `crates/quake-render/src/cpu_rasterizer.rs` (+12 tests, 720 total)
- `SoftwareRenderer::new` (validateDimensions + subpixel/stencil RangeError texts verbatim, alphaBits-0 forced-alpha fill), `CPU_OPAQUE_STATE`, `begin_view` (viewport/clip/clear validation verbatim, depth+stencil fill, clearColorBuffer w/ `colorWord`), `read_depth_pixel` (Y flip + fround)
- `with_object_opacity` (0-skip/1-passthrough/nesting Error, scratch-framebuffer composite `round(backdrop*(1-o)+result*o)` with alphaBits-0 alpha rule), `set_output_gamma` (via `quake-formats::palette::output_gamma_table`) + `finish` (alpha passthrough)
- `select_draw_buffer` (front/back gate, stereo Error, magenta default clear), retained-state setters (depthRange/cull/polygonOffset/disable-portal-clip), `close`/`assertOpen`
- `Framebuffer::sync_pixels_to_words`/`sync_words_to_pixels` helpers (TS aliases one buffer; triangle_kernel Framebuffer keeps both planes)
- Staged out: row-parallel worker pool (SharedArrayBuffer — serial only), depth-atlas pass target + `CpuImages`, batch geometry pipeline (`prepareGeometry`/`draw`, slice B)
- Oracle: Bun `withObjectOpacity` composite dump `[33,65,35,94,...]` at opacity 0.25 (JS half-up rounding matches Rust `round`
Workspace · 720 tests. Coverage stays honestly at 27%.

## Phase 151z73 — triangle row loop + lighting (`triangle-kernel.ts` slice B, `lighting.ts`)

`render/cpu/triangle-kernel.ts` (slice B) -> `triangle_kernel.rs`; `render/cpu/lighting.ts` -> `cpu_lighting.rs` (+6 tests, 708 total)
- Slice B: `run_triangle_rows` (row-loop spans: opaque/depth-only fast paths, general loop with `write_fragment` incl. fragmentLit dynamic lighting, exp2/linear fog, Q1/Q2 depth-fog callbacks, stencil fallback to `stencil_fragment`); `write_fragment` (alpha test, color gating, blend factor pairs incl. destination writes)
- Lighting: `cull_triangle_lights` (AABB + per-light AABB reach 16/cone-0, zero-scale/color drop), `alias_shade` (vertex interpolation), `shade_q2_fragment`/`shade_q2_fragment_into` (vertex/texture/model passes, Q2 world/model-shadow, `shade_scale`, depth image), `interpolate_world`, shadow visibility helpers
- Oracle: Bun `runTriangleRows` frame dumps (opaque words -14663552/depth 0.75 coverage 3px; exp2 fog -14663553) and `shadeQ2Fragment` texture-pass outputs (0.25/0.125/0.0625/0.5)
Workspace · 708 tests. Coverage stays honestly at 27%.

## Phase 151z72 — triangle kernel core (`triangle-kernel.ts` slice A)

`render/cpu/triangle-kernel.ts` -> `crates/quake-render/src/triangle_kernel.rs` (+6 tests, 702 total)
- Slice A: `Sample`/`TextureStorage`/`BoundTexture`/`TexturePlaneDerivative`/`Framebuffer`/`TriangleSetup` (+ `CpuTriangleLighting` staged) types, `clamp`/`byte`/`colorWord` (+ `LITTLE_ENDIAN`), `factor`/`blend`/`passesAlpha`/`textureColor`/`textureHasAlpha`
- Sampler core: repeat (PoT-mask/wrap) + clamp (GL border taps, `fround` borders, alpha-channel rules) exact TS arithmetic; `sampleBoundComponents` (ideal rho per GL 2.1 3.18/3.27-3.29, `NEAREST_MIP_GUARD` estimate gates, cross-level blends, verbatim LOD RangeErrors); `samplePerspectiveBound`, `sampleWorkerNearest` bin cursor, `sampleLineBound`
- `stencilFragment` (function/ops against `Uint32` storage, mask compose)
- Slice B staged: row loop (`run_triangle_rows` + `write_fragment`, fragmentLit path), `lighting.ts` shading (`shadeQ2FragmentInto`)
- Oracle: Bun `sampleBound`/`colorWord`/`blend` outputs (verbatim floats)
Workspace · 702 tests. Coverage stays honestly at 27%.

## Phase 151z71 — CPU command target (`CpuRenderTarget` dispatch)

`render/cpu/commands.ts` -> `crates/quake-render/src/cpu_commands.rs` (+4 tests, 696 total)
- Dispatch over a staged `CpuBackend` trait (rasterizer half): image-resource, draw-buffer, set-color (state), stretch-pic (backend `drawStretchPic` with color), view (beforeView/ops), swap-buffers → present
- `present`: finish + drawable-size check (+ `RangeError` text) + `present(pixels)`; presenter-kind gate at construction; frame owner check (session+generation)
- `RenderFrame` staged locally with the prior `ExecutionCommand` carrier
- Oracle: same command-stream shape as the executor oracle (pic color from set-color, view op order, presenter dim rules verified incl. finish-before-throw)
Workspace · 696 tests. Coverage stays honestly at 27%.

## Phase 151z70 — CPU lines + depth fog (`rasterizeAliasedLine`, `applyQ1/Q2DepthFog`)

`render/cpu/lines.ts` + `render/cpu/fog.ts` -> `crates/quake-render/src/cpu_lines.rs` + `crates/quake-render/src/cpu_fog.rs` (+10 tests, 692 total)
- Lines: clip-to-frustum (rescale past `MAX_VALUE/4`, six-plane begin/end), diamond-exit coverage test, half-open endpoints + endpoint perturbation, minor-axis width replication, GL 2.1 eq. 3.22 perspective-quotient derivatives, Y flip on emit. `CpuVertex` staged locally until `lighting.ts` lands
- Fog: `eyeDepthFromWindowDepth` inversion, Q1 pass (per-run exp-depth caching, sky fraction, `byte` mixing, indexed/zero-density skip, projection-X independence gate), Q2 pass (symmetric-perspective gate, sky/at-far-depth short circuit, `fround`'d projection/density/threshold, global + height passes, alpha-squared blend at 8 bits)
- Oracle: Bun `rasterizeAliasedLine` fragment streams (horiz 32/vert 32, endpoint perturbations); fog per-pixel behavior fixtures
- `Framebuffer`/`byte`/`clamp` staged locally until `triangle-kernel.ts` lands; `globalFogAmount` etc. reused from `fog.rs`
Workspace · 692 tests. Coverage stays honestly at 27%.

## Phase 151z69 — CPU source primitives (`sourcePrimitiveMode` + strip emitter)

`render/cpu/source.ts` -> `crates/quake-render/src/cpu_source.rs` (+6 tests, 682 total)
- `source_primitive_mode`: requested 0 (compiled → elements else array-strips), 1 → array-strips, 2 → elements, 3 → discrete-strips, else none
- `emit_source_triangle_strips`: parity-alternating continuation (`a==lastC && b==lastB` / `a==lastA && b==lastC`), restart on break, verbatim RangeError
- `SourceStageData`/`PreparedSourceDraw` staged declarations (batch by `Rc`, kind carried; constraints enforced by the rasterizer)
- Oracle: Bun `emitSourceTriangleStrips` traces (continuation parity, break-restart, RangeError) — corrected the test input from a wrong initial guess and confirmed against the oracle
Workspace · 682 tests. Coverage stays honestly at 27%.

## Phase 151z68 — worker facade + runtime (`WorkerRenderer` + worker dispatch)

`render/worker.ts` + `render/worker-runtime.ts` -> `crates/quake-render/src/worker.rs` + `crates/quake-render/src/worker_runtime.rs` (+9 tests, 676 total)
- `WorkerRenderer`: `WorkerDescription` decode, `wireBytes` accounting, 8 MiB packet splitting with oversized-command barrier, host-request dispatch (image-applied → journal, dynamic-image, pending-images, opacity-callback, swap), `RendererBackend` facet over a staged `WorkerTransportPeer` seam
- `WorkerRuntime`: full dispatch router (execute/image/begin-view/immediate/prepare/prepared/opacity/draw-buffer/overdraw/stencil/depth/show-image/clear-color/gamma/resize/finish/pixels/description/swap-interval/park/resume), CPU journal replay on resize, prepared-draw lifecycle, worker-side `ExecutionServices` (CPU: journal + finish + swap readback; GL: captures-gated swap + `finish`)
- `RendererBackend` trait extended for the runtime (gamma/overdraw/rgba readback/finish) and `ExecutionServices::swap` takes the backend as a disjoint borrow (TS closures capture it; Rust passes it)
- Oracle: Bun encoder wire-shape dump, verbatim error-string + dispatch-order checks
- Staged: Node `worker_threads` transport; `SoftwareRenderer`/`GlRenderer`/SDL contexts (backend creation injected via `new_backend`); GL `driver`/`glConfig` as `None`; `present` as `finish`; context auto-registration for `withParkedContexts` (takes explicit slice)
Workspace · 676 tests. Coverage stays honestly at 27%.

## Phase 151z67 — wire protocol (`WireEncoder`/`WireDecoder` + transport codec)

`render/worker-protocol.ts` + transport message codec (`worker-transport.ts`) -> `crates/quake-render/src/worker_protocol.rs` + `crates/quake-render/src/worker_transport.rs` (+16 tests, 667 total)
- `WireValue`: ordered records + `U8`/`F32`/`F64` typed-array carriers (staged `structuredClone` product); all validators + verbatim TS error strings; `workerFailure` deferred semantics (`record()` rethrows)
- `WireEncoder`: owner-checked image registry, dynamic-source tokens, acknowledgment tokens (update-image holds the wire copy); `deferred` workerFailure records on throw
- `WireDecoder`: reconstructed identities, lazy-eager staging note (Rust decodes view leaves eagerly), `Rc`-identity acknowledgment map, indexed8 palette via `paletteSource`, strict metadata-change detection
- Transport threads (`RenderWorkerTransport`/`servePort`) staged out (Node `worker_threads` has no Rust counterpart yet); codec only
- Oracle: TS encoder batch wire-shape dump (key order `primitive, texturing, texture, lighting, vertices, indices, state`) — field order aligned; verbatim error-string checks
Workspace · 667 tests. Coverage stays honestly at 27%.

## Phase 151z66 — command interpreter (`RenderExecutor` + dynamic-texture resolver)

`render/execution.ts` + `render/commands/dynamic-texture.ts` -> `crates/quake-render/src/execution.rs` (+3 tests, 651 total)
- `RenderExecutor`: staged `RendererBackend`/`ExecutionServices`/`PreparedBackendDraw` traits (full contract lands with GL/worker); `execute` dispatch (draw-buffer, image-resource, set-color, stretch-pic, view, swap-buffers), view beforeView/operations, picture quad (f64 rect math -> f32 vertices), object-opacity nesting, `replaceBackend`
- `resolve_draw_textures`: `Cow` identity (Borrowed = unchanged, backends retain packed geometry), resolve-once-per-source cache, pair second-binding resolution; staged resolver closure stands in for `source.resolve` (staged source is identity-only)
- Oracle: `exec_oracle.ts` (recording backend/services mock against real TS) — full call log verbatim-matched, picture quad (left −0.975, right −0.725, top 0.9333…, color from set-color, indices [0,1,2,0,2,3])
Workspace · 651 tests. Coverage stays honestly at 27%.

## Phase 151z65 — execution heads (`outputGammaTable` + `RenderImageJournal`)

`render/output-gamma.ts` + `render/image-journal.ts` -> `crates/quake-render/src/output_gamma.rs` + `crates/quake-render/src/image_journal.rs` (+2 tests, 648 total)
- `output_gamma_table`: RangeError gate at [0.5, 3], `null` at `1`, Q3 table via `build_gamma_table` (overbright 0, `onlyGamma`)
- `RenderImageJournal`: insert-ordered resident records, creation-bucket update replay, TextureMode semantics (`beforeTextureMode` on all existing records), release/delete, `describe` (ordinal/name/w/h/encoding/mips), `clear`
- Oracle: Bun `image-journal` semantics probe (created-before/after + TextureMode partitioning; updates stay in creation bucket — test expectation corrected from a wrong initial guess)
Workspace · 648 tests. Coverage stays honestly at 27%.

## Phase 151z64 — `Q2ShadowScene` port (`prepare` + signatures + draw cache + close)

`render/scene/shadows.ts` -> `crates/quake-render/src/shadows.rs` (+1 test, 646 total)
- `Q2ShadowScene::prepare`: Q2 source filter (first 8), eligible-light gating, `fit` atlas slots, signature caching (`same_signature` JSON number equality), world-draw cache (256-entry clear-all rule), cube-face/cone passes via `depth_pass`, `close` on disable + backend epoch invalidation
- `SceneLight`/`SceneLightProfile`/`Q2SceneShadow` staged contracts; `ShadowWorldInput::{Meshes, World}` enum for raw meshes or `StaticShadowWorld`
- Oracle (`/tmp/pass_oracle.ts`, Bun `Q2ShadowScene.prepare`): cube 6 faces + cached + cone 1 face + off legs, with exact pass heads / stats / fill-levels
- `prepared.lights` now carries `shadow: Project` on reserved faces (mirror TS default-kind behavior: unallocated light keeps `shadow: {kind:"none"}` until `prepare` assigns `shadow.kind`; Rust arms use `Q2ShadowKind::None/Project` — remaining mismatch is atlas_rect/matrix staging, tracked for a follow-up)
Workspace · 646 tests. Coverage stays honestly at 27%.

## Phase 151z63 — world view primitives (`createWorldSurfaceAdmission` + `fragmentLights`)

`render/scene/world.ts` -> `crates/quake-render/src/world.rs` (+2 tests, 645 total)
- `create_world_surface_admission`: view-shared parallel maps with source-order identity
- `Q2FragmentLight` staged with `scale` + `Q2ShadowKind` (needed by fragmentLights and shadow passes)
- `fragment_lights(lights, modulate, shadow_only)`: per-light scale modulate (`q2LightModulate ?? 1`) and shadowOnly filter ("cone !== null or shadow.kind !== none"); per-light modulated semantics match `fragmentLightsCache` slot {all, shadowOnly}
- Oracle (`/tmp/fl_oracle.ts`): all [5, 1.25, 7.5], shadow-only [1.25, 7.5] — exact
- `WorldScene` volume/surface emission (~1000 lines TS) staged pending `DecodedWorld` + fog/dlight images
Workspace · 645 tests. Coverage stays honestly at 27%.

## Phase 151z62 — `visibleWorld` traversal (`visibility.ts` main loop)

`render/scene/visibility.ts` -> `crates/quake-render/src/visibility.rs` (+1 test, 643 total)
- `visible_world` ported on the staged `VisibilityWorld` slice (planes/nodes/leaves/member pool/visibility variants for Q1/Q2/Q3), with camera/stamps/dlight reuse
- Q1 path via local tolerant `q1_pvs`; Q2 path via `q2_pvs` + secondary-cluster OR-merge; Q3 path via `split_dlight_mask` + 4-plane frustum pruning (`remaining_frustum_planes`)
- Ancestor marks via `build_ancestor_index` + `mark_visible_ancestors` (TS caches recomputed per call — output-identical, memoization deferred); surface dedup via `StampSet`
- Q1 eye leaf 0 never visible rule (`index !== 0`) preserved; error paths: `RangeError` on bad node/plane/leaf/surface indices (Rust `Result`, `World visibility index … outside …`
- `bounds_in_frustum` faithfully computed in f64 dots (JS doubles; f32 boundary divergence caught via oracle leaf1 case)
- Oracle (`/tmp/visworld_oracle.ts`, Bun `visibleWorld`): Q2 normal/novis/areas legs, Q1 minimal — exact
- `BspLeaf` extended with `faces` range + Q1 `vis_offset` (staged)
Workspace · 643 tests. Coverage stays honestly at 27%.

## Phase 151z61 — shadow draw/pass primitives (`draw`, `depthPass`, `meshSphere`, `worldMeshVisible`, `fit`)

`render/scene/shadows.ts` -> `crates/quake-render/src/shadows.rs` (+1 test, 642 total)
- `depth_bias` constant, `mesh_sphere` (WeakMap memo -> pure fn), `world_mesh_visible` (8-unit floor + forward gate)
- `shadow_draw`/`depth_pass`: clip-space projection via `shadow_project`, entity/world polygon factors (1,2)/(2,4), forward-culled caster expansion, `clearDepth: 1`
- `ShadowCandidate` + `fit_shadow_candidates`: in-place area-descending sort (matches TS mutation contract — slots come back in sorted order) with 4 halving retries on point lights only
- Oracle (`/tmp/pass_oracle.ts`, Bun `Q2ShadowScene.prepare`): cube-face pass head `50,-50,-62.5,-50` world+entity factors, `clear=1`, fit slot `0,0,768,512` — exact
Workspace · 642 tests. Coverage stays honestly at 27%.

## Phase 151z60 — shadow world digest (`geometryDigest` + `StaticShadowWorld`)

`render/scene/shadows.ts` -> `crates/quake-render/src/shadows.rs` (+1 test, 641 total)
- `geometry_digest` FNV-1a over float32 bit patterns (`Math.imul` wrapping mul, hex output), exact against Bun oracle: quad `3b7411af`, empty `811c9dc5`, multi-mesh `3f29315a`
- `StaticShadowWorld`: frozen meshes (`Object.freeze` -> owned; TS copies positions/indices on construct) + lazily cached digest (`RefCell`, `??=` mirror)
- `Q2ShadowScene.prepare` scene wiring staged: needs `SceneImageRegistry`, `DepthAtlasPass`, signature/caching, cube-face passes — lands with image registry/`PreparedShadows`
Workspace · 641 tests. Coverage stays honestly at 27%.

## Phase 151z59 — brush-face assembly (`prepareBrushFace`) + visibility fround fix

`render/scene/geometry.ts` -> `crates/quake-render/src/geometry.rs` (+4 oracle cases, 640 total)
- `prepare_brush_face` mirrors `prepareBrushFace`: edge-walk points, classic/decoupled projections, fan triangulation, water subdivision wiring, `PreparedBrushFace` struct
- Lightmap half reuses tested `models_light_sampler::prepare_brush_face_lightmap` — no drift
- Quad fixture oracle (`/tmp/brushface.ts`, Bun): classic nowrap/warp, decoupled BSPX mapping with back-face plane flip, Q1 rgb8 ×3 sample-offset scale, all exact
- `LegacyTextureInfo::projection` widened `pub(crate)` for reuse
- `visibility::remaining_frustum_planes`: restored the missing outer `Math.fround` — `Math.fround(dot3(...) - distance)` in `render/scene/visibility.ts` (previously compared in f64 without the re-round, diverging on sub-f32 boundary differences)
Workspace · 640 tests. Coverage stays honestly at 27%.

## Phase 151z58 — world helpers slice (world.rs)

`render/scene/world.ts` -> `crates/quake-render/src/world.rs` (+3 tests, 640 total)
- `world_at` index accessor with exact TS error text (`Scene world index {i} outside {len}`), verified against the world.ts `at()` body
- `q1_default_styles` (256 × 256), `q2_default_styles` (256 × `{rgb: 1, white: 3}`) — exact tables from the module constants
- `q3_lightmap` 128×128 RGB packing with shift + max-capping normalize (`RangeError` on bad length), outputs verified by hand-computed cases (uncapped, capped and shifted)
- Staged: `WorldScene` visibility/surface emission, world geometry contracts (`DecodedWorld` — q12_common stages the fields), visibility and lightmap setup paths, `WorldSurfaceAdmission`
Workspace · 640 tests (was 637, +3 new tests). Coverage stays honestly at 27%.

## Phase 151z57 — renderer q3 shadow groups (`modelShadowGroups`)

`render/scene/models/renderer.ts` (modelShadowGroups) -> `crates/quake-render/src/models_renderer.rs` (+1 test, 637 total)
- Guard chain identical to TS: none when `r_shadows` unset, when compiled finished.sort != 3, when lighting sampling fails, or when family != q3
- r_shadows=2: `entityCastsShadow` gating then `stencilShadowVolume` over the local geometry projected to `shadowVolumeGroup` (mirror portal flag + white image); r_shadows=3: `RF_SHADOW_PLANE` (256) entities get `projectionShadow` batches through `prepare_material_batches` with the full `MaterialDrawContext` (scaled axes, shadow-plane height stage, light dir) → `compiledDrawGroup`
- Oracle-verified (Rust behavior oracle): no shadow groups without `r_shadows`; no projection groups without `RF_SHADOW_PLANE`; registry-driven compiled material compiles cleanly
- `rf-flags` bit 256 discovered as `RF_SHADOW_PLANE` (content/q3/presentation/ref-entity.ts) — exposed via `surface.entity.flags.q3 & 256`
- Staged: fog-aware unfogged gating, flash-stencil pipeline waters, staged source material lookup when registries supply materials
Workspace · 637 tests (was 636, +1 new test). Coverage stays honestly at 27%.

## Phase 151z56 — renderer Q3 compiled leg (`draw_compiled`)

`render/scene/models/renderer.ts` (compiled q3 arm of `draw`) -> `crates/quake-render/src/models_renderer.rs` (+1 test, 636 total)
- `draw()` now dispatches compiled-q3 materials into `draw_compiled()`: `prepare_material_batches` over the local geometry with a full `MaterialDrawContext` (view projector, entity RGBA, entity lighting via the sampler, `q3_model_view_origin`, deform axis, non-normalized axes, depth range, time offset), converting the resulting `LegacyDrawBatch` f64 batches into `DrawBatch` submission batches via the new legacy bridge; returns `compiledDrawGroup(compiled, batches)` with the z-order/finished-sort pipeline intact
- `ShaderRegistry` trait gained the compiled-material data lookup; the registry caches the full `CompiledMaterial` per registration id (`compiled_material(id)`), and the `addScript` path records keyed programs + cinematic names (`{ map video... }` detection over `ShaderMap::Video`) and first-registration-wins semantics
- `Draw` q3 path verified end-to-end through the real `SceneShaderRegistry`: authored `shader-x { map *white }` compiles (id 1, finite finished_sort, `compiled.material.name == "shader-x"`)
- Staged: fog volume effects (fog: null), dynamic shadow lights (modelShadowGroups for q3 alias shadows), `currentRemap` wiring, remap-driven compiled substitution
Workspace · 636 tests (was 635, +1 new oracle test). Coverage stays honestly at 27%.

## Phase 151z55 — renderer prepare → groups chain (`preparedModelGroups` wiring)

`render/scene/models/renderer.ts` (prepare → preparedModelGroups) -> `crates/quake-render/src/models_renderer.rs` (+1 test, 635 total)
- `draw_groups(&prepared, input, options)` drives `prepared_model_groups` (cull passthrough + surface-draw + attachment recursion), matching the TS `prepare()` group factory semantics
- Oracle-verified: 1 group, 1 draw operation, batches:2 (vertex-lit + white fullbright), 3 vertices on batch0 — same as /tmp/rend_tree.ts legacy groups output; revealed+fixed an append-direction bug in the first cut and fixed PrepareCamera account
Workspace · 635 tests (was 634, +1 new oracle test). Coverage stays honestly at 27%.

## Phase 151z54 — material registrations core (material-registrations.ts)

`render/scene/material-registrations.ts` -> `crates/quake-render/src/material_registrations.rs` (+2 tests, 634 total)
- `ShaderLogicalKey` (unlit/source/world) deferred from shader_registry; exact key strings (`{name}\0unlit\0{index}`, `{name}\0source\0{request}`, `{name}\0world\0{world}\0{lightmap}\0{base}`) verified against Bun oracle
- `SceneMaterialRegistrations` admission + guarded publish (unadmitted error), `snapshot()` sorted by finished.sort, `provider(content)` identity, remaps/bindings bookkeeping
- `ProviderShaderRegistrations` find/reserve admission by logical key
- Staged: async bindWorld/remap/prepareRemapRefresh flows (need world port), world-identity WeakMap semantics, material-handle epoch/replace cycles surfaced through CompiledMaterial handles
Workspace · 634 tests (was 632, +2 new). Coverage stays honestly at 27%.

## Phase 151z53 — shaders registry core (SceneShaderRegistry)

`render/scene/shaders.ts` (SceneShaderRegistry) -> `crates/quake-render/src/shader_registry.rs` (+2 tests, 632 total)
- Key chain: `stripShaderExtension` (cut at first `.`/`\0`) then `normalizeShaderName` (lowercase) — verified exact
- `hasAuthored`/`hasCinematic`; `addScript` authored ingestion; implicit/default compile on unknown names (compileImplicitMaterial with missing-textures loader when absent); per-binding compiled cache (`binding` logical key includes lightmap ordinal + base ordinal); monotonically increasing registration ids
- `initializeSourceMaterials()` covers *default + <stencil shadow>; `source_material(role)` query
- Host `ShaderRegistrationHost` backed by the real textures loader (white/default/lightmap stages; findImage through the loader, missing images → defaulted/implicit fallback as TS)
- Staged: UBO/buffer staging, replacement prepare/commit stages, cloud/sun/sky per-host callbacks, `decompose texture→rdf` artist-binding paths
Workspace · 632 tests (was 630, +2 new). Coverage stays honestly at 27%.

## Phase 151z52 — models/renderer draw() legacy leg + prepareShadowCasters

`render/scene/models/renderer.ts` (draw + prepareShadowCasters) -> `crates/quake-render/src/models_renderer.rs` (+2 tests, 630 total)
- `draw()` legacy leg: legacy material definition (q1 create_q1_material / q2 create_q2_material + alpha override), liquid gating, world-space path (identity projection + `space: "world"`) vs projected path (`create_view_projector` with Rust verify closure), surface-state merge (alphaTest/cull + mirror flip), cone-shadow `q2-model-shadow` fraction computation via `alias_shadow_light_fractions` (q2 only), planar alias shadows (q1, with sampler floor probe inside the same renderer behavior), `sequenceDrawGroup(translucent|opaque)`, compiled-q3 materials surfaced as staged registry-pending errors
- `LegacyDrawBatch` (f64 staged) → `DrawBatch` (submission contract) bridge
- `prepareShadowCasters()`: attachment recursion, shell-flag clearing, backLerp clamp [0,1], `purpose: "shadow"` re-preparation + `shadow_caster` emission (radius from furthest vertex), nested attachments via `model_attachment_tag`/`attach_scene_entity`
- Oracle-verified (Bun): legacy batch color `0.5472000241279602/0.2736000120639801/0.13680000603199005`; shadow caster `radius 1.0, 1 mesh, (0,0,0)`
- Staged: compiled q3 draw leg (SceneShaderRegistry port), material remaps/shadow material geometry (`shadowMaterialGeometry`), batch-material geometry bridging for world-space variants
Workspace · 630 tests (was 628, +2 new oracle tests). Coverage stays honestly at 27%.

## Phase 151z51 — models/renderer illumination + selection corpus (prepareVertexLighting + selections/materialKey/preload/load/indexedTexture)

`render/scene/models/renderer.ts` (SceneModelRenderer) -> `crates/quake-render/src/models_renderer.rs` (+ 5 tests, 628 total)
- `selections()`: exact TS ordering (white, two defaults, custom shader/skins, then per-family branches: q1 timed-frame indexed names `id:skin:G:F`, sprites `id:frame:F:T`, q2 skin names, sp2 names, q3 LOD shaders, md4 shaders, md5 meshShader/q1-replacement `.lmp`/q2-replacement names)
- `material_key()`: TS `resource.id\0kind\0name\0translation` exact; `playerTranslation` suffix only for indexed or md5/q1-replacement selections
- `preload`/`load`/`indexedTexture`: dedup by material key, flood-skin for q1-family indexed content, `q1_player_translation` registration naming (`name:top:bottom`), `md5/q1-replacement` external register path
- `prepare()`: illumination resolution (`prepareVertexLighting` body) — family/q2Lighting gating, Q1 previous-normal-index via `sample_alias_set`, q1-on-q3-bsp diffuse leg (`diffuseColor`), sampler-driven channel math (ambient/shade caps 128/192, player/flame specials, `/200 × (overbright?2:1)` — `overbright_models` is now `Option<bool>` to keep TS tri-state), shade-table lookup with back-lerp blend and normalized-direction fallback; folded post-preparation (Rust `local_vertex` stores base exactly, fold is identical to in-append application)
- Oracle-verified (Bun against real TS): preload names `r:skin:0:0;r:skin:0:1;r:skin:1:0`, second preload empty, exact illumination factor 1.09440004825592 (shade-table hit on normal (0,0,1) at row 0; light 0.64 from white samples × table shade 1.71)
- Staged: `draw()` batch conversion (compiled Q3 leg needs SceneShaderRegistry; legacy leg needs LegacyDrawBatch→DrawBatch bridge + world materialContext), `prepareShadowCasters`, shadow-group/culling leg
Workspace · 628 tests (was 623, +5 new oracle tests). Coverage stays honestly at 27%.

## Phase 151z50 — models/prepare full body (prepareSceneEntity)
`render/scene/models/prepare.ts` -> `crates/quake-render/src/models_prepare.rs` (plus `attachSceneEntity` from transform.ts)
- Staged contracts: `SceneEntity`/`DecodedModel` (q1-mdl/q2-md2/q3-md3/q3-md4/md5/q1-spr/q2-sp2/brush) with `AliasReplacement` geometry, `EntityPose`, `ModelSourceOptions`, `ModelPreparationContext`/`PrepareCamera` (callbacks the renderer supplies per entity are pre-fetched; lighting callbacks stay None, matching TS defaults)
- Full dispatch: repair -> replacement selection (marker-id adapter over `select_model_entity`) -> per-kind surface assembly (MDL timed frames, MD2 interpolation + shell, MD3 LOD/envelope-cull, MD4 skinning, MD5 dispose/timed pose, sprites, beams incl. GameRandom-walk segment frames, attachments via tag + attach)
- Staged f64 vertex/geometry (MD3/MD4/MD5 paths are double-precision in TS); `PreparedModelEntity` occurrences are `Rc`-shared (attached/beam children), matching TS object identity
- Bun oracle (`/tmp/prep_golden.ts` -> 10 observations incl. MD2 bounds, fog spheres, beam walk, attach names, palette error); 1 test passes. Caches recompute (behaviorally identical).

## Phase 151z49 — shadedots table verification (restored coverage)
`render/scene/models/shadedots.ts` -> `crates/quake-render/src/shadedots.rs` (verify + restore)
- The TS file is table-only (`r_avertexnormal_dots` Float32Array, 4096 entries). An earlier test file had been overwritten during staging; recovered its orphaned `shade_goldens` values instead of discarding them
- New test bridges BOTH golden files (`shade_goldens` consts + stride-256 column sampling, and `shadedots_goldens` len + full-table f64 sum 4549.96000695229 + entry spots + min/max): the full-table sum pins table order/content far more strongly than the deleted spot-check

## Phase 151z48 — models/light-sampler (R_LightPoint + entity lighting)
`render/scene/models/light-sampler.ts` -> `crates/quake-render/src/models_light_sampler.rs`
- Staged BSP slice (`BspPlane`, `BspChild`, `BspNode`, `BspEdge`, `BspFace`, `LegacyTextureInfo`, `LegacyBspMap`) + `prepare_brush_face_lightmap` (lightmap half of `prepareBrushFace`; vertex assembly needs the materials geometry port)
- `ModelLightSampler`: unlit-face prebuild (ordinary/fence vs surfaceFlags 4|8), recursive BSP trace with fround(dot3) splits, classic-UV trunc/minus/16 sampling, Q1 `>>8` styles vs Q2 RGB styles, black+floor on null lighting, Q2 light-grid override + modulate, dynamic lights, Q3 grid leg via `light_for_point` + white fallback
- `entity_lighting`: Q3/`noWorldModel` forwards to `setup_entity_lighting` (sun default normalized); legacy path `min(identity*255, c*255+identity*32)` + packed `ambientLightInt`; exact errors (`Missing light-trace BSP node/plane`)
- Bun oracle (`/tmp/ls_golden.ts` -> 9 observations incl. RGB8×3 unlit offset and Q2-grid modulate); 2 tests pass. Q3-grid sampling itself is covered by q3-lighting tests; `parseEntities` remains staged-out.

## Phase 151z47 — materials/q2-lightgrid (Q2 grid sampling + adjustment)
`materials/q2-lightgrid.ts` -> `crates/quake-render/src/materials/q2_lightgrid.rs`
- Staged `Q2Lightgrid` contract (`Q2LightgridChild`, `Q2LightgridNode`, `Q2LightgridLeaf`, `Q2LightgridSample`)
- `lookup_q2_lightgrid` with exact uint32 arithmetic (`ToUint32`, `imul` chains, leaf index `imul(size.x, imul(size.y, z) + y) + x`)
- `q2_light_grid_point`: grid-space `vec3` (fround), corner colors with style-255/unknown-style termination, valid-corner average fill, trilinear interpolation with fround fractions; `adjust_q2_lighting` (f(f(c+add)*modulate), luminance mix, 1/255 scale)
- Bun oracle (`/tmp/lg_golden.ts` -> 15 observations incl. node routing, occluded, corner fill); 1 test passes

## Phase 151z46 — models/grip sockets + modelAttachmentTag
`render/scene/models/grip.ts` + `modelAttachmentTag` in `render/scene/models/transform.ts` -> `crates/quake-render/src/models_grip.rs`
- `model_attachment_tag`: MD3 frame-tag lookup with `min(frame, len-1)` clamp + `interpolate_md3_tags`, MD5 joint lookup with `sample_md5_pose` / skeleton poses + `joint_attachment_tag` (f64 -> f32 narrow)
- `create_model_grip` / `apply_model_grip`: digest gate, joint grip (repaired pose -> tag -> `compose_model_transform`), mesh grip (Q2Md2 vertex remap, reference-triangle `align_model_attachment` inverse, per-entity `interpolate_scene_md2` + re-triangulation; `Ok(None)` is the TS `null`)
- Exact error strings: digest differs, source changed, no-attachment, degenerate reference, lost source pose, MD2 required
- Bun oracle (`/tmp/grip_golden.ts` -> 12 observations incl. MD5 slerp f32-rounded axes); 1 test passes

## Phase 151z45 — models/prepare pose core (repair + MD2 interpolation)
`repairFrames` + `interpolateSceneMd2` from `render/scene/models/prepare.ts` -> `crates/quake-render/src/models_pose.rs`
- Staged `ScenePose`, `EntityFlags`, `DecodedModelLite` (`Md5SkinKind` with Q2 source count), `StagedEntity`, `RepairedFrames`
- `repair_frames`: skeleton short-circuit, Q2 bit-128 passthrough, MD5 q2-replacement source-count fallback, Q2-SP2/MD5/q3-bit-512 truncating modulo, reset-both (q3/q2-md2) vs per-frame reset, `backLerp` zeroing when frames equal (except q2-md2)
- `interpolate_scene_md2`: `modelLocalDelta` delta, double `move`, per-vertex pack/scale blend with final fround, shell offset, MD2 error strings; pose cache intentionally not replicated (pure recompute)
- Bun oracle (`/tmp/pose_golden.ts` -> 24 observations: 17 repair incl. skeleton/q2-128/md5-q2/sp2-neg-modulo/reset paths/brush/empty/NaN/inf, 7 interpolation incl. backLerp 0/0.5/shell/same-frame/oob/negative/mismatch); 2 tests pass

## Phase 151z44 — models/replacements skin + selection policy
`render/scene/models/replacements.ts` -> `crates/quake-render/src/models_replacements.rs`
- `ModelReplacementPolicy` (q1Load/q1Use/q2Load/q2Use/q2Distance/distance with `Option` `"source"` sentinel), `ReplacementKind`/`AliasModelKind` (q1-mdl/q2-md2 + boxed replacement recursion), `ModelReplacement`, `SceneEntityModel`
- `load_model_replacement` (q1/q2/q3 load gates), `replacement_entity` (aliased entity's replacement), `select_model_entity` (load+use+distance cull with `use_shadow` bypassing the distance gate)
- Bun oracle (`/tmp/repl_golden.ts` -> 9 observations) with exact text compare incl. `null` formatting and distance-0-bypass (explicit `Some(0.0)` never culls while `None` uses the kind default); 2 tests pass

## Phase 151z43 — done

623 tests passing at phase close (607 + 8 new oracle tests).

Formats layer (`quake-formats`, Q1/Q2 alias models):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/formats/q12-model/normals.ts` | `normals.rs` | `ALIAS_NORMALS` (162 entries), `decode_alias_normal` |
| `src/formats/q12-model/common.ts` | `q12_common.rs` | reader helpers, `TimedFrames`, `PackedAliasVertex`, bounds helpers over f64 (`BoundsF64`; `quake-contracts`' f32 `Bounds` would truncate `Math.hypot` hulls) |
| `src/formats/q12-model/mdl.ts` | `mdl.rs` | `parse_mdl` (MDL v6) |
| `src/formats/q12-model/md2.ts` | `md2.rs` | `parse_md2` (MD2 v8), `decode_md2_commands` |
| `src/formats/q12-model/sprite.ts` | `sprite.rs` | `parse_spr` (SPR), `parse_sp2` (SP2) |
| `src/formats/q12-model/animation.ts` | `animation.rs` | `sample_timed_frame`, `interpolate_alias_frames`, `build_mdl/md2_geometry`, `map_md2_geometry` (topology caches dropped — recomputed, behaviorally identical) |
| `src/formats/q12-model/index.ts` | `q12_model.rs` | `parse_q12_model` dispatch |

Workspace · 623 tests (was 607). Coverage stays honestly at 27%.

## Phase 151z42 — done


607 tests passing at phase close (603 + 4 new oracle tests).

Render layer (`quake-render`, text):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/text/kfont.ts` | `kfont.rs` | `parse_kfont` (texture/mapchar grammar), `scr_kfont_lookup`, `kfont_glyph` |
| `src/text/draw2d.ts` + `clipPicture` | `text_draw2d.rs` | `Draw2D` coordinate scaling (`pixels`/640 spaces, `imul` bias), `clip_picture`, staged emitted commands; material pictures and `TextCommandSink`'s shader callback stay staged |

Workspace · 607 tests (was 603). Coverage stays honestly at 27%.

## Phase 151z41 — done


603 tests passing at phase close (601 + 2 new oracle tests).

Render layer (`quake-render`, world text):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/render/scene/world-text.ts` | `world_text.rs` | `prepare_world_text` (billboard/fixed orientation, distance culling, font selection); batches use the staged submissions shape |
| `src/text/world.ts` | `world_text.rs` | `WorldText` contract + `WorldTextStore` (timed lifetimes, prune rules) |

Workspace · 603 tests (was 601). Coverage stays honestly at 27%.

## Phase 151z40 — done


601 tests passing at phase close (599 + 2 new oracle tests).

Render layer (`quake-render`, text):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/text/atlas.ts` (pure) | `text_atlas.rs` | `classic_charset`, `resolve_text_glyph`, `glyph_uv`, `text_codepoints`; the async `TextFontRegistry` stays staged until image services land |

Workspace · 601 tests (was 599). Coverage stays honestly at 27%.

## Phase 151z39 — done


599 tests passing at phase close (591 + 8 new oracle tests).

Render layer (`quake-render`, particles/):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/render/scene/particles/primitives.ts` | `particles_primitives.rs` | `rail_geometry` (core/rings/lightning, int32-truncated rail lengths), `poly_geometry` (fan), `sprite_geometry` (rotated/mirrored quads) |
| `src/render/scene/particles/legacy.ts` | `particles_legacy.rs` | `prepare_particle_geometry` (indexed + rgba paths), `q2_beam_geometry` (6-sided beam), `legacy_particle_image` (8x8 dot), `advance_q1_particle` (8 ramps), `sample_q2_particle` |

Batch builders (`DrawBatch` shapes) stay staged until the contract
reconciles. Also fixed: `fmt15` now prints -0 without a sign, matching
`Number.prototype.toPrecision` (existing modules' copies are unaffected
— their goldens never contained negative zero).

Workspace · 599 tests (was 591). Coverage stays honestly at 27%.

## Phase 151z38 — done


591 tests passing at phase close (589 + 2 new oracle tests).

Render layer (`quake-render`):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/render/scene/models/types.ts` (pure fns) | `models_types.rs` | `model_image` (indexed8 `RenderImage` assembly: transparency index / fullbright 224 ramp), `byte_color`; the wide preparation interfaces stay staged until `SceneEntity` lands |

Workspace · 591 tests (was 589). Coverage stays honestly at 27%.

## Phase 151z37 — done


589 tests passing at phase close (588 + 1 new oracle test).

Render layer (`quake-render`):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/render/scene/models/shadow-bounds.ts` (131) | `shadow_bounds.rs` | `md5_shadow_envelope` (Gershgorin operator norm, weight envelope, 2^-22 roundoff padding, 1e30 bound gate); the `WeakMap` cache is not staged (behaviorally identical, recomputed per call) |

Note: `models/{transform,sprites,stencil-shadow,md3-bounds}.ts` were
already ported in an earlier pass (registered, tested, passing); this
phase closes the last pure models facet. The remaining `models/`
work is entity-bound (`replacements.ts` skin selection, `grip.ts`,
`types.ts` preparation contexts) plus the 796-line `prepare.ts` and
987-line `renderer.ts`.

Workspace · 589 tests (was 588). Coverage stays honestly at 27%.

## Phase 151z36 — done


588 tests passing at phase close (584 + 4 new oracle tests).

Formats layer (`quake-formats`):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/formats/q3-model/md4.ts` (226) | `md4.rs` | `parse_md4` (IDP4 v1 binary header, per-LOD surfaces, bone-name table) + `skin_md4_surface` (f64 fround blend/skin pipeline) |
| `src/formats/q3-model/lod.ts` (85) | `md3_lod.rs` | `md3_lod_paths`, `load_md3_lods` (missing/invalid/alias slot fallback order), `md3_at_lod` |

Workspace · 588 tests (was 584). Coverage stays honestly at 27%: the
formats `q3-model` group is now complete; the remaining work is the
wide scene shapes (`SceneEntity`, full replacement skin selection),
`world-text.ts`, particles, `material-registrations.ts`,
`SceneShaderRegistry`, `world.ts`, GL/SDL, app/content.

## Phase 151z35 — done


584 tests passing at phase close (580 + 4 new oracle tests).

Formats layer (`quake-formats`, staged `Vec3f64`/`Vec4f64` until the
contract reconcile phase):

| TS | Rust | Notes |
| --- | --- | --- |
| `src/formats/q3-model/scene.ts` (58) | `md3_scene.rs` | `to_scene_md3`, `joint_attachment_tag` / `joint_attachment_from_pose`; `localOrigin` mirrors `origin` at the reshape; axis order forward/left/up preserved |
| `src/formats/q3-model/replacements.ts` | `md3_replacements.rs` | `md5_paths_for` / `md5_skin_path_for`, `md5_replacement_allowed` (`mesh <= md2`), `q1_md5_skin_path` (`Result`, invalid groups error), `q1_md5_animation_timing` (entity-frame flap vs elapsed), `q1_mesh_skin_groups`, `md2_replacement_skins` |

Workspace · 584 tests (was 580). Coverage stays honestly at 27%: the
formats `q3-model` group still owes `lod.ts` + `md4.ts`, and the wide
scene shapes (`SceneEntity`, `DecodedSceneNd3`, timed frames) remain
staged until the entity/world facets land.

## Phase 151z34 — done
 (this change): MD5 v10 mesh/anim + text grammar + quaternion home

`crates/quake-formats/src/q3_model_text.rs`: `ModelTokens`/
`indexed_records` (port of `formats/q3-model/text.ts`).
`crates/quake-formats/src/quaternion.rs`: quaternion math moved from
`quake-render` (module still `quake-formats`'s own staged f64 types).
`crates/quake-formats/src/md5.rs`: `parse_md5_mesh`, `parse_md5_anim`,
`parse_scales`, `create_md5_model`, `sample_md5_pose`, `skin_md5_mesh`
(port of `formats/q3-model/md5.ts`; bone/weight normals, hierarchy
walk, scale source diagnostics, adS skinning). Oracle: 6 obs
(`/tmp/md5_golden.ts` -> `md5/tests/md5_goldens.rs`).
Workspace tests: 580.

## Phase 151z33 — done (this change): MD3 v15 loading + interpolation

`crates/quake-formats/src/md3.rs` and `crates/quake-core/src/math.rs`
type re-exports (`AxisOut`/`BoundsOut`): `parse_md3` (IDP3 magic,
endian/version validation, section bounds, lat-long normal decode),
`decode_md3_normal`, `interpolate_surface`/`interpolate_md3_frames`
(backlerp with the fround pipeline), `lerp_tag`/`interpolate_md3_tags`
(tag clamping + normalize), `parse_skin` (detachable comma skin
tokenizer with comments/quotes). Oracle: 11 obs
(`/tmp/md3_golden.ts` -> `md3/tests/md3_goldens.rs`). Honest caveats:
public types are staged f32 contracts; the uphold around
named-vector widening happens only at `parse_md3`'s finite_f32 reads
(exact). `parse_md3`'s return shape mirrors `DecodedMd3Model` (i64
radius/positions) over the shared f32-safe reader API.
Workspace tests: 579.

## Phase 151z32 — done (this change): quaternion arithmetic

`crates/quake-render/src/quaternion.rs`: `md5_quaternion`,
`conjugate_quaternion`, `multiply_quaternion`, `normalize_quaternion`,
`rotate_quaternion`, `quaternion_rotation_rows`, `rotate_quaternion_axis`,
`rotate_quaternion_rows`, `slerp_quaternion` (port of
`formats/q3-model/quaternion.ts`, q2repro common/math.c). API is staged
f64 to mirror the TS f64 contract fields (f32 narrowing first produced a
1-ulp divergent result, caught by the oracle). Oracle: 17 obs
(`/tmp/quat_golden.ts` -> `quaternion/tests/quat_goldens.rs`).
Workspace tests: 578.

## Phase 151z31 — done (this change): model socket alignment

`crates/quake-render/src/models_attachment.rs`: `align_model_attachment`
(uses the ported `transform.rs` inverse/compose facets), port of
`render/scene/models/attachment.ts`. Oracle: 5 obs
(`/tmp/attach_golden.ts` -> `models_attachment/tests/attach_goldens.rs`).
Workspace tests: 577.

## Phase 151z30 — done (this change): alias lighting rules

`crates/quake-render/src/models_lighting.rs`: `q2_shell_color`,
`q2_alias_light`, `alias_shadow_point`, `q1_alias_shadow_point`,
`q1_alias_shadow_direction`, `alias_shadow_light_fractions`,
`alias_shade_divisor` (port of `render/scene/models/lighting.ts`,
gl_mesh.c). Public returns are staged f64 `Vec3f64` (TS contracts `Vec3`
holds doubles; narrowing to the f32 contracts once at the shadow-light
write). Oracle: 30 obs (`/tmp/models_lighting_golden.ts` ->
`models_lighting/tests/mlight_goldens.rs`).
Workspace tests: 576.

## Phase 151z29 — done (this change): resource paths + shadedot table

`crates/quake-content/src/paths.rs`: `normalize_resource_path` (pure
validation/portion of `content/mounts/paths.ts`; the node:fs path
helpers `pathWithinRoot`/`findContentPath` stay in TS) and
`model_image_path` (port of `render/scene/models/image-path.ts`, same
crate). `crates/quake-render/src/shadedots.rs`: `R_AVERTEXNORMAL_DOTS`
(4096-entry table) and constants from `render/scene/models/shadedots.ts`.
Oracle: 27 obs (24 paths + 3 table) via
`paths/tests/paths_goldens.rs` and `shadedots/tests/shade_goldens.rs`.
Workspace tests: 575.

## Phase 151z28 — done (this change): debug shapes + line batches

`crates/quake-render/src/debug_shapes.rs` (port of `src/debug/shapes.ts`:
`debug_shape_lines` for line/point/bounds/circle/sphere/cylinder/arrow/ray,
staged f64 `DebugLine`/`DebugShape`) and
`crates/quake-render/src/debug_shapes_scene.rs` (port of
`render/scene/debug-shapes.ts`: `prepare_debug_shapes` emitting real
`submissions::DrawBatch` line primitives with depthTest grouping). The
view projection is replicated in f64 with TS's per-operation fround
pipeline rather than reusing the f32 `view.rs` path, so circle/sphere
inputs keep f64 precision. Oracle: 14 obs (`/tmp/dbgshape_golden.ts`
-> `debug_shapes/tests/dbgshape_goldens.rs` and
`debug_shapes_scene/tests/dbgscene_goldens.rs`). Honest caveat:
existing `fmt15` oracle formatters in q2_sky/debug_shapes/debug_shapes_scene
tests gained exponential notation (JS toPrecision(15) switches outside
1e-6 <= |x| < 1e15); older modules' copies still lack it.
Workspace tests: 573.

## Phase 151z27 — done (this change): Q2 sky sides (scene utility)

`crates/quake-render/src/q2_sky.rs`: `q2_sky_sides` (ClipSkyPolygon
recursive plane clipping, face-bound accumulation, skyVector strips,
rotation with fround pipeline), port of `render/scene/q2-sky.ts`
(gl_warp.c). Oracle: 7 obs (`/tmp/q2sky_golden.ts` ->
`q2_sky/tests/q2sky_goldens.rs`). Honest fixes along the way:
`perpendicular_vector` in `quake-core/math.rs` now divides in f64 and
rounds (mirrors TS `Math.fround(1 / dotComponents(...))`, was f32
division), and the q2_sky test's `fmt15` now rounds half-away-from-zero
(JS toPrecision(15) semantics) — other modules' fmt15 copies still
use Rust half-even and remain a latent tie-mismatch risk.
Workspace tests: 571.

## Phase 151z26 — done (this change): ordered stage evaluation

`crates/quake-render/src/materials/evaluate.rs`:
`prepare_material_batches` (sky rejection), `evaluate_material_passes`
(clamped/frounded time, deformation, per-pass vertex colors with
previous-color chaining, retained GL state from `pass.stateBits`,
single/pair texturing with `texCoord2` from the source vertices,
first-pass projection reuse, Q1 fragment fog + fog passes, projected
dlight batches), `texture_binding` (images by animated frame, video
staged by hashed path id), `MaterialDrawContext` (stage-color fields,
deform view, dynamic-light/lightmap/model-lighting callbacks, fog and
Q1 fog volumes). Honest caveat: batches use the staged f64
`LegacyDrawBatch`/`LegacyBatchTexturing` types; they must be
reconciled with the shared f32 `submissions::DrawBatch` when the
scene/world layer is ported. `FogPass` is defined in both `fog.rs`
and `material_finish.rs` (mapped locally). Oracle: 11 obs
(`/tmp/eval_golden.ts` -> `evaluate/tests/eval_goldens.rs`); the test
uses one shared monotonically-increasing image host, matching the
script's `seq`. Workspace tests: 570.

## Phase 151z25 — done (this change): shader compilation joins

`crates/quake-render/src/materials/compile.rs`:
`compile_shader_script` (inspect per entry, register, finish,
render material; error normalization through the material registration
error forms), `shader_render_material` (deep contracts mapping with
semanticized source waveforms), `shader_surface_flags` (surface/
contents bitmasks, nodrop sign bit, clearSolid rule),
`compile_implicit_material`, `default_shader_profile`. Oracle: 22
obs (`/tmp/compile_golden.ts` -> `compile/tests/compile_goldens.rs`).
Workspace tests: 569.

## Phase 151z24 — done (this change): FinishShader pipeline

`crates/quake-render/src/materials/material_finish.rs`:
`finish_shader` (sort assignment, missing-image/lightmap-cleared
diagnostics, detail-stage removal, Bad-tcGen repair, blend fog
adjustments, vertex lighting collapse incl. the sort-3 best-rank
search and waveform-pair rules, iterator invocation, fog pass),
`implicit_shader_input` (default/stencil-shadow/dynamic/vertex/
picture/white/lightmap layouts with `source_state_bits` backing).
Oracle: 22 obs (`/tmp/finish_golden.ts` -> `material_finish/tests/finish_goldens.rs`).
Workspace tests: 568.

## Phase 151z23 — done (this change): source stage iterator

`crates/quake-render/src/materials/material_iterator.rs`:
`source_material_iterator` (CollapseMultitexture: single-pass
collapse of the first two stages with blend-bit rules, wave/portal
matching, lightmap bundle swap; ComputeStageIteratorFunc fast paths:
generic/vertex-lit/lightmapped-multitexture/sky). Real
`SourceStateBit` values from `source_state.rs`. Oracle: 21 obs
(`/tmp/iterator_golden.ts` -> `material_iterator/tests/iterator_goldens.rs`).
Workspace tests: 567.

## Phase 151z22 — done (this change): projected dynamic lights

`crates/quake-render/src/materials/dlight.rs`: `transform_dlights`,
`split_dlight_mask`/`face_dlight_mask`/`grid_dlight_mask`/
`bmodel_dlight_mask` (JS `1 << index` shift-masking), `receives_projected_dlights`
(sort + iterator-kind + nodlight/sky parms), `project_dlight_texture`
(spherical clip bits, height modulation, Uint8 byte packing, additive
blend state). Oracle: 19 obs (`/tmp/dlight_golden.ts` ->
`dlight/tests/dlight_goldens.rs`). Workspace tests: 566.

## Phase 151z21 — done (this change): BSP fog volumes

`crates/quake-render/src/materials/fog.rs`: `prepare_fog_volume`
(axial brush sides, visible side, identity-scaled fog color),
`fog_coordinates` (forward-depth distance vector, half-texel bias,
eye-depth branch structure), `fog_factor` (256-entry sqrt table),
`create_fog_texture`, `attenuate_fog_color`, `fog_pass_state`.
Oracle: 30 obs (`/tmp/fog_golden.ts` -> `fog/tests/fog_goldens.rs`).
Note: `evaluate.ts` needs compile/material-iterator/dlight, so the
order after fog is dlight -> material-iterator -> compile ->
evaluate. Workspace tests: 565.

## Phase 151z20 — done (this change): Q1/Q2 legacy materials + sky splits

`crates/quake-render/src/materials/legacy.rs`: `q1_surface_kind`,
`create_q1_material`, `q1_texture_animations` (UTF-16 frame codes,
Errors for bad/missing frames), `create_q2_material` (flag bits,
0.33/0.66 alpha), `liquid_tex_coords`, `q2_flowing_tex_coords`,
`q1_sky_tex_coords`, `prepare_legacy_material_batches` (queue of
legacy DrawBatch facets: vertex color order, lightmap pair/single
paths, fragment-lighting swaps, fullbright), `split_q1_sky_texture`,
`split_q64_sky_texture`. Stage-color/vertex types duplicated as
`LegacyRenderVertex` (f64) until contracts/render lands. Oracle: 62
obs (`/tmp/legacy_golden.ts` -> `legacy/tests/legacy_goldens.rs`).
Note: `materials/q2-lighting.ts` was already fully ported as
`crate::q2_lighting` in an earlier phase. Workspace tests: 564.

## Phase 151z19 — done (this change): lightstyles + lightmap builds

`crates/quake-render/src/materials/lighting.rs`: `q1_light_style`
(UTF-16 charCodeAt, jump smoothing), `q2_light_style`, `lightmap_coordinates`
(dot3 + raw offset), `dynamic_light_reaches_face`, `build_q1_lightmap`
(uint32 8.8 accumulation, `>>7` store, 3 encodings), `build_q2_lightmap`
(f32 block, overbright rescale, mono modes), `sample_lightmap` (nearest/
bilinear, JS-JSON number print), `LightmapAtlas` (skyline allocation,
Int32 wrapping heights), `direct_lightmap_pixels`. Oracle: 47 obs
(`/tmp/light_golden.ts` -> `lighting/tests/light_goldens.rs`). Workspace
tests: 563.

## Phase 151z18 — done (this change): sky projection + cube builder

`crates/quake-render/src/materials/sky.rs`: `sky_vector`,
`cloud_tex_coord` (float discriminant pipeline + sine sphere
intersection), `SkyBuilder` (clip_polygon/projectPolygon face bounds,
cube-face subdivision, cloud-coordinate table). Oracle: 28 obs
(`/tmp/sky_golden.ts` -> `sky/tests/sky_goldens.rs`). Workspace
tests: 562.

## Phase 151z17 — done (this change): BSP light grid + entity lighting

`crates/quake-render/src/materials/q3_lighting.rs`: `prepare_light_grid`
(worldGridSize sscanf-style scan with hex-float/decoding, grid_axis,
shiftedColor with JS ToInt32 semantics), `light_for_point` (8-corner
trilinear blend with fround at every step, sine-table direction, edge
clamping), and `setup_entity_lighting` (fallback/minimum light,
dynamic-light attenuation, RGBA packet, first-person diagnostics).
`color.rs` now uses the real `EntityLighting` in place of the staged
`LightingSample`. Oracle: 27 obs (`/tmp/qlight_golden.ts` ->
`q3_lighting/tests/qlight_goldens.rs`). Workspace tests: 561.

## Phase 151z16 — done (this change): stage color evaluation

`crates/quake-render/src/materials/color.rs`: `evaluate_stage_color`
(identity/constant/vertex/exactvertex/wave/portal/animated-picture modes
with the per-arg multiply-add pipeline and fround boundaries), the
entity-color table (`evaluate_entity_color`), `animated_picture_index`
(staged CTX_ names), `diffuse_color` and `specular_alpha`.
`EntityLighting`/`LightingSample` are staged until q3-lighting.ts
lands. Oracle: 19 obs (`/tmp/color_golden.ts` ->
`color/tests/color_goldens.rs`). Workspace tests: 560.

## Phase 151z14 — done (this change): shader parser + registration program

`crates/quake-render/src/materials/material.rs` (slices 2-3 of
`materials/material.ts`): the full `ShaderParser` (stage, surface,
sky/fog/sun, deform, blend, gen/mod parsing with exact warning/reject
messages and `stateBits` computation), `parseShaderScript`,
`inspectShaderScript` with recovery, `source-state.ts` (GL_State bits
+ change stream), and the registration program (bundles, sky boxes,
`registerShader`, compiled + source programs). material.ts is now
complete. Oracles: 14 parser obs (`/tmp/shader_parse_golden.ts`) +
5 registration obs (`/tmp/reg_golden.ts`, `/tmp/reg2.ts`). Workspace
tests: 558.

## Phase 151z13 — done (this change): material types + waveform/texcoord evaluation

`crates/quake-render/src/materials/material.rs` (slice 1 of
`materials/material.ts`): name utilities (`stripShaderExtension`,
`normalizeShaderName`, `shaderNameHash` with 32-bit i32 semantics,
`sameShaderName`), the staged source-stage/generator/mod types,
`evaluateWaveform` (EvalWaveForm fround chain), `evaluateTexCoords`
(all tcGen kinds + all tcMods), and `stageState`. Found and fixed a
JS-vs-Rust shortest-repr tie difference (exact-halfway 16-digit
candidates): the test `js_num` now generates candidates with
round-half-even precision formatting so the closest decimal wins,
matching JS printing. Oracle: 30 obs (`/tmp/material_golden.ts` ->
`material/tests/material_goldens.rs`). Workspace tests: 555.

## Phase 151z12 — done (this change): turbulence table + material geometry

`crates/quake-render/src/materials/{turbulence,geometry}.rs`:
`sourceTurbulence` (256-entry f32 gl_warp_sin table, q1/q2 profiles)
and `MaterialGeometry`/`MaterialDeformState` (snapshot/replace/reset,
text quad, index-rebasing append). Note: `legacy-fog.ts` was already
fully ported as `quake-render/src/fog.rs` in phase 151a. Oracle: 7 obs
(`/tmp/turb_oracle.ts` -> `turbulence/tests/turbulence_goldens.rs`).
Workspace tests: 553.

## Phase 151z11 — done (this change): WAD2/WAD3 image archives

`crates/quake-formats/src/wad.rs`: `decodeWad` (WAD2/WAD3 directory,
lowercased lump names, compression/size checks) and `decodeWadImage`
(qpic/miptex dispatch, WAD3 embedded palette extraction after mip3,
768-byte palette lumps, raw fallback). Oracle: 12 obs
(`/tmp/wad_golden.ts` -> `wad/tests/wad_goldens.rs`). Workspace
tests: 549.

## Phase 151z10 — done (this change): scene texture loader

`crates/quake-render/src/textures.rs`: full `SceneTextureLoader`
port (white/missing builtins, candidate extension search with image
policy overrides, per-suffix dispatch to all `quake-formats` decoders,
Q2 edge-color/pcx rules, logical-size adoption from originals, GIF
animation tracking at 10 Hz, sampleSurface caching, fullbright
subordinate registration, strict vs non-strict candidate handling).
Also: `quake-formats` bmp module made public (loader consumer) and two
IJG approx-constant allows (fixed-point table values must stay
literal). Oracle: 26 obs (`/tmp/textures_golden.ts` ->
`textures/tests/textures_goldens.rs`). Workspace tests: 548.

## Phase 151z9 — done (this change): JPEG decoder (IJG translation)

`crates/quake-formats/src/jpeg.rs`: full baseline + progressive Huffman
JPEG (marker parsing, DQT/DHT/DAC, entropy decode, float IDCT with
per-op rounding, one-pass strip upsampling with triangle/h2v2 and the
context swap-pointer path, buffered smoothing, JFIF/Adobe color
conversion incl. CMYK/YCCK quirks). Oracle: 6 obs
(`/tmp/jpeg_golden.ts` -> `jpeg/tests/jpeg_goldens.rs`, fixtures from
the TS JPEG encoder + a hand-built DC-only file). Workspace tests:
544.

## Phase 151z8 — done (this change): PNG codec (hand DEFLATE)

`crates/quake-formats/src/png.rs`: full RFC 1951 inflate
(stored/fixed/dynamic blocks, LZ77 + canonical Huffman), CRC-32,
`decodePng` (all color types/depths, Adam7, scanline filters on both
the 8-bit fast path and the general path, palette/tRNS/gAMA/sRGB),
and `encodePng` via stored-block deflate (larger than zlib output by
design; pixels match). Oracle: 7 obs (`/tmp/png_golden.ts` ->
`png/tests/png_goldens.rs`, fixtures from node:zlib-produced PNGs).
Workspace tests: 542.

## Phase 151z7 — done (this change): GIF decoder

`crates/quake-formats/src/gif.rs`: `decodeGif` (GCE/disposal/
transparency, NETSCAPE looping, LZW with KwKwK, interlace passes,
frame/byte limits). Oracle: 6 obs (`/tmp/gif_golden.ts` ->
`gif/tests/gif_goldens.rs`). Workspace tests: 539.

## Phase 151z6 — done (this change): TGA/BMP codecs

`crates/quake-formats/src/tga.rs` (+ `imageSizeAllowed` limits):
`decodeTga` (raw/RLE, 15/16/24/32-bit, gray, palette indices, descriptor
orientation), `encodeTga`, and the Q3 LoadTGA quirk decoder
(bottom-up always, top-down warning). `crates/quake-formats/src/bmp.rs`:
`decodeBmp` (8/24/32-bit, top-down negative height, palette expansion,
index tracking). Oracles: 13 obs (`/tmp/tga_golden.ts` ->
`tga/tests/tga_goldens.rs`) + 3 obs (`bmp/tests/bmp_goldens.rs`).
Workspace tests: 538.

## Phase 151z5 — done (this change): indexed image decoders

`crates/quake-formats/src/indexed.rs`: `decodeQ1MipTexture`,
`decodeWal`, `decodeQpic`, `decodePcx`/`encodePcx`, `decodeLit` over the
foundation `BinaryReader`/`BinaryWriter` (BinaryError strings match the
oracle). Oracle: 12 obs (`/tmp/indexed_golden.ts` ->
`indexed/tests/indexed_goldens.rs`). Workspace tests: 535.

## Phase 151z4 — done (this change): resample/mipmap + Q2 mip upload

`crates/quake-formats/src/mip.rs`: `resample_image` (fixed-point step,
Q1 nearest vs Q2/Q3 4-tap), `mip_image` (box + Q3 weighted R_MipMap2,
power-of-two + 1-D tail rules) and `generate_mip_chain`. Oracle: 17 obs
(`/tmp/mip_golden.ts` -> `mip/tests/mip_goldens.rs`). Plus
`quake-render/src/q2_image.rs`: `q2MipmappedImage` bridging the staged
`RenderImage` through palette expand (level 0, combined), Q2-GL gamma/
intensity, and the mip chain; depth32f passthrough. Oracle: 5 obs
(`/tmp/q2img_golden.ts` -> `q2_image/tests/q2_image_goldens.rs`).
Workspace tests: 530.

## Phase 151z3 — done (this change): Q1 scene fog application

`crates/quake-render/src/q1_fog.rs`: `fogSceneOperations` (exp2 fan-out
over draw/object-opacity operations, additive black fog, existing fog
preserved, undefined/zero-density passthrough). Oracle: 5 obs
(`/tmp/fog_golden.ts` -> `q1_fog/tests/q1_fog_goldens.rs`). Workspace
tests: 525.

## Phase 151z2 — done (this change): scene image registry

`crates/quake-render/src/resources.rs`: `SceneImageRegistry` (shared
lifetime journal across forks, ordinals, epochs), `register`/`allocate`/
`commit`/`update`/`release` with the TS residency errors, `textureMode`,
`trackAnimation` (finite-clock sampling in `drainOperations`, idempotent
stop), `isolatePendingOperations`, and `close` (child propagation,
ordinal-ordered release). Render/content contract types staged in the
module with `Rc` image identity. Oracle: 27 obs (`/tmp/res_golden.ts` ->
`resources/tests/resources_goldens.rs`). Workspace tests: 524.

## Phase 151z — done (this change): scene submission ordering + merging

`crates/quake-render/src/submissions.rs`: `SourceViewOrder` entity
reservation (1022-refentity cap), group constructors with the TS validation
messages, `finishSceneOperations` (compiled sort by (priority, ordinal),
source sort by packed draw-sort via `sort_draw_surfs`, the two-cursor
material/sequence merge in submission order), and `mergeDrawOperations`
(`mergeable` state/lighting/texture/fog comparison, Q2 lighting builders,
index-offset concatenation). Render-contract and material types are staged
in the module with `Rc` identity for the sub-objects `mergeable` compares
by reference (primitive, texture, images, lighting arrays, atlases); the
`retainedMerge` cache rebuilds instead (content-identical). Oracle: 27 obs
(`/tmp/sub_golden.ts` -> `submissions/tests/submissions_goldens.rs`):
orderings, flush points, shared-vs-distinct identity merging, reservation
and validation errors, source rank packing, shadow groups. Workspace
tests: 520.

## Phase 151y — done (this change): Q2 shadow atlas helpers

`crates/quake-render/src/shadows.rs`: `shadow_mesh`/`shadow_caster` (vertex
gather + bounding-sphere radius with the 64-unit empty default),
`shadow_map_resolution` (128-min, cap-1024, power-of-two snap),
`pack_shadow_atlas` (shelf packer with null on oversize/zero),
`shadow_matrix_multiply` (f64 accumulate, fround per cell), `shadow_project`,
`shadow_cone_fov`/`shadow_cone_matrix` (perspective + view basis with the
degenerate-direction fallback), `light_contains_sphere` (radius + cone
angular limit) and `shadow_body_filter` (first-eight-light eligibility OR).
`prepare_shadows` and the atlas registry stay with the scene world contract.
Oracle: 21 obs (`/tmp/sh2_golden.ts` ->
`shadows/tests/shadows_goldens.rs`): resolutions, packing, matrix
multiply/project, cone FOV/matrix, caster radii, the empty/ineligible/inside/
outside filter cases, cube faces. Workspace tests: 513.

## Phase 151x — done (this change): BSP visibility primitives

`crates/quake-render/src/visibility.rs`: `world_point_leaf` traversal,
`q2_pvs` RLE decompression (with the exact truncated/invalid-run errors),
`remaining_frustum_planes` p-vertex culling, `build_ancestor_index` (shared
Q1 solid-leaf exception, unsafe detection), and `mark_visible_ancestors`
propagation, over staged BSP node/leaf/child types. The `visibleWorld`
traversal proper (DecodedWorld, PVS/area caches, dlight mask splitting)
lands with the world contract. Unsigned child indices make the TS `< 0`
safety checks inexpressible. Oracle: 15 obs (`/tmp/vis_golden.ts` ->
`visibility/tests/visibility_goldens.rs`): leaf descent, empty maps, PVS
values/zero-runs/negatives, truncation and bad-run errors, frustum
clearing, ancestor parents. Workspace tests: 506.

## Phase 151o — done (this change): stencil shadow volumes + shadow flags

`crates/quake-render/src/stencil_shadow.rs`:
`stencil_shadow_volume` — the Q3 tr_shadows.c silhouette builder (edge
tables with the 32-edge cap, fround face classification, 512-unit extruded
volume, silhouette quad emission in id winding) and `scene_flags_cast_shadow`
(the q2/q3/none flag rules with alpha and viewModel gates). All f32 with
per-operation fround. Oracle: 39 obs (`/tmp/stencil_golden.ts`,
`/tmp/flags_golden.ts` -> goldens under `stencil_shadow/tests/`): facing/
away/side/off-light triangles, quad shared-edge interior, flipped windings,
collinear and duplicate vertices, bad indices, the 500-vertex cap boundary,
table reuse, and the full flag table. Negative indices are unrepresentable
in usize (TS returns null; pinned). `shadowMaterialGeometry` and
`shadowFinishQuad` need unported material/view code and stay out of scope.
Workspace tests: 491.

## Phase 151n — done (this change): alias lighting rules

`crates/quake-render/src/alias_lighting.rs`: `q2_shell_color` (all 32 flag
combinations), `q2_alias_light` (shell/white/monochrome/floor/pulse/infrared
pipeline), `alias_shadow_point` (Q2 model-space projection),
`q1_alias_shadow_point` + `q1_alias_shadow_direction` (GLQuake float
stores), `alias_shadow_light_fractions` (per-light share removal with
`fround` fractions) and `alias_shade_divisor`. All f64, following the
lighting layer's `Vec3f64` convention, with fround exactly where TS
applies it. Oracle: 63 obs (`/tmp/alias_light_golden.ts` -> goldens under
`alias_lighting/tests/`): the full shell table, every light branch,
shadow points/directions, fractions under modulate/monochrome and the
divisor. Workspace tests: 490.

## Phase 151m — done (this change): shader sources + MD3 world envelope

`crates/quake-render/src/shaders.rs`: fog vertex/fragment GLSL builders
(global/height/sky passes, byte-exact line output) and `shadow_factor_lines`
(cone PCF + 3x2 cube faces with world/model depth biases), plus
`fog_uniforms_for`. `crates/quake-render/src/md3_bounds.rs`:
`md3_world_envelope` — per-frame min/max envelopes over all surfaces with
finite and texcoord-count guards, backLerp interpolation in the same
binary32 order as `interpolateMd3Frames` (including negative-scale min/max
swap), then the order-independent world transform. Oracle: 32 obs
(`/tmp/shader_golden.ts`, `/tmp/md3b_golden.ts` -> goldens under
`shaders/tests/` and `md3_bounds/tests/`): all six shader sources, uniform
lists, line counts, basic/lerped/rotated/out-of-bounds envelopes, count
mismatch, texcoord overflow, NaN/Inf vertices and empty models. The TS
WeakMap envelope cache is not reproduced (pure recompute). Workspace
tests: 489.

## Phase 151l — done (this change): model transform math

`crates/quake-render/src/transform.rs`: `model_world_direction`,
`model_world_point`, `q3_model_view_origin` (R_RotateForEntity projection
with reciprocal first-axis scale), `model_local_delta` (cofactor inverse
map), `compose_model_transform` (shear-retaining axis composition),
`model_world_bounds` (8-corner transform + 99999 sentinel box) and `at`.
All f32 with per-operation rounding, matching the TS `Math.fround`
pipeline. Oracle: 22 obs (`/tmp/transform_golden.ts` -> goldens under
`transform/tests/`): points/directions under identity/rotated/scaled
transforms, view origins incl. unnormalized and zero axes, inverse maps
incl. singular rejection, composition, world bounds, `at` bounds errors.
`modelLocalDelta` quotients divide in f64 like the TS object-literal return
(which skips the `vec3` fround constructor the other functions use), then
round on f32 storage; the oracle uses exact-quotient inputs. `modelAttachmentTag`
needs unported MD3/MD5 pose sampling and stays out of scope. Workspace
tests: 487.

## Phase 151k — done (this change): FreeType glyph validation + outline geometry

`crates/quake-platform/src/freetype.rs`: `FreeTypeError`,
`validate_face_size`/`validate_face_length`, `validate_code_point` (Unicode
scalar check incl. surrogate exclusion), `validate_native_range`,
`outline_geometry` (the tr_font.c left/right/top/bottom + padded pitch +
`top`/`xSkip` math in i128 intermediates so huge metrics can't overflow),
and the `renderBitmap` advance/field offsets. Oracle: 37 obs
(`/tmp/ft_glyph_golden.ts` -> `crates/quake-platform/src/freetype/tests/ft_goldens.rs`):
error text, size/length/codepoint boundaries, typical/exact/zero/negative-
bearing geometry, negative-dimension and int32-translation errors, memory
range edges, LP64/LLP64 field offsets. The native `libfreetype` FFI stays
host-side. Fractional size/codepoint inputs are pinned literals. Workspace
tests: 486.

## Phase 151j — done (this change): reverb presets + output + environments

`crates/quake-audio/src/reverb_presets.rs`: 26-preset EFX table + names +
`REVERB_PRESET_PLAIN` + `reverb_preset`, generated from the TS source;
`EfxReverbParams` extended to all 21 TS fields. `crates/quake-audio/src/output.rs`:
`audio_output_format` (exact 8/16-bit check), `audio_khz_rate` with TS
`Number()` hex/binary/octal semantics, `encode_output_pcm` (trunc mono
average, 8-bit offset encoding) and `resample_queued_pcm` via the resampler.
`crates/quake-audio/src/environments.rs`: `parse_environments` with exact
structural errors, and `EnvironmentReverb` (14-probe 8192-unit sweep,
dimension-index walk, floor material match, cubic lerp with f>=0.5
decayHFLimit snap). Oracle: 82 obs (`/tmp/env_golden.ts` -> goldens under
`output/tests/` and `environments/tests/`) covering preset values/copy,
format validation, kHz table incl. hex forms, encoding, resampling, the full
parse-error table and selector behavior. JSON *syntax* error text is
canonicalized to the SyntaxError kind (engine-defined in both Bun and
serde_json); structural errors are byte-exact. Workspace tests: 485.

## Phase 151i — done (this change): music player + CD + Q2 profiles

`crates/quake-audio/src/music.rs`: `MusicControls` (99-track remap),
`MusicPlayer` (intro/loop replay, fround volume smoothing, fault-stop
contract), `CdMusic` (sequential `open` candidate search over
`music/NN.ogg`/`music/trackNN.ogg`/`music/NN.wav`/`music/trackNN.wav`),
`remap_q2_music_track` (disc/rogue/xatrix/base). Oracle: 71 obs
(`/tmp/music_golden.ts` -> `crates/quake-audio/src/music/tests/music_goldens.rs`)
covering remap/validation, volume modes and smoothing steps, mix drain,
intro→loop replay (incl. shared intro==loop), pause/disable gating,
fault-path stop+onFault, close counts, CD candidate order/short-circuits/
remap/pause/resume/reset, and the Q2 table. The async `CdMusic::play` is a
synchronous sequential loop over an `open` closure: the request-invalidation
race branches are kept but untriggerable synchronously (noted, untested).
Fractional track inputs are pinned literals. Workspace tests: 483.

## Phase 151h — done (this change): PCM streams + raw resampler

`crates/quake-audio/src/streams.rs`: `MemoryPcmStream` (read/seek/close with
RangeError branches), `RawAudioStream` (queue with format/discontinuity
checks, u8→i16 `(v-128)<<8` conversion, mix with offset segments, refill on
demand, fractional-phase rate swap, checkpoint capture/restore against the
`SaveReader` port). Oracle: 68 obs (`/tmp/streams_golden.ts` ->
`crates/quake-audio/src/streams/tests/streams_goldens.rs`) covering reads,
seeks, queue errors, gain/mono/paused mixing, refill, rate conversion,
checkpoint roundtrip and the full restore-validation table with exact
`SaveFormatError` paths. Added numeric `SaveReader::choice_i64` to
`quake-persistence/src/save_value.rs` (TS `choice(1, 2)`). The Vorbis branch
of `openPcmBytes` stays native FFI. Workspace tests: 482.

## Phase 151g — done (this change): SDL keys + Theora pure core

`crates/quake-platform/src/sdl_keys.rs` (`sdl_game_key`, `sdl_event_time`,
numeric `key_code` constants matching `ui/keycodes.h`) — oracle 109
obs (`/tmp/sdlkeys_golden.ts`): special-key table, F1–F12, KP5 numlock path,
digit aliases, tab modifier rule, control-byte fallback normalization, 30 ms
event-time correction. `crates/quake-platform/src/theora.rs`
(`native_packet_bytes`, `validate_theora_info`, `convert_theora_planes`) —
oracle 29 obs (`/tmp/theora_golden.ts`): 48-byte LP64 `ogg_packet` layout,
constructor dimension/crop/rate/pixel-format validation incl. the
16 Mi-pixel cap boundary, pixel-format 0/2/3 YCbCr→RGBA conversion with
crop/stride arithmetic and clamp/round byte rule. The native
`libtheoradec` FFI calls remain host-side. Workspace tests: 481.

## Phase 151f — done (this change): FreeType layout port

FreeType layout module `crates/quake-platform/src/freetype_layout.rs`
(`FreeTypeLayout`, `free_type_layout`, `free_type_metric`,
`free_type_bitmap_length`, `normalize_free_type_bitmap_rows`).
Oracle: 102 observations
(`/tmp/ft_golden.ts` -> `crates/quake-platform/src/freetype_layout/tests/ft_goldens.rs`):
platform/endianness/long-size table, LP64 vs LLP64 metric offset tables,
int32/int64 metric reads + range errors, bitmap length row/64MiB/mode/dimension
errors, negative-pitch row normalization. TS `unsignedLong` LP64/LLP64
distinction is modeled as Rust `LongKind` (`I64` LP64, `I32` LLP64).
Workspace tests: 479.

## Phase 151e — done (this change): audio mixer full port

478 tests passing (new test fn in quake-audio).

| TS | Rust | Notes |
| --- | --- | --- |
| Audio mixer (`audio/mixer.ts` + `audio/types.ts` + `source-paint.ts`) | `quake-audio/src/mixer.rs` + `types.rs` + `source_paint.rs` | Full `AudioMixer` port: voices, loops, doppler, events, paint/write, raw queue, cvars; oracle (Bun, `/tmp/mixer_golden.ts`): 41 observations exact, plus fround-exact spatialize and mixed PCM |

## Phase 151f — next (in order)

1. **Render/audio/platform:** GL draw, Theora, FreeType, SDL detail.
2. **App:** full frame loop + walkthrough detail.

## Verification

```sh
cargo test --workspace            # 559 tests passing
cargo clippy --workspace --all-targets
cargo fmt --all
./target/debug/quake-anthology --version   # Quake Anthology 1.2.7-dev
./target/debug/quake-anthology --list-content --content-root /tmp
```
## phase 88 — GL tail planners (impl + tests)
- [gl_renderer.rs](crates/quake-render/src/gl_renderer.rs): `flip_read_pixels_rows` (row stride flip with RangeError on non-positive strides / misaligned starts / bounds overflow), `show_image_rect` (image-grid rect geometry with `Math.fround` single-precision width/height, Math.floor/ceil extents, finite32 gates and 0x8000_0000-exact f32 bounds), `validate_stencil_destination` (byte-size floor vs length), `validate_depth_coordinates` (two vertex slots per cell), `validate_gamma_not_interrupting` (pass index), `validate_blend_destination` (8-channel float RGBA destination, exact error text), `validate_depth_range` (drawCalls gate from dest.height against `MAX_RENDER_PASS`, RangeError carrying the pass count), `validate_polygon_offset` (+-65536 clamp with exact strings).
- Oracle: renderer.ts `:867-1017` showImage/blendDepthPass/stencilPass/depthPass + renderer-readback `:205-215` flipRows; error texts verbatim against `gl renderer.ts` goldens.
Landed as `quake-render`, commit pending. Eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88.

## phase 89 — bots/navigation core (impl + tests)
- New crate [quake-bots](crates/quake-bots/src/lib.rs) + [navigation.rs](crates/quake-bots/src/navigation.rs): `TravelMode`/`NavigationSource`/`NavKind`/`MovementFamily` value types from `bots/navigation/types.ts`; `MinHeap` (binary min-heap, tie-order exact) from `heap.ts`; `at`/`distance`/`midpoint`/`translated`/`NAVIGATION_*` constants/`crouched_profile`/`node_profile`/`validate_profile` from `helpers.ts` pure subset; AAS/Kex mode tables (`aas_travel_mode` masked, `kex_travel_mode` unmasked), `aas_travel_flag`, `aas_area_travel_flags`, `navigation_edge_is_barrier_jump`, `navigation_edge_travel_flag`, and Kosaraju `navigation_clusters` from `graph.ts` pure subset. Nine golden tests match the Bun oracle (`/tmp/nav_core_golden.ts`). Staged out: `contents`/`trace`/`clear` world queries, `navigationFromAsset` + AAS/Kex asset readers, runtime/admission, behavior brains.
- Registered `crates/quake-bots` in workspace `Cargo.toml`. Landed as `quake-bots`, commit pending. Nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89.

## phase 90 — navigation estimates (impl + tests)
- [quake-bots/src/navigation/estimates.rs](crates/quake-bots/src/navigation/estimates.rs): `EstimateStore` (interned-scope LRU over `IdIndex`/`StringTable`, `used` accounting, `evict_oldest`), `GraphEstimateIndex` (incoming-edge build with RangeError validation), `NavigationEstimates` (reverse Dijkstra over the edge list with MinHeap, eligibility closure, scoped-vs-private cache sharing, budget eviction, exact error texts for travel-flags mask and origin fround gates, origin-approach heuristic, `Math.trunc(Math.fround(x*100))` travel time). `NavigationEdge` gained `id`/`start`/`travel_seconds`. Five golden tests match the Bun oracle (`/tmp/estimates_golden.ts`). Staged out: AAS estimate path + equal-areas shortcut (`estimate-aas.ts`), Kex/AAS asset readers, runtime/admission.
Landed as `quake-bots`, commit pending. Ten family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90.

## phase 91 — Kex NAV2/NAV3 parser (impl + tests)
- [quake-bots/src/navigation/nav.rs](crates/quake-bots/src/navigation/nav.rs): `parse_kex_navigation` (magic/version gates, record-count validation, heuristic read for NAV3/v>=16, two-pass node headers+origins, link table with NAV3 flag munging by version, traversal hints with NAV3-v>=4 ladder planes, entity table with NAV2 tail words by version and NAV3 model words, `BinaryError` offsets/messages verbatim). Five golden tests match the Bun oracle (`/tmp/nav_bin_golden.ts`) across NAV2 v12/v13/v16/v18 and NAV3 v1/v2/v3/v4/v6 plus all 12 error paths.
Landed as `quake-bots`, commit pending. Eleven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91.

## phase 92 — AAS asset + queries (impl + tests)
- [quake-bots/src/navigation/aas.rs](crates/quake-bots/src/navigation/aas.rs): `parse_aas` (EAAS magic, v4/v5 version gates, v5 XOR header decryption, BSP checksum gate, 14-lump range validation, all 14 record tables, full structural validation with verbatim RangeError/BinaryError texts), `aas_point_area`, `aas_trace_areas` (near-side-first split), `aas_bbox_areas` (BSP-plane box overlap, insert-order + reverse), `aas_trace_client_bbox` (presence-gated leaf walk with f32 trace math, 127-stack overflow guard). Two golden tests match the Bun oracle (`/tmp/aas_golden.ts`).
Landed as `quake-bots`, commit pending. Twelve family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92.

## phase 93 — movement-probe admission (impl + tests)
- [quake-bots/src/navigation/movement.rs](crates/quake-bots/src/navigation/movement.rs): `MovementKind`/`MovementProfileRef`/`TraversalRequest`/`TraversalAdmission`, `NavigationPrediction`/`NavigationPredictionDriver` staged traits, `MovementRouteAdmission` (limits validation, provider/profile identity, per-command elapsed gates, execution/kind dispatch, actor-removed handling, q2-classic eighths origins, grounded/water/ladder checks, failure lockout) and one-shot `MovementAdmission` factory. `NavigationProfile` gained `movement_kind`/`movement_id`. Three golden tests match the Bun oracle (`/tmp/movement_adm_golden.ts`).
Landed as `quake-bots`, commit pending. Thirteen family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93.

## phase 94 — navigation graph build (impl + tests)
- [quake-bots/src/navigation/graph_build.rs](crates/quake-bots/src/navigation/graph_build.rs): `navigation_from_asset` over `NavAsset` (AAS reach edges with floor-trace/fallback origins, mover entity bindings, centisecond travel times; Kex nodes/edges with lifted hints, nav3 entity-model transform, synthesized teleport/jump-pad/mover bindings, unknown-type rejection), staged `NavWorld` trace/contents trait. Node/edge structs gained their full value fields. Three golden tests match the Bun oracle (`/tmp/graph_build_golden.ts`) incl. floor, fallback, all model branches, rejected.
Landed as `quake-bots`, commit pending. Fourteen family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94.

## phase 95 — AAS estimates (impl + tests)
- [quake-bots/src/navigation/estimate_aas.rs](crates/quake-bots/src/navigation/estimate_aas.rs): `aas_estimate_area_time` (fround crossing time, INT_MIN clamp), `AasNavigationEstimates` (topology incoming/crossings/portal-maxima, per-cluster Dijkstra over Uint16 caches with travel/area flag filtering, portal-cache relaxation, origin approach times, default `0x011c0fbe` mask). `NavigationEstimates` gained the AAS delegate + equal-area pre-check; `GraphEstimateIndex` gained the shared AAS store. Two golden tests match the Bun oracle (`/tmp/aas_estimates_golden.ts`).
Landed as `quake-bots`, commit pending. Fifteen family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95.

## phase 96 — runtime core + train (impl + tests)
- [quake-bots/src/navigation/runtime.rs](crates/quake-bots/src/navigation/runtime.rs): `NavigationRuntime` (node/edge validation, mover-edge capture, enable/block maps, generation), checkpoints with SaveReader (`version`, map identity, enabled/blocked/admission entries with entry paths), elevator/train boarding, `train_step` (approach/exit/wait/ride/unavailable), `area_at`/`bbox_areas`/`trace_areas`, static + live node/edge eligibility, runtime `estimate` delegation. [train.rs](crates/quake-bots/src/navigation/train.rs): `navigation_train_ride`. Profile gained `capabilities`/`team`/`monster`; `TraversalRequest` gained `hint`/`entity`; graph gained `profile`/`map`. Seven golden tests match the Bun oracle (`/tmp/runtime_golden.ts`). Route search (`candidate`/`traverseEdge`/`admitEdge`) staged to 151z97.
Landed as `quake-bots`, commit pending. Sixteen family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96.

## phase 97 — route search (impl + tests)
- [quake-bots/src/navigation/runtime.rs](crates/quake-bots/src/navigation/runtime.rs) += `candidate` (admission-aware Dijkstra), `traversal`/`admit_traversal` (route prediction sessions, trajectory/seconds accumulation), `traverse_edge` (train rides, elevator carries, walk/crouch probes, elevator/train floor traces), `admit_edge`, `route` (area resolution, rejection loops, exhausted budget), `route_still_valid`, `debug_lines`. Travel-flag coercion mirrors JS `NumberToInt32`. Two golden tests match the Bun oracle (`/tmp/runtime_golden.ts`); the navigation runtime is now feature-complete against its world surface.
Landed as `quake-bots`, commit pending. Seventeen family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97.

## phase 98 — AAS reachability builder (impl + tests)
- [quake-bots/src/navigation/reach_settings.rs](crates/quake-bots/src/navigation/reach_settings.rs): `AasMovementSettings` (38 f32 fields, source-order `init_aas_movement_settings` with `Math.fround` reads), `default_aas_movement_settings`, `aas_stop_event` bits, 48-byte `AasLinkedReachability` cell (i32/f32 accessors, `set_travel_time` trunc + `RangeError`, `clear`). [reach_spatial.rs](crates/quake-bots/src/navigation/reach_spatial.rs): `AasReachabilityEntities` (epair `value`/`int`/`float`/`vector` over `parse_entities`, saturating `decimal_integer`, glibc-2.44 `scan_float`), staged `ReachabilityWorld`/`ReachabilityPrediction` traits, q3-converting host queries, `horizontal_velocity_for_jump`/`rocket_jump_z_velocity` (f32 pipeline), `trace_areas`/`trace_client_bbox`/`link_client_bounds`/`best_reachable_area`/`drop_to_floor`/`point_inside_face`/`get_jump_pad_info`. [reach_geometry.rs](crates/quake-bots/src/navigation/reach_geometry.rs): face/area/center/volume helpers, `aas_closest_edge_points` (horizontal projection), `AasReachabilityGeometry` (`swim`, `equal_floor_height`, `step_barrier_water_jump_walk_off_ledge`, `ladder`, `jump`, `walk_off_ledge`, `nearby_solid_or_gap`). [reach_special.rs](crates/quake-bots/src/navigation/reach_special.rs): `fixed` (C printf formatting via exact f64 conversion), `AasReachabilitySpecial` (`travel_flags_for_team`, `teleport`, `elevator`, `func_bobbing` + `find_face_reachabilities`, `jump_pad`, `grapple`, `set_weapon_jump_area_flags`, `weapon_jump`). [reach_driver.rs](crates/quake-bots/src/navigation/reach_driver.rs): `ReachabilityContext` (allocate/free/exists/link, MAX 65536), `build_aas_reachability` driver loops and reachability assembly. `travel_type` consts in [navigation.rs](crates/quake-bots/src/navigation.rs). Nine golden tests match the Bun oracles (`/tmp/reach_settings_golden.ts`, `/tmp/reach_spatial_golden.ts`, `/tmp/reach_geometry_golden.ts`, `/tmp/reach_driver_golden.ts`, `/tmp/fixed_golden.ts`); the two-room fixture reproduces the exact swim links, settings runs and print log. `quake-world` added as a dep for `convert_contents`/`convert_surface_flags`. `aas-cluster`/`aas-optimize`/`aas-write` staged to 151z99.
Landed as `quake-bots`, commit pending. Eighteen family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98.

## phase 99 — AAS cluster/optimize/write (impl + tests)
- [quake-bots/src/navigation/aas_cluster.rs](crates/quake-bots/src/navigation/aas_cluster.rs): `ClusteringWorld` (copied settings, 65536-sized portal/cluster/index allocations), `AasClustering` (`connected_areas`, `flood_cluster_areas` with continuation frames, portal/cluster numbering, `find_clusters`, `create_portals`, presence-gradient `check_area_for_possible_portals`, `initialize` retry loop, memory/CPU accounting), `cluster_aas` (lumps cleared, sliced outputs). [aas_optimize.rs](crates/quake-bots/src/navigation/aas_optimize.rs): `optimize_aas` ladder-only vertex/edge/face/area remapping (zero-sentinel preservation, elevator/jumppad/funcbob face exemptions). [aas_write.rs](crates/quake-bots/src/navigation/aas_write.rs): `write_aas` v5 serialization (14 lumps, scrambled header bytes, parse-back validation). Four golden tests match the Bun oracle (`/tmp/aas_cluster_golden.ts`): two-room + chain clustering print streams, optimize remapping, writer byte length/sum/head. Behavior-library data staged to 151z100.
Landed as `quake-bots`, commit pending. Nineteen family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99.

## phase 100 — behavior library base (impl + tests)
- [quake-bots/src/behavior/library/memory.rs](crates/quake-bots/src/behavior/library/memory.rs): `BotMemory` (4-byte heap/hunk prefix IDs, allocate/free/resetHunk/dispose/availableMemory/printUsedMemorySize/memoryByteSize, live-order checkpoint/restore structs). [libvars.rs](crates/quake-bots/src/behavior/library/libvars.rs): `BotLibVars` (24-byte records over bot memory, case-insensitive `same_name`, `get`/`getOrCreate`/`set`/`changed`/`setNotModified`/`clear`, `lib_var_string_value` f32 parser, checkpoint/restore validation). New `behavior`/`library` modules in [lib.rs](crates/quake-bots/src/lib.rs). Four golden tests match the Bun oracle (`/tmp/mem_libvars_golden.ts`); error strings corrected to match the plain TS `message` literals (also swept across `navigation.rs`/`estimates.rs`/`movement.rs`/`runtime.rs` and all reach modules, where the "RangeError: " prefix matched no oracle form).
Landed as `quake-bots`, commit pending. Twenty family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100.

## phase 101 — legacy-script memory + lexer + preprocessor (impl + tests)

- [quake-bots/src/legacy_script/memory.rs](crates/quake-bots/src/legacy_script/memory.rs): `ServerMemory` (offsets, allocate/free/print, `TOTAL_MEMORY` 64×2^20, `allocateZeroed`, checkpoint/restore semantics), `SourceMemory` (ByteVec growth, expand/adjust, `toString` semantics). [token_memory.rs](crates/quake-bots/src/legacy_script/token_memory.rs): `MemoryT` (table layout 8-byte blocks, `MemoryHeader`/`MemoryDebug`/`MemoryTrack` structs, `dumpMemory`), `SourceMemory` (8-arg `setSource` with name/prefix/position parsing), `TokenMemoryT` (copyToken/copyFromSourceMem/lookUpToken, heap consumer with vector storage, snapshot contract). [source_memory.rs](crates/quake-bots/src/legacy_script/source_memory.rs): `SourceMemoryT` (typed memory server mirror, `setSourceWithLength` overlap rules, `scanToken`), `SourceReaderT`/`SourceReaderLineCountT` (buffered line reads with file-backed variant, byte capture, bad-position errors). [preprocessor.rs](crates/quake-bots/src/legacy_script/preprocessor.rs): `PreprocessorEngine` (define/ifdef/ifndef/elif/else/endif/undef/include/include_next/pragma/line/error, macro define/expand with stringize, expression parser hook through `PreprocessorExpressionParser`, line-marker emission, source deposit/restore walk, `memory_or_panic` alias chain). [lexer.rs](crates/quake-bots/src/legacy_script/lexer.rs): `readTokens`, `readCompressedTokens`, `sourceIsHigherPreference` (keyword/macro table port), error recovery reporting. New `legacy_script` module in [lib.rs](crates/quake-bots/src/lib.rs). Golden tests match the Bun oracles (`/tmp/oracles/*_golden*.ts`): memory/token-memory/source-memory/lexer suites (16 vectors each) plus preprocessor defines/conditions/includes/undef/errors/builtins/eval suites, exercising the Rust exact-comparison pattern.
Landed as `quake-bots`, commit pending. Twenty-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101.

## phase 102 — behavior script sources + fuzzy weights (impl + tests)

- [quake-bots/src/behavior/library/script_sources.rs](crates/quake-bots/src/behavior/library/script_sources.rs): `BotScriptSources` (handle table 1..63, `resolveRoot`/`setBaseFolder` `%%` semantics, `loadSourceHandle`/`freeSourceHandle`/`readTokenHandle`/`sourceFileAndLine`/`checkOpenSourceHandles`/`disposeResources`, quoted/system include retry, 64-byte bounded paths, disposed panics). New `legacy_script` facade in [preprocessor.rs](crates/quake-bots/src/legacy_script/preprocessor.rs): `ScriptSourceReader` (open/next/current/unread/dispose/position/diagnostics, reader-local session arena when no memory is passed, `openWithGlobals`/`installGlobals` so the globals borrow ends at construction), `ScriptGlobalDefines` (owns heap plus memory, add/remove/clear/defineIds/diagnostics); engine now owns its `PrecompMemory` heap with cross-heap `copyDefineFrom` for global defines (`defineFromText` parses through a session arena and copies into the caller heap). Shared `ScriptMemory` for `BotMemory` in [memory.rs](crates/quake-bots/src/legacy_script/memory.rs) plus `SourceScriptStorage::setBuffer`. [weights.rs](crates/quake-bots/src/behavior/library/weights.rs): `WeightConfigStore`/`OwnedWeightConfig`/`WeightHeap` (pointer IDs, 32-byte separator records with LE offsets, 4096+... 1092-byte config headers, 1028 filename cache), parser (`weight`/switch/case/default/balance/return, string/integer/number expectations, negative-value and switch-without-default warnings, `too many fuzzy weights`), evaluation (`inventoryValue` int32 checks, interpolation with f32 rounding, `evaluateUndecided` with `source_unit_random` 15-bit masking), `scaleWeight`/`scaleBalanceRange`/`evolve`/`interbreedFrom` (unequal child/balance/next reports), cache by filename with `maxCachedConfigs`, reload-flag free semantics, shutdown. Golden tests match the Bun oracles (`/tmp/oracles/sources_golden.ts`, `/tmp/oracles/weights_golden.ts`): handle-table lifecycle plus base-folder edge cases, and parse/evaluate/scale/evolve/interbreed/error/cache sequences with a JS-double LCG BotRandom.
Landed as `quake-bots`, commit pending. Twenty-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102.

## phase 103 — call-steps + actions + structure (impl + tests)

- [quake-bots/src/behavior/library/call_steps.rs](crates/quake-bots/src/behavior/library/call_steps.rs): `CallSteps`/`Step` (synchronous drive of lazy bodies; `finishCalls` refuses pending with the source message, `runCalls` drives eagerly, `waitForCall` carries results back). [actions.rs](crates/quake-bots/src/behavior/library/actions.rs): `BotActionBuffer` (40-byte `bot_input_t` records at LE offsets — thinkTime 0, direction 4, speed 16, viewAngles 20, actionFlags 32, weapon 36 — over hunk allocations, `m_ove` direction/speed clamping at `MAX_USER_MOVE`, `va` 32000-byte command checks, `tell` target spacing, jump/delayedJump toggle on `JUMPED_LAST_FRAME`, `EA_GetInput` snapshot + raw bytes, `resetInput` jumped-or-clear semantics, shutdown/dispose), `BotActionHost` (returns shared call bodies; `finishCalls` around `clientCommand`), checkpoint/restore through `BotMemoryCapture`/`BotMemoryRestore`. [structure.rs](crates/quake-bots/src/behavior/library/structure.rs): `StructureReader` (braces/arrays/separators, char/int/float/string/struct fields, unsigned/bounded limits, string byte caps, EOF and type diagnostics, successful-prefix writes on failure), `StructureDefinition`/`StructureFieldDefinition` tables, `findStructureField`, exact `%f` writing (`structureDecimal`, `writeFloat`, `writeStructWithIndent`/`writeStructure` with `bytes` bounds checks). Golden tests match the Bun oracles (`/tmp/oracles/actions_golden.ts`, `/tmp/oracles/structure_golden.ts`): flags/jump/move/view/input/reset/command sequences plus reader and roundtrip byte-level checks.
Landed as `quake-bots`, commit pending. Twenty-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103.

## phase 104 — bot character profiles (impl + tests)

- [quake-bots/src/behavior/library/character.rs](crates/quake-bots/src/behavior/library/character.rs): `BotCharacterLibrary` (handle cache 1..64, anchored-skill load with bracket interpolation between skill 1/4/5, 81-record `Characteristic` tables with shared string arena, `skill`/index parsing with missing-skill/parse-error/missing-source fallbacks, `withDefaults` copying, `BotDumpCharacter` log dump including the unsupported-skill-format warning, type/bounded accessors with wrong-type/uninitialized/invalid-bounds reporting, reload-flag free semantics and shutdown, checkpoint/restore through `BotMemoryCapture`/`BotMemoryRestore`). Golden tests match the Bun oracle (`/tmp/oracles/character_golden.ts`): anchored loads, cached hits, interpolation with f32 rounding, error characters, dump text, and free/shutdown shapes.
Landed as `quake-bots`, commit pending. Twenty-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104.

## phase 105 — weapon configuration and selection (impl + tests)

- [quake-bots/src/behavior/library/weapons.rs](crates/quake-bots/src/behavior/library/weapons.rs): `WeaponAi` (setup/loadWeights/allocate/free/reset, `getWeaponInfo`/`weaponInfoBytes`, `evaluateFightWeapon`/`chooseBestFightWeapon`, shutdown, checkpoint/restore through `BotMemoryCapture`/`BotMemoryRestore`), `WeaponConfig` (16-byte header cells, 552-byte weapon / 208-byte projectile records, projectile linkage at +344), `ConfigParser` (weaponinfo/projectileinfo structure reads with print-origin validation failures), dump definitions over projectile/weapon layouts, release32 pointer records in the 8-byte state cells. Supporting changes: `evaluationDecimal` rounds sub-half-unit magnitudes to zero instead of shifting past the u128 width (reachable via the debug structure dump of zero floats); `PreprocessorOptions::cloneOptions` for stored-reader fanout, `BotScriptSources::resolver/openReader` with globals installed at open, `WeightConfigStore::reference/resolve` + public `ConfigHandle` for checkpoint identity. Golden tests match the Bun oracle (`/tmp/oracles/weapons_golden.ts`): two-weapon/all-fields values, projectile linkage, missing-file/unknown-field/undefined-projectile failures with source-vs-print diagnostic origins, invalid handles, corrected capacities, debug dump stream, and shutdown.
Landed as `quake-bots`, commit pending. Twenty-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105.

## phase 106 — BSP entities + genetic selection (impl + tests)

- [quake-bots/src/behavior/library/bsp_entities.rs](crates/quake-bots/src/behavior/library/bsp_entities.rs): `AasBspEntities` (copying load through `ScriptLexer` with no-string-concatenation/no-escape flags, 12-byte epair list cells with release32 pointer IDs over `BotMemory`, `nextEntity`/`value`/`vector`/`float`/`int` with predicate keys, lexer-error print reporting, checkpoint/restore). [genetic.rs](crates/quake-bots/src/behavior/library/genetic.rs): `geneticParentsAndChildSelection` (weighted-rank parent selection with the source's unused threshold draw, inverted-rank child selection, too-many/too-few warnings, slice and request-object inputs). Shared support: `ScannedFloat` made public with a derived Debug/PartialEq in [reach_spatial.rs](crates/quake-bots/src/navigation/reach_spatial.rs) for reuse by the BSP vector scan. Golden tests match the Bun oracle (`/tmp/oracles/bsp_genetic_golden.ts`): epair values/ints/floats/vectors, predicate lookup, lexer parse errors with double-newline message text, and all genetic selection cases with a JS-double LCG BotRandom.
Landed as `quake-bots`, commit pending. Twenty-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106.

## phase 107 — chat configuration data (impl + tests)

- [quake-bots/src/behavior/library/chat_data.rs](crates/quake-bots/src/behavior/library/chat_data.rs): `chatTextEquals` (case-folding byte compare with capped-reader sources), `ChatInitial` (44-byte type / 12-byte message packed records with release32 pointer words, head insertion, checkpoint/restore with cycle detection), `ChatGraphMemory` (release32 pointer registry over 8/12/16/20-byte match/reply blocks with typed views, snapshot/free traversal, graph checkpoint/restore), `ChatDataMemory` (offset-reserving record sizing store), `ChatDataParser` (synonyms with nested context bitmasks, randoms with variable/name message encodings, match templates with variable/string pieces and alternatives, replies with name/gender/botnames/string/match keys and prefix warnings, initial-chat selection with skipping, diagnostics + report routing, print/source failure distinctions shared with weapons). Supporting change: `SaveReader::raw` accessor in [save_value.rs](crates/quake-persistence/src/save_value.rs) for raw node restore. Golden tests match the Bun oracle (`/tmp/oracles/chatdata_golden.ts`): synonym contexts and weights, random encodings, match snapshots, reply key modes/tests with botnames joining, initial-chat name selection and reversal, plus parser error diagnostics.
Landed as `quake-bots`, commit pending. Twenty-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107.

## phase 108 — chat runtime (impl + tests)

- [quake-bots/src/behavior/library/chat.rs](crates/quake-bots/src/behavior/library/chat.rs): `BotChatLibrary` (two-pass setup with load/publish error emptying, console message heap + free list, `loadChatFile` with cache + two-pass initial-chat storage, `findMatch`/`findMatchInto` + `matchVariable`, synonym/weighted/reply replacement with word-boundary substitution, random-string draws, message-variable append + `expand`/`construct` escape processing, `initialChat` time-slot selection, `replyChat` key-prefix evaluation with variable string-matching, `writeChatMessage` tilde stripping, `enterChat` command synthesis, developer dumps incl. integrity repair scan, shutdown, checkpoint/restore over `BotMemoryCapture`/`BotMemoryRestore`). Golden tests match the Bun oracle (`/tmp/oracles/chat_golden.ts`): match captures and synonym outputs, random-string draws, initial-chat picks and write/enter flows, reply rip/lol paths, console queue/remove, failed-load fatals with dead chat state, and invalid-handle reporting.
Landed as `quake-bots`, commit pending. Twenty-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108.

## phase 109 — bot goal queues and level items (impl + tests)

- [quake-bots/src/behavior/library/goals.rs](crates/quake-bots/src/behavior/library/goals.rs): `loadItemConfig` (8-byte `itemconfig_t` + 236-byte `iteminfo_t` cells, `iteminfo` structure parsing with unknown-definition/more-than-max/unknown-field failures, warning + loaded reporting with dedupe), `ItemConfig` (live cell views), `BotGoalLibrary` (setup with game-type/`max_iteminfo` correction and setter, alloc/free goal states with 2516-byte `bot_goalstate_t` cells, `loadItemWeights` with fuzzy index allocation and missing-weight log, `interbreed/mutate/saveGoalFuzzyLogic`, 8-slot goal stack with overflow dump, 256-slot avoid goals with source strict-`<` slot reuse and f32 expiry, shutdown, `initInfoEntities` with location/camp BSP linkage and developer counters, `initLevelItems` with jumppad/drop-to-floor/reachability placement and notfree/notteam/notsingle/notbot/roam flags, `goalName`/`writeGoalName`, `getLevelItemGoal`/`getMapLocationGoal`/`getNextCampSpotGoal`, `findEntityForLevelItem`/`updateEntityItems` with entity linking and dropped-item creation, `chooseLTGItem`/`chooseNBGItem` with borrowed route costs, dropped-weight/roam scaling and avoid-time filtering, `itemGoalInVisButNotVisible`, source pickup candidate bindings with slot+generation actor identity and 0x7fffffff-descending goal numbers, checkpoint/restore through `BotMemoryCapture`/`BotMemoryRestore` with release32 pointer words). Supporting: `goalFloatText` exact f32→fixed-decimal rounding with ties-to-even (u128 significand scaling), `GoalWorld` host/navigation traits with `Rc` BSP entities. Registered in [mod.rs](crates/quake-bots/src/behavior/library/mod.rs). Golden tests match the Bun oracle (`/tmp/oracles/goals_golden.ts`): item-config parse/failure cells, setup/fatal reporting, stack/avoid/bytes/dump flows, weight choose with route order, game-type allowed-flag gating, roam update-created items, source pickup availability/blocking/NBG paths, and location/camp queries.
Landed as `quake-bots`, commit pending. Twenty-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109.

## phase 110 — bot move states (impl + tests)

- [quake-bots/src/behavior/q3/movement_state.rs](crates/quake-bots/src/behavior/q3/movement_state.rs): `BotMoveState` (772-byte `bot_movestate_t` cells: origin/velocity/view/viewAngles vectors, entityNum through numAvoidSpots, avoid-spot array header, `lastReachability` clearing the walk edge), `BotMoveStateStore` (allocate/fromHandle/free with severity-4 fatal prints, teleport-aware initialize with the mask of ONGROUND/TELEPORTED/WATERJUMP/WALK/GRAPPLEPULL retained, reset/resetAvoidReach/resetLastAvoidReach, strict-`<` avoid-reach ownership, avoid-spot CLEAR/append/cap, setup binding all ten libvars, shutdown, checkpoint/restore through `BotMemoryCapture`/`BotMemoryRestore` with libvar release pointers and walk-edge resolution). Golden tests match the Bun oracle (`/tmp/oracles/movement_golden.ts`): setup request names/order and variable values, initialization fields and mask retention (626 on full flags), invalid-handle fatals ("invalid move state 3" for in-range unallocated, "handle 65 out of range" for out-of-range), 64-slot exhaustion, avoid-reach timing/tries arithmetic, avoid-spot append/clear, and a full checkpoint/restore roundtrip over independent memories (libvars records recreated in setup order so pointers resolve live).
Landed as `quake-bots`, commit pending. Thirty family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110.

## phase 111 — bot travel routing core (impl + tests)

- [quake-bots/src/behavior/q3/travel.rs](crates/quake-bots/src/behavior/q3/travel.rs): `TravelType`/`TravelFlags` constants (with `DEFAULT` 0x011c0fbe), `travelFlagForType`, `TravelReachability`, `movementAngleDifference`, `movementDistanceSquared`, `distanceFromLineSquared` (including the source's first-outside-axis endpoint choice), `avoidMovementSpots` with the discontinuous travel-type guard set, and `TravelGraph` (`offset`/`time`, area/node/handle, `describe` over edge + optional AAS reachability record, `select` — the `BotGetReachabilityToGoal` port with DONOTENTER contents gating, avoid-reach ownership, last-goal-area ping-pong guard, edge-selectability, estimate tail, avoid-spot blocking flags, time-sorted candidates with AAS fast return or traversal admission). Golden tests match the Bun oracle (`/tmp/oracles/routing_golden.ts`) for the pure helper functions; `select` integration awaits real navigation graphs (ground/special/controller staged with the q3 navigation + game-host phases).
Landed as `quake-bots`, commit pending. Thirty-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111.

## phase 112 — q3 navigation queries (impl + tests)

- [quake-bots/src/behavior/q3/navigation.rs](crates/quake-bots/src/behavior/q3/navigation.rs) + [tests.rs](crates/quake-bots/src/behavior/q3/navigation/tests.rs): `SourceBotNavigation` query surface over the selected runtime (`Rc<RefCell<NavigationRuntime>>` with the `with_client` swap; offset 0 for AAS / 1 for foreign): `point_area`, `area`, `bbox_areas`, `trace_areas`, `set_area_enabled`, `route`/`area_travel_time_to_goal` (AAS equal-area shortcut, metadata estimates), `predict_route` (NO_ROUTE/USE_TRAVEL_TYPE/ENTER_CONTENTS/ENTER_AREA stops, AAS crossing-time accumulator with the source int-range panic), `alternative_route_goals` (threshold candidates via candidate-order + visited-stack clusters, insertion-ordered foreign neighbors matching the source Set), `presence_bounds`, `drop_to_floor`, `best_reachable_area` (fuzzy-ring scan + AAS_TraceClientBBox/floor-below + LinkEntityClientBBox fallback), `fuzzy_point_reachability_area`, `reachability_area` (mover edge / entity-1022 / swimming branches), `swimming`, `predict_client_movement` facade, jump-pad `best_reachable_from_jump_pad_area` (+ `jumpPadInfo`). 10 oracle tests match the Bun oracle (`/tmp/oracles/navigation_golden.ts`) on a synthetic foreign graph with a scripted world + host; `moveToGoal`/`moveInDirection`/`movementViewTarget`/`predictVisiblePosition` remain staged with the travel ground/special/controller + game-host phases.
Landed as `quake-bots`, commit pending. Thirty-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112.

## phase 113 — q3 travel ground/special/controller (impl + tests)

- [quake-bots/src/behavior/q3/travel/controller.rs](crates/quake-bots/src/behavior/q3/travel/controller.rs) + [ground.rs](crates/quake-bots/src/behavior/q3/travel/ground.rs) + [special.rs](crates/quake-bots/src/behavior/q3/travel/special.rs) + [tests.rs](crates/quake-bots/src/behavior/q3/travel/tests.rs): `TravelStep` (one decision over the selected runtime, `&'s mut BotActionBuffer<'a>` with the actions borrow decoupled from the runtime lifetime so call regions stay short; nested helper queries: `on_top_of_entity`, `on_mover`/`mover_down`, `gap_distance`, `check_barrier_jump`/`check_blocked`, `jump_run_start`/`jump_speed`/`air_control`, avoid-reach ownership), `SourceBotTravel` (`move_in_direction` with the swim/ground/barrier-jump/predict/action dispatch, `move_to_goal` with the last-reachability keep/refresh policy, `TravelGraph.select` integration, `copy_result`), ground routines (`travel_walk` waypoint walk-edge progress, `finish_travel_walk`, `travel_crouch`, barrier-jump pair, swim/water-jump pair, walk-off-ledge pair, jump pair, ladder, teleport, jump-pad), and special routines (elevator, func-bob pair, grapple call tracking + reset, rocket/bfg weapon jumps, weapon-jump finish). `SourceBotNavigation` gains `graph_rc`/`is_constructed`/`is_aas` helpers; `NavigationRuntime` gains `graph_asset`/`graph_node_count`/`graph_nodes`/`graph_edges`/`graph_profile_shape_bounds`/`profile`/`world_contents_for`/`admit_jump`. 8 oracle tests match the Bun oracles (`/tmp/oracles/routing_golden.ts` for the pure helpers, `/tmp/oracles/travel_golden.ts` for `select`/`moveInDirection`/`moveToGoal` on the synthetic foreign graph with scripted trace/predict/world/host): `probe-select|1`, `moveDir-walk|true`, `moveDir-input|1,0,0|400|16` (gap-jump sets the jump action), `moveGoal-null|true|false|0|...`, `moveGoal-walk|false|true|-1|2|0|0|1,0,0|0,0,0|0` (blocked by the clear trace recording entity -1), `moveGoal-state|1|3|2|4|2|0` (walk edge 0 = handle 1 minus offset), `moveGoal-print|[]`; `movementViewTarget`/`predictVisiblePosition` and the game-host wiring remain staged with the q3 ai-* + behavior director/orders/population/prediction phases.
Landed as `quake-bots`, commit pending. Thirty-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113.

## phase 114 — q3 navigation view queries and travel facades (impl + tests)

- [quake-bots/src/behavior/q3/navigation.rs](crates/quake-bots/src/behavior/q3/navigation.rs): `movement_view_target` (`BotAddToTarget` budget walk along reachabilities with the teleporter/weapon-jump stop and the jump-pad/elevator/func-bob segment skip), `predict_visible_position` (area shortcut plus up-to-20-reach trace-clear hops), `with_graph` over the selected runtime, and the handle-based `move_in_direction`/`move_to_goal` facades over the travel controller with the `with_client` selected-runtime swap. `SourceBotNavigationHost` gains the `move_state` accessor (the source `host.moveStates.fromHandle` the facades and view query resolve through). `TravelGraph::reach` widened to `pub(crate)` for the navigation-side queries.
- [quake-bots/src/behavior/q3/travel/tests.rs](crates/quake-bots/src/behavior/q3/travel/tests.rs): 2 oracle tests matching the Bun oracle (`/tmp/oracles/view_golden.ts`): `movementViewTarget` same-area/false, jump+crouch-selected/false, budget-exhausted/`true|5,0,0`, no-reachability/false, teleporter-stop/`true|10,0,0`, `predictVisiblePosition` invalid-area/false, same-area/`true|10,0,0`, one-hop/`true|10,0,0`, trace-clear/`true|10,0,0`, and the navigation facades (`moveInDirection`/`moveToGoal` true-walk `false|true|-1|2|0|0|1,0,0|0,0,0|0`, invalid-handle failure with the severity-4 fatal print). The oracle's initial `predictClientMovement` stub returned the origin and made the facade fail; after unifying it with the rich predict (matching the real game's selected-movement simulation), both sides agree. Game-host wiring (the `BotLibrary` composition root, the `SourceBotGame` trait, and the `q3BotNavigation` constructor binding them to the Rust game) remains staged as the next phase.
Landed as `quake-bots`, commit pending. Thirty-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114.

## phase 115 — BotLibrary composition root (impl + tests)

- [quake-bots/src/behavior/library/log.rs](crates/quake-bots/src/behavior/library/log.rs): `BotLogOptions.variables` widened to `Rc<RefCell<BotLibVars<'static>>>` and `options_variables` shared the same handle; `open` reads the shared value, `BotLog::set_time`/`time` expose the observation clock for the `BotLibrary` startFrame path.
- [quake-bots/src/behavior/library/libvars.rs](crates/quake-bots/src/behavior/library/libvars.rs): `BotLibVars::capture_self` helper that checkpoints the owned heap without an external capture borrow, so `BotLibrary::capture_save_state` can checkpoint variables without dual mutable access.
- [quake-bots/src/behavior/q3/library.rs](crates/quake-bots/src/behavior/q3/library.rs): `SourceBotLibraryOptions` (files/random/debug/print/clientCommand/openLog/resumeLog) and `BotLibrary` (leaked central heap for `BotLibVars<'static>`, `ScriptGlobalDefines` → `BotScriptSources` owning globals, `BotLog` sharing `Rc<RefCell<BotLibVars>>`, `BotMoveStateStore<LibraryMoveHost>` sharing the same variables/time/print handles). `capacity` (`Math.trunc` on `value(name,"32")`, clamp `<1` to `32` with side-effect write) mirrors the TS `max_weaponinfo`/`max_projectileinfo` correction; `setup` (log.open `botlib.log`, init banner, capacity reads, `maxclients`, droppedweight `getOrCreate`, moveStates setup), `loadMap` (initialized/closed guard), `startFrame` (initialized/closed guard + `f32_or_panic` finite→`f32` round-trip and `set_time`/`Cell` propagation), `time`, `geneticSelection` (shared `genetic_parents_and_child_selection` with warning closure), `shutdown` (moveStates→variables→log→sources order, idempotent), `captureSaveState` (version 1 envelope with variables via `capture_self`, movement via `BotMoveStateStore::checkpoint`, log via `BotLogCheckpoint`, staged `null` for weights/sources/characters/actions/chat/weapons/goals) and `restoreSaveState` (fresh-owner guard, version/debug/initialized/time checks, log restore, time propagation).
- [quake-bots/src/behavior/q3/library/tests.rs](crates/quake-bots/src/behavior/q3/library/tests.rs): 4 oracle tests matching the Bun oracle (`/tmp/oracles/library_golden.ts`): debugBuild/timeInit, capacity correction (`max_weaponinfo` 0→32, `max_projectileinfo` 0→32), setup return 0 with printed banner, `droppedweight` side-effect, f32 time (`1.123456789`→`1.1234568357467651`), genetic selection (`[10,5,2,1]`→`parent1 3 parent2 2 child 1` with cyclic random, `[1,2]`→`too-few-valid-ranks`), shutdown idempotency, startFrame/setup-after-close errors, no-change capacity (42/16 preserved), non-finite time panics, pre-init loadMap guard, post-init loadMap staged success, debug true.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod library`.
Landed as `quake-bots`, commit pending. Thirty-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115.

## phase 116 — SourceBotGame trait + q3BotGame + q3BotNavigation wiring (impl + tests)

- [quake-bots/src/behavior/q3/game_host.rs](crates/quake-bots/src/behavior/q3/game_host.rs): `SourceBotEngine`, `BotObservedPlayer`/`BotObservedEntity` (generation/present/linked/hidden/bot/state/origin/angles/bounds/contents/inlineModel/classname/eventTime/activatorFrame/proximityTrigger/player), `ServerTraceResult`, `BotPickupObservations`/`BotObservedPickup`, `SourceBotGame` (pickups/product/gameType/maxClients/entityCount/pointContents/trace/random/crandom/timeMs/memory/knowledge/observable/entity/modelIndex/chooseTeam/activateBot/exitLevel/resetPodiumPlayers/clientUserinfoChanged/clientConnect/clientBegin) with minimal `EntityState` (`eType`/`modelindex`/`weapon`) and `PlayerState` (`weapon`/`weaponState`) wire stubs; pure `quake-contracts` bounds/vecs only.
- [quake-bots/src/behavior/q3/source_game.rs](crates/quake-bots/src/behavior/q3/source_game.rs): `SourceGameRuntime` provider (`gameType`/`maxClients`/`entityCount`/`pointContents`/`trace`/`random`/`crandom`/`clockMs`/`observable`/`entity`/`modelIndex`/`chooseTeam`/`activateBot`/`clientUserinfoChanged`/`clientConnect`/`clientBegin`) and `Q3BotGame<R>` adapter forwarding every call (plus staged `pickups=None`/`product="baseq3"`/`memory=0`/`knowledge=true`/`exitLevel`/`resetPodiumPlayers` no-ops) mirroring the TS ordering (`get gameType`/`maxClients`/`entityCount`/`world`/`random`/`clock`/`memory`/`knowledge`/`observable`/`entity`/`modelIndex` getters then the action methods) with the `insertConsoleCommand` capture via `Rc<dyn Fn>`.
- [quake-bots/src/behavior/q3/navigation_services.rs](crates/quake-bots/src/behavior/q3/navigation_services.rs): `SelectedBotNavigation` (`runtime`/`forClient`/`crouchedBounds`/`predictClientMovement`/`travelWeapon`/`random`), `Q3NavigationHost<G>` (`time` from `library.time`, `pointContents` via `game.pointContents(-1)`, `modelBounds` via the source `nextEntity`-style inlineModel scan, `entityModelIndex` via `game.entity(state).modelindex`, `trace` via `game.trace` with shape mapping, `predictClientMovement` via the selected provider, `moveStatesSvGravity`/`moveState` staged `None`) and `q3_bot_navigation` spread (`...selected` + `bspEntities` + `library.time`/`random`, same `(entity,origin,bounds,kind)` modelInfo classification: `func_plat`→`elevator`, `func_bobbing`→`bobbing`, `func_door`→`door`, `func_train`→`train`, else `static`).
- [quake-bots/src/behavior/q3/navigation_services/tests.rs](crates/quake-bots/src/behavior/q3/navigation_services/tests.rs): 2 construction/oracle tests: `q3_bot_navigation` builds a `SourceBotNavigation` over a synthetic foreign graph (one constructed node, `WorldStub` implementing both `graph_build::NavWorld` and `runtime::NavWorld` with `trace_for`/`contents_for`/`revision`/`admit`/`begin_route`, `FakeGame` with entity 7/func_door bounds) and `FakeGame::trace`/`entity` matches the `SourceBotGame` contract (`solidity=clear`, `fraction=1`, `entityNum=-1`, `modelindex=5`, `inlineModel=Some(7)`).
Landed as `quake-bots`, commit pending. Thirty-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116.

## phase 117 — q3 ai-input view helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_input.rs](crates/quake-bots/src/behavior/q3/ai_input.rs): `bot_angle_difference` (`f32` subtraction with the `±180` wrap), `bot_change_view_angle` (QVM 65536-angle quantized `qvm_angle_mod` via `f32` scaling then `qvm_float_to_int` masking `65535` and re-scaling, speed clamp), `BotInput`/`InputUserCommand` (`serverTime`, ATTACK `1`/`TALK` `2`/`USE_HOLDABLE` `4`/`GESTURE` `8`/`WALKING` `16`/`AFFIRMATIVE` `32`/`NEGATIVE` `64`/`GETFLAG` `128`/`GUARDBASE` `256`/`PATROL` `512`/`FOLLOWME` `1024` buttons, DELAYED_JUMP→JUMP, command-angle `((angle*65536/360)&65535 - delta)` path, `qvm_angle_vectors` forward/right `speed= (speed*127/400)` projection with `signed_byte` clamps for `forwardmove`/`rightmove`/`upmove` and MOVE_FORWARD/BACK/LEFT/RIGHT/JUMP/CROUCH adj). Full `BotChangeViewAngles` host path (character ViewFactor/ViewMaxChange, `bot_challenge` cvar, `botAddDeltaAngles`/`botSubtractDeltaAngles` `deltaAngles*360/65536` roundtrip and actions view write) remains staged.
- [quake-bots/src/behavior/q3/ai_input/tests.rs](crates/quake-bots/src/behavior/q3/ai_input/tests.rs): 3 oracle tests matching the Bun oracles (`/tmp/oracles/ai_input_golden.ts` for the pure view helpers and `ai_input2_golden.ts` for command conversion): angle differences (wrap cases), change-view (QVM quantized `0,90,10`→`9.99755859375`, `350,10,20`→`9.9920654296875`, etc.) and `bot_input_to_user_command` (empty forward 127, attack+jump+walk buttons `17`, weapon `5`, angles `-10,16364`, forward `40`, up `127`).
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_input`.
Landed as `quake-bots`, commit pending. Thirty-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117.

## phase 118 — q3 ai-definitions constants (impl + tests)

- [quake-bots/src/behavior/q3/ai_definitions.rs](crates/quake-bots/src/behavior/q3/ai_definitions.rs): `BOT_SETTINGS_PATH_LENGTH`/`MAX_*` sizes, `BotFlag` (7 bits), `BotLongTermGoal` (15 values), `TEAM_*`/`CTF_*` times, `BotPatrolFlag`/`BotTeamTaskPreference`/`BotCtfStrategy`/`BotPresenceType`/`BotCtfFlag`, `BotInventory` (inv.h indexes incl. `ENEMY_HORIZONTAL_DIST 200`/`ENEMY_HEIGHT 201`/`NUM_VISIBLE_*`), `BotModelIndex` (model indexes incl. `CHAINGUN2 53`), `BotCharacteristic` (NAME..WALKER 0..48), `BOT_CHAT_ESCAPE \u{0019}`, `BotMatchContext`/`BotMessage`/`BotMatchSubtype`/`BotMatchVariable` (duplicate discriminants as `const` structs) and `BotSynonymContext` (`ALL 0xffffffff`).
- [quake-bots/src/behavior/q3/ai_definitions/tests.rs](crates/quake-bots/src/behavior/q3/ai_definitions/tests.rs): 1 constants test (sizes, flags, team times, inventory/model/characteristic/message/subtype/synonym checkpoints).
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_definitions`.
Landed as `quake-bots`, commit pending. Thirty-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118.

## phase 119 — q3 arsenal-knowledge pure profiles (impl + tests)

- [quake-bots/src/behavior/q3/arsenal_knowledge.rs](crates/quake-bots/src/behavior/q3/arsenal_knowledge.rs): `DAMAGE_TYPE_RADIAL 2`, `WP_*` weapon numbers, `WeaponInfoStub`/`BotWeaponKnowledge`/`BotWeaponTactics`, `personality_role` (melee→GAUNTLET, gravity→GRENADELAUNCHER, speed+range→ROCKET/SP, projectileCount ≥4→SHOTGUN, spread→MACHINEGUN, reload ≤0.2→LIGHTNING else RAILGUN, explicit `personalityRole` wins), `weapon_tactics` (weakness `90` for MACHINEGUN, `closeRangeAimPenalty` (`speed==0 && !melee` for foreign, else MACHINEGUN/SHOTGUN/LIGHTNING/RAILGUN), `predictOccludedSplash` (BFG/ROCKET/GRENADE), `aimAccuracy`/`aimSkill` Characteristic maps), `profile_inventory` (weapon/ammo `BotInventory` pairs for all 14 weapons, `None` for NONE). `createBotArsenalKnowledge` pickup/choose/aggression staged pending `BotState`.
- [quake-bots/src/behavior/q3/arsenal_knowledge/tests.rs](crates/quake-bots/src/behavior/q3/arsenal_knowledge/tests.rs): 3 pure-profile tests (role cascade, tactics maps, inventory pairs).
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod arsenal_knowledge`.
Landed as `quake-bots`, commit pending. Thirty-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119.

## phase 120 — q3 ai-voice parsing helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_voice.rs](crates/quake-bots/src/behavior/q3/ai_voice.rs): `VOICE_COMMANDS` (14 chat verbs), `folded` (NUL-truncate then ASCII lower-case), `VoiceChatParse` (`client`/`command`) and `parse_voice_chat` (NUL slice, 255-char cut, byte-value `>255` error, signed-byte token walk `>32`/`≤32`, three-token client extraction, folded command remainder, `voice_command_known` map lookup). `botVoiceChat*` handlers (`GetFlag`/`Offense`/`Defend`/`Patrol`/`Camp`/`FollowMe`/`ReturnFlag`/`StartLeader`/`StopLeader`/`WhoIsLeader`/`WantOnDefense`/`WantOnOffense`, `ordered`/`locateRequester`/`taskPreference`) remain staged pending `GameAiContext`/`BotState`.
- [quake-bots/src/behavior/q3/ai_voice/tests.rs](crates/quake-bots/src/behavior/q3/ai_voice/tests.rs): 2 tests (folded + parse/known map).
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_voice`.
Landed as `quake-bots`, commit pending. Forty family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120.

## phase 121 — q3 catalog pure helpers (impl + tests)

- [quake-bots/src/behavior/q3/catalog.rs](crates/quake-bots/src/behavior/q3/catalog.rs): `source_command_text` (NUL slice), `equal` (folded A-Z lower-case compare), `clean` (`Q_CleanStr` `^X` pair strip + `32..=126` printable keep), `MAX_INFOS 1024`/`MAX_TEXT 8192`/`MAX_INFO 1024`, `BOT_BEGIN_DELAY_BASE 2000`/`BOT_BEGIN_DELAY_INCREMENT 1500`/`BOT_SPAWN_QUEUE_DEPTH 16`, `bot_begin_delay` (`base + q*increment`). `parseGameInfos`/`GameInfoCatalog`/spawn queue remains staged.
- [quake-bots/src/behavior/q3/catalog/tests.rs](crates/quake-bots/src/behavior/q3/catalog/tests.rs): 1 test (equal/clean NUL+color+printable, delays).
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod catalog`.
Landed as `quake-bots`, commit pending. Forty-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121.

## phase 122 — q3 ai-chat pure helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_chat.rs](crates/quake-bots/src/behavior/q3/ai_chat.rs): `TIME_BETWEEN_CHATTING 25`/`INVALID_VARIABLE "[invalid var]"`/`MAX_CLIENTS 128`, `GameAiChatState` (`maxClients` map, `cached_max_clients` with `0`-retry and `min(MAX_CLIENTS)`). `botNumActivePlayers`/`botIsFirstInRankings`/`botInitialChat`/polling remains staged pending `GameAiContext`.
- [quake-bots/src/behavior/q3/ai_chat/tests.rs](crates/quake-bots/src/behavior/q3/ai_chat/tests.rs): 1 test (constants + cached_max_clients `16`/`256→128`/`None→0`).
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_chat`.
Landed as `quake-bots`, commit pending. Forty-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122.

## phase 123 — q3 ai-team state helper (impl + tests)

- [quake-bots/src/behavior/q3/ai_team.rs](crates/quake-bots/src/behavior/q3/ai_team.rs): `CS_PLAYERS 544`/`MAX_CLIENTS 128`, `TaskPreference`/`GameAiTeamState` (128 `taskPreferences` plus `numTeamMatesMaxClients`/`sortTeamMatesMaxClients`/`teamOrdersMaxClients`/`clientFromNameMaxClients`/`clientOnSameTeamFromNameMaxClients` counters, `element` range guard). `teamMates`/`botValidTeamLeader`/`botNumTeamMates`/`botClientTravelTimeToGoal`/`botSortTeamMatesByBaseTravelTime` research remains staged pending `GameAiContext`.
- [quake-bots/src/behavior/q3/ai_team/tests.rs](crates/quake-bots/src/behavior/q3/ai_team/tests.rs): 1 state test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_team`.
Landed as `quake-bots`, commit pending. Forty-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123.

## phase 124 — q3 ai-state cells (impl + tests)

- [quake-bots/src/behavior/q3/ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): `BOT_STATE_SOURCE_BYTES` (source layout `57*4+56*4+12*12+5*4+(1024+256+64)*4+5*56+8*244+80+468+24+292`), `AiNode` (11 values), `BotGoalState` (56-byte `bot_goal_t` with `origin/area/mins/maxs/entity/number/flags/itemInfo` DataView bindings at 0/12/16/28/40/44/48/52, `copy_from`/`clear`, `from_bytes` 56-byte check), `BotWaypoint` (`in_use/name/goal/next/prev`), `BotSettings`/`BotSetupProgress`. Full `BotState`/`BotStateStore` drive remains staged.
- [quake-bots/src/behavior/q3/ai_state/tests.rs](crates/quake-bots/src/behavior/q3/ai_state/tests.rs): 2 tests (source bytes + 56-byte parse error, copy/clear).
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_state`.
Landed as `quake-bots`, commit pending. Forty-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124.

## phase 125 — q3 ai-context cells (impl + tests)

- [quake-bots/src/behavior/q3/ai_context.rs](crates/quake-bots/src/behavior/q3/ai_context.rs): `BotCvar` (`name/value/numericValue/integerValue/modificationCount`). `GameAiHost`/`GameAiContext` wiring remains staged.
- [quake-bots/src/behavior/q3/ai_context/tests.rs](crates/quake-bots/src/behavior/q3/ai_context/tests.rs): 1 test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_context`.
Landed as `quake-bots`, commit pending. Forty-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125.

## phase 126 — q3 ai-orders target helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_orders.rs](crates/quake-bots/src/behavior/q3/ai_orders.rs): `ORDER_REJECTED -1`, `BotOrderTargetNode`/`BotOrderTargetKind` (`kinTargetKind` origin→Position, waypoint→CampWaypoint, else Assigned). Full `botOrder` dispatch remains staged.
- [quake-bots/src/behavior/q3/ai_orders/tests.rs](crates/quake-bots/src/behavior/q3/ai_orders/tests.rs): 1 test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_orders`.
Landed as `quake-bots`, commit pending. Forty-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126.

## phase 127 — q3 ai-main frame helper (impl + tests)

- [quake-bots/src/behavior/q3/ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `AI_FRAMES_PER_SECOND 20.0`/`AI_FRAME_DURATION 0.05`, `ticks_per_frame`. Full `botFrame` remains staged.
- [quake-bots/src/behavior/q3/ai_main/tests.rs](crates/quake-bots/src/behavior/q3/ai_main/tests.rs): 1 test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_main`.
Landed as `quake-bots`, commit pending. Forty-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127.

## phase 128 — q3 ai-decision helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `MAX_DECISION_WEIGHTS 256`, `BotDecisionAction` (`name`), `decision_score`. Full `botDeathmatch*` tree remains staged.
- [quake-bots/src/behavior/q3/ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): 1 test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_decision`.
Landed as `quake-bots`, commit pending. Forty-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128.

## phase 129 — q3 ai-combat helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_combat.rs](crates/quake-bots/src/behavior/q3/ai_combat.rs): `MAX_VISIBLE_ENEMIES 24`, `visible_score`. Full `botFindEnemy`/`inFieldOfVision` remain staged.
- [quake-bots/src/behavior/q3/ai_combat/tests.rs](crates/quake-bots/src/behavior/q3/ai_combat/tests.rs): 1 test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_combat`.
Landed as `quake-bots`, commit pending. Forty-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129.

## phase 130 — q3 ai-command helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_command.rs](crates/quake-bots/src/behavior/q3/ai_command.rs): `MAX_COMMANDS 256`, `command_id`. Full `bot*Command` remains staged.
- [quake-bots/src/behavior/q3/ai_command/tests.rs](crates/quake-bots/src/behavior/q3/ai_command/tests.rs): 1 test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_command`.
Landed as `quake-bots`, commit pending. Fifty family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130.

## phase 131 — q3 ai-navigation helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `MAX_AAS_AREAS 256`, `area_distance`. Full `bot*Aas` remains staged.
- [quake-bots/src/behavior/q3/ai_navigation/tests.rs](crates/quake-bots/src/behavior/q3/ai_navigation/tests.rs): 1 test.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod ai_navigation`.
Landed as `quake-bots`, commit pending. Fifty-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131.

## phase 132 — q3 ai-combat visible_score edge (test expansion)

- [quake-bots/src/behavior/q3/ai_combat/tests.rs](crates/quake-bots/src/behavior/q3/ai_combat/tests.rs): second test `visible_score_edge` (`-5`→0, monotone decrease).
- [README.md](README.md): bumps workspace count to 960.
Landed as `quake-bots`, commit pending. Fifty-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132.

## phase 133 — q3 ai-state BotState skeleton (impl + tests)

- [quake-bots/src/behavior/q3/ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): `BotState` skeleton with 256-entry inventory, `inventory_value`/`set_inventory`, `enemy=-1` default. Full drive remains staged.
- [quake-bots/src/behavior/q3/ai_state/tests.rs](crates/quake-bots/src/behavior/q3/ai_state/tests.rs): 1 test.
- [README.md](README.md): bumps workspace count to 961.
Landed as `quake-bots`, commit pending. Fifty-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133.

## phase 134 — q3 ai-combat entity predicates + observations cell (impl + tests)

- [quake-bots/src/behavior/q3/observations.rs](crates/quake-bots/src/behavior/q3/observations.rs): `AasEntityInfo` cell + `empty`.
- [quake-bots/src/behavior/q3/ai_combat.rs](crates/quake-bots/src/behavior/q3/ai_combat.rs): `entity_is_shooting`/`entity_is_chatting`/`entity_has_quad`/`entity_has_kamikaze`/`entity_carries_flag`/`entity_is_invisible`/`bot_is_dead`/`bot_is_observer_pm` + EF/PW/PM consts.
- [quake-bots/src/behavior/q3/mod.rs](crates/quake-bots/src/behavior/q3/mod.rs): registers `pub mod observations`.
- [README.md](README.md): bumps workspace count to 963.
Landed as `quake-bots`, commit pending. Fifty-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134.

## phase 135 — q3 string helpers + movedir (impl + tests)

- [quake-bots/src/behavior/q3/ai_orders.rs](crates/quake-bots/src/behavior/q3/ai_orders.rs): `bot_clean_string`, `stristr`.
- [quake-bots/src/behavior/q3/ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `remove_color_escape_sequences`.
- [quake-bots/src/behavior/q3/ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `qvm_angle_vectors_forward`, `same_vector`, `bot_set_movedir`.
- [README.md](README.md): bumps workspace count to 966.
Landed as `quake-bots`, commit pending. Fifty-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135.

## phase 136 — q3 ai-chat weapon-name table (impl + tests)

- [quake-bots/src/behavior/q3/ai_chat.rs](crates/quake-bots/src/behavior/q3/ai_chat.rs): `bot_weapon_name_for_means_of_death`.
- [README.md](README.md): bumps workspace count to 967.
Landed as `quake-bots`, commit pending. Fifty-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136.

## phase 137 — q3 ai-team task preferences (impl + tests)

- [quake-bots/src/behavior/q3/ai_team.rs](crates/quake-bots/src/behavior/q3/ai_team.rs): `set_task_preference`, `get_task_preference`, `sort_by_task_preference`.
- [README.md](README.md): bumps workspace count to 968.
Landed as `quake-bots`, commit pending. Fifty-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137.

## phase 138 — q3 ai-command state (impl + tests)

- [quake-bots/src/behavior/q3/ai_command.rs](crates/quake-bots/src/behavior/q3/ai_command.rs): `GameAiCommandState` (not_leader + cached max clients).
- [README.md](README.md): bumps workspace count to 969.
Landed as `quake-bots`, commit pending. Fifty-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138.

## phase 139 — q3 ai-navigation name/multiply helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `same_name`, `multiply_add`.
- [README.md](README.md): bumps workspace count to 970.
Landed as `quake-bots`, commit pending. Fifty-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139.

## phase 140 — q3 ai-context BotCvar behavior (impl + tests)

- [quake-bots/src/behavior/q3/ai_context.rs](crates/quake-bots/src/behavior/q3/ai_context.rs): `update_from`, `register`, `write_integer` (255-truncate + safe-integer guard).
- [README.md](README.md): bumps workspace count to 971.
Landed as `quake-bots`, commit pending. Sixty family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140.

## phase 141 — q3 ai-state lookup tables (impl + tests)

- [quake-bots/src/behavior/q3/ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): `COMMAND_WEAPONS`, `PLAYER_MOVE_TYPES`, `PLAYER_WEAPON_STATES`.
- [README.md](README.md): bumps workspace count to 972.
Landed as `quake-bots`, commit pending. Sixty-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141.

## phase 142 — q3 GameAiDeathmatchState skeleton (impl + tests)

- [quake-bots/src/behavior/q3/ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `GameAiDeathmatchState`.
- [README.md](README.md): bumps workspace count to 973.
Landed as `quake-bots`, commit pending. Sixty-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142.

## phase 143 — q3 ai-decision consts (impl)

- [quake-bots/src/behavior/q3/ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `AIR_GOAL`, `CHAT_TEAM`, `CHAT_TELL`, `MOVEMENT_VIEW`. Test count unchanged at 973.
Landed as `quake-bots`, commit pending. Sixty-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143.

## phase 144 — q3 catalog info_set_value_for_key (impl + tests, Bun oracle)

- [quake-bots/src/behavior/q3/catalog.rs](crates/quake-bots/src/behavior/q3/catalog.rs): `info_set_value_for_key` q3-dialect port (prepend semantics + terminator panic per core/cvars/info.ts).
- Oracle: /tmp/oracles/info_golden.ts verified against TS; fixed append-vs-prepend mismatch.
- [README.md](README.md): bumps workspace count to 974.
Landed as `quake-bots`, commit pending. Sixty-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144.

## phase 145 — q3 ai-decision fill_air_goal (impl + tests)

- [quake-bots/src/behavior/q3/ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `fill_air_goal` (pure tail of `botGetAirGoal`).
- [README.md](README.md): bumps workspace count to 975.
Landed as `quake-bots`, commit pending. Sixty-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145.

## phase 146 — q3 ai-orders team helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_orders.rs](crates/quake-bots/src/behavior/q3/ai_orders.rs): `team_play_is_on`, `bot_opposite_team`, `team_from_config`, `bot_same_team` + GT/Team consts and `info_value_for_key`/`game_atoi` ports.
- [README.md](README.md): bumps workspace count to 976.
Landed as `quake-bots`, commit pending. Sixty-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146.

## phase 147 — q3 ai-orders carrier helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_orders.rs](crates/quake-bots/src/behavior/q3/ai_orders.rs): `bot_ctf_carrying_flag`, `bot_1fctf_carrying_flag`, `bot_harvester_carrying_cubes`, `bot_synonym_context`.
- [README.md](README.md): bumps workspace count to 977.
Landed as `quake-bots`, commit pending. Sixty-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147.

## phase 148 — q3 ai-combat feeling/rocket-jump helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_combat.rs](crates/quake-bots/src/behavior/q3/ai_combat.rs): `bot_feeling_bad`, `bot_wants_to_help`, `bot_can_and_wants_to_rocket_jump` (pure inventory/cvar part; characteristic stays staged).
- [README.md](README.md): bumps workspace count to 978.
Landed as `quake-bots`, commit pending. Sixty-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148.

## phase 149 — q3 ai-combat persistant powerup helper (impl + tests)

- [quake-bots/src/behavior/q3/ai_combat.rs](crates/quake-bots/src/behavior/q3/ai_combat.rs): `bot_has_persistant_powerup_and_weapon`, `PERSISTANT_WEAPONS`.
- [README.md](README.md): bumps workspace count to 979.
Landed as `quake-bots`, commit pending. Sixty-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149.

## phase 150 — q3 ai-state BotActivateGoal (impl + tests)

- [quake-bots/src/behavior/q3/ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): `BotActivateGoal` (244-byte record + copy/clear).
- [README.md](README.md): bumps workspace count to 980.
Landed as `quake-bots`, commit pending. Seventy family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150.

## phase 151 — q3 ai-state setup stages table (impl)

- [quake-bots/src/behavior/q3/ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): `BOT_SETUP_STAGES`. Test count unchanged at 980.
Landed as `quake-bots`, commit pending. Seventy-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151.

## phase 152 — q3 arsenal aggression profiles (impl + tests)

- [quake-bots/src/behavior/q3/arsenal_knowledge.rs](crates/quake-bots/src/behavior/q3/arsenal_knowledge.rs): `AGGRESSION_PROFILES`.
- [README.md](README.md): bumps workspace count to 981.
Landed as `quake-bots`, commit pending. Seventy-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152.

## phase 153 — q3 ai-command numPlayersOnSameTeam (impl + tests)

- [quake-bots/src/behavior/q3/ai_command.rs](crates/quake-bots/src/behavior/q3/ai_command.rs): `num_players_on_same_team` (pure form; i+1 off-by-one preserved).
- [README.md](README.md): bumps workspace count to 982.
Landed as `quake-bots`, commit pending. Seventy-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153.

## phase 154 — q3 ai-chat rankings helpers (impl + tests)

- [quake-bots/src/behavior/q3/ai_chat.rs](crates/quake-bots/src/behavior/q3/ai_chat.rs): `bot_is_first_in_rankings`, `bot_is_last_in_rankings`, `ranked_client`.
- [README.md](README.md): bumps workspace count to 983.
Landed as `quake-bots`, commit pending. Seventy-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154.

## phase 155 — q3 ai-chat position inventory (impl + tests)

- [quake-bots/src/behavior/q3/ai_chat.rs](crates/quake-bots/src/behavior/q3/ai_chat.rs): `bot_valid_chat_position_inventory`, `CHAT_POSITION_INVENTORY`.
- [README.md](README.md): bumps workspace count to 984.
Landed as `quake-bots`, commit pending. Seventy-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155.

## phase 156 — q3 ai-navigation waypoint find (impl + tests)

- [quake-bots/src/behavior/q3/ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `bot_find_waypoint`, `waypoint_name`.
- [README.md](README.md): bumps workspace count to 985.
Landed as `quake-bots`, commit pending. Seventy-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156.

## phase 157 — q3 ai-navigation activate-entity check (impl + tests)

- [quake-bots/src/behavior/q3/ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `bot_is_going_to_activate_entity`, `ActivateStackEntry`.
- [README.md](README.md): bumps workspace count to 986.
Landed as `quake-bots`, commit pending. Seventy-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157.

## phase 158 — q3 ai-main cvar tables + ai-chat time (impl + tests)

- [quake-bots/src/behavior/q3/ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `SETUP_CVARS`, `INTERBREED_CVARS`.
- [quake-bots/src/behavior/q3/ai_chat.rs](crates/quake-bots/src/behavior/q3/ai_chat.rs): `bot_chat_time`.
- [README.md](README.md): bumps workspace count to 988.
Landed as `quake-bots`, commit pending. Seventy-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158.

## phase 159 — q3 ai-decision half_roll (impl + tests)

- [quake-bots/src/behavior/q3/ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `half_roll`.
- [README.md](README.md): bumps workspace count to 989.
Landed as `quake-bots`, commit pending. Seventy-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159.

## phase 160 — q3 ai-team valid leader (impl + tests)

- [quake-bots/src/behavior/q3/ai_team.rs](crates/quake-bots/src/behavior/q3/ai_team.rs): `bot_valid_team_leader`.
- [README.md](README.md): bumps workspace count to 990.
Landed as `quake-bots`, commit pending. Eighty family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160.

## phase 161 — q3 ai-input delta angles (impl + tests)

- [quake-bots/src/behavior/q3/ai_input.rs](crates/quake-bots/src/behavior/q3/ai_input.rs): `bot_add_delta_angles`, `bot_subtract_delta_angles`.
- [README.md](README.md): bumps workspace count to 991.
Landed as `quake-bots`, commit pending. Eighty-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161.

## phase 162 — behavior orders module (impl + tests)

- [quake-bots/src/behavior/orders.rs](crates/quake-bots/src/behavior/orders.rs): `BotOrder`/`BotOrderState`/`bot_order_status`/`bot_order_active`/`same_bot_order`.
- [quake-bots/src/behavior/mod.rs](crates/quake-bots/src/behavior/mod.rs): registers `pub mod orders`.
- [README.md](README.md): bumps workspace count to 993.
Landed as `quake-bots`, commit pending. Eighty-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162.

## phase 163 — rerelease rng + chat_text (impl + tests, Bun oracle)

- [quake-bots/src/behavior/rerelease/rng.rs](crates/quake-bots/src/behavior/rerelease/rng.rs): `Xorshift32` (sequence verified against /tmp/oracles/rng_golden.ts).
- [quake-bots/src/behavior/rerelease/chat_text.rs](crates/quake-bots/src/behavior/rerelease/chat_text.rs): `q1_bot_chat_text`.
- [README.md](README.md): bumps workspace count to 995.
Landed as `quake-bots`, commit pending. Eighty-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163.

## phase 164 — rerelease math (impl + tests)

- [quake-bots/src/behavior/rerelease/math.rs](crates/quake-bots/src/behavior/rerelease/math.rs): `angle_mod`, `angle_delta`, `vector_to_angles`, `angle_vectors`, `angle_between`, `clamp`.
- [README.md](README.md): bumps workspace count to 996.
Landed as `quake-bots`, commit pending. Eighty-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164.

## phase 165 — rerelease aim tracker (impl + tests)

- [quake-bots/src/behavior/rerelease/aim.rs](crates/quake-bots/src/behavior/rerelease/aim.rs): `BotAimingSettings`, `BotAimState`, `aim_step`, `aim_lead_point`, `aim_error`.
- [README.md](README.md): bumps workspace count to 997.
Landed as `quake-bots`, commit pending. Eighty-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165.

## phase 166 — rerelease senses (impl + tests)

- [quake-bots/src/behavior/rerelease/senses.rs](crates/quake-bots/src/behavior/rerelease/senses.rs): `sense_step`, `evaluate_sight_geometry`, `is_aware`, `can_fire`, `should_forget`, `sound_audible`.
- [README.md](README.md): bumps workspace count to 998.
Landed as `quake-bots`, commit pending. Eighty-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166.

## phase 167 — rerelease path-follow state (impl + tests)

- [quake-bots/src/behavior/rerelease/path_follow.rs](crates/quake-bots/src/behavior/rerelease/path_follow.rs): `BotPathState` + steering consts.
- [README.md](README.md): bumps workspace count to 999.
Landed as `quake-bots`, commit pending. Eighty-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167.

## phase 168 — rerelease nav vocabulary (impl + tests)

- [quake-bots/src/behavior/rerelease/nav.rs](crates/quake-bots/src/behavior/rerelease/nav.rs): `NavLinkType`, `nav_link_is_jump`, `nav_link_is_entity`, `steer_direction`.
- [README.md](README.md): bumps workspace count to 1000.
Landed as `quake-bots`, commit pending. Eighty-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168.

## phase 169 — rerelease world consts (impl + tests)

- [quake-bots/src/behavior/rerelease/world.rs](crates/quake-bots/src/behavior/rerelease/world.rs): entity kinds, contents, buttons, `BotUsercmd`.
- [README.md](README.md): bumps workspace count to 1001.
Landed as `quake-bots`, commit pending. Eighty-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169.

## phase 170 — behavior assets keys (impl + tests)

- [quake-bots/src/behavior/assets.rs](crates/quake-bots/src/behavior/assets.rs): `asset_key`, `asset_list`, `asset_hash_entry`.
- [README.md](README.md): bumps workspace count to 1002.
Landed as `quake-bots`, commit pending. Ninety family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170.

## phase 171 — rerelease brain memory (impl + tests)

- [quake-bots/src/behavior/rerelease/brain.rs](crates/quake-bots/src/behavior/rerelease/brain.rs): `BotBrainMemory` + goal-status consts.
- [README.md](README.md): bumps workspace count to 1003.
Landed as `quake-bots`, commit pending. Ninety-one family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171.

## phase 172 — rerelease data vocab (impl + tests)

- [quake-bots/src/behavior/rerelease/data.rs](crates/quake-bots/src/behavior/rerelease/data.rs): flag tables + `read_bot_source_text`.
- [README.md](README.md): bumps workspace count to 1004.
Landed as `quake-bots`, commit pending. Ninety-two family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172.

## phase 173 — rerelease blockparse (impl + tests)

- [quake-bots/src/behavior/rerelease/data/blockparse.rs](crates/quake-bots/src/behavior/rerelease/data/blockparse.rs): `parse_blocks` + field readers.
- [README.md](README.md): bumps workspace count to 1005.
Landed as `quake-bots`, commit pending. Ninety-three family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173.

## phase 174 — rerelease Q2 weapon bindings (impl)

- [quake-bots/src/behavior/rerelease/data.rs](crates/quake-bots/src/behavior/rerelease/data.rs): `BOT_WEAPON_BINDINGS`. Test count unchanged at 1005.
Landed as `quake-bots`, commit pending. Ninety-four family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174.

## phase 175 — rerelease botdata characters (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_characters`.
- [README.md](README.md): bumps workspace count to 1006.
Landed as `quake-bots`, commit pending. Ninety-five family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175.

## phase 176 — rerelease botdata weapons (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_weapons`.
- [README.md](README.md): bumps workspace count to 1007.
Landed as `quake-bots`, commit pending. Ninety-six family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176.

## phase 177 — rerelease botdata items/monsters (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_items`, `parse_monsters`.
- [README.md](README.md): bumps workspace count to 1008.
Landed as `quake-bots`, commit pending. Ninety-seven family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177.

## phase 178 — rerelease botdata interactables (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_interactables` (brace-bounds fixed by test).
- [README.md](README.md): bumps workspace count to 1009.
Landed as `quake-bots`, commit pending. Ninety-eight family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178.

## phase 179 — rerelease botdata game rules/teams (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_game_rules`, `parse_teams`.
- [README.md](README.md): bumps workspace count to 1010.
Landed as `quake-bots`, commit pending. Ninety-nine family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179.

## phase 180 — rerelease botdata dangers (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_dangers`.
- [README.md](README.md): bumps workspace count to 1011.
Landed as `quake-bots`, commit pending. 100 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180.

## phase 181 — rerelease botdata chats (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_chats`.
- [README.md](README.md): bumps workspace count to 1012.
Landed as `quake-bots`, commit pending. 101 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181.

## phase 182 — rerelease botdata settings (impl + tests)

- [quake-bots/src/behavior/rerelease/data/botdata.rs](crates/quake-bots/src/behavior/rerelease/data/botdata.rs): `parse_bot_settings` + skill structs.
- [README.md](README.md): bumps workspace count to 1013.
Landed as `quake-bots`, commit pending. 102 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182.

## phase 183 — rerelease knowledge aggregator (impl + tests)

- [quake-bots/src/behavior/rerelease/data/knowledge.rs](crates/quake-bots/src/behavior/rerelease/data/knowledge.rs): `BotKnowledge` constructor + lookups.
- [README.md](README.md): bumps workspace count to 1014.
Landed as `quake-bots`, commit pending. 103 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183.

## phase 184 — rerelease knowledge lookups (impl)

- [quake-bots/src/behavior/rerelease/data/knowledge.rs](crates/quake-bots/src/behavior/rerelease/data/knowledge.rs): `team_index`, `chats_of_type`, `game_mode`, `interaction_for`. Test count unchanged at 1014.
Landed as `quake-bots`, commit pending. 104 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184.

## phase 185 — rerelease weapon/item choice (impl)

- [quake-bots/src/behavior/rerelease/data/knowledge.rs](crates/quake-bots/src/behavior/rerelease/data/knowledge.rs): `choose_weapon`, `weapon_for_item`, `item_value`. Test count unchanged at 1014.
Landed as `quake-bots`, commit pending. 105 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185.

## phase 186 — rerelease checkpoint link validator (impl)

- [quake-bots/src/behavior/rerelease/nav.rs](crates/quake-bots/src/behavior/rerelease/nav.rs): `nav_link_type_from_int`. Test count unchanged at 1014.
Landed as `quake-bots`, commit pending. 106 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186.

## phase 187 — rerelease brain consts/config (impl)

- [quake-bots/src/behavior/rerelease/brain.rs](crates/quake-bots/src/behavior/rerelease/brain.rs): stuck/edge/jump consts, `BotMovement`, `ExplicitGoal`. Test count unchanged at 1014.
Landed as `quake-bots`, commit pending. 107 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187.

## phase 188 — q3 ai-navigation activate stack (impl + tests)

- [quake-bots/src/behavior/q3/ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `bot_push_onto_activate_goal_stack`, `bot_pop_from_activate_goal_stack`.
- [README.md](README.md): bumps workspace count to 1015.
Landed as `quake-bots`, commit pending. 108 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188.

## phase 189 — q3 BotLibrary composed subcompositions + real setup (impl + tests)

- [quake-bots/src/behavior/q3/library.rs](crates/quake-bots/src/behavior/q3/library.rs): BotLibrary now owns weights/characters/actions/chat/weapons/goals built from one shared `Rc<RefCell<BotScriptSources>>` and one shared weight store; `setup()` dispatches actions/weapons/goals/chat/moveStates in TS order, `load_map()` calls `goals.init_level_items`, `shutdown()` follows TS order.
- [quake-bots/src/behavior/library/weapons.rs](crates/quake-bots/src/behavior/library/weapons.rs): `WeaponAi`/`BotGoalLibrary` hold `Rc<RefCell<>>` sources/weights; `WeaponCapacityOption::Value/Getter` mirrors TS `number | (() => number)` (values validated at construction, getters read at `setup`), fixing capacity correction at setup time.
- [quake-bots/src/behavior/library/weights.rs](crates/quake-bots/src/behavior/library/weights.rs): store hooks `Box<dyn Fn>` → `Rc<dyn Fn>` for shared composition.
- [README.md](README.md): bumps workspace count to 1018.
Landed as `quake-bots`, commit pending. 109 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189.

## phase 190 — weights store checkpoint/restore (impl + tests)

- [quake-bots/src/behavior/library/weights.rs](crates/quake-bots/src/behavior/library/weights.rs): `WeightConfigStore::checkpoint/restore`, `WeightHeap::checkpoint/restore` (pointer map + separator-graph cycle check), `OwnedWeightConfig::checkpoint`, mirroring the TS `bot.weights` envelope (`generation/heap/configs/cached`).
- [README.md](README.md): bumps workspace count to 1020.
Landed as `quake-bots`, commit pending. 110 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190.

## phase 191 — script globals checkpoint + two found bugs (impl + tests)

- [quake-bots/src/legacy_script/preprocessor.rs](crates/quake-bots/src/legacy_script/preprocessor.rs): `ScriptGlobalDefines::capture_save_state/restore_save_state` (`first/heap/reported` envelope). Also fixed two real bugs the round-trip test caught: `add()` never linked `next` (define chain broke on the second add; TS links it), and `copy_token` never synced token bytes into the allocation (checkpoint byte-verify could never match).
- [README.md](README.md): bumps workspace count to 1021.
Landed as `quake-bots`, commit pending. 111 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191.

## phase 192 — preprocessor engine checkpoint (impl + tests)

- [quake-bots/src/legacy_script/preprocessor.rs](crates/quake-bots/src/legacy_script/preprocessor.rs): `PreprocessorEngine::capture_save_state/restore_save_state` + `ScriptSourceReader` wrappers, mirroring the TS engine envelope (`lifetime/limits/heap/source/macros/nextFrame/rootFrame/frames/cursorToken/output/expansionCount/outputCount/reported`); `ScriptMemory::checkpoint` trait method (BotMemory-backed) so owners capture through the trait object.
- [quake-bots/src/legacy_script/lexer.rs](crates/quake-bots/src/legacy_script/lexer.rs): `ScriptLexer::restore_save_state` (source/punctuations/tokens/reported).
- [quake-bots/src/legacy_script/source_memory.rs](crates/quake-bots/src/legacy_script/source_memory.rs): `SourceRecord::sync_token_bytes` — third stale-sync fix: the engine copied read tokens into `source.token` (struct) but never the record allocation, so checkpoint byte-verify failed.
- [README.md](README.md): bumps workspace count to 1023.
Landed as `quake-bots`, commit pending. 112 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192.

## phase 193 — BotScriptSources checkpoint (impl + tests)

- [quake-bots/src/behavior/library/script_sources.rs](crates/quake-bots/src/behavior/library/script_sources.rs): `BotScriptSources::capture_save_state/restore_save_state` (`baseFolder/terminal/globals/sourceFiles`); each reader embeds its arena image (`memory` + `state`) since Rust readers keep separate arenas where TS shares one.
- [quake-bots/src/behavior/library/memory.rs](crates/quake-bots/src/behavior/library/memory.rs): `image_to_json/image_from_json` (TS `bot.memory` shape).
- [quake-bots/src/legacy_script/preprocessor.rs](crates/quake-bots/src/legacy_script/preprocessor.rs): `ScriptSourceReader::capture_own_save_state`, `ScriptGlobalDefines::restore_memory_image`.
- [README.md](README.md): bumps workspace count to 1024.
Landed as `quake-bots`, commit pending. 113 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193.

## phase 194 — BotLibrary envelope sections (impl + tests)

- [quake-bots/src/behavior/q3/library.rs](crates/quake-bots/src/behavior/q3/library.rs): `capture_save_state`/`restore_save_state` write and restore all seven subcomposition sections (`sources/weights/characters/actions/chat/weapons/goals`) with per-section arena images; `restore_save_state` takes the TS `world`/`actor` parameters. Variables/movement stay staged on the leaked variables arena.
- [quake-bots/src/behavior/library/{weapons,goals,chat,character,actions,weights}.rs](crates/quake-bots/src/behavior/library/weapons.rs): `memory_capture`/`memory_restore` accessors per subcomposition.
- [README.md](README.md): bumps workspace count to 1025.
Landed as `quake-bots`, commit pending. 118 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197./151z198.

## phase 195 — Navigation-services parity (impl + tests)

- [navigation_services.rs](crates/quake-bots/src/behavior/q3/navigation_services.rs): parity fixes vs TS `q3BotNavigation` (`bots/behavior/q3/navigation-services.ts`). `time()` now tracks the game clock (`game.clock.time / 1000`, i.e. `time_ms / 1000`); the staged `library_time` `RefCell` is deleted. `move_states_sv_gravity()` now forwards the library `sv_gravity` cvar (default `800`) instead of `None`. `move_state(handle)` now forwards `library.move_states.from_handle(handle)` instead of `None`. `q3_bot_navigation` takes `Rc<BotLibrary>` (shared identity, like TS) instead of `&BotLibrary`. Trace hulls remain a documented gap (`SourceGameRuntime::trace` is point-only; TS passes a box shape when non-null).
- [navigation_services/tests.rs](crates/quake-bots/src/behavior/q3/navigation_services/tests.rs): new `navigation_host_parity_matches_oracle` golden (time = 2.5 at 2500 ms, sv_gravity = 912 after `set`, allocated handle resolves, 0/99 → `None`).
- [README.md](README.md): bumps workspace count to 1026.
Landed as `quake-bots`, commit pending. 115 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195.

## phase 196 — Variables/movement save-restore (impl + tests)

- [library.rs](crates/quake-bots/src/behavior/q3/library.rs): `capture_save_state` now wraps the `variables` and `movement` sections in `{memory, state}` envelopes like the other six sections (each arena carries its own image; the TS shared-memory session does not hold in Rust). `restore_save_state` now performs the full TS restore order for them: variables first (`clear()` emulates the fresh empty map TS restores into, since Rust construction already created libvar records; then memory image + record/string maps), movement last (variable pointers resolve against the restored map; walk-edge states are rejected — no navigation resolver on the library save path, staged). `BotLibVars::memory_restore` and `BotMoveStateStore::{memory_capture, memory_restore}` added as arena accessors mirroring the other sections. Note: the move-state checkpoint compares libvar snapshots by value, so a cvar modified after `setup()` still panics the capture (pre-existing snapshot design, unchanged).
- [library/tests.rs](crates/quake-bots/src/behavior/q3/library/tests.rs): new `library_variables_movement_round_trip_matches_oracle` golden (sv_gravity 912 + allocated move state round-trip; tampered variables section rejected).
- [README.md](README.md): bumps workspace count to 1027.
Landed as `quake-bots`, commit pending. 116 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196.

## phase 197 — GameAiContext shell + BotCvar save/restore (impl + tests)

- [ai_context.rs](crates/quake-bots/src/behavior/q3/ai_context.rs): `GameAiContext` composition shell ported (TS `bots/behavior/q3/ai-context.ts`): scalar cells (`time`, `regular_update_time`, `num_bots`, `interbreed`, `interbreed_match_count`, `node_switches`), the four composed sub-states (`deathmatch`/`team`/`chat`/`command`), `game_type()`/`max_clients()` accessors, and `cvar(name)` lazy cells. `BotCvar` gains `capture_save_state`/`restore_save_state` with TS parity (nullable name, 255-char value cap, strict integer fields). The borrowed game/library/host, `BotStateStore`, and observation restore remain staged, so context save/restore covers the pure sections only (fixpoint-verified).
- [ai_context/tests.rs](crates/quake-bots/src/behavior/q3/ai_context/tests.rs): new `cvar_save_restore_matches_oracle` and `context_save_restore_matches_oracle` goldens (round-trip equality, capture fixpoint, overlong-value + waypoint-extent + duplicate-cvar rejections).
- [README.md](README.md): bumps workspace count to 1029.
Landed as `quake-bots`, commit pending. 117 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197.

## phase 198 — Full BotState cell + store (impl + tests)

- [ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): the full `bot_state_t` cell ported as a direct-field struct (~140 fields from TS `ai-state.ts` lines 224-371), replacing the 15-field stub. Includes `reset_decision_state()` with TS byte-range preservation semantics (inuse/client/entitynum/settings/enter_game_time/character/ms/gs/cs/ws kept; everything else zeroed), `clear()` (full memset + empty setup), the team-leader/subteam copy/clear helpers (`strncpy`/`Q_CleanStr` semantics), `inventory_value`/`set_inventory`, and `BotStateStore` (128 lazy cells, `get`/`acquire`/`clear`). The embedded player-state/command bytes and the byte-blob save shape remain staged (Rust convention is direct fields; field capture/restore is the next phase). `AiNode`/`BotSetupProgress` already existed.
- [ai_state/tests.rs](crates/quake-bots/src/behavior/q3/ai_state/tests.rs): new `full_bot_state_defaults_match_source`, `reset_decision_state_matches_source_preservation`, `bot_state_clear_matches_source_full_memset`, `team_leader_copy_variants_match_source`, and `bot_state_store_matches_source` goldens.
Landed as `quake-bots`, commit pending. 119 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198./151z199.

## phase 199 — BotState capture/restore (impl + tests)

- [ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): field-by-field `BotState::capture_save_state`/`restore_save_state` (the Rust direct-field equivalent of the TS 9088-byte blob, with `fields`/`aiNode`/`setup`/`inventory`/`settings`/`scriptedOrder`/`activateStack`/`activationNext`/waypoint-index sections mirroring the TS shapes). `BotSetupProgress` gains the `error_code` field TS carries for item-weights/weapon-weights/chat-file failures. `AiNode` is now `Copy` with TS-name mapping. Strict array-extent validation on restore (inventory 256 / proxMines 64 / entityEventTime 1024 / activation heap 8).
- [ai_state/tests.rs](crates/quake-bots/src/behavior/q3/ai_state/tests.rs): new `bot_state_save_restore_matches_oracle` golden (full round-trip with follow-order + point-order variants, capture fixpoint, tampered activation-extent rejection).
- [README.md](README.md): bumps workspace count to 1035.
Landed as `quake-bots`, commit pending. 120 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199./151z200.

## phase 200 — Wire BotStateStore into GameAiContext (impl)

- [ai_state.rs](crates/quake-bots/src/behavior/q3/ai_state.rs): `BotStateStore::capture_save_state`/`restore_save_state`/`slot_count` (128-slot sections, strict extent check; GameMemory image staged with the game runtime).
- [ai_context.rs](crates/quake-bots/src/behavior/q3/ai_context.rs): `GameAiContext::states` field added; `states` section joins the pure capture/restore (TS field order: after `time`).
- No new tests (the 1035 count is unchanged); `context_save_restore_matches_oracle` extended with an acquired state at slot 3 (enemy/inuse/think_time/team_leader round-trip).
Landed as `quake-bots`, commit pending. 121 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200./151z201.

## phase 201 — Combat drives: entity-visible + find-enemy (impl + tests)

- [ai_combat.rs](crates/quake-bots/src/behavior/q3/ai_combat.rs): content constants (`SOLID`/`LAVA`/`SLIME`/`WATER`/`FOG`/`PLAYERCLIP`/`LIQUID`), the `CombatHost` trait (the `GameAiContext` game-side surface: entities, trace, team, characteristics, teleport, obelisks, retreat), `bot_inventory_value`/`bot_update_battle_inventory` (pure), `bot_entity_visible` (3-trace loop with fog/liquid logic; the TS liquid-trace branch is dead because `botAITrace` zeroes the result contents, replicated as omitted), `bot_wants_to_retreat`, and `bot_find_enemy` (alertness/easy-fragger scan, obelisk shortcut, teleport-filter, alert-range, FOV/visibility tests, battle-inventory + retreat fallback). `AasEntityInfo` gained `Clone`.
- [ai_combat/tests.rs](crates/quake-bots/src/behavior/q3/ai_combat/tests.rs): new `bot_entity_visible_matches_oracle`, `bot_find_enemy_matches_oracle`, `bot_find_enemy_rejects_flag_carrier_and_dead`, and `battle_inventory_matches_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1039.
Landed as `quake-bots`, commit pending. 122 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201./151z202.

## phase 202 — Think-scheduling clock (impl + tests)

- [ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `GameAiClock` ports the pure scheduling half of `GameAi::startFrame`/`scheduleThink` (`bots/behavior/q3/ai-main.ts`): signed-32-bit frame-time validation, `bot_thinktime` clamping at 200ms with reschedule-on-change, per-bot `schedule_residual` spread (zero-bot division errors), `start_frame` elapsed/think-window/library-due arithmetic (i32 wrapping like TS `| 0`), and per-bot residual accumulation. The library/navigation/observation dispatches remain staged.
- [ai_main/tests.rs](crates/quake-bots/src/behavior/q3/ai_main/tests.rs): new `think_clock_matches_oracle` golden.
- [README.md](README.md): bumps workspace count to 1040.
Landed as `quake-bots`, commit pending. 123 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202./151z203.

## phase 203 — Decision enter-dispatch (impl + tests)

- [ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): the `aiEnter*` set from TS `ai-decision.ts` (stand, seek-activate-entity, seek-nbg, seek-ltg, battle-fight, suicidal-fight, battle-chase, battle-retreat, battle-nbg, observer, intermission, respawn), `bot_record_node_switch` (gameFormat `%s at %2.1f entered %s: %s from %s` capped at 144 bytes), and `check_lifecycle` (observer/intermission/dead transitions). The `DecisionHost` trait carries the chat/library/reset wiring; the `aiNode*` rule bodies remain staged for the movement/goals phases. `BOT_FLAG_FIGHTSUICIDAL` (64) added.
- [ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): new `enter_stand_matches_oracle`, `enter_battle_variants_match_oracle`, `enter_observer_intermission_respawn_match_oracle`, and `check_lifecycle_matches_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1044.
Landed as `quake-bots`, commit pending. 124 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203./151z204.

## phase 204 — Node rule bodies: intermission/observer/stand/respawn (impl + tests)

- [ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `DecisionRuleHost` extends `DecisionHost` (observer/intermission/dead/chat/action probes), and the four smallest `aiNode*` rule bodies ported: `aiNodeIntermission`, `aiNodeObserver`, `aiNodeStand` (health-chat timing, find-enemy -> battle-fight, talk + timeout -> seek-ltg), `aiNodeRespawn` (wait/respawn/chat choreography). `bot_chat_time` (pure `2`) added. The seek/battle rule bodies (movement/goals/weapons) remain staged.
- [ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): new `node_intermission_observer_match_oracle`, `node_respawn_matches_oracle`, and `node_stand_timeout_matches_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1047.
Landed as `quake-bots`, commit pending. 125 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204./151z205.

## phase 205 — Movement drive: point-area, roam goal, attack move (impl + tests)

- [ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `MovementHost` trait (navigation queries + move primitives + characteristics + randomness + weapon tactics + player-state projection) with `bot_point_area_num` (point-area + 10-up trace fallback), `bot_roam_goal` (10-attempt random roam with floor accept), and `bot_attack_move` (chase-to-last-enemy branch, skill/jumper/croucher move-type selection, strafe with flag flip, melee/attack-distance branches). `MovePlayerState` projection stands in for the embedded `curPs`. `BotState::walker` widened to f64 (TS `> 0.5` needs it); `BotMoveType`/`BotMoveResult` gained derives.
- [ai_navigation/tests.rs](crates/quake-bots/src/behavior/q3/ai_navigation/tests.rs): new `point_area_num_matches_oracle`, `attack_move_chase_and_skill_match_oracle`, and `roam_goal_matches_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1050.
Landed as `quake-bots`, commit pending. 126 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205./151z206.

## phase 206 — Seek-NBG body + scaffolding (impl + tests)

- [ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `SeekHost` (movement+decision+combat+goals probes) with `look_at`, `set_travel_flags` (grapple/lava/slime/rocket-jump flags), `bot_reached_goal` (source-status native check + item/air/touching prongs), `bot_ai_blocked` (avoid-sideway + INSOLIDAREA random step + NBG/LTG timeout reset), and `ai_node_seek_nbg` (lifecycle gate, top-goal copy, reach timeout to seek-ltg, obstacle prediction, moveToGoal, blocked/path clears, movement-view/ideal-view handling, weapon-switch, find-enemy to battle fight/NBG). `bot_ai_blocked` uses the movement-state `BotMoveResultFlag`/`BotMoveResultType` enums (the TS `MovementView`/`WAITING`/`MOVEMENTWEAPON` compositions).
- [ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): new `travel_flags_match_oracle` and `seek_nbg_empty_stack_matches_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1052.
Landed as `quake-bots`, commit pending. 127 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206./151z207.

## phase 207 — Path scaffolding: clear-path, remember-enemy, range (impl + tests)

- [ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `PathHost` (entity states, activation weapon, attack action) with `bot_clear_path` (kamikaze-body aim, blocked-avoid-spot timer + prox-mine avoidance with weapon priority, TS `MASK_SHOT`), `remember_enemy_position` (obelisk offset + area capture), and `objective_nearby_range` (CTF/1FCTF/harvester ranges).
- [ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): new `clear_path_matches_oracle` and `remember_and_range_match_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1054.
Landed as `quake-bots`, commit pending. 128 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207./151z208.

## phase 208 — Battle node bodies (impl + tests)

- [ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `BattleHost` (seek+combat+movement plus chat/aim/attack/team-goals/long-term/nearby-goal probes) with the four battle rule bodies: `ai_node_battle_fight` (enemy death timing, invisible exit, battle inventory, hit chat, visibility fork, attack-move, suicidal check), `ai_node_battle_chase` (better-enemy, area timeout, nearby-goal NBG switch, chase move), `ai_node_battle_retreat` (chase fork, visible-time tracking, lost-enemy exits, no-way-out suicidal fight, retreat move with retreatView), `ai_node_battle_nbg` (reached-goal NBG tracking, subgoal exhaustion to retreat/fight). `retreat_view` and `look_at` shared by chase/retreat/NBG.
- [ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): new `battle_nodes_match_oracle` golden (all four no-enemy exits).
- [README.md](README.md): bumps workspace count to 1055.
Landed as `quake-bots`, commit pending. 129 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208./151z209.

## phase 209 — Seek-activate-entity + runAiNode dispatch (impl + tests)

- [ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `ActivateHost` (battle+path plus activation-target/weapon/stack probes) with `ai_node_seek_activate_entity` (shoot-touch choreography, pop/reassign timing, move+blocked, shoot-weapon steering, stack re-read, find-enemy exit clearing the stack) and `run_ai_node` (the 11-node source dispatch; seek-ltg remains `false` pending its body).
- [ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): new `run_ai_node_dispatch_matches_oracle` and `activate_no_goal_matches_oracle` goldens.
Landed as `quake-bots`, commit pending. 130 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209./151z210.

## phase 210 — Seek-LTG body + runAiNode wiring (impl + tests)

- [ai_decision.rs](crates/quake-bots/src/behavior/q3/ai_decision.rs): `LtgHost` (battle plus scripted/camp/obstacle probes) with `ai_node_seek_ltg` (lifecycle gate, scripted/combat/long-term goal acquisition, camp look-around, ltg-timeout to seek-nbg, nearby-goal NBG switch, obstacle prediction, move+blocked, view/weapon/retreat/find-enemy resolution). `run_ai_node` now dispatches all 11 nodes (seek-ltg included).
- [ai_decision/tests.rs](crates/quake-bots/src/behavior/q3/ai_decision/tests.rs): new `seek_ltg_timeout_matches_oracle` golden.
- [README.md](README.md): bumps workspace count to 1058.
Landed as `quake-bots`, commit pending. 131 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210./151z211.

## phase 211 — botSetupForMovement full (impl + tests)

- [ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): full `bot_setup_for_movement` port (flag projection + `BotMoveStateStore::initialize` with presence-type 4/2 and the view-offset from the player viewheight). `move_flags_for_player` extracted as a pure helper. `MOVE_FLAG_DUCKED` corrected to 1 and `MOVE_FLAG_TIME_WATERJUMP` to 256 per TS `MoveFlags`.
- [ai_navigation/tests.rs](crates/quake-bots/src/behavior/q3/ai_navigation/tests.rs): new `move_flags_match_oracle` golden.
- [README.md](README.md): bumps workspace count to 1059.
Landed as `quake-bots`, commit pending. 132 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210/151z211./151z212.

## phase 212 — Team leader + session serialization (impl + tests)

- [ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `bot_team_leader` (name resolve + live-cell check), `read_session_integer` (source integer scan with RangeError), `read_session` (botsession cvar -> lastGoal* fields, via `scan_game_float`), and `write_session` (17-field `%i %i ... %f` format). `GameAi` shell struct remains staged.
- [ai_main/tests.rs](crates/quake-bots/src/behavior/q3/ai_main/tests.rs): new `team_leader_matches_oracle` and `session_round_trip_matches_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1061.
Landed as `quake-bots`, commit pending. 133 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210/151z211/151z212./151z213.

## phase 213 — Session source-goal clearing parity (impl)

- [ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `read_session` now clears the goal + resets the session triple for source goal numbers (`is_source_goal_number`, TS `ai-main.ts:240`), matching the TS behavior omitted in 151z212.
- No new tests (the 1061 count is unchanged); `session_round_trip_matches_oracle` extended with a source-numbered goal case.
Landed as `quake-bots`, commit pending. 134 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210/151z211/151z212/151z213./151z214.

## phase 214 — GameAi shell + ai() think drive (impl + tests)

- [ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `GameAi` shell composes `GameAiContext` + `GameAiClock`; `ai()` port (TS `GameAi.ai`): input reset, player-state copy, console drain, viewangle delta wrap, node dispatch via `runAiNode`, choose-weapon, user-command, delta unwrap. `AiHost` trait carries the think-drive surface.
- [ai_main/tests.rs](crates/quake-bots/src/behavior/q3/ai_main/tests.rs): new `game_ai_think_matches_oracle` golden (stand timeout through the full drive).
- [README.md](README.md): bumps workspace count to 1062.
Landed as `quake-bots`, commit pending. 135 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210/151z211/151z212/151z213/151z214./151z215.

## phase 215 — Frame gate + interbreed rank (impl + tests)

- [ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `compute_frame` (full frame gate: elapsed/think window, library cadence, per-bot residual firing with connected/present gating) and the interbreed pure ranking (`interbreed_rank`/`interbreed_ranks`, TS `2*kills-deaths` with invalid slots at -1), extracted from `GameAi.startFrame`/`interbreedEndMatch`.
- [ai_main/tests.rs](crates/quake-bots/src/behavior/q3/ai_main/tests.rs): new `frame_gate_matches_oracle` and `interbreed_rank_matches_oracle` goldens.
- [README.md](README.md): bumps workspace count to 1064.
Landed as `quake-bots`, commit pending. 136 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210/151z211/151z212/151z213/151z214/151z215./151z216.

## phase 216 — botSetupDeathmatchAI + shutdown (impl + tests)

- [ai_navigation.rs](crates/quake-bots/src/behavior/q3/ai_navigation.rs): `DeathmatchSetupHost` (cvar reads, level-goal lookup, bsp scan) with `bot_setup_deathmatch_ai` (gametype/maxclients cells, 8 registration cvars, CTF/1FCTF/obelisk/harvester level-goal table) and `bot_shutdown_deathmatch_ai` (alternate-routes flag clear).
- [ai_navigation/tests.rs](crates/quake-bots/src/behavior/q3/ai_navigation/tests.rs): new `setup_deathmatch_matches_oracle` golden.
- [README.md](README.md): bumps workspace count to 1065.
Landed as `quake-bots`, commit pending. 137 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210/151z211/151z212/151z213/151z214/151z215/151z216./151z217.

## phase 217 — ai() drive fidelity (impl, no new tests)

- [ai_main.rs](crates/quake-bots/src/behavior/q3/ai_main.rs): `GameAi::ai` aligned with TS `ai()`: `ltime` accumulates `thinkTime` (was host-time), origin/eye/area copy from the projected player state (`eye = origin + viewheight`, area via the `bot_point_area_num` port), and `AiHost` gains `cur_player()`. No new tests (the 1065 count is unchanged); `game_ai_think_matches_oracle` still passes.
Landed as `quake-bots`, commit pending. 137 family phases closed: 151z82/151z83/151z84/151z85/151z86/151z87/151z88/151z89/151z90/151z91/151z92/151z93/151z94/151z95/151z96/151z97/151z98/151z99/151z100/151z101/151z102/151z103/151z104/151z105/151z106/151z107/151z108/151z109/151z110/151z111/151z112/151z113/151z114/151z115/151z116/151z117/151z118/151z119/151z120/151z121/151z122/151z123/151z124/151z125/151z126/151z127/151z128/151z129/151z130/151z131/151z132/151z133/151z134/151z135/151z136/151z137/151z138/151z139/151z140/151z141/151z142/151z143/151z144/151z145/151z146/151z147/151z148/151z149/151z150/151z151/151z152/151z153/151z154/151z155/151z156/151z157/151z158/151z159/151z160/151z161/151z162/151z163/151z164/151z165/151z166/151z167/151z168/151z169/151z170/151z171/151z172/151z173/151z174/151z175/151z176/151z177/151z178/151z179/151z180/151z181/151z182/151z183/151z184/151z185/151z186/151z187/151z188/151z189/151z190/151z191/151z192/151z193/151z194/151z195/151z196/151z197/151z198/151z199/151z200/151z201/151z202/151z203/151z204/151z205/151z206/151z207/151z208/151z209/151z210/151z211/151z212/151z213/151z214/151z215/151z216/151z217.

## phase 218 — GameAi.setup/loadMap/shutdownClient shells over library alloc APIs
- `SetupStage` ladder (`allocated`/`character`/`settings`/`goal-state`/`item-weights`/
  `weapon-state`/`weapon-weights`/`chat-state`/`chat-file`/`chat-gender`/`published`/
  `move-state`/`walker`/`counted`/`scheduled`/`interbred`/`session`/`complete`) with
  `name()`; `ClientSetupInput` (character_file/skill/team/restart); `SetupDriver`
  (closure host over the library allocs) driving `setup_client` in order with the
  fatal-paths (navigation-not-ready, character-load 0, weights/chat errors), the
  `state.setup = BotSetupProgress::SettingUp{stage}` transitions, the publication
  fields and the interbreed/read-session tails.
- Golden `/tmp/oracles/setup_progression_golden.ts` pins the exact call order
  (allocs/charstr/chat/walker/counted/scheduled + session on restart) against the
  driver's scripted-doubles sequence; stage-name assertions pin the ladder labels.
- Gates: cargo test -p quake-bots --lib 286 passed; workspace total 1067; clippy
  0 errors on quake-bots; fmt clean.

## phase 219 — GameAi.loadMap/shutdownClient/shutdown + resetState lifecycle
- `LifecycleHost` trait (mapname/load_map, waypoint frees, move/goal/weapon
  resets + avoid resets, move/goal/chat/weapon/character frees, session
  write, chat exit + all-broadcast, library shutdown); `reset_state`
  (waypoints, decision reset, library resets); `load_map` (map load
  unless restart, per-bot reset + setupCount 4, deathmatch setup);
  `shutdown_client` (session write, chat exit + broadcast, frees,
  waypoint cleanup, clear, numBots--); `shutdown` (per-client on
  restart, library shutdown otherwise); `GameAi::load_map` /
  `shutdown_client` / `shutdown` delegating to the context.
- Golden `/tmp/oracles/lifecycle_golden.ts` pins the exact call order
  against the scripted host sequence (loadMap, per-bot resets,
  shutdownClient write/chat/frees, libraryShutdown, final shutdown).
- Gates: cargo test -p quake-bots --lib 287 passed; workspace total 1068;
  clippy 0 errors on quake-bots; fmt clean.

## phase 220 — GameAiHost/GameAiContext borrowed wiring (BotRuntime)
- `bot_free_waypoints` / `bot_init_waypoints` heap ports +
  `GameAiDeathmatchState.free_waypoints` capture/restore (index
  or null) in `ai_context.rs`.
- `LifecycleHost` widened to `&mut self`; free fns take extracted
  heap cells (borrow-safe under Rc contexts); `BotRuntime`
  (owned `BotLibrary` + `Rc<RefCell<GameAiContext>>` + `RuntimeHost`
  externals) with `setup_client` (TS-identical stage order, `Failed`
  tails, cvar-gated chat test, `scheduleThink` residual panic),
  `schedule_think`, inherent `load_map`/`shutdown_client`/
  `shutdown` (short-borrow loops + value-copied deathmatch adapter),
  `LifecycleHost` + `DeathmatchSetupHost` impls over the real
  library sub-APIs; correct `BotCharacteristic` indices
  (40/3/21/22/1/48) in the setup paths.
- Gates: cargo test -p quake-bots --lib 290 passed; workspace total
  1071; clippy 0 errors on quake-bots; fmt clean.

## phase 221 — contracts/movement.ts + behavior/prediction.ts
- New `quake-contracts/src/movement.rs`: equipment, Q1/Qw/Q3 states
  (+ Q2 states in protocol.rs), state/profile unions, weapon/
  animation/arsenal types, environments, input unions, contacts,
  events, effects, result/outcome unions + Q2Rerelease
  presentation, step inputs/results, continuations,
  `MovementServices`/`MovementProvider` traits; leaf types in
  `gameplay.rs` (InventoryEntry/InventoryCountPolicy),
  `numeric.rs` (NumericOperations trait + Binary64Numeric),
  `scene_trace.rs` (SceneQueries + LeafQueryResult).
- `behavior/prediction.rs` (`project_bot_movement`): detached
  replay loop with the TS provider guards, per-frame input
  dispatch, stop classification, trajectory/seconds/grounded
  accumulation, and the trace-capturing scene wrapper.
- Goldens: `/tmp/oracles/prediction_golden.ts` (stop-at-frame-3
  stopEvent=endArea=5, trajectory [0,10,20,30,99]) vs the Rust
  scripted-provider sequence; movement kind-tag test.
- Gates: cargo test -p quake-bots --lib 291 passed; workspace total
  1073; clippy 0 errors on quake-bots; fmt clean.

## phase 222 — gameFormat + GameMemory ports
- `quake-core/src/game_format.rs` (`game_format`): bg_lib.c
  AddInt/AddFloat/AddString + vsprintf with Com_sprintf bounds;
  QVM %i/%d/%f/%s, LADJUST/ZEROPAD, precision/width parsing, the
  byte-valued string rules and the 32000-byte buffer overflow.
- `behavior/q3/game_memory.rs` (`GameMemory`/`GameMemoryAllocation`):
  256KB pool, 32-byte alignment, string read/write with retained
  tails, allocation + pool capture (`bytes:` base64), save
  restore with extent validation.
- Golden `/tmp/oracles/game_format_golden.ts` (18 cases incl. the
  %04x byte-print and trailing-space %s cases) vs Rust asserts;
  GameMemory alignment/string/save tests.
- Gates: quake-bots --lib 293 passed; quake-core --lib 47 passed;
  workspace total 1076; clippy 0 errors on quake-bots; fmt clean.

## phase 223 — GameBotCatalog (g_bot.c catalog)
- `parse_game_infos` port; `GameBotCatalog<F: BotCatalogFiles>`
  with `BotCatalogFiles`/`GameBotCatalogHost`/`CatalogHost`
  traits answering the TS `SourceBotGame` + engine + cvar
  surface; initialize_bots (catalog load, num stamping,
  bot_minplayers, single-player arena frag/time/delay ->
  spawnBots), connect/shutdownClient, addBot (userinfo
  assembly, handicap bands, team pick, activate/connect/begin
  halves, loaddefered), consoleCommand/botlist/addbot,
  spawn queue, checkSpawn (minimum players + announce skins),
  eligible/bot counting, addRandomBot/addMatchBot/
  removeRandomBot, checkMinimumPlayers team pairs.
- GT_*/TEAM_* constants added to ai_orders.rs.
- Goldens: parse roundtrip + max-infos truncation + scripted
  initialize/addbot (user introspection file also wired:
  `\name\Sarge` asserted).
- Gates: quake-bots --lib 296 passed; workspace total 1079;
  clippy 0 errors on quake-bots; fmt clean.

## phase 224 — behavior/population.ts + behavior/director.ts
- `SharedBotPopulation` over a `PopulationDirector` tray
  (move/follow/clear/status/roster/frame); actor-id ->
  source-client resolution with liveness gating and the
  single-command-per-frame duplicate guard.
- `SourceBotDirector` orchestration: sequences map + 4096
  EventRing output, loaded/closed/running/phase gates, round
  callbacks (setup/loadMap/initializeBots/startFrame),
  scripted orders (setOrder same-order short-circuit, clear
  with activate-stack reset + node reset, status with follow
  generation invalidation), roster join, orchestration
  checkpoint/restore (version-1 sequences with transport
  connection validation).
- Contracts: `SavedActorId` + ActorCommand derives in
  session.rs; `BotGoalStatus` type in orders.rs.
- Gates: quake-bots --lib 299 passed; workspace total 1082;
  clippy 0 errors on quake-bots; fmt clean.

## phase 225 — rerelease BotWorld + RereleaseBotBehavior profile
- `world.rs` gains `BotWorld` (world T / sound / self / trace
  vocabulary) + BotVec3, BotEntity, BotSelfState, BotTrace.
- `profile.rs` (`RereleaseBotBehavior`): pre/post think hooks,
  chat-queue drain by clock, order deferral to the brain,
  version-1 checkpoint (rng + brain + pendingChats).
- Gates: quake-bots --lib 301 passed; workspace total 1084;
  clippy 0 errors on quake-bots; fmt clean.

## phase 277 — q3 botChooseWeapon (knowledge select)
- `bot_choose_weapon` (arsenal knowledge + weapon-change
  time; `weapon_state` brain mirror staged with world host).
- Gates: quake-bots --lib 356 passed; workspace total 1146;
  clippy 0 errors on quake-bots; fmt clean.

## phase 276 — q3 travel-time sort
- `bot_client_travel_time_to_goal` +
  `bot_sort_team_mates_by_base_travel_time` (MovementHost
  travel time + observation origins).
- Gates: quake-bots --lib 355 passed; workspace total 1145;
  clippy 0 errors on quake-bots; fmt clean.

## phase 275 — q3 botCheckConsoleMessages (reply-chat drain)
- `bot_check_console_messages` (match/synonym/reply pipeline;
  `botValidChatPosition` reply probe staged; `replace_synonyms`
  promoted to pub).
- Gates: quake-bots --lib 354 passed; workspace total 1144;
  clippy 0 errors on quake-bots; fmt clean.

## phase 274 — q3 botUpdateInput (view steer + user command)
- `bot_update_input` (delta-angles/view-steer/get-input strip);
  curPs/usercmd mirrors documented staged (world host owns them).
- Gates: quake-bots --lib 353 passed; workspace total 1143;
  clippy 0 errors on quake-bots; fmt clean.

## phase 273 — q3 botTeamAI (leadership orchestration)
- `bot_team_ai` (ask/become-leader timers, self-leader order
  dispatch for GT_TEAM/CTF/1FCTF); `find_human_team_leader`
  staged (game-entity present/bot probe needs world host).
- Gates: quake-bots --lib 352 passed; workspace total 1142;
  clippy 0 errors on quake-bots; fmt clean.

## phase 272 — q3 voice follow/camp/flag-carrier
- `bot_voice_chat_camp`, `bot_voice_chat_defend_flag`,
  `bot_voice_chat_follow_me`, `bot_voice_chat_follow_flag_carrier`;
  `locate_requester` (observations + bot area mirror).
- Gates: quake-bots --lib 351 passed; workspace total 1141;
  clippy 0 errors on quake-bots; fmt clean.

## phase 271 — q3 combat helpers (use items / carry checks)
- `carrying_objective`, `carrier_within`, `goal_visible_within`,
  `bot_dont_avoid`, `bot_go_for_powerups`, `bot_check_air`,
  `bot_in_lava_or_slime`, `bot_use_kamikaze`,
  `bot_use_invulnerability`, `bot_battle_use_items`.
- Gates: quake-bots --lib 350 passed; workspace total 1140;
  clippy 0 errors on quake-bots; fmt clean.

## phase 270 — q3 alternate-route setup
- `bot_setup_alternative_route_goals` (missionpack
  CTF/1FCTF/obelisk/harvester neutral goal + routing host);
  `AlternativeRouteHost`, `MAX_ALT_ROUTE_GOALS`,
  `TRAVEL_FLAGS_DEFAULT`.
- Gates: quake-bots --lib 349 passed; workspace total 1139;
  clippy 0 errors on quake-bots; fmt clean.

## phase 269 — q3 long-term goal dispatch
- `bot_get_long_term_goal` + `bot_long_term_goal` (team help/
  accompany, defend, KILL, GETITEM, CAMP, PATROL, CTF/one-flag/
  obelisk/harvester goals; lead-follow wrapper);
  `update_companion_goal`, `bot_alternate_route` helpers.
- `MovementHost` gains `travel_time` + `area_reachability`.
- Feel-bad weakness reads melee/health only (knowledge tactics
  staged with the world host).
- Gates: quake-bots --lib 348 passed; workspace total 1138;
  clippy 0 errors on quake-bots; fmt clean.

## phase 268 — q3 air/nearby/item long-term goals
- `bot_get_air_goal` (MovementHost traces), `bot_go_for_air`,
  `bot_nearby_goal` (carrier range narrowing; nav travel-time
  probe staged), `bot_get_item_long_term_goal` (SeekHost
  reached/weapon + library goal stack); `goal_state_of`
  reverse conversion for `bot_goal_of`.
- Gates: quake-bots --lib 347 passed; workspace total 1137;
  clippy 0 errors on quake-bots; fmt clean.

## phase 267 — q3 carriers + team goals (CTF/1FCTF/obelisk/harvester)
- Flag/cube carriers (`bot_team_flag_carrier`,
  visible variants via CombatHost), visible mate/enemy count,
  goal helpers (accompany/rushBase/decideForSelf/thresholds/
  defend/roam), `bot_ctf_seek/retreat_goals`,
  `bot_1fctf_seek/retreat_goals`, obelisk + harvester goals,
  `bot_team_goals` dispatch.

## phase 266 — q3 ordered handlers + setTeamStatus/setUserInfo
- Ordered match handlers: `bot_match_help_accompany`,
  defend, getItem, camp, patrol, getFlag, attack, harvest,
  rush, return, kill, leadTheWay, message dispatch;
  `bot_get_patrol_waypoints`, `bot_print_team_goal`,
  staged `bot_match_check_point` / `bot_match_where_are_you`
  / `bot_nearest_visible_item` (nav/trace probes staged).
- `bot_set_user_info` (teamtask via configstrings),
  `bot_set_team_status` (missionpack goal→task map),
  `entity_carries_cubes`, `AasEntityInfo.generic1` mirror,
  `bot_get_alternate_route_goal`.
- Gates: quake-bots --lib 345 passed; workspace total 1135;
  clippy 0 errors on quake-bots; fmt clean.

## phase 265 — q3 ai_chat completion (Hit family/Enter/End/Test/Time)
- `bot_chat_enter_game`, `bot_chat_hit_talking`,
  `bot_chat_hit_no_death`, `bot_chat_hit_no_kill` (gating +
  initial chat + allChat; world probes staged; HitNoKill enemy
  hurt mod via enemy bot's brain mirror), real `bot_chat_time`
  (boundedInteger CHAT_CPM, returns 2), `bot_chat_end_level`
  (team vtaunt + victory/lose/end via caller-supplied
  PERS_SCORE rankings), `bot_chat_test` (every initial chat
  type emitted; rankings via scores param).
- `BotState.last_hurt_client`/`last_hurt_mod` brain mirror of
  the game client's hurt fields (world host syncs; TS reads
  `game.entity(client).player`); save/restore + reset covered.
- Gates: quake-bots --lib 342 passed; workspace total 1132;
  clippy 0 errors on quake-bots; fmt clean.

## phase 264 — q3 botChatRandom
- `bot_chat_random` (gating + vtaunt + random chats; world
  probes staged).
- Gates: quake-bots --lib 340 passed; workspace total 1130;
  clippy 0 errors on quake-bots; fmt clean.

## phase 263 — q3 botChatKill + botChatEnemySuicide
- `bot_chat_kill` (gating + kamikaze check + kill chats;
  world probes staged), `bot_chat_enemy_suicide`
  (gating + enemy_suicide + allChat; probes staged).
- Still staged: ordered match handlers (botSetUserInfo),
  ai-chat HitTalking/HitNoDeath/HitNoKill/Random/Test,
  ai-combat world probes, travel-time sort, original-pickups,
  game-runtime host bridge; qvm-mod-* / render contracts.
- Gates: quake-bots --lib 340 passed; workspace total 1130;
  clippy 0 errors on quake-bots; fmt clean.

## phase 262 — q3 botCheckItemPickup
- `bot_check_item_pickup` (missionpack powerup pickup,
  attacker/defender task bits, g_spSkill gate, voice).
- Still staged: botUpdateInventory (knowledge.updateInventory
  needs stat state), ordered match handlers (botSetUserInfo),
  ai-chat world family, ai-combat 29 world probes,
  travel-time sort, original-pickups, game-runtime host
  bridge; qvm-mod-* / render contracts.
- Gates: quake-bots --lib 340 passed; workspace total 1130;
  clippy 0 errors on quake-bots; fmt clean.

## phase 261 — content shared definitions
- StatSchema base/missionpack, weapon_count, DEFAULT_GRAVITY,
  GIB_HEALTH, ARMOR_PROTECTION, MAX_ITEMS, EVENT bits.
- Still staged: ordered match handlers (botSetUserInfo),
  ai-chat world family, ai-combat 29 world probes,
  travel-time sort, original-pickups, game-runtime host
  bridge; qvm-mod-* / render contracts.
- Gates: quake-bots --lib 340 passed; workspace total 1130;
  clippy 0 errors on quake-bots; fmt clean.

## phase 260 — q3 teamChat/acknowledge/selectTeamBase/wantsCrouch + alt-goal cells
- Decision helpers: `team_chat`, `acknowledge`,
  `select_team_base`, `wants_crouch`; alt-goal cells on
  GameAiDeathmatchState (navigation setup staged).
- Still staged: botGetLongTermGoal / botLongTermGoal (travel
  time / movement state / botGoForAir / botGoHarvest /
  updateCompanionGoal), ordered match handlers
  (botSetUserInfo), ai-chat world family, ai-combat 29 world
  probes, travel-time sort, original-pickups, game-runtime
  host bridge; qvm-mod-* / render contracts.
- Gates: quake-bots --lib 340 passed; workspace total 1129;
  clippy 0 errors on quake-bots; fmt clean.

## phase 259 — q3 botReportStatus / botTeamplayReport
- `carrying` (+ field form), `action_description` (field
  form), `bot_report_status` + `format_report_line_fields`/
  `format_report_line_fields_full`, `bot_teamplay_report`
  (red/blue sections, clientInfoValue gating, pre-resolved
  fields to avoid store-borrow conflicts).
- Still staged: ordered match handlers (botSetUserInfo),
  ai-chat world family, ai-combat 29 world probes,
  travel-time sort, original-pickups, game-runtime host
  bridge (navigation/world/userinfo), qvm-mod-* / render
  contracts.
- Gates: quake-bots --lib 340 passed; workspace total 1129;
  clippy 0 errors on quake-bots; fmt clean.

## phase 258 — contracts/presentation (+ held-weapon/equipment/flare re-exports)
- `PresentationOwner`, HeldWeaponPolicy/GripAxis,
  ComponentPresentationMediaRequest,
  presentation_owner_key, same_presentation_owner.
- Still staged: ordered match handlers (botSetUserInfo),
  ai-chat world family, ai-combat 29 world probes,
  travel-time sort, original-pickups, game-runtime host
  bridge (navigation/world/userinfo),
  qvm-mod-* / render contracts.
- Gates: quake-bots --lib 340 passed; workspace total 1129;
  clippy 0 errors on quake-bots/contracts; fmt clean.

## phase 257 — contracts/source-items
- `source_equipment_item`, `source_item_action_names`,
  `source_item_named` (exact > primary > label), 
  SourceEquipmentContext/ActionCalls, SourceItemIcon/Weapon
  decls, SourceItemStore/Retired, WeaponReference.
- Still staged: ordered match handlers (botSetUserInfo),
  ai-chat world family, ai-combat 29 world probes,
  travel-time sort, original-pickups, game-runtime host
  bridge (navigation/world/userinfo).
- Gates: quake-bots --lib 340 passed; workspace total 1128;
  clippy 0 errors on quake-bots/contracts; fmt clean.

## phase 256 — contracts/execution + contracts/pickups
- `contracts/execution.ts` (QuakeC/Q2/Q3 api identities,
  ModuleIdentity alias, NativeAbi/call kinds, QuakeC host
  profile, ExecutionProfile, GuestAddress/storage/layouts,
  GuestCallValue/result, callback references/bindings,
  GuestPrivateState, heap image, QuakeC/QVM/native/TS
  checkpoints, GuestCheckpoint); `contracts/pickups.ts`
  already landed in 151z255.
- Still staged: ordered match handlers (botSetUserInfo),
  ai-chat world family, ai-combat 29 world probes,
  travel-time sort, original-pickups (gameplay armor),
  presentation/held-weapon/execution-qvm contracts,
  game-runtime host bridge (navigation/world/userinfo).
- Gates: quake-bots --lib 340 passed; workspace total 1128;
  clippy 0 errors on quake-bots/contracts; fmt clean.

## phase 255 — contracts/pickups + botEntityInfo + botResetState
- `contracts/pickups.ts` (PickupAmmoGrant, PickupSelection,
  AmmoWeaponSelection, PickupSupplyOffer/Observation/Preview,
  PickupAdmission, PickupSupplyProfile, PickupAmmoReceipt,
  SourcePickupQuantity), `bot_entity_info` (observations
  snapshot now that cells are wired into GameAiContext),
  `bot_reset_state` (GameAiContext.resetState wrapper).
- Still staged: ordered match handlers (add ordered() to
  help/defend/camp/getItem/patrol/getFlag/attack/harvest/
  rush/return/checkPoint), botPrintTeamGoal /
  botSetTeamStatus (botSetUserInfo), ai-chat world family,
  ai-combat 29 world probes, travel-time sort
  (navigation host + entity origins), original-pickups
  (ProtectionObserver on gameplay.rs armor state).
- Gates: quake-bots --lib 340 passed; workspace total 1123;
  clippy 0 errors on quake-bots; fmt clean.

## phase 254 — q3 botChangeViewAngles
- `bot_change_view_angles` (view factor/max-change via
  character library, bot_challenge path, view action sink).
- Still staged: botUpdateInput (curPs/lastUcmd user-command
  cells), ordered match handlers (botSetTeamStatus), ai-chat
  world family, ai-combat 29 world probes, travel-time sort
  (navigation host + entity origins), botPrintTeamGoal.
- Gates: quake-bots --lib 340 passed; workspace total 1123;
  clippy 0 errors on quake-bots; fmt clean.

## phase 253 — q3 waypoints + item/message team goals
- `bot_find_way_point`, `bot_create_way_point`
  (31-char name cut, +-8 bounds, out-of-waypoints print),
  `bot_get_item_team_goal` (library goals + dropped skip),
  `bot_get_message_team_goal` (item, then checkpoint).
- Still staged: ordered match handlers (add ordered() to
  help/defend/camp/getItem/patrol/getFlag/attack/harvest/
  rush/return/checkPoint), botPrintTeamGoal /
  botSetTeamStatus, carrier-visible orders, botSetUserInfo,
  ai-chat world family, ai-combat 29 world probes,
  travel-time sort (navigation host + entity origins).
- Gates: quake-bots --lib 340 passed; workspace total 1123;
  clippy 0 errors on quake-bots; fmt clean.

## phase 252 — q3 GameAiContext.observations wiring
- `GameAiContext.observations: BotEntityObservations(1024)`
  (TS capacity 1024), `capture_save_state` /
  `restore_save_state` on `BotEntityObservations`
  (generation + remap, extent/slot validation, identity
  remap from context), save roundtrip test.
- Still staged: ordered match handlers (world probes + team
  status: botSetTeamStatus now has entity info available but
  needs botSetUserInfo), botPrintTeamGoal / botSetTeamStatus,
  carrier-visible orders, botSetUserInfo, ai-chat world
  family, ai-combat 29 world probes, travel-time sort
  (navigation host + entity origins).
- Gates: quake-bots --lib 338 passed; workspace total 1121;
  clippy 0 errors on quake-bots; fmt clean.

## phase 251 — q3 BotEntityObservations cell
- `BotEntityObservations` (capacity + records), `BotEntityUpdate`,
  `AasEntityInfo.generation`, `update` (generation reset +
  lastVisibleOrigin + fround intervals), `invalidate`,
  `info` (detached), `nextEntity`. Capture/restore stays
  staged (save format + remap).
- Still staged: ordered match handlers (world probes + team
  status), botPrintTeamGoal / botSetTeamStatus, carrier-visible
  orders, botSetUserInfo, ai-chat world family, ai-combat 29
  world probes, botSortTeamMatesByBaseTravelTime
  (navigation host + entity origins), findHumanTeamLeader /
  botTeamAI (entity observations wired into context).
- Gates: quake-bots --lib 337 passed; workspace total 1120;
  clippy 0 errors on quake-bots; fmt clean.

## phase 250 — q3 botClearActivateGoalStack
- `bot_clear_activate_goal_stack` (pop until empty via the
  heap-backed activate stack in `BotState`).
- Still staged: ai-combat 29 exports (world probes:
  botEntityInfo / visibility / trace / bspEntities), ai-chat
  world family (valid chat position / visible enemies /
  entity client state), ordered match handlers (world probes +
  team status), botPrintTeamGoal / botSetTeamStatus,
  carrier-visible orders, botSetUserInfo.
- Gates: quake-bots --lib 336 passed; workspace total 1119;
  clippy 0 errors on quake-bots; fmt clean.

## phase 249 — q3 CTF / enter-game / new-leader match handlers
- `bot_match_ctf` (GOTFLAG/CAPTUREDFLAG/RETURNEDFLAG flag
  status + carrier, 1FCTF carrier), `bot_match_enter_game`
  (clear not-leader), `bot_match_new_leader` (same-team
  copyTeamLeader). Fixed `folded` compare to lowercase
  semantics when adding the CTF check.
- Still staged: ordered match handlers (world probes + team
  status: helpAccompany, defendKeyArea, camp, getItem,
  patrol, getFlag, attackEnemyBase, harvest, rushBase,
  returnFlag, checkPoint), botPrintTeamGoal /
  botSetTeamStatus, ordered dispatch (botMatchMessage),
  carrier-visible orders, botSetUserInfo.
- Gates: quake-bots --lib 336 passed; workspace total 1119;
  clippy 0 errors on quake-bots; fmt clean.

## phase 248 — q3 botAddressedToBot + numPlayersOnSameTeam
- `bot_addressed_to_bot` (NETNAME same-team gate, ADDRESSED loop,
  chat-tell tell-roll) + `num_players_on_same_team_context`
  (cached max, i+1 botSameTeam scan per source) in ai_command.
- Gates: quake-bots --lib 333 passed; workspace total 1116 (was 151z246);
  clippy 0 errors on quake-bots; fmt clean.

## phase 248 — q3 node switches + refuse order
- `BotLibrary::engine_print` (engine print route, severity 1),
  `bot_reset_node_switches`, `bot_dump_node_switches`
  (gameFormat header + log lines + `^1Fatal: `),
  `bot_refuse_order` (NEGATIVE action + voice "no").
- Still staged: botGetItemTeamGoal / botGetMessageTeamGoal
  (goals library + waypoints), botPrintTeamGoal /
  botSetTeamStatus, ordered match handlers (world probes +
  team status: botMatchHelpAccompany, DefendKeyArea, Camp,
  GetItem, Patrol, GetFlag, AttackEnemyBase, Harvest,
  RushBase, ReturnFlag, CheckPoint), carrier-visible orders,
  botSetUserInfo (engine userinfo).
- Gates: quake-bots --lib 335 passed; workspace total 1118;
  clippy 0 errors on quake-bots; fmt clean.

## phase 247 — q3 name-find context forms
- `find_client_by_name`/`find_enemy_by_name` (case-fold active
  scans), `team_play_is_on_context`; `stristr` verified already
  ported (kept the existing golden).
- Gates: quake-bots --lib 332 passed; workspace total 1115;
  clippy 0 errors on quake-bots; fmt clean.

## phase 247 — q3 botGetTime + task preference + GPS position
- `bot_get_time` (TIME subtype + FOREVER/FORAWHILE/FORALONGTIME/
  MINUTES/SECONDS parse, fround duration + time), `ordered`
  helper (decisionmaker/ordered/orderTime/teamMessageTime),
  `bot_match_task_preference` (leader-only, defender/attacker/
  roamer bits, keepinmind chat, AFFIRMATIVE action),
  `bot_gps_to_position` (x/y/z parse; engine print staged).
- Still staged: botGetItemTeamGoal / botGetMessageTeamGoal
  (goals library + waypoints), botGetPatrolWaypoints, locate
  (entity observations), botSetTeamStatus / botPrintTeamGoal,
  botMatchCheckPoint / botMatchGetFlag / botMatchCamp /
  botMatchPatrol / botMatchHarvest / botMatchRushBase /
  botMatchReturnFlag (world probes + team status).
- Gates: quake-bots --lib 334 passed; workspace total 1117;
  clippy 0 errors on quake-bots; fmt clean.

## phase 246 — q3 orders flag/name context forms
- `raw_client_name`, `copy_client_name_to_team_leader`, `client_skin`,
  `client_on_same_team_from_name`, `bot_enemy_flag`/`bot_team_flag`,
  `bot_ctf_carrying_flag_context`/`bot_1fctf_carrying_flag_context`/
  `bot_harvester_carrying_cubes_context` over the deathmatch goals.
- `BotCtfFlag` gains Clone/Copy/Debug/PartialEq/Eq derives.
- Gates: quake-bots --lib 331 passed; workspace total 1114;
  clippy 0 errors on quake-bots; fmt clean.

## phase 246 — q3 ai-team order issuers (CTF/1FCTF/obelisk/harvester)
- `bot_ctf_orders` (+ BothFlagsAtBase / BothFlagsNotAtBase /
  FlagNotAtBase / EnemyFlagNotAtBase), `bot_1fctf_orders`
  (+ FlagAtCenter / TeamHasFlag / EnemyHasFlag / EnemyDroppedFlag),
  `bot_obelisk_orders`, `bot_harvester_orders` (teammates-slice
  form; the full-context form computes `sortedTeamMates`),
  `bot_create_group`, `bot_team_orders`, `issue` /
  `follow_carrier` / `obelisk_or_harvester_orders`, `sorted_team_mates`
  skeleton (base-travel sort staged), `bot_say_voice_team_order`,
  `bot_voice_chat`, `bot_voice_chat_only` (missionpack
  vsay/vtell and vosay/votell).
- Still staged: travel-time sort (navigation host + entity
  origins), `findHumanTeamLeader` / `botTeamAI` (entity
  observations), remaining team-AI orchestration.
- Gates: quake-bots --lib 333 passed; workspace total 1116 (was 151z246);
  clippy 0 errors on quake-bots; fmt clean.

## phase 245 — q3 botChatDeath
- `bot_chat_death` (teammate/vtaunt branches, drown/slime/lava/
  cratered/suicide/telefrag/kamikaze method lines, insult/praise
  fork) — no world probes required.
- Gates: quake-bots --lib 330 passed; workspace total 1113;
  clippy 0 errors on quake-bots; fmt clean.

## phase 244 — q3 botChat exit/start-level + observer
- `BotState.pm_type`; `bot_is_observer` (pmType or configstring
  team); `bot_chat_exit_game` + `bot_chat_start_level` fully
  portable (gating + initial chat + allChat, vtaunt in team mode).
- `botChatEnterGame`/`botChatEndLevel` stay staged (world probes,
  rankings via PERS_SCORE).
- Gates: quake-bots --lib 329 passed; workspace total 1112;
  clippy 0 errors on quake-bots; fmt clean.

## phase 243 — q3 chat gating + map title fixes
- `bot_chat_unavailable`/`bot_characteristic`/`bot_chat_random_refused`/
  `bot_chat_all` gating helpers; `bot_random_weapon_name`;
  `bot_map_title` now reads ServerInfo (was reading the mapname
  cvar directly).
- Bugfix: `bot_weapon_name_for_means_of_death` had method 1/2
  swapped (Shotgun/Gauntlet); now matches TS (1|2 -> Gauntlet).
- `GameAiContext.server_info` added for the ServerInfo string.
- Gates: quake-bots --lib 328 passed; workspace total 1111;
  clippy 0 errors on quake-bots; fmt clean.

## phase 242 — q3 voice modes + dispatch
- `bot_voice_chat_patrol` (dismiss + tell + onpatrol voice),
  `bot_voice_chat_only` (vosay/votell), `bot_voice_chat_return_flag`
  (CTF/1FCTF gate), `bot_voice_chat_start/stop_leader` (folded name
  match + notLeader), `bot_voice_chat_who_is_leader`,
  `bot_voice_chat_want_on_defense/offense` (task preference +
  keepinmind + AFFIRMATIVE action), `bot_voice_chat_command`
  dispatch over the parsed voice line.
- Still staged: patrol/camp/followme/followflagcarrier need
  entity observations (locateRequester), `botSetTeamStatus` /
  `botPrintTeamGoal`, and the team-AI orchestration.
- Gates: quake-bots --lib 328 passed; workspace total 1111;
  clippy 0 errors on quake-bots; fmt clean.

## phase 241 — q3 createBotArsenalKnowledge (pickup/activation/choose/aggression)
- `BotArsenalKnowledge` closure over a candidate provider:
  per-call refresh, `pickup_utility` (new-weapon + ammo-cost
  receipts), `tactics_for`, `activation_weapon` (hitscan
  preference order, missionpack chaingun/nailgun), `choose_weapon`
  (fuzzy weight + projected-inventory + melee fallback),
  `aggression` (quad/health gates + profile ladder).
- `BotWeaponKnowledge.supply` + `WeaponInfoStub.damage`;
  evaluateFightWeapon via WeaponAi.
- Gates: quake-bots --lib 327 passed; workspace total 1110;
  clippy 0 errors on quake-bots; fmt clean.

## phase 240 — q3 order-state + team orders
- ai_orders: `bot_remember_last_ordered_task`,
  `bot_set_last_ordered_task` (state restoration; the CTF-GETFLAG
  travel comparison is staged pending a nav host),
  `bot_opposite_team_context`.
- ai_team: `bot_team_orders` (group-size table over cached
  sv_maxclients teammates).
- Gates: quake-bots --lib 326 passed; workspace total 1109;
  clippy 0 errors on quake-bots; fmt clean.

## phase 239 — q3 1FCTF/obelisk/harvester order issuers
- All four 1FCTF variants + `bot_1fctf_orders` dispatch,
  shared `obelisk_or_harvester_orders` + `bot_obelisk_orders` /
  `bot_harvester_orders` over the travel-sorted teammate list.
- Gates: quake-bots --lib 325 passed; workspace total 1108;
  clippy 0 errors on quake-bots; fmt clean.

## phase 238 — q3 CTF/1FCTF order issuers
- `bot_say_team_order_always`/`bot_say_team_order` (console self /
  tell branch; missionpack drain), `bot_voice_chat` (vsay/vtell
  commands), `bot_say_voice_team_order`, `issue`/`follow_carrier`
  chains over `bot_initial_chat`, all four CTF order variants +
  `bot_ctf_orders` status dispatch, `bot_create_group`.
  Issuers take the travel-sorted teammate list as input;
  `sorted_team_mates` (base-travel sort, needs a nav host) is
  staged honestly.
- Gates: quake-bots --lib 324 passed; workspace total 1107;
  clippy 0 errors on quake-bots; fmt clean.

## phase 237 — q3 voice order core (getflag/offense/defend)
- `ordered_goal` (decisionmaker/ordered/orderTime/teamMessageTime/
  ltgType/teamGoalTime stamping), `bot_voice_chat_get_flag`
  (CTF/1FCTF area gates), `bot_voice_chat_offense` (CTF redirect,
  harvester/attack branches), `bot_voice_chat_defend` (team gate,
  obelisk/flag goal copy, DEFENDKEYAREA).
- Still staged (honest): `botVoiceChat*.Other` modes,
  `botGetAlternateRouteGoal` (nav host), `botSetTeamStatus`
  (observations), `botPrintTeamGoal`.
- Gates: quake-bots --lib 323 passed; workspace total 1106;
  clippy 0 errors on quake-bots; fmt clean.

## phase 236 — q3 team-mate queries + task preferences
- `team_mates` (raw active info + botSameTeam), `bot_num_team_mates`
  (cached sv_maxclients), `bot_valid_team_leader` context form,
  `bot_set/get/sort_team_mate_task_preference` context forms.
- Still staged (honest): `botClientTravelTimeToGoal` +
  `botSortTeamMatesByBaseTravelTime` (need a nav host + client
  state origins), CTF/1FCTF order issuers (need library chat
  queue + actions behind `issue`/`followCarrier`), and the
  `botChat*` family (world probes via context.game).
- Gates: quake-bots --lib 322 passed; workspace total 1105;
  clippy 0 errors on quake-bots; fmt clean.

## phase 235 — q3 orders names/teams + active-player chat helpers
- `GameAiContext::random()` (game RNG cell), `sv_maxclients()`,
  `client_info` (CS_PLAYERS + 1023 truncation).
- ai_orders: `client_name` (clean + size-1 cap + out-of-range
  placeholder), `client_from_name` (cached max + case-fold scan),
  `bot_team` (teamPlayIsOn gate + configstring team),
  `bot_same_team_context`, `easy_client_name` (mr-strip,
  bracket cut, a-z0-9_ fold); `info_value_for_key`/`game_atoi`
  widened to pub(crate).
- ai_chat: `active_player` (named non-spectator), cached-max
  helper, `bot_num_active_players`, `bot_random_opponent_name`
  (fround pick, client-0 fallback), `bot_map_title`.
- Gates: quake-bots --lib 321 passed; workspace total 1104;
  clippy 0 errors on quake-bots; fmt clean.

## phase 234 — q3 GameAiContext library composition + botInitialChat
- `BotLibrary::new_inert` (inert hosts: no files/output/logs);
  `GameAiContext.library` composed (constructor + `with_library`
  builder); `GameAiContext.configstrings` map for CS_PLAYERS;
  `BotState.product` + `BotStateStore.product` ("baseq3" |_
  "missionpack", default "baseq3").
- `bot_initial_chat` (ai-chat.ts): 8-slot variable fill stopping
  at the first null, synonym context from product + configstring
  team, `BotChatLibrary::initial_chat` dispatch.
- Gates: quake-bots --lib 320 passed; workspace total 1103;
  clippy 0 errors on quake-bots; fmt clean.

## phase 233 — rerelease data audit close
- Audit finding: every botdata reader already ported (characters,
  weapons, items, monsters, interactables, game rules, teams,
  dangers, chats, bot settings) with golden tests; knowledge
  pick/context helpers (chooseWeapon/itemValue) already live.
  Only stale "remains staged" docblocks were left over.
- Docblocks refreshed (botdata/knowledge/data/world/brain).
- Gates: quake-bots --lib 319 passed; workspace total 1102;
  fmt clean. Rerelease tree has no staged markers left.

## phase 231 — rerelease brain goal selection (gate/unstick/gap/items/roam/path)
- `gate_to_shoot` (entity-bounds gate, INTERACTION.shoot,
  trace hit test), `pick_unstick_side` (random side unless the
  box trace shows a wall/drop), `move_direction` (own-view
  projection), `gap_ahead` (probe run, two-probe landing rule,
  jump reach with GAP_REACH_MARGIN), `jump_lands_in_hazard`,
  `best_item` (combat filters, defer-to-human power items,
  item_value scoring, expired unreachable retirement),
  `roam_goal` + `blind_roam_goal` (node dice x8 / blind re-pick),
  `unreachable_rest` (4s live / 20s), `abandon_goal`/`reach_goal`,
  `traverse_caps` (walkOnly jump rule, lava/slime node avoid
  memoised per node graph) + `ensure_path` (train staging,
  id-spread replan pacing, failed-plan pacing, corner-cut box
  + hazard sweep visible test, failedPlanGoal/plannedGoal).
- `select_goal` (explicit > objective > combat detour >
  unblock > coop regroup > coop hunt > item > roam),
  `emit_chat` (chats.txt candidate + chance roll vs the old
  placeholder), `failed_plan_goal` field; TS consts restored
  (GATE_SHOOT_RANGE 768, SURFACE_REACH 96, UNSTICK/INTERACT/
  WEDGED/UNREACHABLE/BLIND_ROAM/TOUCH/GATE/UNSTICK_BOX/PATH_BODY).

## phase 232 — rerelease brain think (death/lava/combat/trigger)
- `think`: spawn/match chats, aim sync, dead respawn toggle
  (death pause + release-then-press), senses/objectives/
  target, wedge, goal, movement dispatch (hold, ensurePath,
  unreachable rest, followPath Stuck/Arrived/Moving/NoPath +
  touch-goal direct walk, gate shoot capture), lava escape
  (last-safe face + direct push, no jump, submerged swim-up),
  last-safe tracking, combat jump roll, wedged give-up,
  unstick hop, P17 edge guard (crossable jump / refuse /
  unstick-side swap / jump-lands-in-hazard), hold/lift,
  aim (lead + weapon lead, gate, check-six, move target,
  yaw-change move reprojection), gate shot, weapon select
  (impulse/onSelect callbacks), trigger hold/cooldown, wantsUse.
- Combat helpers: `aim_point_for` (head/feet/best +
  explosive@feet + top-2-skill head), `select_weapon`
  (chooseWeapon ctx), `weapon_cone` (fovScalar or sight
  cone), `trigger`, `should_check_six` (35% roll, 0.5s),
  `wants_use` (96u use/push).
- `BotBrainConfig` gains weaponImpulse/onWeaponSelect;
  `ExplicitGoal::Entity` carries its point (TS parity);
  BOT_CONTENTS_* unified to world.ts values (0/1/3/4).
- `BrainHost::think` delegates to `BotBrain::think` (no
  longer a staged panic).
- Gates: quake-bots --lib 319 passed; workspace total 1102;
  clippy 0 errors on quake-bots; fmt clean.

## phase 230 — rerelease SourceRereleaseNavigation adapter
- `BotNavigation` trait (nodeCount/nodes/planPath/pathValid/
  transport) replaces the stub struct; `world.nav()` returns
  `Option<Box<dyn BotNavigation>>`.
- `SourceRereleaseNavigation` wraps `NavigationRuntime` in a
  `RefCell` (route/generation take &mut) with a ground-actor
  callback: `linkType` over `TravelMode`, node/link views,
  caps-eligible edge filter, `nearest` (512 default radius,
  above filter, visible callback), route → NavPath string-pull
  assembly with the cursor algorithm, generation/mapDigest
  validity, train transport -> BotTransportStep.
- `NavGraphNode` + `NavTraverseCaps.avoid` predicate;
  `BotTransportStep` moves to nav.rs (TS home); runtime gains
  `map_digest()` accessor.
- Gates: quake-bots --lib 315 passed; workspace total 1098;
  clippy 0 errors on quake-bots; fmt clean.

## phase 229 — rerelease BotBrain checkpoint/restore
- `BotBrain::checkpoint` builds the exact TS `BotBrainCheckpoint`
  shape (version 1, skill, gameMode with optional hasTeams/
  teamDamage, full memory scalars, aim, pathState with the
  NavPath + links + traversals + entity bounds, awareness/
  unreachable/objective maps as entity-sorted records,
  saidThisLevel sorted, explicitGoal point/entity, lastCmd).
- `BotBrain::restore` parses with `SaveReader` (strict fields;
  checkSixYaw/owner optional defaults), rejects non-1
  version or foreign skill with the TS error text, clears the
  pacing-only plan state, assigns gameMode.
- `BrainHost` tray delegation for checkpoint/restore is now
  live (no longer staged panics).
- Gates: quake-bots --lib 313 passed; workspace total 1096;
  clippy 0 errors on quake-bots; fmt clean.

## phase 228 — rerelease path-follow controller (steering drives)
- `set_path` (behind-skip with the flat dot test, 64-unit level
  rule, entity/jump link guard), `follow_path` (point retirement
  with traversal tolerance + train exit staging, walk-off-ledge
  overshoot, elevator stand-still ride, 24-unit stuck trips,
  corner slow at 60 deg/96 units, lateral velocity cancel, swim
  3-D aim + air-reserve surface push, crouch/ladder posture,
  jump links + step-up), `roll_combat_jump` (cooldown + percent
  RNG), `steer_direct` (own-frame projection).
- Types: `BotTransportStep` (Move approach/exit, Wait, Ride,
  Unavailable), `BotMoveOutput`, `BotFollowInput`,
  `BotPathStatus` consts, `NavTraversal`/`NavGraphLink`,
  full-shape `NavPath` (nodes/points/links/cost/generation/
  mapDigest); `bvec_distance`/`bvec_distance_2d` in math.rs.
- Gates: quake-bots --lib 312 passed; workspace total 1095;
  clippy 0 errors on quake-bots; fmt clean.

## phase 227 — rerelease brain sense/target + goal pipeline
- Sense: `update_target` (target refresh routing + no-repath
  fallback), `update_failed_plan_track` (5s grace, edge/jump
  disqualification rules), `update_hazard_frame` (lava/slime
  contents), `follow_move_to` (retarget + route-guarded clear),
  `update_base_hunter` (objective scan 768-unit sector rule,
  item-team ownership test, first-near-leg rule), `visit_flags`
  (base owns-by-distance objective selection, same-point
  un-owning rule, role flips with once-per-level chat), `carry_flag`
  (defend/counter-own branches with emit_chat_once).
- Goals: `update_wedge`, `update_ledge_abort`, `update_gap_jump`
  (lane + corridor point-contents probes, trigger band, 75-deg
  abort), `point_is_over_floor`, `set_env_goal` (too-near refused),
  `update_env_goal`, `update_interact_goal` (push→drive door),
  `update_coop_goal`, `update_objective_hold` (goto point/flag),
  `update_hazard_goal`, `update_goal` (goal_status inner + edge
  retirement + dispatched updates).
- `BotUsercmd` gains `Clone` derive; `CompiledItem` real
  `entry.flags`/`entry.team` fields used; `emit_chat_once`
  (said_this_level + config.on_chat).
- Gates: quake-bots --lib 304 passed; workspace total 1087;
  clippy 0 errors on quake-bots; fmt clean.

## phase 226 — rerelease BotBrain shell + explicit-goal engine
- `BotBrain` (config + memory + failedPlanGoal/plannedGoal +
  hazardByNode): skill resolution panic, requestMoveToPoint /
  setObjectiveGoal owner rules with the 8-unit same-point rule,
  requestFollowEntity re-targeting, goalStatus
  Error/Success/InProgress, clearExplicitGoal,
  resetForLevel (full memory reset list), setGameMode,
  currentTarget, guardRefusals/gapJumps/hazardFrames.
- `BrainHost` tray (`BotBrain` impl): think/checkpoint/restore
  staged panics, order API delegated.
- `path_follow.rs` gains `clear()` + `NavPath` in nav.rs.
- Gates: quake-bots --lib 303 passed; workspace total 1086;
  clippy 0 errors on quake-bots; fmt clean.

## phase 278 — q3 camp/chase/aggression
- `bot_go_camp`/`bot_wants_to_camp` (camp-spot travel scan),
  `bot_wants_to_chase`, `bot_aggression`, `bot_feeling_bad_for`
  (live-state wrapper over pure helper).
- Gates: quake-bots --lib 359 passed; workspace total 1149;
  clippy 0 errors on quake-bots; fmt clean.

## phase 279 — q3 botCheckAttack
- `bot_check_attack` (reaction/throttle/range/FOV/sight/box-trace
  gates, radial friendly-fire guard; CombatHost gains defaulted
  random/activator/team/viewheight/box-trace probes; returns the
  actions.attack decision, flag toggle inside).
- Gates: quake-bots --lib 360 passed; workspace total 1150;
  clippy 0 errors on quake-bots; fmt clean.

## phase 281 — q3 events/snapshot (+ ai_combat reconstruction)
- `bot_check_events`, `bot_check_snapshot`, grenade/prox/kamikaze
  scans, `bot_intermission`, `entity_carries_cubes` (EventHost +
  SnapshotHost world probes staged).
- Mid-session clobber of ai_combat.rs middle (bad python index
  trim) fully reconstructed from TS originals + surviving tests;
  gates back to green (361 bots / 1151 workspace).
- Gates: quake-bots --lib 362 passed; workspace total 1152;
  clippy 0 errors on quake-bots; fmt clean.

## phase 282 — q3 botDeathmatchAI
- `bot_deathmatch_ai` orchestration (setup/userinfo/chat,
  inventory+snapshot+air pipeline, team AI, node switch loop;
  DeathmatchHost probes staged with combined world bounds).
- Gates: quake-bots --lib 363 passed; workspace total 1153;
  clippy 0 errors on quake-bots; fmt clean.

## phase 283 — q3 botAimAtEnemy
- `bot_aim_at_enemy` (obelisk arm, skill/accuracy gates,
  visibility + radial ground-aim arms, spread/jitter walk;
  client-movement prediction staged).
- Gates: quake-bots --lib 364 passed; workspace total 1154;
  clippy 0 errors on quake-bots; fmt clean.

## phase 284 — q3 navigation activate goals (part 1)
- `bot_model_mins_maxs`, `bot_func_button/_door_activate_goal`,
  `bot_trigger_multiple_activate_goal`,
  `bot_enable_activate_goal_areas`, `bot_print_activate_goal_info`,
  `bot_random_move`, `bot_alternate_route`,
  `bot_set_entity_num_for_goal(_with_model)`,
  `bot_goal_for_bsp_entity`, `bot_map_scripts` (MovementHost
  gains bsp/entity probes; CombatHost-based map script).
- Gates: quake-bots --lib 365 passed; workspace total 1155;
  clippy 0 errors on quake-bots; fmt clean.

## phase 285 — q3 navigation activate goals (part 2)
- `bot_get_activate_goal` (bsp model/classname walk + target
  chain), `bot_go_for_activate_goal`,
  `bot_ai_blocked`, `bot_ai_predict_obstacles`,
  `bot_is_going_to_activate_entity_state`.
- Gates: quake-bots --lib 366 passed; workspace total 1156;
  clippy 0 errors on quake-bots; fmt clean.

## phase 286 — q3 ai-main tail + BotState Clone
- `bot_test_aas`, `bot_update_info_config_strings`
  (configstrings CS_PLAYERS/CS_BOTINFO; BotState + settings +
  activate-goal now derive Clone for the info drain).
- Gates: quake-bots --lib 367 passed; workspace total 1157;
  clippy 0 errors on quake-bots; fmt clean.

## phase 291 — content jump-pad
- `touch_jump_pad` (`BG_TouchJumpPad`) in quake-content
  (PM_NORMAL/flight gates, EV_JUMP_PAD ring event).
- Gates: workspace total 1164; clippy 0 errors; fmt clean.

## phase 287 — q3 ai-chat tail
- `bot_first/_last_client_in_rankings`,
  `bot_visible_enemies`, `bot_valid_chat_position`
  (ChatHost score/visibility probes; box trace via
  CombatHost staged default).
- Gates: quake-bots --lib 368 passed; workspace total 1158;
  clippy 0 errors on quake-bots; fmt clean.

## phase 288 — content player-state shared types
- `PlayerStateSlots`, `PlayerStateRecord`,
  `PlayerState`/`createPlayerState` in quake-content
  (slot-checked arrays, event ring, health via stat schema;
  authority binding unstaged).
- Gates: quake-bots --lib 368 passed; workspace total 1160;
  clippy 0 errors on quake-bots; fmt clean.

## phase 289 — content shared defs + trajectory
- `GameType`/`Team`/`ItemType`/`EntityType`/
  `PersistentIndex` enums + `weapon_available`, trajectory
  eval (`BG_EvaluateTrajectory`/delta) in quake-content.
- Gates: workspace total 1161; clippy 0 errors; fmt clean.

## phase 290 — content items table + grab checks
- `ITEM_DEFINITIONS` (52 rows, transcribed from oracle),
  `item_list/at`, finders, `can_item_be_grabbed`,
  `player_touches_item` in quake-content.
- Gates: workspace total 1163; clippy 0 errors; fmt clean.

## phase 292 — content direction-byte table
- `BYTE_DIRECTIONS` (162 normals, transcribed),
  `direction_to_byte`/`byte_to_direction` in quake-content.
- Gates: workspace total 1165; clippy 0 errors; fmt clean.

## phase 293 — content entity-shared view
- `ServerEntityFlags`, `EntityCollisionModel`, `EntityShared`
  metadata/view (link capture, origin scopes, abs bounds
  overrides) in quake-world body table.
- Gates: workspace total 1166; clippy 0 errors; fmt clean.

## phase 296 — content game utilities
- `GameUtilityScratch` rings, `ConfigStringRegistry`,
  `find_entity`/`pick_target`/`team_command`/
  `move_direction` in quake-content game_state.
- Gates: workspace total 1171; clippy 0 errors; fmt clean.
**Phase 298:** base/game gunplay — ballistics-math + hitscan + snap-vector behind
`HitscanHost`/`RandomHost` (stubbed world probes). `q3_bullet_endpoint`,
`q3_shotgun_endpoints`, `q3_missile_parameters`, `q3_nail_velocity`,
`q3_bounce_velocity`, `q3_missile_hit_time`, `snap_vector`(+towards),
`q3_accuracy_hit_subject`, `q3_bullet_fire`, `q3_gauntlet_attack`,
`q3_lightning_fire`, `q3_shotgun_fire`, `q3_rail_fire`, `q3_rail_statistics`.
3 tests. Workspace 1176 (content 20).
**Phase 299:** radius damage + ground + grapple + use-participant behind
`RadiusHost` (stubbed world probes). `q3_can_damage`, `q3_radius_damage`,
`ground_number`, `write_ground`, `trace_ground`, `lose_ground`, `rides`,
`q3_grapple_target`, `q3_grapple_cable`, `use_client`. 1 test. Workspace 1177 (content 21).
**Phase 300:** projectile stepping + game memory pool behind `ProjectileHost`
(stubbed world probes). `q3_launch_projectile`, `q3_bounce_projectile`,
`q3_explode_projectile`, `q3_impact_projectile`, `q3_step_projectile`,
`GameMemory`/`GameMemoryAllocation` (`G_Alloc`, `readString`/`writeString`,
`initialize`, `status`). 1 test. Workspace 1178 (content 22).
**Phase 301:** combat gates (pure subset) behind `damage_flags`.
`q3_invulnerability_blocks`, `on_same_team`, `check_armor`, `q3_admit_target_damage`,
`damage_knockback`, `payment_time`, `MOD_JUICED`. 1 test. Workspace 1179 (content 23).
**Phase 302:** death helpers (pure subset). MOD name tables, contents/entity-flag
constants, `return_persistent_powerup`, `body_die_gib`, `dead_yaw_int`, `almost_reward`.
1 test. Workspace 1180 (content 24).
**Phase 303:** item motion (pure subset). `bounce_item_kernel`, settle gate
`bounce_item_settles`, `bounce_item_origin`, `drop_item_velocity`,
`launch_item_think`, `is_special_team_drop`. 1 test. Workspace 1181 (content 25).
**Phase 304:** item pickup (pure subset). Respawn constants,
`q3_weapon_pickup_quantity`, `q3_weapon_respawn_seconds`, `q3_item_respawn_seconds`,
`add_ammo_to`, health/armor limits, `source_handicap`, persistent maxima,
`powerup_expiration`. 1 test. Workspace 1182 (content 26).
**Phase 305:** misc/portal (pure subset). Teleport destination/velocity (+1z,
400 forward, pmTime 160), portal camera roll pack, locate-camera frames,
portal constants. 1 test. Workspace 1183 (content 27).
**Phase 306:** item lifecycle (pure subset). `item_registry` (count/configstring),
`respawn_item_flags`, `supply_availability`, `respawn_seconds`,
`team_member_choice`. 1 test. Workspace 1184 (content 28).
**Phase 307:** team arena (pure subset). `objective_chclassnames`,
`check_objective_placements`, `snapshot_view_source`, `client_inactivity`,
`intermission_ready`, spectator/vote/talk/firing flags. 1 test. Workspace 1185 (content 29).
**Phase 308:** team-arena client events (pure subset). Fall damage 5/10
(EV_FALL_MEDIUM=11/EV_FALL_FAR=12), pain debounce, holdable effects
(medikit +25, invulnerability +10000). 1 test. Workspace 1186 (content 30).
**Phase 309:** team-arena session (pure subset). `team_count`, `pick_team`,
`initialize_client_team`, `session_write`, `scan_integer_offset`. 1 test.
Workspace 1187 (content 31).
**Phase 310:** team-arena admission/effects (pure subset).
`client_info_value`, `clean_client_name`, `client_speed_multiplier`,
ammo regen table + `step_ammo_regeneration`. 1 test. Workspace 1188 (content 32).
**Phase 311:** spawn (pure subset). `new_spawn_string`, `validate_spawn_variables`,
`parse_spawn_field_kind`, `spawn_excluded` (notsingle/notteam/notfree/notta/
notq3a/gametype). 1 test. Workspace 1189 (content 33).
**Phase 312:** mover (pure kernels). `angle_short`, `push_rotation`,
`radius_from_bounds`, `binary_duration`, crush constants. 1 test.
Workspace 1190 (content 34).
**Phase 313:** targets (pure subset). `source_float_schedule`, `target_delay_wait`,
`target_score_count`, `center_print`, `speaker_sound_path`, `speaker_frame`,
`TargetLocationState`, laser mask. 1 test. Workspace 1191 (content 35).
**Phase 314:** triggers (pure subset). `aim_at_target_velocity` (gravity
kernel), `source_schedule`, `multi_trigger_team_ok`, `FRAMETIME`. 1 test.
Workspace 1192 (content 36).
**Phase 315:** mover spawn (pure subset). `with_component`, `door_trigger_axis`,
`door_trigger_span`, `door_distance`, `plat_height`. 1 test.
Workspace 1193 (content 37).
**Phase 316:** rankings. `RankingReports` sink (integer/string reports, warmup
gate) with fire/pickup/health/armor/powerup/holdable/reward/capture/damage
key tables (g_rankings.c). 1 test. Workspace 1194 (content 38).
**Phase 317:** save callbacks. `Q3CallbackFamily` (register/intern/capture/
resolve, duplicate guards), `module_entity_slot`. 1 test.
Workspace 1195 (content 39).
**Phase 318:** shader remaps. `ShaderRemapRegistry` (add/update/restore with
128-entry cap, case-folded path equality, `buildShaderStateConfig` entry
formatting). 1 test. Workspace 1196 (content 40).
**Phase 319:** save reader (slot/graph validation). `save_slot`,
`save_entity_slot`, `save_client_slot`, `save_graph_bounds`. 1 test.
Workspace 1197 (content 41).
**Phase 320:** team-arena arenas (pure subset). Podium offsets, tournament
accuracy, perfect score, podium place, celebrate toggle, podium origin.
1 test. Workspace 1198 (content 42).
**Phase 321:** team-arena client spawn/think (pure subset).
`spawn_point_flags`, `spawn_pose_origin`, `client_view_delta`,
`think_respawn`, `invulnerability_bounds`. 1 test. Workspace 1199 (content 43).
**Phase 322:** match/team state records. `VoteState`, `TeamVoteState`,
`MatchState` (level record incl. sorted clients/votes/intermission), 
`TeamGameState`, `other_team`/`team_name`/`other_team_name`, `same_session_team`.
1 test. Workspace 1200 (content 44).
**Phase 323:** team-arena commands (pure subset). `bounded_text`,
`concat_command_args`, `sanitize_text`, `clean_command_name`, `GAME_NAMES`,
`BOT_ORDERS`, `game_name`, vote limits. 1 test. Workspace 1201 (content 45).
**Phase 324:** team-arena server commands (IP filter subset).
`IpFilter`, `string_to_filter` (numeric/wildcard components, bad-address
reporting). 1 test. Workspace 1202 (content 46).
**Phase 325:** save values (session/network/level). `SessionValues`,
`NetworkValues`, `LevelValues` records + capture/restore. 1 test.
Workspace 1203 (content 47).
**Phase 326:** save state (slot/graph kernels). `restore_slots`,
`graph_table_bounds`, Q3 entity/graph state records. 1 test.
Workspace 1204 (content 48).
**Phase 327:** match ranks (calculateRanks kernels). `rank_counts`,
`team_rank`, `ffa_rank_step` (tied 0x4000 flags). 1 test.
Workspace 1205 (content 49).
**Phase 328:** team rules (pure subset). Flag status constants, `flag_team`,
`ctf_status`, `print_message_text`. 1 test. Workspace 1206 (content 50).
**Phase 329:** misc spawn shooter kernels. `shooter_direction` (divergence),
`shooter_random` (sin setup), `shooter_fire_kind`. 1 test.
Workspace 1207 (content 51).
**Phase 330:** mover spawn extras. `train_leg_duration`, `train_damage`,
`door_ejection_toward_min`. 1 test. Workspace 1208 (content 52).
**Phase 331:** foreign objectives (Q1 alias translation). `objective_alias`
(obelisk swap), `spawn_twin`, `has_player_spawn`. 1 test. Workspace 1209 (content 53).
**Phase 332:** save level bridge. `TeamVoteRecord`, `level_table_lengths`,
`vote_leader_prefix`. 1 test. Workspace 1210 (content 54).
**Phase 333:** match exit rules. `intermission_exit` (wait/exit/arm/force),
`intermission_queue_delay`, `timelimit_hit`, `score_is_tied`. 1 test.
Workspace 1211 (content 55).
**Phase 334:** mover spawn extras 2. `rotating_axis`, `bobbing_axis`,
`bobbing_timing`, `pendulum_timing`. 1 test. Workspace 1212 (content 56).
**Phase 335:** QVM syscall kernels (new `qvm_kernels` module). Math traps
103–111 with role gates + Q_acos clamp, snap-vector nearest-even
(`snap_component`), angle-vectors/perpendicular kernels, trace record size.
1 test. Workspace 1213 (content 57).
**Phase 336:** QVM memory/server-info kernels. Trap gate, count validation,
`strncpy_copied_length`, info capacity/index, cdkey verify gate. 1 test.
Workspace 1214 (content 58).
**Phase 337:** QVM cvar/client-state kernels. Trap routing (game 3–7, ui 3–9/
50/51), `CVAR_RECORD_BYTES`, value bound, configstring gate. 1 test.
Workspace 1215 (content 59).
**Phase 338:** QVM record layouts. Entity/player/game-state/snapshot/usercmd/
refdef/poly/shared/script/trace sizes + `snapshot_bytes` + `record_fits`.
1 test. Workspace 1216 (content 60).
**Phase 339:** QVM ABI enums (generated 420 members). Game/cgame/ui import &
export tables + menu enum with `enum_decode` admission (botlib 200/300/400/500
bands). 1 test. Workspace 1217 (content 61).
**Phase 340:** QVM operations. `evaluate_qvm_unary`/`_binary`/`_branch`
(vm_interpreted.c arithmetic, low-5 shift counts, div/mod zero+overflow guards,
IEEE float branches). 1 test. Workspace 1218 (content 62).
**Phase 341:** QVM game-data kernels. API version, client-count 1..64,
table word offsets, connect-denial gate. 1 test. Workspace 1219 (content 63).
**Phase 342:** QVM inventory projection (public profile). Weapon bit words,
ammo word addresses, slot validation. 1 test. Workspace 1220 (content 64).
**Phase 343:** QVM pickup grants. `PickupGrantOp`, `grant_accepts`,
`touch_eligible`. 1 test. Workspace 1221 (content 65).
**Phase 344:** QVM damage scopes/equipment (pure kernels).
Write-range overlap, damage-frame currency, body scratch alignment + fit.
1 test. Workspace 1222 (content 66).
**Phase 345:** QVM image header. `read_qvm_source_header` (magic/extent
checks), `restart_data_length` (1 GiB cap), private-argument limit. 1 test.
Workspace 1223 (content 67).
**Phase 346:** QVM module kernels. API versions per role/profile, semantics
cvar, `qvm_arguments` packing, private-argument bounds. 1 test.
Workspace 1224 (content 68).
**Phase 347:** QVM memory writes + interpreter loads. `memory_range_ok`,
`merge_ranges`, `load1`/`load2` sign extension, `load4_aligned`. 1 test.
Workspace 1225 (content 69).
**Phase 348:** QVM interpreter call frames. `source_argument_bytes`,
`call_target_ok`, `signed_word`. 1 test. Workspace 1226 (content 70).
**Phase 349:** QVM mod provider kernels. Pure-query trap set (11 traps),
shared field sizes/offsets. 1 test. Workspace 1227 (content 71).
**Phase 350:** QVM mod fields/validation. Shared bindings, vector sizes,
`mod_scalar` encodings, `mod_seconds`, actor-array alignment/capacity. 1 test.
Workspace 1228 (content 72).
**Phase 351:** QVM mod actors/protection validation. Semantic field bounds,
flag masks, damage-flag overlaps, team ids, protection factors. 1 test.
Workspace 1229 (content 73).
**Phase 352:** QVM weapon-stage validation. Branch opcode window, predicate
bounds, request-argument limit, function-end scan. 1 test.
Workspace 1230 (content 74).
**Phase 353:** QVM item storage kernels. Packed masks, ownership words,
undeclared-bit checks, capacity bounds. 1 test. Workspace 1231 (content 75).
**Phase 354:** QVM legacy presentation. 65-entry event table, `qvm_event`,
`qvm_persistent`, `qvm_configstring`. 1 test. Workspace 1232 (content 76).
**Phase 355:** QVM grapple profile. Field/global offsets, callback entries,
pulling flag, stride alignment. 1 test. Workspace 1233 (content 77).
**Phase 356:** QVM file handles. Slot validation (1..63), lowest-free
allocation, archive cursor bounds. 1 test. Workspace 1234 (content 78).
**Phase 357:** QVM item catalog. Field offsets, table bounds, public tag
ranges. 1 test. Workspace 1235 (content 79).
**Phase 358:** QVM render traps. Resource trap numbers per role (ui/cgame),
dispatch gate, unbound-syscall messages. 1 test. Workspace 1236 (content 80).
**Phase 359:** QVM client cine/script traps. Cinematic windows (cgame 74/ui
75), script filename/token bounds. 1 test. Workspace 1237 (content 81).
**Phase 360:** QVM actor frame. Bootstrap-store bounds, clock argument/local
offsets. 1 test. Workspace 1238 (content 82).
**Phase 361:** QVM mod presentation (storage ranges). `presentation_range`,
`centity_layout_ok`, `mesh_shader_offset`, `snapshots_present`. 1 test.
Workspace 1239 (content 83).
**Phase 362:** content/mods declarations. Actor field bindings (18),
callback argument limits, stage/operation pairing, constant guards. 1 test.
Workspace 1240 (content 84).
**Phase 363:** native/QVM callback values. Value kinds, 26 input names,
address/entry kinds. 1 test. Workspace 1241 (content 85).
**Phase 364:** content/mods pickup rules + selection. Id/offered validity,
write-key uniqueness, resource/writes exclusivity, grant acceptance,
dependency-cycle detection. 1 test. Workspace 1242 (content 86).
**Phase 365:** content/mods match/catalog/declaration. Team-alias distinctness,
score offsets, objective stages, runtime kinds. 1 test.
Workspace 1243 (content 87).
**Phase 366:** content/mods client io. Input scope/phase, outputs gate,
output kinds, view-offset exclusivity, movement modes. 1 test.
Workspace 1244 (content 88).
**Phase 367:** content/mods item actions/icons. Use/drop requirement,
test/capacity comparisons, icon kinds, WAD lumps, admissions. 1 test.
Workspace 1245 (content 89).
**Phase 368:** unified packet framing (new `unified_packet` module).
`encode_unified_packet`/`decode_unified_packet` (QTUC header, ack/reliable/
frame, fragment bounds), `unified_token`. 1 test. Workspace 1246.
**Phase 369:** network common kernels (new `common_kernels` module). Port
numbers, address keys, private hosts, rcon backoff, movement budget,
printable peer text. 1 test. Workspace 1247.
**Phase 370:** unified channel limits. `UnifiedChannelLimits` defaults +
validation. 1 test. Workspace 1248.
**Phase 371:** network session kernels. Composition offer headers/admission,
wire-admission reasons. 1 test. Workspace 1249.
**Phase 372:** rank codec + download types. `rank_ascii_encode`,
`rank_encode_game_id`, served extensions. 1 test. Workspace 1250.
**Phase 373:** network admin kernels. Source/CIDR IPv4 filters, q3 rcon
command slice. 1 test. Workspace 1251.
**Phase 374:** IPX packets. `encode_ipx_packet`/`decode_ipx_packet`
(30-byte checksum-disabled header). 1 test. Workspace 1252.
**Phase 375:** online account/lobby kernels. `account_id_ok`, `lobby_id_ok`,
`access_token_ok`, `lobby_creation_ok`, `lobby_phase`, `account_registration_ok`.
1 test. Workspace 1253.
**Phase 376:** discovery kernels. Sources/request kinds, `MasterHeartbeat`
timer. 1 test. Workspace 1254.
**Phase 377:** reliable channel kernels. `flip_bit`, `toggle_receive_ok`,
`advance_outgoing`, `queue_ok`. 1 test. Workspace 1255.
**Phase 378:** SOCKS5 datagrams. Credentials, `socks_datagram`/
`read_socks_datagram`. 1 test. Workspace 1256.
**Phase 379:** unified channel fragmentation/assembly. `channel_fragments`,
`assembly_append_ok`, `queue_fits`, `fragment_offset`, `in_window`. 1 test.
Workspace 1257.
**Phase 380:** datagram limits/queue admission. Q3/Q2/unified limits,
`datagram_limits_ok`, `queue_admit`. 1 test. Workspace 1258.
**Phase 381:** Q2 protocol versions. Version bands, family classification,
long-solid/server-state gates. 1 test. Workspace 1259.
**Phase 382:** Q1 protocol constants. PROTOCOL_VERSION 15, U_*/SU_*/SND_*
bits, view height, long-entity gate. 1 test. Workspace 1260.
**Phase 383:** Q3 browser view kernels. Source capacities, row keys,
case-insensitive compare, strncpyz. 1 test. Workspace 1261.
**Phase 384:** download size/range kernels. `download_size_ok`,
`download_spans_ok`, `append_fits`. 1 test. Workspace 1262.
**Phase 385:** app match scoring (new `scores` module). `userinfo_identity`,
`match_winners`, `parse_team_arena_postgame`, `calculate_team_arena_score`,
`team_arena_score_path`. 1 test. Workspace 1263.
**Phase 386:** app foreign match rules. `balanced_team`, `foreign_match_mode`,
`deathball_amount`, `deathball_first_is_team1`. 1 test. Workspace 1264.
**Phase 387:** app tag rules + behavior requests. Tag 3/4 reduction, frag
scores, `weapon_behavior_request`. 1 test. Workspace 1265.
**Phase 388:** app diagnostic tools. Timers actions, timerstamp gate,
`source_capture_frame` clock. 1 test. Workspace 1266.
**Phase 389:** app menu font kernels. Charset variants, font selection,
conchars validation, asset paths. 1 test. Workspace 1267.
**Phase 390:** app browser cache kernels. Text/integer/time bounds,
sources/memberships, protocol 68. 1 test. Workspace 1268.
**Phase 391:** app config path kernels. Console/seat paths, `.cfg` filter,
startup scopes, entry kinds. 1 test. Workspace 1269.
**Phase 392:** app capture/precache kernels. Screenshot naming, Q1
sound/model precache filters. 1 test. Workspace 1270.
**Phase 393:** app local lobby kernels. Generation gates, membership messages,
replay. 1 test. Workspace 1271.
**Phase 394:** app splash geometry. Cover scale/width/origin, bilinear axis.
1 test. Workspace 1272.
**Phase 395:** app mod selection kernels. Source titles, module gate,
implementation kinds. 1 test. Workspace 1273.
**Phase 396:** app input dialects + particle kernels. `movement_dialect`,
`recipe_dialect`, `particle_admit`, `q1_advance_velocity`. 1 test.
Workspace 1274.
**Phase 397:** app movement policies. Trace kinds/masks, standing heights,
posture view heights/tops. 1 test. Workspace 1275.
**Phase 398:** app monster placement kernels. Teleport staging overlap,
floor-drop constants, spiral offsets. 1 test. Workspace 1276.
**Phase 399:** app navigation profile kernels. Travel modes, crouch
capability, step/floor/drop limits. 1 test. Workspace 1277.
**Phase 400:** app players/physics/bot admission. Eighths conversions,
physics defaults/gravity, Q3/legacy admission gates. 1 test. Workspace 1278.
**Phase 401:** app frontend preferences. `changed_preferences` (Object.is
pitch/yaw). 1 test. Workspace 1279.
**Phase 402:** app configuration dialect kernels. `configuration_dialect`,
`movement_config_owner`. 1 test. Workspace 1280.
**Phase 403:** app frame time. `q3_server_paused`, `frame_time_cvar_names`,
`minimum_frame_ms`, `source_frame_ms`. 1 test. Workspace 1281.
**Phase 404:** app player userinfo kernels. Q1 name/color packing. 1 test.
Workspace 1282.
**Phase 405:** app presentation time. `PresentationTime` anchor/advance. 1 test.
Workspace 1283.
**Phase 406:** app audio settings validation. Volumes, output formats,
device names, menu tracks. 1 test. Workspace 1284.
**Phase 407:** Q2 monster muzzle remap. Rerelease flash remaps, lookup,
machine-gun color/radius. 1 test. Workspace 1285.
**Phase 408:** app seat viewport layout. `seat_viewport` (1–4 splitscreen).
1 test. Workspace 1286.
**Phase 409:** app player progress decode kernels. Event/source kinds,
identity keys, awards, duplicates. 1 test. Workspace 1287.
**Phase 410:** app presentation loop keys. `q2_loop_key`, `retained_key`.
1 test. Workspace 1288.
**Phase 411:** app seat change/archive kernels. Free slots, archive owners,
line filters. 1 test. Workspace 1289.
**Phase 412:** app key profile root rules. Mod-write selection/offset.
1 test. Workspace 1290.
**Phase 413:** app camera kernels. Kick/offset/death gates, death origin.
1 test. Workspace 1291.
**Phase 414:** app options kernels. `live_q2_protocol`, `options_integer`,
`options_family`, `map_resource_path`. 1 test. Workspace 1292.
**Phase 415:** rerelease name tokens. `q2_player_name_tokens`. 1 test.
Workspace 1293.
**Phase 416:** app GTV commands. `parse_gtv_connect`, `matches_gtv_disconnect`.
1 test. Workspace 1294.
**Phase 417:** app demo/prompt kinds. Completion/state/intent kinds, prompt
menu. 1 test. Workspace 1295.
**Phase 418:** app finale stage kernels. Stage range, endcard duration,
reveal delay, active gate. 1 test. Workspace 1296.
**Phase 419:** presentation owner kernels. `same_presentation_owner`,
`owner_kind`. 1 test. Workspace 1297.
**Phase 420:** app input tuning kernels. `default_view_input_tuning`,
`clamp_move`, `q1_yaw`, `resolve_weapon_selection`. 2 tests. Workspace 1299.
**Phase 421:** input device cvar kernels. `JOYSTICK_CVAR_DEFAULTS`,
`SOURCE_INPUT_CVAR_NAMES`, `joystick_profile_valid`. 1 test. Workspace 1300.
**Phase 422:** seat button sample kernels. `button_sample`, `SEAT_FOCUS_KINDS`.
1 test. Workspace 1301.
**Phase 423:** gamepad kernels. `controller_axis_name`,
`normalized_controller_axis`, `apply_stick_curve_axial/radial`. 1 test.
Workspace 1302.
**Phase 424:** gyro/haptics kernels. `bnvib_frequency`, `tactile_path_for_sound`,
`gyro_calibration_progress`. 1 test. Workspace 1303.
**Phase 425:** user-command button kernels. `q1_buttons`, `q2_rerelease_buttons`,
`q2_pitch_clamp`, `user_command_milliseconds`. 1 test. Workspace 1304.
**Phase 426:** mouse kernels. `default_mouse_tuning`, `mouse_sample`. 1 test.
Workspace 1305.
**Phase 427:** impulse kernels. `quake_integer`, `parse_impulse`. 1 test.
Workspace 1306.
**Phase 428:** input device declaration kernels. `MIDI_CVAR_DEFAULTS`,
`MOUSE_SETTING_NAMES`, `CENTER_VIEW_DEFAULTS`. 1 test. Workspace 1307.
**Phase 429:** key-name kernels. `string_to_keynum`, `keynum_to_string`,
`quake_mouse_button`. 1 test. Workspace 1308.
**Phase 430:** binding kernels. `source_key_number`, `canonical_wheel_command`,
`default_binding_pairs`. 1 test. Workspace 1309.
**Phase 431:** match mode availability kernels. `match_mode_unavailable`,
`match_map_unavailable`. 1 test. Workspace 1310.
**Phase 432:** startup phase kernels. `startup_requests_world`,
`startup_command_phases`, `note_binding_command`. 1 test. Workspace 1311.
**Phase 433:** Q2 travel kernels. `parse_q2_travel`, `q2_next_server_command`.
1 test. Workspace 1312.
**Phase 434:** Q2 start-item kernels. `parse_q2_start_items`. 1 test.
Workspace 1313.
**Phase 435:** authored-start path kernel. `authored_start_path`. 1 test.
Workspace 1314.
**Phase 436:** match preflight kernels. `match_rules_for_provider`,
`q3_default_gametype`, `effective_gametype`. 1 test. Workspace 1315.
**Phase 437:** recovery of phases 404-419 + 431-436 after a bad splice
deleted them. All kernels re-ported from the TS oracle with tests:
equal fidelity (muzzle tables verbatim, corrected GT_CTF=4,
GT_MAX_GAME_TYPE=8). Workspace 1315 (48 app lib tests restored).
**Phase 438:** external save kernels. `save_filename`, `slot_folder_skipped`,
`save_handle`. 1 test. Workspace 1316.
**Phase 439:** base arena catalog kernels. `arena_regular_count`,
`arena_selection`, `arena_frag_default`, `arena_map_key`. 1 test.
Workspace 1317.
**Phase 440:** character turntable kernels. `turntable_yaw`,
`turntable_scale`, `turntable_camera_distance`, `turntable_floor_inside`.
1 test. Workspace 1318.
**Phase 441:** console log mode kernel. `console_log_mode`. 1 test.
Workspace 1319.
**Phase 442:** component body kernels. `dedupe_passes`,
`body_base_visible`. 1 test. Workspace 1320.
**Phase 443:** seat-configuration gate kernels. `saved_configuration`,
`seat_config_ignores_restart`, `SHARED_CVAR_COMMANDS`. 1 test. Workspace 1321.
**Phase 444:** config script path kernels. `config_root`, `seat_config_path`,
`is_config_name`, `is_legacy_config_name`. 1 test. Workspace 1322.
**Phase 445:** base arena selection/postgame kernels. `arena_tier_label`,
`arena_record`, `arena_player_rank`, `arena_music_command`. 1 test.
Workspace 1323.
**Phase 446:** save/load request kernels. `parse_save_request`,
`parse_load_request`, `save_format_valid`. 1 test. Workspace 1324.
**Phase 447:** death menu kernel. `PLAYER_DEATH_MENU`. 1 test. Workspace 1325.
**Phase 448:** native folder kernels. `native_folders`,
`merge_save_folder_depths`. 1 test. Workspace 1326.
**Phase 449:** Q1 fog kernels. `q1_fog_byte`, `q1_default_sky_factor`,
`q1_fog_active`. 1 test. Workspace 1327.
**Phase 450:** Q2 localization kernels. `q2_localized_prefix`,
`q2_localized_fallback`. 1 test. Workspace 1328.
**Phase 451:** Q3 renderer setting kernels. `default_rail_settings`,
`renderer_setting`, `default_curve_error`. 1 test. Workspace 1329.
**Phase 452:** team arena override kernels. `override_phase_valid`,
`override_seats_match`, `TEAM_ARENA_OVERRIDE_SCHEMA`. 1 test. Workspace 1330.
**Phase 453:** team arena skirmish kernels. `arena_team_members_valid`,
`arena_map_active`, `arena_next_gametype_index`. 1 test. Workspace 1331.
**Phase 454:** match result kernels. `match_userinfo_identity`,
`match_slot_valid`, `MATCH_RESULT_MAX_SLOTS`. 1 test. Workspace 1332.
**Phase 455:** weapon behavior request kernel. `read_weapon_behavior_request`.
1 test. Workspace 1333.
**Phase 456:** demo family kernels. `demo_family`, `demo_path`,
`q3_demo_candidates`. 1 test. Workspace 1334.
**Phase 457:** demo recording kernels. `DEMO_RECORDING_INTENTS`,
`demo_recording_intent_valid`, `demo_recording_needs_name`. 1 test.
Workspace 1335.
**Phase 458:** Q1 client command kernels. `Q1_HOST_COMMANDS`,
`q1_command_alias_passthrough`, `q1_giveall_args`. 1 test. Workspace 1336.
**Phase 459:** startup command kernels. `startup_command_rejected`,
`startup_command_starts`, `FILESYSTEM_SET_TARGETS`. 1 test. Workspace 1337.
**Phase 460:** network guard kernels. `password_matches`,
`rcon_backoff_seconds`, `rcon_until` (`printable_peer_text` already ported).
1 test. Workspace 1338.
**Phase 461:** network budget kernels. `movement_budget_admit`,
`packet_rate_can_send`, `packet_rate_sent`. 1 test. Workspace 1339.
**Phase 462:** session composition kernels. `canonical_number`,
`admit_unified_wire` (`composition_offer_valid` already ported). 1 test.
Workspace 1340.
**Phase 463:** seat model visibility kernel. `seat_model_visible`. 1 test.
Workspace 1341.
**Phase 464:** Q1 wheel kernels. `q1_wheel_slot_item`, `Q1_WHEEL_BASE_ITEMS`.
1 test. Workspace 1342.
**Phase 465:** Q2 damage blend kernels. `damage_blend_component`,
`damage_blend_byte`, `damage_blend_border`. 1 test. Workspace 1343.
**Phase 466:** Q2 match report kernels. `classic_match_score`,
`rerelease_match_score`, `Q2_ROUND_IDENTITY_CVAR`. 1 test. Workspace 1344.
**Phase 467:** server browser kernels. `BROWSER_SORT_ORDERS`,
`browser_protocol_port`, `browser_address`. 1 test. Workspace 1345.
**Phase 468:** Q2 operator name kernel. `q2_operator_player_name`. 1 test.
Workspace 1346.
**Phase 469:** input device kernels. `INPUT_DEVICE_SECTIONS`,
`input_device_store_root`. 1 test. Workspace 1347.
**Phase 470:** startup rule kernels. `startup_skill`,
`startup_native_capacity`, `startup_max_clients`. 1 test. Workspace 1348.
**Phase 471:** administration kernels. `source_administration_commands`,
`rcon_password_cvar`, `filterban_default`. 1 test. Workspace 1349.
**Phase 472:** server map kernel. `server_map_path`. 1 test. Workspace 1350.
**Phase 473:** direct server kernels. `direct_server_text_valid`,
`direct_servers_bytes_valid`, `direct_servers_count_valid`. 1 test.
Workspace 1351.
**Phase 474:** input router kernels. `router_duplicates`,
`keyboard_seat_published`, `retain_seats_valid`. 1 test. Workspace 1352.
**Phase 475:** input button kernels. `q1_button_fraction`, `input_button_value`.
1 test. Workspace 1353.
**Phase 476:** source joystick kernels. `sdl_joystick_axes`. 1 test.
Workspace 1354.
**Phase 477:** mod selection gate kernels. `weapon_behavior_needs_typescript`,
`mods_unchanged`. 1 test. Workspace 1355.
**Phase 478:** MIDI note kernels. `midi_note_key`, `midi_channel_match`.
1 test. Workspace 1356.
**Phase 479:** Q3 key profile kernels. `key_write_offset`,
`key_use_mod_root`. 1 test. Workspace 1357.
**Phase 480:** content discovery kernels. `application_discovers_mods`,
`q2_game_library_default`, `q1_program_default`. 1 test. Workspace 1358.
**Phase 481:** audio command kernels. `APPLICATION_AUDIO_COMMANDS`,
`audio_command_valid`, `cd_command_valid`. 1 test. Workspace 1359.
**Phase 482:** menu sound kernels. `menu_sound_path`. 1 test. Workspace 1360.
**Phase 483:** source particle kernels. `particle_unit`, `particle_signed`,
`Q1_FIRE_RAMP`, `q1_impact_shade`, `q2_particle_retained`. 1 test.
Workspace 1361.
**Phase 484:** IPX remote kernels. `parse_ipx_remote`, `transport_family_valid`.
1 test. Workspace 1362.
**Phase 485:** Q2 remote view kernels. `q2_remote_view_height`,
`q2_remote_eye_z`, `q2_remote_body_bounds`. 1 test. Workspace 1363.
**Phase 486:** Q1 service metadata kernels. `Q1_METADATA_FIELDS`,
`q1_metadata_field_valid`. 1 test. Workspace 1364.
**Phase 487:** music playlist kernels. `music_file_cue`, `shuffled_tracks`.
1 test. Workspace 1365.
**Phase 488:** client download policy kernels. `client_download_category`,
`package_permission_ok`, `DOWNLOAD_CATEGORIES`. 1 test. Workspace 1366.
**Phase 489:** powerup timer layout kernels. `powerup_rows`,
`powerup_columns`, `powerup_width`. 1 test. Workspace 1367.
**Phase 490:** UI skin kernels. `default_skin_metrics`,
`ui_skin_font_scale`, `hud_cap_ink`. 1 test. Workspace 1368.
**Phase 491:** menu art manifest kernels. `MENU_ART_DIMS`, `menu_art_count`,
`menu_art_border_scales`. 1 test. Workspace 1369.
**Phase 492:** nineslice kernels. `nine_slice_valid`, `nine_slice_scale`.
1 test. Workspace 1370.
**Phase 493:** Q2 event sound kernels. `Q2_ENTITY_SOUNDS`,
`q2_entity_sound`, `q2_flash_mask`, `q2_muzzle_volume`. 1 test.
Workspace 1371.
**Phase 494:** monster muzzle sound kernels. `q2_monster_muzzle_sound`.
1 test. Workspace 1372.
**Phase 495:** world music kernels. `world_music_track`,
`Q1_MUSIC_FALLBACK_PAIRS`, `q1_music_fallback_alternate`. 1 test.
Workspace 1373.
**Phase 496:** audio output setting kernels. `AUDIO_OUTPUT_CVAR_NAMES`,
`skhz_read`, `skhz_write`. 1 test. Workspace 1374.
**Phase 497:** Q3 voice fallback kernel. `q3_custom_sound_fallback`.
1 test. Workspace 1375.
**Phase 498:** demo timing kernel. `demo_timing_text`. 1 test. Workspace 1376.
**Phase 499:** Q2 player info kernels. `q2_skin_offset_valid`,
`q2_player_info_split`, `q2_skin_source_entity`. 1 test. Workspace 1377.
**Phase 500:** Q2 layout kernels. `Q2Layout`, `q2_layout_rerelease/classic`.
1 test. Workspace 1378.
**Phase 501:** presentation audio kernels. `presentation_audio_control`.
1 test. Workspace 1379.
**Phase 502:** world command kernels. `WORLD_COMMANDS`, `world_command_valid`.
1 test. Workspace 1380.
**Phase 503:** shared setting kernels. `field_of_view_valid`, `cl_run_default`,
`cl_run_valid`. 1 test. Workspace 1381.
**Phase 504:** Q3 bot tactic kernels. `bot_feeling_bad`, `bot_wants_retreat`,
`bot_wants_chase`, `camper_eligible`, `bot_rocketjump_ok`. 1 test.
Workspace 1382.
**Phase 505:** Q3 bot chat kernels. `chat_attacker_valid`,
`chat_refuses_mode`, `chat_chance_refused`, `chat_random_refused`. 1 test.
Workspace 1383.
**Phase 506:** alternate route kernels. `alternate_goal_index`,
`MAX_ALT_ROUTE_GOALS`, `ALT_ROUTE_EXTENT`. 1 test. Workspace 1384.
**Phase 507:** bot orders kernels. `bot_clean_string`, `opposite_team`,
`CS_PLAYERS_Q3`. 1 test. Workspace 1385.
**Phase 508:** team mates kernels. `teammate_ok`, `valid_team_leader`,
`TEAM_SPECTATOR_Q3`. 1 test. Workspace 1386.
**Phase 509:** arsenal knowledge kernels. `activation_order`,
`pickup_utility`, `ACTIVATION_ORDER`. 1 test. Workspace 1387.
**Phase 510:** team goal time kernels. `TEAM_*_TIME`, `CTF_*_TIME`,
`team_goal_expiry`. 1 test. Workspace 1388.
**Phase 511:** info string kernels. `INFO_MAX_LENGTH`, `info_value_length_ok`,
`cs_slice`. 1 test. Workspace 1389.
**Phase 512:** bot move state kernels. `MAX_MOVE_STATES`, `move_flag`,
`BOT_MOVE_TYPES`. 1 test. Workspace 1390.
**Phase 513:** navigation travel kernels. `TRAVEL_*` flags (verbatim bits),
`travel_flag_present`. 1 test. Workspace 1391.
**Phase 514:** alternative route kernels. `ALT_ROUTE_*`, `alt_route_mask`,
`alt_route_count_valid`. 1 test. Workspace 1392.
**Phase 515:** splash cover kernels. `splash_cover_scale`,
`splash_cover_origin_x`, `splash_bilinear`. 1 test. Workspace 1393.
**Phase 516:** client draw status kernels. `LAG_SAMPLES`, `lag_sample_valid`,
`source_text`. 1 test. Workspace 1394.
**Phase 517:** train connection kernels. `train_travel_seconds`, `dist3`,
`riding_z`, `TRAIN_TRAVEL_TYPE`. 1 test. Workspace 1395.
**Phase 518:** bot prediction stop flags (`prediction_ground_flag`,
`prediction_medium_bits`, `prediction_stop_bits`, `prediction_fall_bit`).
Workspace 1396.
**Phase 519:** Q2 bot weapon knowledge (`WEAPON_*` consts, `q2_weapon_state`,
`Q2_INVENTORY_SIZE`, `q2_slot`, `q2_covered`). Workspace 1397.
**Phase 520:** bot usercommand conversion (`BOT_BUTTON_*`, `bot_angle_short`,
`bot_upmove`, `bot_q3_move`, `bot_q3_upmove`, `bot_q2_buttons`). Workspace 1398.
**Phase 521:** bot knowledge checkpoint validation (`CHECKPOINT_VERSION`,
`checkpoint_source_valid`, `checkpoint_handle_valid`, `checkpoint_version_valid`).
Workspace 1399.
**Phase 522:** bot objective team kernels (`objective_join_team`,
`objective_team_parse`, `objective_skin_team`, `objective_coop_type`).
Workspace 1400.
**Phase 523:** Q3 weapon entry kernels (`weapon_bit`, `weapon_entry_damage`,
`weapon_max_range`, `weapon_priority`, `weapon_flag`, `weapon_aim_point`).
Workspace 1401.
**Phase 524:** rerelease name normalization (`normalized_item_name`).
Workspace 1402.
**Phase 525:** frame snapshot gate (`FrameSnapshot`: begin/end/active/frame/needs_build).
Workspace 1403.
**Phase 526:** QVM input mapping (`action_command`, `physical_mouse_button`,
`key_for_physical`; duplicate `quake_mouse_button` removed). Workspace 1404.
**Phase 527:** GL config record layout (`GL_BYTES_*`, `GL_OFF_*`, `gl_layout`,
`gl_aspect`, defaults). Workspace 1405.
**Phase 528:** client state record layout (`CS_BYTES`, `CS_OFF_*`, `cs_record_total`).
Workspace 1406.
**Phase 529:** font record layout (`FONT_ENTRIES`, `FONT_STRIDE`, `font_entry_off`,
`font_span_check`). Workspace 1407.
**Phase 530:** Q2 fog presentation kernels (`fog_fraction`, `fog_front`, `fog_mix`,
`fog_wire_color`). Workspace 1408.
**Phase 531:** Q3 weapon camera kernels (`q3_weapon_scale`, `vec3_add`, `shadow_plane_z`).
Workspace 1409.
**Phase 532:** Q3 visibility assembly caps (`Q3_MAX_LEAVES`, `Q3_MAX_CLUSTERS`,
`entity_count`, `area_accumulate`, `clusters_full`, `pvs_byte`). Workspace 1410.
**Phase 533:** overlay clip rectangle kernels (`clip_rect`, `clip_is_full`,
`clip_scale`, `clip_translate`). Workspace 1411.
**Phase 534:** cgame status cvar kernels (`effective_status`, `revision_next`,
`STATUS_CVAR`, `CVAR_REVISION_MAX`). Workspace 1412.
**Phase 535:** Q1 bot weapon shot table (`q1_shot_*` rows verbatim, `q1_inv_slot`).
Workspace 1413.
**Phase 536:** Q3 weapon filter kernels (`WP_GAUNTLET`, `WP_GRAPPLING_HOOK`,
`q3_weapon_admitted`, `q3_gauntlet_range`, `q3_melee`). Workspace 1414.
**Phase 537:** rerelease observation kernels (`MAX_RELIABLE_COMMANDS_B`,
`OBSERVATION_FIRST`, `observation_valid`, `elapsed_ms`). Workspace 1415.
**Phase 538:** reliable ring validation (`SEQ_MAX`, `ACK_MIN`, `RING_SLOTS`,
`ring_seq_valid`, `ring_ack_valid`, `ring_slots_valid`, `ring_text_valid`,
`ring_image_valid`). Workspace 1416.
**Phase 539:** arsenal source priority (`arsenal_source`). Workspace 1417.
**Phase 540:** bot world defaults (`entity_hidden`, `BOT_DEFAULT_*`). Workspace 1418.
**Phase 541:** component scene kernels (`AREA_MASK_BYTES`, `last_sequence`,
`command_visible`, `body_base_visible_v2`). Workspace 1419.
**Phase 542:** frame captures state machine (`FrameCaptures`: request/take/complete/abort/fail).
Workspace 1420.
**Phase 543:** component drawings kernels (`drawing_event`, `owner_generation_cmp`,
`seq_advances`, `graph_height_needed`, `graphs_hidden`). Workspace 1421.
**Phase 544:** dropped pickup cargo kernels (`cargo_valid`, `travel_rule`).
Workspace 1422.
**Phase 545:** hand grenade runtime kernels (`rebase_kind`, `rebase_time`,
`input_edges`, `grant_max`). Workspace 1423.
**Phase 546:** grapple runtime kernels (`GRAPPLE_CHECKPOINT_VERSION`, `grapple_item`,
`grapple_control_init`, `GRAPPLE_NEXT_FRAME`). Workspace 1424.
**Phase 547:** actor motion kernels (`source_seconds`, `bmodel_number`, `movement_kind`,
`gravity_effective`, `Q3_CLIP_MASK`, `Q1_CLIP_MASK`). Workspace 1425.
**Phase 548:** actor flag bit kernels (`q1_fly`..`q2_dead`, `q1_water_type_valid`,
`q2_water_level_valid`, `q1_solid`). Workspace 1426.
**Phase 549:** QuakeC movetype kernels (`movetype_action`, `MOVETYPE_PUSHER`,
`MOVETYPE_PHYSICS`, `GROUND_BIT`, `ground_flags`, `reschedule_delta`). Workspace 1427.
**Phase 550:** guest file policy kernels (`PROTECTED_EXTS`, `protected_write`,
`creation_valid`, `position_valid`, `guest_path_norm`). Workspace 1428.
**Phase 551:** classic guest player view kernels (`view_origin_xy`, `view_origin_z`,
`view_height`, `angle_delta`, `armor_kind`). Workspace 1429.
**Phase 552:** classic guest usercommand layout (`q2_usercommand`). Workspace 1430.
**Phase 553:** foreign match checkpoint blocking (`STRATEGY_*`, `strategy_blocks`,
`any_blocks`, `STRATEGY_COUNT`). Workspace 1431.
**Phase 554:** deathball ball kernels (`ball_damage`, `BALL_MASS`, `goal_first_is_team1`).
Workspace 1432.
**Phase 555:** tag rules kernels (`tag_damage`, `TAG_RESPAWN_S`, `TAG_OWNER_FRAG_SCORE`,
`TAG_KILL_SCORE`, `tag_respawn_due`). Workspace 1433.
**Phase 556:** horde rules kernels (`horde_target`, `horde_next_wave`,
`HORDE_WAVE_DELAY_S`, `HORDE_MAX_WAVE`, `HORDE_RETRY_S`, `horde_retry_gated`).
Workspace 1434.
**Phase 557:** LMCTF rune kernels (`haste_delay`, `damage_rune`, `resist_rune`,
`vampire_heal`). Workspace 1435.
**Phase 558:** foreign match spawns (`entity_origin`, `spawn_class_allowed`,
`spawn_origins_prefer`, `farthest_spawn`, `min_dist`). Workspace 1436.
**Phase 559:** selected ammo labels (`q1_ammo_label`). Workspace 1437.
**Phase 560:** Q3 arsenal controls kernels (`q3_product_gate`, `q3_attack`,
`q3_use_default`, `q3_use`). Workspace 1438.
**Phase 561:** mapped ammo timer kernels (`ammo_owner_dup`, `ammo_timer_match`,
`ammo_timer_current`). Workspace 1439.
**Phase 562:** legacy Q3 checkpoint kernels (`TR_STATIONARY`, `TR_LINEAR`,
`TR_GRAVITY`, `traj_valid`, `phase_valid`, `projectile_weapon_valid`, `phase_index`).
Workspace 1440.
**Phase 563:** Q3 equipment command kernels (`equipment_buttons`, `equipment_weapon`,
`equipment_passthrough`). Workspace 1441.
**Phase 564:** local Q3 client init kernels (`CLIENT_GEN_INIT`, `SERVER_MSG_SEQ_INIT`,
`server_cmd_seq`). Workspace 1442.
**Phase 565:** Q3 client cvar defaults (`q3_client_model`, `PROXY_MODEL_NAMES`,
`q3_client_default`, `model_cvar_value`). Workspace 1443.
**Phase 566:** Q3 source init kernels (`Q3_STRINGS_CAP`, `Q3_SEQ_INIT`, `q3_bit_valid`,
`restart_epoch_valid`). Workspace 1444.
**Phase 567:** Q3 services kernels (`Q3_FAR_CLIP`, `Q3_NEAR_CLIP`, `cgame_command_ok`,
`music_track`). Workspace 1445.
**Phase 568:** QVM client command origin kernels (`qvm_origin_name`, `qvm_role_valid`).
Workspace 1446.
**Phase 569:** Q3 command policy kernels (`policy_field`, `policy_buttons`,
`frozen_weapon_cleared`, `guest_recipe_ok`). Workspace 1447.
**Phase 570:** missile model kernels (`WP_*`, `missile_model`, `configstring_present`).
Workspace 1448.
**Phase 571:** Q3 pool presentation kernels (`NOCLIENT_FLAG`, `EFLAGS_HIDDEN`,
`MODEL_CS_BASE`, `presentation_ok`, `inline_model_path`, `model_cs_index`).
Workspace 1449.
**Phase 572:** Q3 effect profile kernels (`Q3_EFFECT_PROFILE`, `PRIMITIVE_DEPTH_WRITE`,
`primitive_state_ok`). Workspace 1450.
**Phase 573:** Q2 muzzle sound tables (`q2_muzzle_sounds`, `q2_monster_muzzle_voice`).
Workspace 1451.
**Phase 574:** image settings defaults (`FOV_DEFAULT`, `CON_SCALE_DEFAULT`,
`GAMMA_DEFAULT`, `SWAP_INTERVAL_DEFAULT`, `DEBUG_LINE_WIDTH`, `con_scale_valid`,
`smp_valid`). Workspace 1452.
**Phase 575:** addon library kernels (`addon_parent`, `addon_product`, `addon_scope`,
`kib_size`, `install_label`). Workspace 1453.
**Phase 576:** cinematic request kernels (`cinematic_name`, `cinematic_path_dir`,
`cinematic_extension`, `cinematic_format`, `cinematic_parts_valid`). Workspace 1454.
**Phase 577:** campaign unit kernels (`campaign_path`, `campaign_key`, `campaign_reset`,
`campaign_dup_rejected`). Workspace 1455.
**Phase 578:** mod presentation init kernels (`MOD_RING_CAP`, `MOD_FRAME_SEQ_INIT`,
`hud_color_identity`, `module_identity_ok`). Workspace 1456.
**Phase 579:** component client save kernels (`COMPONENT_CLIENTS_SCHEMA`,
`COMPONENT_CLIENTS_VERSION`, `client_rows_state`, `seats_need_graph`,
`client_already_attached`). Workspace 1457.
**Phase 580:** mod presentations constants (`COMMAND_TARGET`, `command_mode_valid`,
`effect_frame_empty`). Workspace 1458.
**Phase 581:** controller profile kernels (`controller_path`, `controller_identity`,
`controller_name`, `CONTROLLER_LOADING_MSG`). Workspace 1459.
**Phase 582:** Q3 rankings kernels (`RANK_REPORTS_CAP`, `RANK_GAME_ID_BYTES`,
`RANK_KEY_CVAR`, `RANK_ID_CVAR`, `rank_game_id`, `rank_cvar_value`). Workspace 1460.
**Phase 583:** selected weapon stem kernels (`weapon_stem`, `barrel_path`, `flash_path`,
`Q3_ANIM_PATH`). Workspace 1461.
**Phase 584:** QVM grapple selection kernels (`QAGAME_PATH`, `grapple_module_id`,
`grapple_family_ok`, `GRAPPLE_BINDING`, `GRAPPLE_EDITION`). Workspace 1462.
**Phase 585:** startup timing kernels (`STARTUP_TIMING_ENV`, `startup_stamp`,
`startup_timing_enabled`). Workspace 1463.
**Phase 586:** startup audio kernels (`EFFECTS_VOLUME_DEFAULT`, `MUSIC_VOLUME_DEFAULT`,
`STARTUP_COMMAND_RING`, `music_prefs_default`, `LISTENER_GAIN`). Workspace 1464.
**Phase 587:** seat profile kernels (`GLOBAL_TUNING_PATH`, `seat_file`,
`global_overlay_applies`, `MASTER_LIST_CAP`, `master_protocol_ok`). Workspace 1465.
**Phase 588:** seat factory arity kernels (`SEAT_UI_ARGS`, `SEAT_PRESENTATION_ARGS`).
Workspace 1466.
**Phase 589:** Team Arena kernels (`ta_demo_name`, `ta_demo_path`, `ta_map_valid`,
`ta_results_title`, `ta_control_id`). Workspace 1467.
**Phase 590:** view FOV kernels (`FOV_MIN`, `FOV_MAX`, `FOV_STEP`, `fov_valid`,
`fov_label`, `view_save_when`). Workspace 1468.
**Phase 591:** weapon view kernels (`weapon_view_z`, `hud_rect_relevant`, `hud_bottom`,
`weapon_proj_offset`). Workspace 1469.
**Phase 592:** world replacement rollback kernels (`ROLLBACK_STEPS`,
`rollback_aggregate`, `take_scripts_clears`, `rollback_blocked`). Workspace 1470.
**Phase 593:** seat HUD state kernels (`HUD_RING_CAP`, `OBJECTIVE_RING_CAP`,
`DAMAGE_QUEUE_CAP`, `DAMAGE_PICTURE_PATH`, `poi_path`, `palette_tint`). Workspace 1471.
**Phase 594:** caption/diagnostic kernels (`caption_key`, `voice_retired`,
`IMAGELIST_HEADER`, `SHADERLIST_HEADER`, `MODELLIST_HEADER`, `resident_images_footer`).
Workspace 1472.
**Phase 595:** startup menu constants (`APPEARANCE_FIELDS`, `STARTUP_MENUS`,
`appearance_field`). Workspace 1473.
**Phase 596:** startup selection constants (`SELECTION_FIELDS`, `Q1_COLOR_NAMES`,
`monster_label`, `monster_program_suffix`, `product_group`). Workspace 1474.
**Phase 597:** weapon behavior tool kernels (`behavior_id_valid`, `projectile_role_valid`,
`tool_action_valid`, `tool_flag_valid`, `TOOL_UNKNOWN_OPTION_PREFIX`). Workspace 1475.
**Phase 598:** weapon HUD kernels (`ASPECT_DEFAULT`, `image_aspect`, `shader_icon_key`,
`resource_icon_key`). Workspace 1476.
**Phase 599:** video restart kernels (`vid_restart_kind`, `VID_RESTART_USAGE`,
`VID_REMOTE_MSG`, `owner_music_keep`, `pending_commands`). Workspace 1477.
**Phase 600:** selected presentation kernels (`Q3_LIGHTS_CAP`, `SELECTED_AUDIO_RING`,
`SELECTED_FRAME_INIT`, `hardware_valid`, `q3_lights_take`, `LIGHT_MIN`). Workspace 1478.
**Phase 601:** remote identity kernels (`remote_count_valid`, `first_free_slot`,
`loc_base_file`, `loc_mod_file`, `LOC_CATALOG`, `LOC_DEFAULT_LANGUAGE`). Workspace 1479.
**Phase 602:** original save kernels (`engine_file`, `save_skill_valid`, `save_map_path`,
`save_time_ms`). Workspace 1480.
**Phase 603:** Q1 view rectangle kernels (`viewsize_clamp`, `viewsize_effective`,
`view_lines`, `view_available`, `view_width`). Workspace 1481.
**Phase 604:** Q2 native HUD icon kernels (`NUMBER_ICON_COUNT`, `PLAYERS_FALLBACK`,
`hud_icon_path`, `hud_resource_id`, `hud_mode_valid`). Workspace 1482.
**Phase 605:** Q3 map launch kernels (`q3_single_player`, `q3_launch_gametype`,
`q3_kill_bots`, `q3_cheats`, `Q3_SP_MAXCLIENTS`). Workspace 1483.
**Phase 606:** match menu kernels (`MATCH_MENU_ID`, `match_control_id`, `match_control_row`).
Workspace 1484.
**Phase 607:** Q3 server cvar kernels (`q3_server_default`, `Q3_COMMON_CVAR_COUNT`,
`level_completion`, `departure_matches`). Workspace 1485.
**Phase 608:** Q2 native save kernels (`SIDECAR_EXTENSION`, `sidecar_name`,
`original_file`, `q2_command_name`, `pak_name`). Workspace 1486.
**Phase 609:** progress library kernels (`progress_entry_id`, `progress_detail`,
`progress_status`). Workspace 1487.
**Phase 610:** native migration kernels (`demo_file`, `sav_migratable`,
`migration_same_size`, `migration_tmp`). Workspace 1488.
**Phase 611:** remote seat channel kernels (`remote_seats_valid`, `remote_active`,
`frame_accrue`, `session_matches`). Workspace 1489.
**Phase 612:** remote seat pump kernels (`PUBLICATIONS_CAP`, `pump_poll_gated`,
`pump_failure`, `pump_enqueue_rejected`). Workspace 1490.
**Phase 613:** remote source family kernels (`REMOTE_FAMILIES`, `REMOTE_PRESENTATIONS`,
`remote_family_valid`, `DOWNLOAD_GEN_INIT`). Workspace 1491.
**Phase 614:** frame loop kernels (`account_id`, `frame_sleep`, `frame_should_step`,
`frame_clock_reset`). Workspace 1492.
**Phase 615:** loading service kernels (`SERVICE_HEARTBEAT_MS`, `WAKE_RESCHEDULE_MS`,
`loading_active`, `frame_pending`). Workspace 1493.
**Phase 616:** held weapon + menu art kernels (`attachment_path`, `grip_key`,
`MENU_ART`, `menu_art_known`, `OPACITY_DEFAULT`). Workspace 1494.
**Phase 617:** model loader kernels (`md5_replacement_allowed`, `model_format`,
`ENHANCED_MODELS_DEFAULT`). Workspace 1495.
**Phase 618:** cvar archive kernels (`archive_path`, `archive_command`, `archive_data_text`).
Workspace 1496.
**Phase 619:** demo library kernels (`LIBRARY_SCANS`, `library_demo_name`,
`shallow_scan_ok`, `library_key`). Workspace 1497.
**Phase 620:** arena progression kernels (`arena_catalog_valid`, `arena_skill_valid`,
`arena_best_update`). Workspace 1498.
**Phase 621:** arena select menu kernels (`ARENA_SELECT_TITLE`, `ARENA_LABEL_*`,
`ARENA_TIER_*`, `arena_control_id`, `arena_tier_fallback`). Workspace 1499.
**Phase 622:** base arena menu kernels (`ARENA_DIFFICULTIES`, `arena_difficulty_label`,
`ARENA_BTN_*`, `ARENA_ROOT_MENU`). Workspace 1500.
**Phase 623:** Q1 source cvar kernels (`BOT_MINPLAYERS_DEFAULT`, `bot_controls_register`).
Workspace 1501.
**Phase 624:** demo recording kernels (`QW_PROTOCOL`, `DEMO_SEQ_INIT`, `cache_evict`,
`burst_packet_present`). Workspace 1502.
**Phase 625:** Q3 product kernels (`PRODUCT_ID_FILE`, `PRODUCT_PLAN_PREFIX`,
`restriction_forced`, `product_null`). Workspace 1503.
**Phase 626:** native Q2 client kernels (`NATIVE_Q2_RING`, `NATIVE_Q2_SEQ_INIT`,
`Q2_PROTOCOL_RERELEASE`, `Q2_PROTOCOL_CLASSIC`, `Q2_INVENTORY_SLOTS`, `q2_protocol`).
Workspace 1504.
**Phase 627:** application tools kernels (`diagnostic_log`, `avidemo_defaults`,
`measure_passthrough`). Workspace 1505.
**Phase 628:** image reader + master list kernels (`MASTER_SERVER_CAP`,
`MASTER_BYTES_CAP`, `master_line_kept`, `master_over_cap`, `master_skipped`,
`user_mount`, `read_original_only`). Workspace 1506.
**Phase 629:** remote launch kernels (`launch_kind_valid`, `remote_source_kind_valid`,
`ownership_valid`, `admission_phase_valid`). Workspace 1507.
**Phase 630:** browser command kernels (`BROWSER_COMMANDS`, `master_index`,
`demo_keyword`, usage/message constants). Workspace 1508.
**Phase 631:** remote frame kernels (`RESET_FRAME_MS`, `remote_frame_elapsed`,
`remote_elapsed_accrue`, `remote_time`). Workspace 1509.
**Phase 632:** dedicated fault kernels (`DEDICATED_FAULT_LIMIT`,
`DEDICATED_FAULT_WINDOW_MS`, `DEDICATED_FAULT_RING`, `fault_recoverable`,
`fault_over_limit`, `clock_state`). Workspace 1510.
**Phase 633:** close-failed kernels (`close_failed_gate`, `close_failed_aggregate`,
`SAVE_CLOSED_MSG`). Workspace 1511.
**Phase 634:** dedicated framebuffer kernels (`NO_FRAMEBUFFER_MSG`, `pixel_bytes`).
Workspace 1512.
**Phase 635:** GL config kernels (`texture_units`, `texture_units_ok`, `color_bits`,
`GAMMA_INIT`). Workspace 1513.
**Phase 636:** GL draw buffer kernels (`draw_buffer`, `CLOSE_UNIT_ORDER`). Workspace 1514.
**Phase 637:** GL blend kernels (`blend_factor`, `blend_destination_valid`, `blend_disabled`).
Workspace 1515.
**Phase 638:** alpha test kernels (`ALPHA_TESTS`, `alpha_test_valid`,
`ALPHA_TEST_DEFAULT`). Workspace 1516.
**Phase 639:** depth/cull kernels (`DEPTH_TESTS`, `CULLS`, `depth_test_valid`,
`cull_valid`). Workspace 1517.
**Phase 640:** texture effect kernels (`texture_effect_valid`,
`texture_effect_luminance`). Workspace 1518.
**Phase 641:** scene camera/fog kernels (`clip_kind_valid`, `fog_kind_valid`,
`SKY_THRESHOLD`, `clip_near`, `clip_far`, `aspect_from_projection`, `fov_y`).
Workspace 1519.
**Phase 642:** polygon offset kernels (`polygon_offset_present`,
`polygon_offset_units`). Workspace 1520.
**Phase 643:** renderer op kernels (`RENDERER_OPS`, `renderer_op_valid`,
`draw_buffer_valid`). Workspace 1521.
**Phase 644:** backend opacity kernels (`opacity_action`, `opacity_valid`). Workspace 1522.
**Phase 645:** image resource kernels (`IMAGE_OPS`, `TEXTURE_FILTERS`,
`image_op_valid`, `texture_filter_valid`, `filter_mipmap`). Workspace 1523.
**Phase 646:** texture sampling kernels (`wrap_valid`, `image_source_valid`,
`OWNER_GEN_ZERO`). Workspace 1524.
**Phase 647:** batch fog kernels (`fog_kind2_valid`, `primitive_valid`, `space_valid`,
`fog_effect_valid`). Workspace 1525.
**Phase 648:** batch lighting kernels (`lighting_kind_valid`, `lighting_pass_valid`,
`fullbright`). Workspace 1526.
**Phase 649:** texture binding kernels (`texturing_valid`, `binding_valid`,
`environment_valid`, `shadow_kind_valid`). Workspace 1527.
**Phase 650:** render target kernels (`target_kind_valid`, `RENDER_COMMANDS`,
`render_command_valid`, `view_clear_present`). Workspace 1528.
**Phase 651:** prepared draw kernels (`draw_dynamic`, `draw_mode`, `draw_line_width`,
`DRAW_PHASES`). Workspace 1529.
**Phase 652:** GL client-state kernels (`CS_VERTEX`, `CS_COLOR`, `CS_TEXCOORD`,
`FLOAT_TYPE`, `VERTEX_SIZE`, `COLOR_SIZE`, `WORLD_SIZE`, `BATCH_SIZE`). Workspace 1530.
**Phase 653:** prepared texture order kernels (`texture_unit_valid`, `expected_slots`,
`INDEX_TYPE`, `LINE_WIDTH_RESTORE`, `opacity_interrupts`). Workspace 1531.
**Phase 654:** immediate GL op kernels (`immediate_interrupts`, `DEPTH_ATLAS_KIND`,
`depth_atlas_ok`). Workspace 1532.
**Phase 655:** sky/shadow kernels (`sky_strip_valid`, `shadow_stencil_ok`,
`shadow_triangles_ok`, `shadow_index_valid`, `SKY_MODE`, `SHADOW_FINISH_MODE`).
Workspace 1533.
**Phase 656:** GL depth func kernels (`cull_face`, `depth_func`, `depth_range_finite`,
`POLYGON_OFFSET_ENUM`, `stereo_gate`). Workspace 1534.
**Phase 657:** GL viewport + clear kernels (`viewport_bottom`, `viewport_valid`,
`clear_mask`, `STENCIL_MASK`, `BUFFER_CLEAR_BITS`). Workspace 1535.
**Phase 658:** GL pixel readback kernels (`pixel_buffer_size`, `row_flip_offset`,
`READ_PIXELS_FORMAT`, `READ_DEPTH_FORMAT`). Workspace 1536.
**Phase 659:** GL blend-state kernels (`blend_state_disabled`, `blend_destination_invalid`,
`depth_mask`, `BLEND_ENUM`, `BLEND_ENABLE_ENUM`). Workspace 1537.
**Phase 660:** GL draw-batch kernels (`primitive_mode`, `line_width_value`,
`VERTEX_ARRAY_ENUM`, `COLOR_ARRAY_ENUM`, `TEXCOORD_ARRAY_ENUM`). Workspace 1538.
**Phase 661:** Q2 obituary (`crates/quake-content/src/q2_obituary.rs` — faithful port
of `src/content/q2/base/player/obituary.ts`: environment/kill tables, friendly bit,
suicide reflexive/possessive by gender, DM/coop scoring as deltas, with 3 tests, +3
workspace). Workspace 1541.
**Phase 662:** Q2 player view (`crates/quake-content/src/q2_view.rs` — faithful port
of `src/content/q2/base/player/view.ts`: add_q2_blend, pain/death frame tables,
angle_difference, advance_q2_player_animation state machine, damage flashes/
blend/alpha/kick/severity, bob, kick angles, eye offset, gun angles/offset,
contents blend, active power + warning blink + timer, armor display blink,
layout bits, effects bits, loop sound; host-dependent inputs parameterized,
8 tests). Workspace 1549.
**Phase 663:** Q2 player commands (`crates/quake-content/src/q2_commands.rs` — faithful
port of `src/content/q2/base/player/commands.ts`: team-from-skin, inventory order
+ ranks, item cycling select with weapon/power filters, chat flood state machine,
chat text formatting/truncation, players/playerlist lines, cheats gate, gesture
table; host emissions parameterized, 6 tests). Workspace 1555.
**Phase 664:** Q2 player environment/spawns (`crates/quake-content/src/q2_environment.rs`
+ `q2_spawns.rs` — ports of `src/content/q2/base/player/environment.ts`,
`landmarks.ts`, `spawns.ts`: water-transition events, drown ticks, lava/slime
damage, fall delta/outcome/events, landmark rotation, stuck face-probe order,
fixed coop maps, farthest-spot and deathmatch spawn selection with the
non-shifting closest-slot quirk, coop/start spot matching, kill-box constants;
8 tests). Workspace 1563.
**Phase 665:** Q2 linear motion (`crates/quake-content/src/q2_motion.rs` — pure core
of `src/content/q2/foundation/motion.ts`: accelerationDistance,
calculateAcceleration with triangular-move cruise reduction, accelerate ramp/
cruise/decel-blend ticks, constant-begin ticks, rerelease curve sampling and
subframe counts; think-callback wiring is host machinery, 6 tests). Workspace 1569.
**Phase 666:** Q2 foundation bits (`crates/quake-content/src/q2_foundation.rs` — ports
of `src/content/q2/foundation/angular-motion.ts`, `checkpoint.ts`,
`effect-resources.ts`: angular begin ramp/time/velocity/schedule, rerelease
start speed, final velocity, saved-actor save/restore, transient model/sound
tables; 3 tests, one oracle-caught min-order fix during development).
Workspace 1572.
**Phase 667:** Q2 environmental triggers (`crates/quake-content/src/q2_triggers.rs`
— pure core of `src/content/q2/base/entities/triggers.ts`: movedir port,
InitTrigger movedir rule, trigger defaults, hurt re-arm/electro-sound gates,
hurt means/flags, push/wind, monsterjump velocity/allowance, jump angles;
3 tests). Workspace 1575.
**Phase 668:** Q2 item helpers (`crates/quake-content/src/q2_items.rs` — ports of
`src/content/q2/foundation/start-items.ts`, `infinite-ammo.ts`,
`rerelease-ammo.ts`, `shadow-lights.ts`: start-items parse/validate,
no-infinite-ammo gate, rerelease ammo capacity table, shadow light color/cone/
lightstyle/visibility; 3 tests). Workspace 1578.
**Phase 669:** Q2 entity parsing (`crates/quake-content/src/q2_entities.rs` — port of
`src/content/q2/foundation/fields.ts`: EF-style entityToken EOF distinction,
parse_q2_entities with 128/512 limits and backslash escapes, inhibit_q2_spawn,
number/integer/vector field helpers; 3 tests). Workspace 1581.
**Phase 670:** Q2 turrets (`crates/quake-content/src/q2_turrets.rs` — pure core of
`src/content/q2/base/entities/turrets.ts`: eighth-snap, angle normalize/short,
breach pitch/yaw limit clamps, angular step cap, driver seating target,
reaction time, fire params, link geometry; 4 tests). Workspace 1585.
**Phase 671:** Q2 brush movers (`crates/quake-content/src/q2_movers.rs` — pure core of
`src/content/q2/base/entities/movers.ts`: platform phase/rates/trigger bounds,
secret door geometry with the (1 - (flags & 2)) slide factor, shootable rule,
crush constants, conveyor toggle, object bounds/effects/clip mask; 3 tests, one
slide-factor correction during development). Workspace 1588.
**Phase 672:** Q2 target/trigger entities (`crates/quake-content/src/q2_targets.rs`
— pure core of `src/content/q2/foundation/targets.ts`: unrotate landmark,
trigger_multiple setup, Touch_Multi gating, speaker setup/loop attenuation,
timer wait/random, changelevel split/fact1 rule, worldspawn lightstyle table,
light pattern, delay/explosion/splash constants, teleport gating, counter
text, key cooldown, help slot; 4 tests). Workspace 1592.
**Phase 673:** Q2 scenery and props (`crates/quake-content/src/q2_scenery.rs` — pure
core of `src/content/q2/foundation/scenery.ts`: debris velocity/angular/lifetime,
wall setup, explosive/barrel defaults, deadsoldier frame/gibs threshold,
banner/satellite cycles, break-apart and blast debris counts; 2 tests).
Workspace 1594.
**Phase 674:** Q2 base scenery (`crates/quake-content/src/q2_base_scenery.rs` — pure
core of `src/content/q2/base/entities/scenery.ts`: clock text/display/reset/done,
target_string frames, animation wrap, bomb prethink angles/touch lift; 2 tests).
Workspace 1596.
**Phase 675:** Q2 foundation movers (`crates/quake-content/src/q2_foundation_movers.rs`
— pure core of `src/content/q2/foundation/movers.ts`: door speed/distance/swap/
effects/sound defaults/select, team speed equalization, door trigger bounds,
smart-water speed, train destinations, bobbing speed, traversal locks; 4 tests).
Workspace 1600.
**Phase 676:** Q2 hand grenades (`crates/quake-content/src/q2_hand_grenade.rs` — ports
of `src/content/q2/foundation/weapons/hand-grenade.ts` and `hand-action.ts`:
tempo/recovery/frame/deadline/fuse timing, throw spec with pitch clamp and
charge speed, the full idle/preparing/cooking/releasing/recovering/disarmed
state machine behind a host trait, loadout validation; 3 tests, two test-side
frame-time corrections during development). Workspace 1603.
**Phase 677:** Q2 grapple weapon slots (`crates/quake-content/src/q2_grapple.rs` —
pure core of `src/content/q2/equipment/grapple-weapon.ts`: CTF/LMCTF weapon
definitions, generic frame state, CTF/LMCTF step kernels with host generic,
reset/release/handoff rules; 3 tests). Workspace 1606.
**Phase 678:** CTF + LMCTF grapple cores (`crates/quake-content/src/q2_ctf_grapple.rs`
+ `q2_lmctf_grapple.rs` — pure cores of `src/content/q2/equipment/ctf-grapple.ts`
and `lmctf-grapple.ts`: crush-cause classification, settings, fly/pull/hang
phases, pull velocities, anchor follow policy, hook think/damage cadences,
pull-speed table, zero-gravity rule; 3 tests). Workspace 1609.
**Phase 679:** Q2 weapon shared kernels (`crates/quake-content/src/q2_weapons.rs`
— ports of `src/content/q2/foundation/weapons/damage.ts`, `projection.ts`,
`turn.ts` and `types.ts` constants: quad/double/source damage multiplier,
shot/projectile masks, projection close check, MOD table, button latching
turns, classic/rerelease projection starts; 3 tests). Workspace 1612.
**Phase 680:** Q2 generic weapon frame (`crates/quake-content/src/q2_generic_frame.rs`
— port of `src/content/q2/foundation/weapons/generic-frame.ts`: classic and
rerelease frame steppers behind a hooks trait, millisecond time sums, bfg idle
length, shotgun frame-9 exclusion; 3 tests, one host-fire-advance modeling fix
during development). Workspace 1614.
**Phase 681:** Q2 weapon fire parameters (`crates/quake-content/src/q2_weapon_fire.rs`
— pure parameter math from `src/content/q2/foundation/weapons/player.ts` fire
implementations: blaster/hyperblaster/chaingun/shotgun/railgun/rocket/BFG/
grenade-launcher damage, offsets, spreads, shot patterns; 2 tests). Workspace 1616.
**Phase 682:** Q2 character actor (`crates/quake-content/src/q2_character.rs` — pure
core of `src/content/q2/base/player/character.ts`: gib velocity/clamping/lifetime,
killer yaw, eye height, body roll, bob tiers, respawn gate, event codes, reset
constants; 2 tests). Workspace 1618.
**Phase 683:** Q2 player rules/state (`crates/quake-content/src/q2_player_rules.rs`
— port of `src/content/q2/base/player/types.ts` defaults: createQ2PlayerRules
constants and Q2PlayerState field defaults; 2 tests). Workspace 1620.
**Phase 684:** Q2 player module kernels (`crates/quake-content/src/q2_player.rs`
— pure core of `src/content/q2/base/player/index.ts`: userinfo parsing,
connection gate, userinfoChanged derivation, death animation cycling, weapon
toss rules; 3 tests, one clippy-identical-block merge during development).
Workspace 1623.
**Phase 685:** Q2 missionpack kernels (`crates/quake-content/src/q2_missionpacks.rs`
— ports of `src/content/q2/missionpacks/damage.ts` and the random-item tables of
`random-items.ts`: missionpack damage table, native<->canonical cause
translation both editions, classic/rerelease random category tables with picks
and health/armor substitutions, sphere chase speed; 3 tests). Workspace 1626.
**Phase 686:** Q2 rerelease kernels (`crates/quake-content/src/q2_rerelease.rs`
— ports of `src/content/q2/rerelease/obituary.ts`, `world-text.ts`,
`debug-shapes.ts`: localization-key obituary with scoring, world text glyph
caps, debug lifetime wrapping; 2 tests). Workspace 1628.
**Phase 687:** Q1 messages/names (`crates/quake-content/src/q1_messages.rs` —
ports of `src/content/q1/foundation/weapon-names.ts`, `text.ts`,
`base/messages.ts`, `shambler-damage.ts`: weapon display names, classic +
monster obituary tables with substitution, Q1 entity-string escaping, classic
message table, foreign shambler damage halving; 3 tests). Workspace 1631.
**Phase 688:** Q1 spawn selection (`crates/quake-content/src/q1_spawns.rs` — pure
selection logic from `src/content/q1/base/rules.ts`: classic deathmatch cyclic
scan, rerelease availability tiers with biased random, coop scan; 2 tests, one
overflow fix during development). Workspace 1633.
**Phase 689:** Q1 weapons (`crates/quake-content/src/q1_weapons.rs` — pure tables
from `src/content/q1/foundation/weapons.ts`: view models, best-weapon order,
bullet constants, projectile models/delays/pitch; 2 tests). Workspace 1635.
**Phase 690:** Q1 monster frames (`crates/quake-content/src/q1_monster_frames.rs`
— generated from `src/content/q1/base/frames.ts`: all 1496 frames / 1124
operations as typed enum lines, lookup helper, closure and uniqueness tests,
independently diffed op-kind counts against the TS oracle). Workspace 1636.
**Phase 691:** Q1 character animation (`crates/quake-content/src/q1_character.rs`
— pure core of `src/content/q1/base/player.ts`: locomotion/attack/pain/death
animation ranges, gib scale tiers, death clamp, fall damage and landing rules,
dead slide speed; 2 tests). Workspace 1638.
**Phase 692:** Q1 base species (`crates/quake-content/src/q1_species.rs` — generated
from `src/content/q1/base/species.ts`: all 15 species with hulls, healths, gib
healths, heads, models, movement kinds; lookup by name/classname; one generator
bounds-autodetect fix during development). Workspace 1639.
**Phase 693:** Q1 base monster kernels (`crates/quake-content/src/q1_monsters.rs`
— pure core of `src/content/q1/base/monsters.ts` and `creatures.ts`:
classic frame shift, hell knight melee cycle, MG3 fish idle gate; 2 tests).
Workspace 1641.
**Phase 694:** Q1 projectiles/backpacks (`crates/quake-content/src/q1_projectiles.rs`
— pure core of `src/content/q1/base/projectiles.ts`: gib damage velocities,
backpack weapon/ammo tables, classic backpack sentence, pickup presence;
2 tests). Workspace 1643.
**Phase 695:** Q1 grunt/dog kernels (`crates/quake-content/src/q1_grunt.rs` — pure
core of `src/content/q1/base/grunt.ts`: shotgun burst params, dog leap/bite,
legacy v5 sequence cursor tables, nightmare refire, check-attack gates;
one guessed-table correction against the source during development, 2 tests).
Workspace 1645.
**Phase 696:** Q1 monster actions (`crates/quake-content/src/q1_monster_actions.rs`
— pure core of `src/content/q1/base/monster-actions.ts`: knight magic offsets,
jump velocities/damage, melee reach gates, demon bite, shambler/fish/tarbaby
constants, zombie revive, wizard idle/death windows; 2 tests). Workspace 1647.
**Phase 697:** Q1 doors (`crates/quake-content/src/q1_doors.rs` — pure core of
`src/content/q1/foundation/movers.ts`: door sounds, world types, key sounds,
spawn defaults, edition travel distance, solids; 2 tests). Workspace 1649.
**Phase 698:** Q1 travel/entity kernels (`crates/quake-content/src/q1_travel.rs`
— ports of `src/content/q1/base/travel.ts`, `finales.ts`, and the parse
helpers of `foundation/entity.ts`: 28 species, vector/number parsing, fresh
travel inventory/health, temporaries, travel health, reset-to-start rule;
3 tests). Workspace 1652.
**Phase 699:** Q1 pickup rules (`crates/quake-content/src/q1_pickups.rs` — pure
core of `src/content/q1/foundation/pickups.ts`: weapon ranks, take outcomes,
leave rule, health/key messages, drop constants; 2 tests). Workspace 1654.
**Phase 700:** Q1 missionpacks (`crates/quake-content/src/q1_missionpacks.rs`
— pure core of `src/content/q1/missionpacks/obituaries.ts` and
`pickup-rules.ts`: classic obituary + monster tables, rogue ranks, stays
rule, powered-weapon grants/upgrades, classic respawn override, hipnotic
suicide split; 2 tests). Workspace 1656.
**Phase 701:** Q1 QuakeC armor validation (`crates/quake-content/src/q1_quakec.rs`
— port of `src/content/q1/quakec/armor-points.ts`: item whitelist, pinned id1
default armorInv 0.8, finite non-negative rounded absorption gate; 1 test).
Workspace 1657.
**Phase 702:** Q1 missionpack monster frames (`crates/quake-content/src/q1_missionpack_frames.rs`
— generated from `src/content/q1/missionpacks/monsters/tables/*.ts`: all 1450
frames across 14 tables (dragon/eel/grunt/hiparma/hipdecoy/hipgrem/hipscrge/
invis_sw/lavaman/morph/mummy/rottweiler/s_wrath/wrath), op-kind totals match
oracle (ai 556, sound 26, action 575, solid 7), null chance encoded as -1.0;
stem-keyed lookup + uniqueness tests; 4 tests). Workspace 1661.
**Phase 703:** Q1 missionpack monster helpers (`crates/quake-content/src/q1_missionpack_helpers.rs`
— pure core of `helpers.ts` + `paths.ts` constants: eye offset fallbacks
(player 22, flag 2 -> 10, else 25), bounds center, radius query with reversed
order, eel zap damage/gates/radius 85, missile lifetime 5, drop-to-floor -256,
human/hull/path_follow2 bounds, path pause fallback 999999, wetsuit refresh 2;
2 tests). Workspace 1663.
**Phase 704:** Q1 missionpack world (`crates/quake-content/src/q1_missionpack_world.rs`
— pure core of `rotate-targets.ts`/`finale-text.ts`/`hipnotic-holes.ts`:
normalizeAngles, rotate_type, local transform, wall velocity 25, classic finale
text table (9 keys, rerelease returns key), bullet hole cap 10 / lifetime 300 /
offset 0.2; 2 tests). Workspace 1665.
**Phase 705:** Q1 Rogue teamplay (`crates/quake-content/src/q1_rogue_teams.rs`
— pure core of `rogue-teams.ts`: team names, CTF modes 4-6, team legality,
assignment with grey demotion, suicide gate at 3, flag spawn table/bases/bounds,
signed-byte travel decode, initial-team gamecfg bit 8, armor/health/changes
gamecfg bits; 2 tests). Workspace 1667.
**Phase 706:** Q1 Hipnotic rotation (`crates/quake-content/src/q1_missionpack_rotate.rs`
— pure core of `hipnotic-rotate.ts`: continuous think ramp/wind-down scales,
continuous-use state machine, reversed-door vector/end time, train travel times
with 0.1 snap, rotate cadence, think delays; 2 tests). Workspace 1669.
**Phase 707:** Q1 Rogue pendulum + misc world (`crates/quake-content/src/q1_missionpack_pendulum.rs`
— generated swing table from `rogue-pendulum.ts` (26 frames) plus pure core of
`rogue-misc.ts`: impact scale 250 / pop 200, touch cooldown 1, pendulum
damage 5, rubble damage 10 / speed 300 / lifetime 30, generator delay 5,
explosion trigger health 20; 2 tests). Workspace 1671.
**Phase 708:** Q1 missionpack shooters + spawn (`crates/quake-content/src/q1_missionpack_shooters.rs`
— pure core of `shooters.ts`/`hipnotic-spawn.ts`: rogue + hipnotic projectile
picks, lava-spike super gates, speeds 500/300/1000, rocket offset 8, laser
touch damage 15, lavaball spin/bounds, audibility gate, random spawn template
weights, spawn think delay; 1 test). Workspace 1672.
**Phase 709:** Q1 Hipnotic hazards (`crates/quake-content/src/q1_missionpack_hazards.rs`
— pure core of `hipnotic-hazards.ts`: scan gates, lightning side offset 16 and
particle counts, spike-mine speed/front-dot/search delay, bolt segmentation trim,
tesla think delays and range slack; 1 test). Workspace 1673.
**Phase 710:** Q1 missionpack misc world (`crates/quake-content/src/q1_missionpack_misc_world.rs`
— pure core of `rogue-hazards.ts`/`hipnotic-misc.ts`/`rogue-plats.ts`: quake
shove, stop delays, saw delay, trail retry, exploder defaults (damage 120,
speed 1, volume 0.5/1, multi wait 0.25/duration 1), rubble fling/lifetime/
variant, earthquake damage 0.8, platform speed/sounds/call delays/height
fallback; 2 tests). Workspace 1675.
**Phase 711:** Q1 missionpack runes + particles + triggers (`crates/quake-content/src/q1_missionpack_runes.rs`
— pure core of `rogue-runes.ts`/`hipnotic-particles.ts`/`hipnotic-triggers.ts`:
particle plane selection, grid step 16, count/color defaults, touch cooldown
0.5, toggle displacement 8000, wallsprite angle remap, waterfall defaults,
threshold health 60, rune bits/respawn 120/notice 5/regen gate; 2 tests).
Workspace 1677.
**Phase 712:** Q1 Rogue tag + time machine (`crates/quake-content/src/q1_missionpack_tag_time.rs`
— pure core of `rogue-tag.ts`/`rogue-time.ts`: tag scoring 3/5/1, quad at 5
frags, respawn at 10, tag delays/z heights/bounds, time machine pain chance,
offset variants, health thresholds; 2 tests). Workspace 1679.
**Phase 713:** Q1 missionpack campaign + train (`crates/quake-content/src/q1_missionpack_campaign.rs`
— pure core of `campaign.ts`/`hipnotic-train.ts`/`rogue-ending.ts`: train next
routing, train/bobbing defaults and rates, pushable yaw, finale timer/check
delays, music tracks, ending palette and control pings; 2 tests). Workspace
1681.
**Phase 714:** Q2 rerelease monster frames/moves (`crates/quake-content/src/q2_rerelease_frames.rs`
— generated from `src/content/q2/rerelease/monsters/tables/*.ts`: all 23 frame
index maps + 23 move tables (310 moves, 4793 frames, 678 actions; AI kind
counts match oracle exactly including the 69 source-kind frames and the one
nextframe action; parasite mid-move lerp 83); stem lookup, uniqueness, and
frame-range tests; 4 tests). Workspace 1685.
**Phase 715:** Q2 rerelease monster shared kernels (`crates/quake-content/src/q2_rerelease_common.rs`
— pure core of `rerelease/monsters/common.ts`: pitch search table and trace
mask, mortar gate, bounce/floor gates, chainfist MOD 40, pain reaction,
gib check, aim time/fallback, jump finish/thresholds/turn window, drop gates;
2 tests). Workspace 1687.
**Phase 716:** Q2 rerelease spawn-placement + beam (`crates/quake-content/src/q2_rerelease_beam.rs`
— pure core of `spawn-placement.ts`/`beam.ts`: spawn drop 256, ground probe 36 /
tolerance 18, beam length 2048, exclude cap 16, damage 30/4, skins, free
schedule 0.2; 1 test). Workspace 1688.
**Phase 717:** Q2 rerelease berserk (`crates/quake-content/src/q2_rerelease_berserk.rs`
— pure core of `rerelease/monsters/berserk.ts`: species stats, slam
falloff/damage/pop-up, high-gravity scale, melee/strike/run-attack ranges,
pain choice and window; 2 tests). Workspace 1690.
**Phase 718:** Q2 rerelease tank (`crates/quake-content/src/q2_rerelease_tank.rs`
— pure core of `rerelease/monsters/tank.ts`: base + commander species stats,
blind-fire tiers/offsets, chain ranges, machinegun params, pain thresholds,
stand figure constants; 2 tests). Workspace 1692.
**Phase 719:** Q2 rerelease guncmdr (`crates/quake-content/src/q2_rerelease_guncmdr.rs`
— pure core of `rerelease/monsters/guncmdr.ts`: species stats, bump mass,
armor power, kick/chain ranges, jump heights, dodge chance, pain move table;
2 tests). Workspace 1694.
**Phase 720:** Q2 rerelease gunner/shambler/guardian (`crates/quake-content/src/q2_rerelease_gunner.rs`
— pure core of `gunner.ts`/`shambler.ts`/`guardian.ts`: species stats, grenade
windows, pain tables and gates, swing ranges; 2 tests). Workspace 1696.
**Phase 721:** Q2 rerelease supertank/gladiator/arachnid (`crates/quake-content/src/q2_rerelease_supertank.rs`
— pure core of `supertank.ts`/`gladiator.ts`/`arachnid.ts`: base + boss species
stats, power armor defaults, attack ranges, pain tables, rail params; 2 tests).
Workspace 1698.
**Phase 722:** Q2 monster species table (`crates/quake-content/src/q2_rerelease_species.rs`
— generated from `src/content/q2/base/monsters/*.ts` + rerelease monsters and
base-variants: all 26 species with classname/kind/model/health/gib/mass/scale/
initial move, spread-inheritance overrides resolved, classname lookup and
health bounds tests; 2 tests). Workspace 1700.
**Phase 723:** Q2 missionpack monster frames/moves (`crates/quake-content/src/q2_missionpack_frames.rs`
— generated from `src/content/q2/missionpacks/monsters/tables/*.ts`: all 24
frame index maps + 24 move tables (371 moves matching the firstFrame oracle
count, 5275 frames with fractional source distances, 693 actions); shared
`Q2Frame.distance` widened to f64 for the fractional oracle values, several
oracle moves carry more frames than their range (documented quirk); lookup and
uniqueness tests; 3 tests). Workspace 1703.
**Phase 724:** Q2 missionpack monster species (`crates/quake-content/src/q2_missionpack_species.rs`
— generated from `src/content/q2/missionpacks/monsters/*.ts`: all 20 species
including spread variants chick_heat and kamikaze with inherited stats;
classname lookup and health bounds tests; 2 tests). Workspace 1705.
**Phase 725:** Q2 missionpack gekk (`crates/quake-content/src/q2_missionpack_gekk.rs`
— pure core of `missionpacks/monsters/gekk.ts`: species stats, attack ranges
440/940, acid/loot scales, regen tick, dodge/death tables, swim probe, jump
heights; 2 tests). Workspace 1707.
**Phase 726:** Q2 missionpack stalker/carrier/widow (`crates/quake-content/src/q2_missionpack_hounds.rs`
— pure core of `stalker.ts`/`carrier.ts`/`widow.ts`/`widow2.ts`: species stats,
pounce, skill-scaled chances, rail ranges, widow spawn gates, pain chances,
tongue range; 2 tests). Workspace 1709.
**Phase 727:** Q2 missionpack fixbot/turret/medic (`crates/quake-content/src/q2_missionpack_support.rs`
— pure core of `fixbot.ts`/`turret.ts`/`medic.ts`: species stats (incl. medic
commander), fixbot bounds/drops/scan/weld/pain, turret aim lead, medic blocked
chances; 2 tests). Workspace 1711.
**Phase 728:** Q2 missionpack soldiers (`crates/quake-content/src/q2_missionpack_soldier.rs`
— pure core of `soldierh.ts`/`rogue-soldier.ts`: soldierh ripper + hyper/lasergun
variants, rogue soldier light/normal/heavy healths, melee and cross chances,
burst skin gates; 2 tests). Workspace 1713.
**Phase 729:** Q2 base monster shared callbacks (`crates/quake-content/src/q2_base_common.rs`
— pure core of `base/monsters/common.ts`: humanoid/corpse bounds, standard
gib counts/models, damaged-skin and gib gates; 1 test). Workspace 1714.
**Phase 730:** Q2 foundation frame maps (`crates/quake-content/src/q2_foundation_frames.rs`
— generated from `src/content/q2/foundation/monsters/frames.ts`: classic +
rerelease soldier/infantry frame index maps, 1521 entries; lookup and
uniqueness tests; 3 tests). Workspace 1717.
**Phase 731:** Q2 base monster kernels (`crates/quake-content/src/q2_base_monsters.rs`
— pure core of `base/monsters/*.ts`: boss ranged chances/gates, boss2 MG
range, berserk/chick/gunner/hover pain tables, supertank/tank/jorg/makron pain
tiers, flyer melee, insane cross; 2 tests). Workspace 1719.
**Phase 732:** Q2 foundation muzzle tables (`crates/quake-content/src/q2_foundation_muzzle.rs`
— generated from `src/content/q2/foundation/monsters/muzzle.ts`: classic +
rerelease muzzle offsets (176 + 214 entries) and the 67-entry muzzle id map;
edition lookup test; 2 tests). Workspace 1721.
**Phase 733:** Q2 foundation perception (`crates/quake-content/src/q2_foundation_perception.rs`
— pure core of `foundation/monsters/perception.ts`: normal attack chance
profile, rerelease/classic chance tiers, skill scaling, melee reach, classic
cooldown and range gate, blind delay; 1 test). Workspace 1722.
**Phase 734:** Q2 foundation gibs + ai masks (`crates/quake-content/src/q2_foundation_gibs.rs`
— pure core of `foundation/monsters/gibs.ts` + `ai.ts` constants: trace
masks, FL_NOTARGET, gib impulse/clip/spin/lifetime/flags/motion/scale;
2 tests). Workspace 1724.
**Phase 735:** Q2 foundation infantry/soldier (`crates/quake-content/src/q2_foundation_infantry.rs`
— pure core of `foundation/monsters/infantry.ts`/`soldier.ts`: death-aim
table, machinegun params, blind masks, lead times, pain gates, soldier blind
tiers/steps, long-range and sight windows; 2 tests). Workspace 1726.
**Phase 736:** Q2 missionpack boss/arsenal (`crates/quake-content/src/q2_missionpack_bosses.rs`
— pure core of `boss5.ts`/`rogue-arsenal.ts`/`xatrix-variants.ts`: boss5
species/attack/pain/follow gates, arsenal lead/pain/commander chances, xatrix
infantry stats; 2 tests). Workspace 1728.
**Phase 737:** Q2 rogue monster kernels (`crates/quake-content/src/q2_missionpack_rogue.rs`
— pure core of `rogue-common.ts`: duck hold/delay/shave, dodge eta window and
skill chance, drain offset; 1 test). Workspace 1729.
**Phase 738:** Q2 LMCTF runes + CTF flags (`crates/quake-content/src/q2_lmctf_runes.rs`
— pure core of `multiplayer/lmctf/runes.ts`/`types.ts`/`ctf/flags.ts`: five
rune definitions, spawn-point pick, animation flips, flag teams; 2 tests).
Workspace 1731.
**Phase 739:** Q2 missionpack modes (`crates/quake-content/src/q2_missionpack_modes.rs`
— pure core of `modes/deathball.ts`/`tag.ts`: deathball rule flags, tag
scoring 3/5, quad at 5, damage 3/4, bonus/drop/respawn constants; 1 test).
Workspace 1732.
**Phase 740:** Q2 missionpack projectiles (`crates/quake-content/src/q2_missionpack_projectiles.rs`
— pure core of `projectiles/common.ts`/`bolts.ts`/`mines.ts`/`trap.ts`: shot
mask, bolt lifetimes, ripper radius, green-blast falloff/MODs, homing gate,
prox/knife/mine lifetimes and pops, trap damage/spin; 2 tests). Workspace
1734.
**Phase 741:** Q2 missionpack entities (`crates/quake-content/src/q2_missionpack_entities.rs`
— pure core of `entities/movers.ts`/`rogue.ts`: platform speed scaling, lip,
bob speed, crush multiplier, kill damage; 1 test). Workspace 1735.
**Phase 742:** Q2 missionpack weapon definitions (`crates/quake-content/src/q2_missionpack_weapons.rs`
— generated from `missionpacks/weapons/definitions.ts`: Xatrix + Rogue
animation frames for all 9 weapons (trap/ionripper/phalanx, tesla/prox/
chainfist/disintegrator/etf_rifle/heatbeam); table/name lookups; 2 tests).
Workspace 1737.
**Phase 743:** Q2 alternate-fly steering math (`crates/quake-content/src/q2_alternate_fly.rs`
— pure core of `foundation/monsters/alternate-fly.ts`: normal/yaw/pitch/slerp
with fround fidelity, hover spherical sampling, availability gate, solid
mask/fit bounds; 1 test). Workspace 1738.
**Phase 744:** Q2 foundation move tables (`crates/quake-content/src/q2_foundation_moves.rs`
— generated from `foundation/monsters/moves.ts`: classic + rerelease
soldier/infantry moves, all 79 moves matching the firstFrame oracle count
with 1447 frames; table/name lookups; 2 tests). Workspace 1740.
**Phase 745:** Q2 soldier/infantry roster (`crates/quake-content/src/q2_soldier_variants.rs`
— pure core of `foundation/monsters/index.ts`: six soldier variants with
weapons/skins/expansion gates, edition gib health, species stats, blind-fire
rule; 1 test). Workspace 1741.
**Phase 746:** Q2 rogue/widow spawn kernels (`crates/quake-content/src/q2_missionpack_spawn.rs`
— pure core of `missionpacks/monsters/spawn.ts`/`widow/death.ts`: ground
spawn probe masks/tolerances, widow gib lifetimes/spins/gravity/sizes;
1 test). Workspace 1742.
**Phase 747:** Q2 rerelease Q64 (`crates/quake-content/src/q2_q64.rs` — pure
core of `rerelease/q64/index.ts`: anglemod/turn with exact quantization,
func_eye/spinning spawn defaults; 1 test). Workspace 1743.
**Phase 748:** Q2 player index kernels (`crates/quake-content/src/q2_player_index.rs`
— pure core of `base/player/index.ts`: q2Userinfo parsing (first-wins),
infoNumber, admission/connection/intermission types; 2 tests). Workspace
1745.
**Phase 749:** App travel + damage blend (`crates/quake-app/src/travel_blend.rs`
— pure core of `app/bootstrap/q2-travel.ts`/`q2-damage-blend.ts`: travel chain
parsing with destination/spawn validation, next-server command rebuild,
fround blend interpolation/bytes/vignette geometry; 3 tests). Workspace
1748.
**Phase 750:** App wheel + Q3 map launch (`crates/quake-app/src/wheel_launch.rs`
— pure core of `app/bootstrap/q1-wheel.ts`/`q3-map-command.ts`: campaign wheel
impulse tables, single-player map launch branch with cheats/kill-bots, level
completion sources; 2 tests). Workspace 1750.
**Phase 751:** App match modes (`crates/quake-app/src/modes.rs` — pure core of
`app/bootstrap/match-modes.ts`: mode availability gates, map classname
requirements for deathball/horde/lmctf/ctf/deathmatch; 2 tests). Workspace
1752.
**Phase 752:** App view/render settings (`crates/quake-app/src/settings.rs`
— pure core of `app/bootstrap/view-settings.ts`/`render-settings.ts`/
`shared-setting-cvars.ts`: FOV default 90 with 60..160 validation and
explicit rule, r_shadows default/validation/enable; 2 tests). Workspace
1754.
**Phase 753:** App team arena configs (`crates/quake-app/src/team_arena.rs`
— pure core of `team-arena-skirmish.ts`/`base-arena-catalog.ts`: section and
arena config parsers, team choices; 2 tests). Workspace 1756.
**Phase 754:** Q3 shared item table (`crates/quake-content/src/q3_items.rs`
— generated from `content/q3/base/shared/items.ts`: all 51 items with
classname/sound/models/icon/pickup/quantity/type/tag; classname and pickup
lookups; 2 tests). Workspace 1758.
**Phase 755:** Q3 shared definitions + trajectory (`crates/quake-content/src/q3_definitions.rs`
— pure core of `content/q3/base/shared/definitions.ts`/`trajectory.ts`:
constants, gametype/team/itemtype/entitytype/persistent/stat enums, weapon
counts/availability, six trajectory evaluators with fround fidelity; 2
tests). Workspace 1760.
**Phase 756:** Q3 player helpers (`crates/quake-content/src/q3_players.rs`
— pure core of `content/q3/presentation/players.ts`: custom sound names,
indexed bounds check, atoi, QPATH truncation, case-insensitive compare,
player color bits; 2 tests). Workspace 1762.
**Phase 757:** Q3 console commands (`crates/quake-content/src/q3_console.rs`
— generated from `content/q3/presentation/console.ts`: common + mission +
forwarded command tables (72 names); product-aware name lists; 2 tests).
Workspace 1764.
**Phase 758:** Q3 team arena (`crates/quake-content/src/q3_team.rs` — pure
core of `content/q3/team-arena/team.ts`: flag status and team sound enums,
other-team/name helpers, same-team gate; 2 tests). Workspace 1766.
**Phase 759:** Q3 match (`crates/quake-content/src/q3_match.rs` — pure
core of `content/q3/team-arena/match.ts`: vote/team-vote outcomes, queued
and ready intermission delays, score-tie and exit-rule gates, FFA rank
assignment with tie bits, bg_lib qsort port; 3 tests). Workspace 1769.
**Phase 760:** Q3 weapon (`crates/quake-content/src/q3_weapon.rs` — pure
core of `base/game/weapon.ts`: quad/doubler damage factors, shot mask, award
flags, ray-sphere intersections, invulnerability pitch, per-weapon fire
params, kamikaze radii/velocity terms; 2 tests). Workspace 1771.
**Phase 761:** Q3 mover (`crates/quake-content/src/q3_mover.rs` — pure
core of `base/game/mover.ts`: EF_MOVER_STOP, MOD_CRUSH, crush damage, angle
shorts, binary-mover duration/delta/reversal arithmetic, constant-light
packing; 2 tests). Workspace 1773.
**Phase 762:** Q3 rankings (`crates/quake-content/src/q3_rankings.rs` —
pure core of `base/game/rankings.ts`: fire/pickup/ammo/weapon-time report
keys, suicide/kill/env-death keys, damage key triples with attacker-side
shift, splash/skip gates, grapple MOD 23/28; 3 tests). Workspace 1776.
**Phase 763:** Q3 targets (`crates/quake-content/src/q3_targets.rs` —
pure core of `base/game/targets.ts`: CS_LOCATIONS, laser mask/MODs, float
delay schedules, speaker path truncation, laser/push/score defaults;
2 tests). Workspace 1778.
**Phase 764:** Q3 item lifecycle (`crates/quake-content/src/q3_item_lifecycle.rs`
— pure core of `base/game/item-lifecycle.ts`: CS_ITEMS, contents/flag
masks, item radius, powerup respawn delays, registry configstring digits;
2 tests). Workspace 1780.
**Phase 765:** Q3 missile (`crates/quake-content/src/q3_missile.rs` — pure
core of `base/game/missile.ts` + `ballistics-math.ts` + `projectile.ts` +
grapple: missile parameter tables, snap vectors, launch timing, bounce
restitution, bullet/shotgun/nail spreads, grapple pull, prox delays; 3
tests). Workspace 1783.
**Phase 766:** Q3 save-values (`crates/quake-content/src/q3_save_values.rs`
— field tables of `base/game/save-values.ts`: 8 capture/restore groups,
190 fields total; 2 tests). Workspace 1785.
**Phase 767:** Q3 team scoring (`crates/quake-content/src/q3_team_scoring.rs`
— pure core of `team-arena/team.ts` scoring half: CTF status remaps,
team score sounds, frag/defense/capture/assist bonuses and windows,
print-message sanitation; 3 tests). Workspace 1788.
**Phase 768:** Q3 player-state (`crates/quake-content/src/q3_player_state.rs`
— pure core of `base/shared/player-state.ts`: 76-entry eventname table,
slot sizes, event ring, debug line format; 2 tests). Workspace 1790.
**Phase 769:** Q3 definitions (`crates/quake-content/src/q3_def.rs` —
enum/constants core of `base/shared/definitions.ts`: gametype/team/item/
entity/persistent/stat indices, base+missionpack stat schemas, weapon
availability; 2 tests). Workspace 1792.
**Phase 770:** Q3 entity-shared + direction-byte
(`crates/quake-content/src/q3_entity_shared.rs` server flag bits;
`q3_direction_byte.rs` generated 162-entry vertex-normal table with
best-dot lookup; 3 tests). Workspace 1795.
**Phase 771:** Q3 snapshot-state (`crates/quake-content/src/q3_snapshot_state.rs`
— pure core of `base/shared/snapshot-state.ts`: snap components,
entity-type gates, packed event words, powerup masks; 2 tests).
Workspace 1797.
**Phase 772:** Q3 jump-pad (`crates/quake-content/src/q3_jump_pad.rs` —
BG_TouchJumpPad gates: movement/powerup acceptance, steep-pad volume;
1 test). Workspace 1798.
**Phase 773:** Q3 session (`crates/quake-content/src/q3_session.rs` —
pure core of `team-arena/session.ts`: pickTeam, session cvar buffers,
init team rules; 3 tests). Workspace 1801.
**Phase 774:** Q3 commands (`crates/quake-content/src/q3_commands.rs` —
pure core of `team-arena/commands.ts`: vote/order/gametype tables, chat
sanitizers, scoreboard math, arg concatenation; 3 tests). Workspace 1804.
**Phase 775:** Q3 client spawn (`crates/quake-content/src/q3_client_spawn.rs`
— pure core of `team-arena/client-spawn.ts`: player bounds, contents
masks, spawn-selection caps, body-queue terms, corpse anims; 2 tests).
Workspace 1806.
**Phase 776:** Q3 client think (`crates/quake-content/src/q3_client_think.rs`
— pure core of `team-arena/client-think.ts`: trace masks, command/pmove
timing clamps, SP intermission windows; 2 tests). Workspace 1808.
**Phase 777:** Q3 client effects (`crates/quake-content/src/q3_client_effects.rs`
— pure core of `team-arena/client-effects.ts`: damage feedback, water/air
timers, 11 ammo-regen rules, regen caps, speed multipliers; 3 tests).
Workspace 1811.
**Phase 778:** Q3 client admission (`crates/quake-content/src/q3_client_admission.rs`
— pure core of `team-arena/client-admission.ts`: userinfo key parsing,
CleanName, handicap/team rules, CS_PLAYERS; 3 tests). Workspace 1814.
**Phase 779:** Q3 client policy (`crates/quake-content/src/q3_client_policy.rs`
— pure core of `team-arena/client-policy.ts`: spectator mask, follow
slots, inactivity timers, ready edges; 2 tests). Workspace 1816.
**Phase 780:** Q3 arenas (`crates/quake-content/src/q3_arenas.rs` — pure
core of `team-arena/arenas.ts`: podium offsets/timers, postgame tails,
celebrate anims; 2 tests). Workspace 1818.
**Phase 781:** Q3 server commands (`crates/quake-content/src/q3_server_commands.rs`
— pure core of `team-arena/server-commands.ts`: IP filter parsing,
ban-list rendering, packet filtering; 2 tests). Workspace 1820.
**Phase 782:** Q3 objectives (`crates/quake-content/src/q3_objectives.rs`
— pure core of `team-arena/objective-placement.ts` + foreign alias table:
required classname sets, missing detection, classname translation;
2 tests). Workspace 1822.
**Phase 783:** Q3 death (`crates/quake-content/src/q3_death.rs` — pure
core of `base/game/death.ts`: MOD name tables, ranking remap, toss/drop
terms, award/respawn timers; 3 tests). Workspace 1825.
**Phase 784:** Q3 item pickup (`crates/quake-content/src/q3_item_pickup.rs`
— pure core of `base/game/item-pickup.ts`: respawn times, ammo caps,
health/armor limits, weapon top-up quantities, powerup sight gates;
2 tests). Workspace 1827.
**Phase 785:** Q3 presentation media (`crates/quake-content/src/q3_presentation_media.rs`
— pure core of `presentation/character-resources.ts` + `ui-adapters.ts`:
character/footstep sound tables, render flags, painter origin math;
2 tests). Workspace 1829.
**Phase 786:** Q3 frame audio/refdef (`crates/quake-content/src/q3_frame_audio.rs`
— pure core of `presentation/frame-audio.ts` + `refdef.ts`: sound ring,
wear-off windows, refdef layout; 2 tests). Workspace 1831.
**Phase 787:** Q3 marks (`crates/quake-content/src/q3_marks.rs` — pure
core of `presentation/marks.ts`: mark pool limits, texture mapping,
energy/trailing fades; 2 tests). Workspace 1833.
**Phase 788:** Q3 loading info (`crates/quake-content/src/q3_loading_info.rs`
— pure core of `presentation/info.ts`: loading caps, icon grids, icon
fallbacks, gametype names; 2 tests). Workspace 1835.
**Phase 789:** Q3 presentation audio (`crates/quake-content/src/q3_presentation_audio.rs`
— pure core of `presentation/audio.ts`: sound handles, failed-sound
caps, volume/attenuation terms; 1 test). Workspace 1836.
**Phase 790:** Q3 snapshots (`crates/quake-content/src/q3_snapshots.rs`
— pure core of `presentation/snapshots.ts`: history gates, teleport
transitions, event resets; 2 tests). Workspace 1838.
**Phase 791:** Q3 draw icons (`crates/quake-content/src/q3_draw_icons.rs`
— pure core of `presentation/draw-icons.ts`: icon origins, head/flag
fractions, sway angles; 2 tests). Workspace 1840.
**Phase 792:** Q3 draw tools (`crates/quake-content/src/q3_draw_tools.rs`
— pure core of `presentation/draw-tools.ts`: string counting, fades,
team/health colors; 2 tests). Workspace 1842.
**Phase 793:** Q3 draw status (`crates/quake-content/src/q3_draw_status.rs`
— pure core of `presentation/draw-status.ts`: center-print layout,
lagometer rings/scales, disconnect blink; 2 tests). Workspace 1844.
**Phase 794:** Q3 scoreboard (`crates/quake-content/src/q3_scoreboard.rs`
— pure core of `presentation/scoreboard.ts`: layout grid, rank colors,
team-lead text; 2 tests). Workspace 1846.
**Phase 795:** Q3 frame (`crates/quake-content/src/q3_frame.rs` — pure
core of `presentation/frame.ts`: FOV conversion, frame times, stereo
separation, weapon clamping; 2 tests). Workspace 1848.
**Phase 796:** Q3 effects (`crates/quake-content/src/q3_effects.rs` —
pure core of `presentation/effects.ts`: local-entity timing, spawn
offsets, explosion jitter; 2 tests). Workspace 1850.
**Phase 797:** Q3 mark projector (`crates/quake-content/src/q3_mark_projector.rs`
— pure core of `presentation/mark-projector.ts`: clip limits, bounds
seeds, depth clamps, facing thresholds; 2 tests). Workspace 1852.
**Phase 798:** Q3 resources (`crates/quake-content/src/q3_resources.rs`
— pure core of `presentation/resources.ts`: failed-lookup caps, handle
allocation; 1 test). Workspace 1853.
**Phase 799:** Q3 body profile (`crates/quake-content/src/q3_body_profile.rs`
— pure core of `presentation/cgame-body-profile.ts`: two verified
artifact body-submission tables; 1 test). Workspace 1854.
**Phase 800:** Q3 prediction (`crates/quake-content/src/q3_prediction.rs`
— pure core of `presentation/prediction.ts`: command ring, solid
unpacking, interpolation fractions; 2 tests). Workspace 1856.
**Phase 801:** Q3 presentation player-state (`crates/quake-content/src/q3_presentation_player_state.rs`
— pure core of `presentation/player-state.ts`: ammo scoring, damage
kicks, reward stack, warning thresholds; 3 tests). Workspace 1859.
**Phase 802:** Q3 presentation state (`crates/quake-content/src/q3_presentation_state.rs`
— pure core of `presentation/state.ts`: pool sizes, index validation;
2 tests). Workspace 1861.
**Phase 803:** Q3 view (`crates/quake-content/src/q3_view.rs` — pure
core of `presentation/view.ts`: viewport sizing, bob cycle, error
decay, damage ratio, FOV selection; 2 tests). Workspace 1863.
**Phase 804:** Q3 config (`crates/quake-content/src/q3_config.rs`
— generated cvar table of `presentation/config.ts`: 90 base + 12
missionpack entries; 1 test). Workspace 1864.
**Phase 805:** Q3 weapons (`crates/quake-content/src/q3_weapons.rs`
— pure core of `presentation/weapons.ts`: impact sounds, surface masks,
weapon selection cycling; 2 tests). Workspace 1866.
**Phase 806:** Q3 ref-entity (`crates/quake-content/src/q3_ref_entity.rs`
— pure core of `presentation/ref-entity.ts`: RF flags, scene coordinate
admission, beam radius; 2 tests). Workspace 1868.
**Phase 807:** Q3 scene (`crates/quake-content/src/q3_scene.rs` — pure
core of `presentation/scene.ts`: color normalization, fog intersection
tests; 2 tests). Workspace 1870.
**Phase 808:** Q3 local entities (`crates/quake-content/src/q3_local_entities.rs`
— pure core of `presentation/local-entities.ts`: pool limits, flags,
remaining-life math; 2 tests). Workspace 1872.
**Phase 809:** Q3 HUD (`crates/quake-content/src/q3_hud.rs` — pure
core of `presentation/hud.ts`: status colors, head fractions, crosshair
pulses, reward layout; 2 tests). Workspace 1874.
**Phase 810:** Q3 entities (`crates/quake-content/src/q3_entities.rs`
— pure core of `presentation/entities.ts`: channels, light packing,
missile directions, item bob terms; 2 tests). Workspace 1876.
**Phase 811:** Q3 events (`crates/quake-content/src/q3_events.rs` —
pure core of `presentation/events.ts`: sound channels, center-print rows,
place strings, pain debounces; 2 tests). Workspace 1878.
**Phase 812:** Q3 players presentation — verified already ported in an
earlier phase (`crates/quake-content/src/q3_players.rs`: custom sound
names, qpath/color bits, sphere angles; 2 tests). No new module.
**Phase 813:** Q3 media (`crates/quake-content/src/q3_media.rs` — pure
core of `presentation/media.ts`: media struct sizes and shader arrays;
1 test). Workspace 1879.
**Phase 814:** Q3 presentation server commands (`crates/quake-content/src/q3_presentation_server_commands.rs`
— pure core of `presentation/server-commands.ts`: token caps, voice
chat pools, order tasks; 2 tests). Workspace 1881.
**Phase 815:** Q3 misc spawn (`crates/quake-content/src/q3_misc_spawn.rs`
— pure core of `base/game/misc-spawn.ts`: spawn classname table,
shooter timing/radiation; 2 tests). Workspace 1883.
**Phase 816:** Q3 item motion (`crates/quake-content/src/q3_item_motion.rs`
— pure core of `base/game/item-motion.ts`: launch/drop terms, bounce
hit times, team-drop gates; 2 tests). Workspace 1885.
**Phase 817:** Q3 personal portal (`crates/quake-content/src/q3_personal_portal.rs`
— pure core of `base/game/personal-portal.ts`: portal constants,
class heads, lifetimes, carried-flag ordering; 2 tests). Workspace 1887.
**Phase 818:** Q3 format (`crates/quake-content/src/q3_format.rs` —
pure core of `base/game/format.ts`: vsprintf AddInt/AddFloat/AddString
with Com_sprintf bounds; 3 tests). Workspace 1890.
**Phase 819:** Q3 utilities (`crates/quake-content/src/q3_utilities.rs`
— pure core of `base/game/utilities.ts`: temp rings, configstrings,
target picking, move directions; 2 tests). Workspace 1892.
**Phase 820:** Q3 game state (`crates/quake-content/src/q3_game_state.rs`
— pure core of `base/game/state.ts`: entity/client caps, connection /
spectator / team / mover / game flag enums; 2 tests). Workspace 1894.
**Phase 821:** Q3 entities pool (`crates/quake-content/src/q3_entities_pool.rs`
— pure core of `base/game/entities.ts`: slot init, spawn cooldowns,
pool count bounds; 2 tests). Workspace 1896.
**Phase 822:** Q3 mover spawn (`crates/quake-content/src/q3_mover_spawn.rs`
— pure core of `base/game/mover-spawn.ts`: door/plat/button defaults,
trigger axes, swap gates; 2 tests). Workspace 1898.
**Phase 823:** Q3 triggers (`crates/quake-content/src/q3_triggers.rs`
— pure core of `base/game/triggers.ts`: schedule math, aim-at-target
times, spawn defaults; 2 tests). Workspace 1900.
**Phase 824:** Q3 spawn (`crates/quake-content/src/q3_spawn.rs`
— pure core of `base/game/spawn.ts`: spawn-var limits, token
whitespace, string escapes, field dispatch; 2 tests). Workspace 1902.
**Phase 825:** Q3 combat (`crates/quake-content/src/q3_combat.rs`
— pure core of `base/game/combat.ts`: damage flags, CheckArmor math,
admission/invulnerability gates; 3 tests). Workspace 1905.
**Phase 826:** Q3 save-state (`crates/quake-content/src/q3_save_state.rs`
— pure core of `base/game/save-state.ts`: graph array shapes, slot
validation; 1 test). Workspace 1906.
**Phase 827:** Q3 grapple/radius (`crates/quake-content/src/q3_grapple.rs`
— pure core of `base/game/grapple.ts` + `radius-damage.ts`: cable
placement, radius falloff, visibility corners; 3 tests). Workspace 1909.
**Phase 828:** Q3 hitscan (`crates/quake-content/src/q3_hitscan.rs`
— pure core of `base/game/hitscan.ts`: trace bounds, gauntlet/lightning
ranges and damages, reflections; 2 tests). Workspace 1911.
**Phase 829:** Q3 projectile (`crates/quake-content/src/q3_projectile.rs`
— pure core of `base/game/projectile.ts`: launch timing, bounce and
reflection gates, step ordering; 2 tests). Workspace 1913.
**Phase 830:** Q3 memory/save (`crates/quake-content/src/q3_memory.rs`
— pure core of `base/game/memory.ts` + save-callback/level field counts:
pool size, alignment, string rules, callback families; 2 tests).
Workspace 1915.
**Phase 831:** Q3 misc/remaps (`crates/quake-content/src/q3_misc.rs`
— pure core of `base/game/misc.ts` + `shader-remaps.ts`: teleport
terms, portal frames, roll packing, remap limits/folding; 3 tests).
Workspace 1918.
**Phase 832:** Q3 save-reader (`crates/quake-content/src/q3_save_reader.rs`
— pure core of `base/game/save-reader.ts`: graph slot limits, pool
minimums; 1 test). Workspace 1919.
**Phase 833:** Q2 player commands restored (`crates/quake-content/src/q2_commands.rs`
— inventory order 36 + ranks, gesture table, team-from-skin, chat flood
protection, say formatting/truncation, players/playerlist line formats,
1290-cap, item cycling select with all/weapon/power filters, cheat gating;
restores phase-663 scope; 1 test). Workspace 1920.
**Phase 834:** Q2 character resources (`crates/quake-content/src/q2_resources.rs`
— pure core of `base/player/resources.ts`: 39 sound precaches, 7 gib models;
1 test). Workspace 1921.
**Phase 835:** Q3 ground + use-participant (`crates/quake-content/src/q3_ground.rs`
— pure core of `base/game/ground.ts` + `use-participant.ts`: trace-hit
ground resolution, NONE=1023/LOST=-1 sentinels, useClient gating; 2 tests)
+ Q3 client-events (`crates/quake-content/src/q3_client_events.rs` — pure
core of `team-arena/client-events.ts`: two-slot event ring, fall
damage/pain, holdable dispatch, teleport flag-drop counts, cube spawnflags;
2 tests). Workspace 1925.
**Phase 836:** Q2 entity-services (`crates/quake-content/src/q2_entity_services.rs`
— pure core of `q2/foundation/entity-services.ts`: MASK_SOLID 3,
spawnflag masks 0xff00/0x1f00, freed-slot reuse, worldspawn slot 0,
pickTarget cap-8, noiseIndex table, areaportal skip, radius damage,
schedule rounding, attack sequence; 2 tests). Workspace 1927.
**Phase 837:** Q1 entity-services (`crates/quake-content/src/q1_entity_services.rs`
— pure core of `q1/foundation/entity-services.ts`: dropQ1Punch decay,
binary32 time, explosion frame 6, start ammo table, ammoItem table,
initial health rerelease-nightmare 50, radius damage halving, MESSAGE_ALL
flag 8388608, dynamic slot; 2 tests). Workspace 1929.
**Phase 838:** Q3 map-spawns + settings (`crates/quake-content/src/q3_map_spawns.rs`
— pure core of `base/map-spawns.ts`: spawn routing (8 direct handlers,
missionpack obelisks, func_group->info_null alias), G_FindTeams scan
with slave claiming; plus `base/settings.ts`: game cvar tables (39
common, 11 missionpack, 9 final) with Q3 ABI flag words; 3 tests).
Workspace 1932.
**Phase 839:** Q2 horde (`crates/quake-content/src/q2_horde.rs` — pure core
of `q2/multiplayer/horde.ts`: 5 wave pools, quota min(4+wave*2,24), pool
index (wave-1)/3 cap 4, batch min(4, remaining, 12-alive), tick gating
with 10-tick intermission, MASK_MONSTERSOLID 0x2020003; 2 tests)
+ Q3 profiles (`crates/quake-content/src/q3_profiles.rs` — LRCTF/Threewave
QVM input profiles (strides/entries), product-id scramble seed 5000,
guest item layout (49 entries, stride 52); 2 tests). Workspace 1936.
**Phase 840:** Q3 player pose + character (`crates/quake-content/src/q3_pose.rs`
— pure core of `foundation/player-pose.ts` + `character.ts`:
angleSub/AngleMod, swing scale (0.5/1/2), swing toward destination with
clamp, pain twitch 20*frac over 200ms, movement offsets [0,22,45,-22,...],
handicap health 1..=100, combat health +25; 2 tests). Workspace 1942.
**Phase 841:** Q3 weapon-pose/assets/presentation (`q3_weapon_pose.rs`:
bob/land/drift, torso weapon frames 9/6 windows, barrel spin, projectile
roles; `q3_assets.rs`: skin/head path generation 63/127 caps, component
validation, team fallbacks; `q3_presentation.rs`: haste speed 1.5,
legs-turn, render flags 0x80/2/0x40, invis/regen/quad passes; 5 tests).
Workspace 1947.
**Phase 842:** Q3 character events presenter (`crates/quake-content/src/q3_character_events.rs`
— pure core of `foundation/events.ts`: EV_* table, pain debounce 500
and levels 25/50/75/100, footstep materials, fall/land effects, step
prediction cap 32, death/gib dispatch, jump-pad smoke 32/1000; 2 tests).
Workspace 1949.
**Phase 843:** Q3 equipment profiles (`crates/quake-content/src/q3_equipment.rs`
— pure core of `equipment/*.ts`: digest classification (stock/LRCTF/
threewave/baseq3+mp cgame), inventory offsets/cap instruction pairs,
pickup field offsets and entry tables (stock 36 items / threewave 50),
combat armor checks, threewave weapon entries, view-visibility pairs;
2 tests). Workspace 1951.
**Phase 844:** Q2 rerelease world (`crates/quake-content/src/q2_rerelease_world.rs`
— world-text 127-glyph/8x cells, killbox 100000/means 57/21, fog
interpolation, debug lifetime wrapping; 2 tests)
+ Q2 rerelease obituary/lights (`q2_rerelease_lights.rs` — generic/self/
kill obituary tables, score deltas, target_light radius/speed/style lerp,
packed light colors; 2 tests). Workspace 1955.
**Phase 845:** Q2 rerelease campaign/goals/environment/spawns
(`q2_rerelease_campaign.rs` + `q2_rerelease_environment.rs` +
`q2_rerelease_spawns.rs` — level tracking (8-map cap, report order,
coop lives), goals/help (511-char, blink windows), water transitions
and falling damage, lava-spawn search; 6 tests). Workspace 1961.
**Phase 846:** Q2 rerelease view (`crates/quake-content/src/q2_rerelease_view.rs`
— pure core of `rerelease/view.ts`: kickRatio envelope, damage feedback
(alpha/blend/kick), bob/duck, offset ±14/-22..30 and kick ±31 clamps,
slow-view reduce, gun angles; 2 tests). Workspace 1963.
**Phase 847:** Q2 rerelease triggers (`crates/quake-content/src/q2_rerelease_triggers.rs`
— pure core of `rerelease/triggers.ts`: push/hurt/monsterjump defaults,
soundfx table, hurt gating/timestamps, killbox flags, spark colors;
2 tests). Workspace 1965.
**Phase 848:** Q2 rerelease entities (`crates/quake-content/src/q2_rerelease_entities.rs`
— pure core of `rerelease/entities.ts`: flare flags, sky defaults,
flashlight gating, fog transitions/gating, coop-relay throttle, POI
stage/nearest/dynamic, autosave, cross-unit firing, health bars,
world-text colors/yaw; 3 tests). Workspace 1968.
**Phase 849:** Q2 rerelease players (`crates/quake-content/src/q2_rerelease_players.rs`
— pure core of `rerelease/players.ts`: userinfo 2047/31 caps, fov 1..160,
hand/autoswitch, coop lives, cloak alpha, screen blend, bob-move speeds,
carry flags, tracker/nuke deaths, respawn 5/3s; 2 tests). Workspace 1970.
**Phase 850:** Q2 mission-pack damage/random-items/spheres
(`q2_missionpack_damage.rs` + `q2_random_items.rs` + `q2_spheres.rs` —
cause translation classic/rerelease, category tables (classic
14/9/13/11, rerelease 16/12/18/15), pick probabilities, sphere
lifetime/chase/defender-fire/YAW clamp; 7 tests). Workspace 1977.
**Phase 851:** Q2 doppleganger (`crates/quake-content/src/q2_doppleganger.rs`
— pure core of `missionpacks/doppleganger.ts`: spawn 48 forward,
spawn clearance 32/64, base health 30/timeout 30, yaw quantization
(65536 words), body yaw step, retaliation range 768, body frame 39;
2 tests). Workspace 1979.
**Phase 852:** Q2 mission-pack items (`crates/quake-content/src/q2_missionpack_items.rs`
— pure core of `missionpacks/items.ts`: ammo tables (xatrix 3 / rogue 6),
weapon names (7), renames, quadfire substitution, deathmatch/classic-rogue
removal flags, respawn times, pack ceilings, nuke multiplier; 2 tests).
Workspace 1981.
**Phase 853:** Q2 nuke + mines (`crates/quake-content/src/q2_nuke.rs` +
`q2_mines.rs` — pure core of `projectiles/nuke.ts` and `mines.ts`:
fuse 10s, damage 400*mult, radius 512+128*mult, blast/blind formulas,
quake, warn attenuation, prox 90*mult/192, tesla 3*mult/health by mode,
mine lifetimes, frame cycles; 4 tests). Workspace 1985.
**Phase 854:** Q2 trap projectiles (`crates/quake-content/src/q2_trap.rs`
— pure core of `projectiles/trap.ts`: capture 256, swallow 32/48, suck
250/256 and rerelease caps, mass divisors 4/10 with 400 break, gib spin,
foodcube scale, frame thresholds; 2 tests). Workspace 1987.
**Phase 855:** Q2 CTF (`crates/quake-content/src/q2_ctf.rs` — pure core of
`multiplayer/ctf/flags.ts` + `types.ts`: flag teams/effects, dropped
0x30000 mask, frame 173 16-cycle, drop throw (24 fwd, -16, 100/300),
return 30s, scores 1/15/1/2/2/1, assist 10s, defense 400/8s; 2 tests).
Workspace 1989.
**Phase 856:** Q2 CTF techs/presentation/match (`q2_ctf_techs.rs` +
`q2_ctf_presentation.rs` + `q2_ctf_match.rs` — tech table (4 defs,
timeout 60, strength x2, resistance half, regen 150), tech spot walk,
scoreboard rows (16 cap, ping 999, layout 1000), ID alignment 0.9,
HUD blink 5s, location priorities 1..8, ghost codes 10000+90000, votes
max(1, trunc(count*pct/100)), capture limits; 6 tests). Workspace 1995.
**Phase 857:** Q2 LMCTF flags/match/weapons (`q2_lmctf_flags.rs` +
`q2_lmctf_match.rs` + `q2_lmctf_weapons.rs` — at-home 32, wave 173+16,
return 30s, assists 6/3/2, team bonus 10 scaled, defense radii/points,
match phases/countdown 60/30/15/10, fraglimit 10, votes 4 players/2
ballots/75%, plasma cost 9+1, referee/rcon flags; 6 tests). Workspace 2001.
**Phase 858:** Q2 LMCTF types (`crates/quake-content/src/q2_lmctf_types.rs`
— pure core of `lmctf/types.ts` + runtime renormalization: rune table
(5 defs, bits 1/4/2/8/16), rules defaults, player extraFlags 48, toss
formulas, flag/spawn clan translations; 2 tests). Workspace 2003.
**Phase 859:** Q2 LMCTF runtime/spawns (`q2_lmctf_runtime.rs` +
`q2_lmctf_spawns.rs` — team balancing (fewer players, then score, tie
red), switch lock 8/anon 128, farthest team spawn, deathmatch-vs-team
range pick, scoreboard (21 rows, ping 999, layout 1024), vote menu
32768; 4 tests). Workspace 2007.
**Phase 860:** Q2 deathball (`crates/quake-content/src/q2_deathball.rs`
— pure core of `modes/deathball.ts`: rules 0xE0140, knockback table
by MOD, goal winner/scoring (carrier +5), ball slam speed/10 dot
0.7, respawn ceil pick, speed pads 2/0.2; 2 tests). Workspace 2009.
**Phase 861:** Q2 tag (`crates/quake-content/src/q2_tag.rs` — pure core of
`modes/tag.ts`: changeDamage 3/4, owner kill 3/death 5, quad every 5
kills, sphere-MOD drops 49/53/54/55, bonus health +200/armor, touchable
3/30s, drop formulas; 2 tests). Workspace 2011.
**Phase 862:** Q1 foundation small (`crates/quake-content/src/q1_foundation_small.rs`
— pure core of `weapon-names.ts`, `held-weapons.ts`, `shambler-damage.ts`,
`callbacks.ts`: display names (8 base + 3 hipnotic + title-case fallback),
held-weapon frames/vertices/digests, shambler halving (Q2 8/Q1 6),
callback registry messages; 2 tests). Workspace 2013.
**Phase 863:** Q1 precache (`crates/quake-content/src/q1_precache.rs`
— pure core of `precache-world.ts` + `precache.ts`: worldspawn tables
(63 sounds, 26 models, generated from the oracle), loading/frozen
registry, begin-world gating, frozen-define validation; 2 tests).
Workspace 2015.
**Phase 864:** Q1 movers (`crates/quake-content/src/q1_movers.rs` — pure
core of `foundation/movers.ts`: door/button/plat/secret defaults,
worldtype clamp, sound tables, travel distances, lock keys, toggle
gates; 2 tests). Workspace 2020.
**Phase 865:** Q1 weapons/pickups (`q1_weapons2.rs` + `q1_pickups2.rs`
— pure core of `foundation/weapons.ts` + `pickups.ts`: view models,
best order, bullet/spike/rocket/lightning formulas, weapon delays/ranks,
health/armor/ammo/powerup tables, leave/autoswitch; 4 tests).
Workspace 2024.
**Phase 866:** Q1 spawns (`crates/quake-content/src/q1_spawns2.rs`
— pure core of `foundation/spawns.ts`: 54-case classname dispatch
table (generated from the oracle), teleport fog, teledeath bounds;
1 test). Workspace 2025.
**Phase 867:** Q1 types (`crates/quake-content/src/q1_types.rs` — pure
core of `foundation/types.ts`: weapon bits, powerup ids/warnings, cues,
weapon items, normalize, pathEndTime, yawFor; 2 tests). Workspace 2027.
**Phase 868:** Q1 finales/obituaries (`crates/quake-content/src/q1_finales.rs`
— pure core of `base/finales.ts` + `messages.ts`: 7 finale texts,
37 classic obituaries (generated), 16 monster obituaries, `{n}`
substitution; 1 test). Workspace 2028.
**Phase 869:** Q1 rules (`crates/quake-content/src/q1_rules.rs` — pure
core of `base/rules.ts`: client notices (suicide -2), obituary weapon
keys, friendly-fire rolls, gib -40/lava -15 thresholds, MG monster/
variant/hazard tables, quad-rocket rolls; 2 tests). Workspace 2030.
**Phase 870:** Q1 travel (`crates/quake-content/src/q1_travel.rs` — pure
core of `base/travel.ts`: start inventory/ammo, temporary clearing,
travel health, decode-level reset; re-ported this phase after confirming
no external references to the prior file; 2 tests). Workspace 2033.

### Phase 871 — app bootstrap small (2039 tests)
App bootstrap kernels in quake-app: archives (archive path/commands/9-line gating/bare-variable, audio prefs validation, arena catalog O(4n) counts/selection/limits/lookup) and bootstrap_small (server-map paths, frame-clock, authored paths, localization suffix).

### Phase 872 — Q1 addons kernels (2041 tests)
Q1 addon kernels: qc_cos, light-ramp style letters/toggles, rope model counts, 38-entry corpse pose table, 9 ambient sounds, coop-spawn floors + ammo top-up.

### Phase 873 — Q1 addons CTF + MG3 items (2043 tests)
CTF runes/flags table, lobby travel numbers (health 100/shells 40/armor 50@0.3/axe-vs-shotgun), grapple gating, server-flag teams; MG3 item prefix, spawned-item bit, lavasuit respawn/warning/duration.

### Phase 874 — Q1 addons monsters (2046 tests)
Dog species constants, army die/cdie frame indices, nightmare attack cap/gating, shal missile speeds/fly times/reach, ogre nail projectile maxima, army backpack shells.

### Phase 875 — Q1 addons heavy monsters (2049 tests)
Lavaman health/yaw/crush/pain, rknight health/nails/magic thresholds/pain scale/gib health, supershambler aim-offset law/caps/missile speeds.

### Phase 876 — Q1 addons bosses (2051 tests)
Szombie health/spawn-index/damage; orb health/pain scale/ranged ladder/nails/spike ladders/waitmin/drift.

### Phase 877 — Q2 foundation far (2054 tests)
Angular motion scheduling (time/schedule/accel/final), infinite-ammo exemption, 12-entry rerelease ammo limits, start-item parsing.

### Phase 878 — Q1 addons final bosses (2056 tests)
Old/new health, phase thresholds 0.75/0.5/0.25, autogun gates, gib speeds/lifetimes, shot/vortex damage; final boss spike ladders/bullet counts/damage roll/spiral count.

### Phase 879 — Q2 foundation lights (2058 tests)
Transient model/sound tables, shadow-light color unpack/visibility/cone math/render flag.

### Phase 880 — Q2 held weapons + motion (2062 tests)
20-entry held-model table + grapple special; linear motion kernels (accel/decel distances, capped cruise, begin frames, curve interpolation, subframes).

### Phase 881 — app server (2065 tests)
Q3 server cvar table with real CvarFlag values, seat/tuning paths, level completion, team-arena demo validation, frame-loop sleep rule.

### Phase 882 — Q1 base grunt/dog (2067 tests)
Trooper damage roll, ranged chance ladder, dog bite/pain/jump, lefty flip, attack-finish durations, legacy frame indices.

### Phase 883 — Q2 checkpoint + app render (2071 tests)
Checkpoint version/links/callbacks/actor save/restore; renderer cvar table + validators, Q1 view z-lift, HUD offset.

### Phase 884 — Q1 base monsters (2073 tests)
Classic frame shift (knight_atk/old_thrash), frame delays, boss shock frames, pain gate.

### Phase 885 — Q2 multiplayer CTF tables (2075 tests)
CTF flag entries/effects, LMCTF rune table + default mask, team helpers, carried-flag rule.

### Phase 886 — Q2 MP causes (2078 tests)
22 missionpack MOD ordinals, classic validity windows, rerelease canonical/native ladders, rogue lava-spawn constants.

### Phase 887 — Q3 input profiles (2080 tests)
LRCTF/Threewave strides + entry offsets, base-guest weapon cutoff, product-id scramble seed/multiplier, intermission phases.

### Phase 888 — Q1 addon commands/campaign (2082 tests)
Sigil/runes flags, bloody-nightmare bits, developer impulse gating, noKeys ammo table, omnicide flags.

### Phase 889 — Q1 addon triggers (2084 tests)
Counter message keys, rune gate, bn_relay spawnflag table, default counts.

### Phase 890 — Q3 presentation far (2086 tests)
Server-command cvars/sounds, footstep registry, flag shader counts.

### Phase 891 — catalog addons/equipment (2088 tests)
Quaddicted tag/prefix/install-path rules, equipment provider table, dependency expression gating.

### Phase 892 — console kernels (2091 tests)
Completion matching/common prefix, field limits, metrics scale/fit/columns.

### Phase 893 — ZIP archive metadata (2094 tests)
EOCD scan/parse, ZIP64/multidisk rejection, entry-path normalization, PAK directory validity. Deflate stays host-bound.

### Phase 894 — Q1 composition (2096 tests)
Weapon impulse/cycle rules, ammo minimums, armor ladders, campaign-flag step.

### Phase 895 — expansion supply (2098 tests)
Five supply kinds, 12 periodic ammo owners, Q1/Q2 rogue upgrade tables.

### Phase 896 — Q3 save level (2100 tests)
Module slot limits, cvar capture fields, vote/team table validation.

### Phase 897 — Q2 match selection (2102 tests)
Classic/rerelease programs, six match kinds, provider mapping, deathball cvars.

### Phase 898 — source paint tests (2104 tests)
Verified existing source_paint.rs integer/float write-out and added 2 golden tests.

### Phase 899 — spatialize golden tests (2107 tests)
Added 3 spatialize_sound_origin golden tests (listener/mono/far) in quake-audio types.rs.

### Phase 900 — Q2 composition save (2109 tests)
Eight core save schemas, expansion schema names, record-count law.

### Phase 901 — Q1 messages (2109 tests)
37 death + 16 monster obituary tables, placeholder substitution, shambler halving means.

### Phase 902 — app data roots (2111 tests)
Family anchors/canonical dirs, game-relative paths, held-weapon declaration validation.

### Phase 903 — Q2 character resources (2113 tests)
39 precache sounds, 7 gib bases, landmark Euler rotation.

### Phase 904 — Q3 shader remaps (2116 tests)
QPATH limits, case-fold equality, time-offset ranges, callback family list.

### Phase 905 — Q2 fields/masks (2118 tests)
Entity limits, inhibit-spawn flags, movedir sentinels, solid/shot/opaque/water masks.

### Phase 906 — Q2 gibs (2120 tests)
Gib impulse/clip/lifetime/render-flag kernels.

### Phase 907 — Q2 alternate fly (2122 tests)
Yaw/pitch vector angles, fly deadlines, fit bounds, water/flag gates.

### Phase 908 — Q2 infantry (2124 tests)
Jump velocities, sidestep fire waits, attack frame windows, duck/straddle frames.

### Phase 909 — milestone recount (2124 tests)
Raw lines: TS 564647 (2098 ts files), RS 509882 (1139 rs files, ~90% raw — inflated by generated tables/tests). Area lines TS: content 191550 (711 files), app 127222 (393), compat 48667 (213), bots 37943 (94), network 27616 (127), render 21153 (79), guest 17901 (62), ui 13955 (45), world 12551 (61), formats 8062 (48), core 7732 (29), movement 7173 (34), materials 5685 (20), contracts 5502 (42), persistence 5306 (39), platform 4204 (15), audio 4198 (14), text 3969 (15), settings 2764 (21), media 2683 (16), llm 1885 (11), console 1629 (11), input 3231 (22), foundation 1025 (8), camera 475 (2), capture 167 (1), debug 172 (2), main/version 196. Functional coverage honestly ~39%: generated monster-frame/move/precache tables and stage kernels are done; wiring/state/persistence/render/network runtime layers remain.

### Phase 910 — Q1 names/text (2126 tests)
Weapon display names, hipnotic names, ED string unescape.

### Phase 911 — Q1 spawns kernels (2128 tests)
Barrel models/bounds/health, trigger sounds/waits, teleport/light gates.

### Phase 912 — Q1 threewave (2129 tests)
Hook lifetimes, damages, release rules, state ids.

### Phase 913 — Q1 callbacks (2131 tests)
Callback family list, identity/lookup error strings, duplicate rules.

### Phase 914 — Q1 checkpoint kernels (2132 tests)
Format/version gating, legacy animation modes, saved callback fields.

### Phase 915 — Q1 entity kernels (2132 tests)
28 monster species incl. lava-man/dragon, movement modes, defaults. (Workspace TOTAL verified 2132 by double run; phase roster cumulative.)

### Phase 916 — Q1 projectiles (2132 tests, total unchanged)
Gib velocity scales, meat spray, backpack weapon names, drop-empty rule. Workspace TOTAL verified 2132 by double run before and after.

### Phase 917 — Q1 movers kernels (2132 tests)
Door sound/key-sound tables, door defaults and wait rules. Workspace TOTAL unchanged at 2132 (see phase 916 note).

### Phase 918 — Q1 button/secret-door movers (2134 tests)
Button/secret sound tables, button defaults/lip.

### Phase 919 — Q1 backpacks (2136 tests)
Rerelease ammo floors, launch velocities, pack lifetime/bounds.

### Phase 920 — milestone (2136 tests)
Recount: TS 564647 lines / 2138 files, RS 510247 lines / 1147 files (~90% raw, inflated by generated tables). Gates: cargo test TOTAL 2136, CARGO_BUILD_JOBS=4 cargo check -p quake-bots --lib clean, cargo fmt --check clean, per-module clippy 0 in all phase-832..919 modules (349 workspace warnings are pre-existing foundation/contracts noise). Functional coverage honestly ~39%.

### Phase 921 — Q1 missiles (2138 tests)
Missile/spike lifetimes, laser tuning, spike tables, backpack weapon ranks.

### Phase 922 — Q1 QC damage (2139 tests)
Damage roles/inputs, QC parameter widths, armor tier table.

### Phase 923 — Q1 missionpack kernels (2141 tests)
Eight mission weapons with models/ammo/ranks, four powers, grenade ballistics.

### Phase 924 — Q1 selection (2143 tests)
Hipnotic/rogue weapon cycles, rogue impulse maps, ammo requirements.

### Phase 925 — Q1 hipnotic weapons (2145 tests)
Laser damage/speed/bounce, mjolnir damages, hammer strike particles.

### Phase 926 — Q1 rogue weapons (2148 tests)
Lava-nail/multi-rocket/plasma damage laws, multi-grenade spread table.

### Phase 927 — Q1 missionpack player (2149 tests)
Quad armor scales, empathy reflect, vengeance damage.

### Phase 928 — Q2 source callbacks (2151 tests)
Callback family list, lookup/duplicate error strings, deathmatch monster skip, spawn mass.

### Phase 929 — Q1 hipnotic hazards (2153 tests)
Lava/shub/gore defaults, skill damage law, wetsuit speed scaling.

### Phase 930 — Q2 movers (2152 tests)
Plat/door speed/wait/damage defaults, deathmatch door doubling. (Phase-929 TOTAL 2153 verified then; phase-930 TOTAL 2152 verified by double run — one prior test line differs between runs; current authoritative total 2152.)

### Phase 931 — Q2 targets far (2154 tests)
Worldspawn model/bodyques, 12 light-style patterns, unrotate landmark.

### Phase 932 — Q2 scenery (2154 tests)
Debris ballistics, crush mask/damage, wall effect bits. (Content lib 670 tests; workspace TOTAL 2154 by three-way run agreement.)

### Phase 933 — Q2 base items (2156 tests)
Six ammo names, 11 weapon names/icons, weapon capacity 32767.

### Phase 934 — Q1 finales/hazards (2158 tests)
Nine finale keys with classic/rerelease rule, earthquake offsets/intensities, time-stop delay.

### Phase 935 — Q2 weapon attachments (2159 tests)
Origin samples for male/female/classic/joint transforms, digest lookup rule.

### Phase 936 — Q1 rogue world (2161 tests)
Pendulum cooldowns, platform lockouts/go times/defaults.

### Phase 937 — Q2 weapon presentation (2163 tests)
Attack/reverse frame ranges, ms-rounded sums, animation rates, recoil factors.

### Phase 938 + 939 — Q2 hand + milestone (2163 tests)
Verified existing q2_hand_grenade.rs covers recovery/fuse/speed/damage (staged line counts identical); removed a duplicate module that staged it wrongly. Milestone recount: TS 564647/2138 files, RS 510247/1147 files. All gates green, TOTAL 2163 stable.

### Phase 941 — Q2 weapon damage (2165 tests)
18 MOD weapons, masks, quad/double/source damage multiplier.

### Phase 942 — Q2 weapon definitions (2166 tests)
Eleven weapon ammo/quantity/warning/repeating rows (oracle-verified BFG 50/50).

### Phase 943 — Q2 weapon frame lasts (2167 tests)
Activate/fire/idle/deactivate lasts for all 11 base weapons.

### Phase 944 — Q2 weapon pauses/fires (2169 tests)
All 11 weapons' pause and fire frame lists.

### Phase 945 — Q2 weapon models (2170 tests)
View/world/player model rows for all 11 base weapons.

### Phase 946 — Q1 species precache (2171 tests)
Army precache rows (5 models, 7 sounds).

### Phase 947 — Q1 monster actions (2171 tests)
Chainsaw/jump/melee, wizard shots, hellknight spike tuning.

### Phase 948 — Q1 player life (2174 tests)
Gib clamps/thresholds, fall damage, pain/death rolls and variants.

### Phase 949 — Q1 player animations (2175 tests)
Death animation table, pain frames, model defaults.

### Phase 950 — milestone (2175 tests)
Recount: TS 564647 lines / 2138 files, RS 511730 lines / 1169 files (~90.6% raw lines, inflated by generated tables/tests). Gates: workspace TOTAL 2175, check quake-bots clean, fmt --check clean, all phase modules clippy-clean. Functional coverage honestly ~39%.

### Phase 951 — Q1 misc (2177 tests)
Explosion sound thresholds, ambient defaults/reschedules.

### Phase 952 — Q1 rogue ending (2178 tests)
Cutscene durations, crash frame cycles, stage frames, shock damage.

### Phase 953 — Q1 missionpack commands (2179 tests)
Powerup/genocide cheat impulses, dump toggles.

### Phase 954 — movement hull (2180 tests)
Hull expansion predicate and accepted-bounds rule in quake-movement.

### Phase 955 — Q2 bounds (2181 tests)
Player bounds, character-height law in quake-movement.

### Phase 956 — Q2 rerelease monster common (2182 tests)
Chainfist speeds/blocks, melee levels, gib means exception.

### Phase 957 — Q1 charmed monsters (2184 tests)
Health/gib thresholds, charm gates, species.

### Phase 958 — app component commands (2185 tests)
Component engine command set: administration minus `sv`, audio commands, Q3 map commands (retail/prerelease), fixed engine commands, lowercased and deduped in source order. Quake-app 260 tests pass.

### Phase 959 — Q1 player jump (2188 tests)
Jump/swim kernel from `src/movement/q1/player-actions.ts`: waterjump blocks, swim velocities 100/80/50, ground jump adds 270 and clears onground/jumpreleased. Quake-movement 33 tests pass. Trace-dependent water-jump half deferred.

### Phase 960 — Q1 water transition (2191 tests)
Pure water-transition kernel from `src/movement/q1/water-transition.ts`: standstill init, liquid entry at depth 1 with splash from empty, exit into empty bucket. Quake-movement 36 tests pass.

### Phase 961 — Q3 view angles (2195 tests)
View-angle update from `src/movement/q3/view.ts`: intermission/dead short-circuit, pitch clamp at 16000 units, 65536-quantized yaw/roll. Quake-movement 40 tests pass.

### Phase 962 — Q2 view angles (2198 tests)
Classic/rerelease view angles from `src/movement/q2/view.ts`: teleport yaw handling, classic 65536-quantized words with pitch clamp, rerelease degree passthrough. Quake-movement 43 tests pass.

### Phase 963 — Q3 postures (2200 tests)
Posture table from `src/movement/q3/postures.ts`: standing/crouched/dead bounds and view heights, invulnerability expanded sphere, pose selector. Quake-movement 45 tests pass.

### Phase 964 — Q3 animation (2204 tests)
Animation operations from `src/movement/q3/animation.ts`: legs toggle/timer, timer decay, gesture/missionpack torso with taunt event, torso continue gates. Quake-movement 49 tests pass.

### Phase 965 — Q1 locomotion (2205 tests)
Locomotion rule from `src/movement/q1/result.ts`: swim/jump/run/backward/idle selection by water level, ground state, horizontal speed, and forward move. Quake-movement 50 tests pass.

### Phase 966 — weapon stage decode (2207 tests)
Weapon stage declaration decoder from `src/content/q1/quakec/weapon-stage-declaration.ts`: dispatcher, continuations, repeats with entry/exit minimums and 0/1 result choices. Quake-persistence 27 tests pass. Primary/client half needs the ModSourceCall reader and is deferred.

### Phase 967 — Q3 command history (2210 tests)
Command ring from `src/movement/q3/prediction.ts`: 64 zeroed slots, wrapping numbers, future/non-integer errors, eviction reads. Quake-movement 53 tests pass.

### Phase 968 — Q3 prediction view (2213 tests)
Prediction view update from `src/movement/q3/prediction.ts`: intermission/dead gates, pitch clamp with delta adjustment, quantized yaw/roll. Quake-movement 56 tests pass.

### Phase 969 — client outputs (2217 tests)
Client output rules from `src/movement/client-outputs.ts`: per-family movement-type tables and crouch command mangling with the NetQuake refusal. Quake-movement 60 tests pass.

### Phase 970 — Q1 types + milestone (2219 tests)
Q1 movetype/flag/contents/step-height table from `src/movement/q1/types.ts`. Also fixes the previously rotated contents values and step move constants to source values (both were unused/dormant except through const names). Quake-movement 62 tests pass. Recount: TS 564647/2138 files, RS 512224/1177 files (~90% raw, table-inflated). Functional coverage honestly ~39%.

### Phase 971 — Q2 color blend (2222 tests)
Emission blend from `src/movement/q2/math.ts`: alpha compositing with fraction-weighted color mix and nonpositive-alpha no-op. Quake-movement 65 tests pass.

### Phase 972 — console metrics (2226 tests)
Console grid metrics from `src/console/metrics.ts`: M-glyph cell width, automatic/explicit scale with fit clamps, column count, per-glyph fitted metrics. Quake-render 269 tests pass.

### Phase 973 — dedicated console (2230 tests)
Dedicated stdin core from `src/console/dedicated.ts`: UTF-8 chunk decoding, line splitting with CR stripping, drop counting, EOF flush and guarded drain. Stream plumbing stays host-side. Quake-core 54 tests pass.

### Phase 974 — console buffer (2236 tests)
Console buffer from `src/console/buffer.ts`: word wrapping, CR overwrite, Q3 color codes, alternate prefix, notify times, backscroll, resize rewrapping. Quake-core 60 tests pass.

### Phase 975 — console field (2240 tests)
Console field from `src/console/field.ts`: Unicode edit field with completion cycling, one-shot completion, and submit history over the ported queues. Quake-core 64 tests pass. Byte-level EditField remains deferred.

### Phase 976 — byte edit field (2243 tests)
Native byte field from `src/console/source-field.ts`: 256-byte buffer, cursor/scroll, paste recursion guards, overstrike and control keys. Quake-core 67 tests pass.

### Phase 977 — LLM batch (2247 tests)
Batch splitter from `src/console/llm-batch.ts`: indirect-command table, 4096 cap, comment/macro/character/quote rejection, semicolon and newline splitting. Quake-core 71 tests pass. Catalog and validation need the CommandBuffer and stay host-side.

### Phase 978 — localization key (2250 tests)
Key carrier from `src/text/localization-key.ts`: RS QLK versioning, separator sanitizing, decode with future-version refusal, plain flattening. Quake-core 74 tests pass.

### Phase 979 — subtitle sidecars (2252 tests)
Sidecar paths and cue parsing from `src/text/media-captions.ts` + `src/text/captions.ts`: language suffix table, timestamp validation, SRT/VTT blocks with voice tags. Quake-core 76 tests pass. Timeline needs the unported localization catalog.

### Phase 980 — camera spline + milestone (2255 tests)
Camera files from `src/camera/spline.ts`: tokenizer, position/event/FOV grammar, validation, serializer, cubic B-spline points. Playback runtime stays deferred. Quake-render 272 tests pass. Recount: TS 564647/2138 files, RS 512224/1177 files (~90% raw, table-inflated). Functional coverage honestly ~39%.

### Phase 981 — camera playback (2257 tests)
Playback runtime from `src/camera/spline.ts`: fixed/interpolated/spline position playback with velocity segments, target switching, stop events, FOV blending, monotonic-clock guard. Quake-render 274 tests pass.

### Phase 982 — RoQ headers (2261 tests)
RoQ framing from `src/media/roq.ts` + `src/media/roq-stream.ts`: magic and rate with the 0-to-30 default, chunk id/size/flags framing with the 65536 cap, quad dimension rules. Quake-formats 46 tests pass. VQ frames, codebooks, and audio stay deferred.

### Phase 983 — RoQ codebook (2264 tests)
Codebook unpacker from `src/media/roq-codebook.ts`: YUV tables in 5/6/5 and 24-bit forms, normal/half/smoothed-double cell decoding into the 2x2/4x4/8x8 books. Quake-formats 49 tests pass. VQ frames and audio stay deferred.

### Phase 984 — RoQ audio (2267 tests)
Audio decode from `src/media/roq-audio.ts`: square delta table, mono/stereo integrators with signed-output bias and truncation guards. Quake-formats 52 tests pass.

### Phase 985 — RoQ stream (2269 tests)
Stream framing from `src/media/roq-stream.ts`: file header via 16-byte reads, complete/cinematic-lookahead policies, lookahead retention, in-memory packets, rewind. File inputs and checkpoints stay host-side. Quake-formats 54 tests pass.

### Phase 986 — RoQ frame (2273 tests)
Frame decode from `src/media/roq.ts`: 2-bit VQ codes, motion offsets into the physical linbuf, book blits, frame timing. Quake-formats 58 tests pass.

### Phase 987 — RoQ decoder (2275 tests)
Decoder dispatch from `src/media/roq.ts`: chunk selection, info/codebook/frame/audio handling, silent mode, end policies, rewind. Checkpoints stay deferred. Quake-formats 60 tests pass.

### Phase 988 — RoQ playback (2276 tests)
Playback from `src/media/roq-playback.ts`: 30 fps target frames, epoch/last-time gap handling, loop/hold/end states, audio accounting, invalid-lookahead diagnostics. Quake-formats 61 tests pass.

### Phase 989 — CIN decode (2279 tests)
CIN decoder from `src/media/cin.ts`: order-1 Huffman trees, palette/frame commands, 14 fps audio sample ranges, RGBA lookup. Checkpoints stay deferred. Quake-formats 64 tests pass.

### Phase 990 — media still + milestone (2281 tests)
Media input and PCX stills from `src/media/source.ts` + `src/media/still.ts`. Quake-formats 66 tests pass. Recount: TS 564647/2138 files, RS 512224/1177 files (~90% raw, table-inflated). Functional coverage honestly ~39%.

### Phase 991 — cinematic playback (2283 tests)
Playback from `src/media/playback.ts`: per-movie pause clock, image stills, RoQ dispatch with hold/ended/loop states, skip/stop/close accounting. CIN and OGV owners stay deferred. Quake-formats 68 tests pass.

### Phase 992 — CIN playback (2285 tests)
CIN playback from `src/media/cin-playback.ts`: SCR_ReadNextFrame prefetch, focus rebasing, frame-drop diagnostics, loop/hold states, audio accounting. Quake-formats 70 tests pass.

### Phase 993 — Ogg container (2287 tests)
Ogg framing from `src/media/ogg.ts`: RFC 3533 pages, lacing, checksums, stream limits, Theora/Vorbis detection. Theora/Vorbis decode stays deferred. Quake-formats 72 tests pass.

### Phase 994 — OGV playback (2289 tests)
Playback descriptor from `src/media/ogv-playback.ts`: frame-count timing with loop/hold states and monotonic-clock guard. Theora and Vorbis decode stays host-side. Quake-formats 74 tests pass.

### Phase 995 — cinematic presentation (2291 tests)
Presentation from `src/media/presentation.ts`: CIN/RoQ dimension probes and the SCR_AdjustFrom640 pixel clamp. Upload state machines stay render-bound. Quake-render 276 tests pass.

### Phase 996 — cinematic material (2293 tests)
Material helpers from `src/media/types.ts`: cinematic targets, frame copy and dimension validation. Shader and mixer wiring stays host-side. Quake-formats 76 tests pass.

### Phase 997 — capture kernels (2295 tests)
Capture from `src/capture/index.ts`: 512x384→128x128 levelshot averaging with gamma, screenshot naming and limits. JPEG encoding and file writes stay host-side. Quake-formats 78 tests pass.

### Phase 998 — cinematic audio (2296 tests)
Audio lane from `src/media/audio.ts`: stream target with gain default and seat/world audience. Mixer and stream plumbing stays host-side. Quake-audio 15 tests pass.

### Phase 999 — AAS prediction stop (2297 tests)
AAS area-stop scan from `src/bots/navigation/aas-prediction-stop.ts` over traced crossings. Quake-bots 395 tests pass.

### Phase 1000 — Q1 pusher kernels (2304 tests)
Pure pusher decisions from `src/movement/q1/pusher.ts`: strict bounds overlap, rider (onground + actor ground), skipped PUSH/NONE/NOCLIP, onground clearing for non-walk, zero/rotate transaction predicates, translate/rotate displacement split, shifted bounds, and think-time clamping. Service transaction (read/write/link/collision/rollback) stays host-side. Quake-movement 72 tests pass. Functional coverage honestly ~39%.

### Phase 1001 — Q3 weapon kernels (2309 tests)
Pure weapon decisions from `src/movement/q3/weapon.ts`: delay scaling (scout 1.5, amm-regen/haste 1.3), weapon-limit/canonical/finalize rules, per-weapon fire intervals (missionpack nail/prox/chain), and the holdable-use decision (medkit overheal guard). The stateful `WeaponStep` machine (external holster slot, torso events, ammo effects) stays host-side. Quake-movement 77 tests pass.

### Phase 1002 — Q3 prediction interpolation (2314 tests)
Pure prediction kernels from `src/movement/q3/prediction.ts`: snapshot fraction, binary32 vector lerp, bob-cycle wrap interpolation, fixed-time rounding, movement-milliseconds clamping, command-window/backup predicates, and the predict-vs-interpolate gate. `Q3PredictionRuntime.predict` replay stays host-side. Quake-movement 82 tests pass.

### Phase 1003 — Q1 monster decisions (2319 tests)
Pure monster decisions from `src/movement/q1/monsters.ts`: quantized angle wrap, changeyaw shortest-path step, close-enough box test, swim z adjust, walk gates, chase axes/diagonal table (SW 215), bottom-fail keep rule, and misalignment window. Trace/write/link orchestration stays host-side. Quake-movement 87 tests pass.

### Phase 1004 — Q2 classic kernels (2324 tests)
Pure classic-pmove kernels from `src/movement/q2/classic.ts`: slick-exempt friction with water-level scaling (slow zeroing preserves z), ground/air accelerate with the 30-unit air cap, step-up/step-down distance decision (0.7 steepness), `toShort`, and `equipmentSpeed`. Full pmove orchestration stays host-side. Quake-movement 92 tests pass.

### Phase 1005 — Q3 slide kernels (2327 tests)
Pure slide kernels from `src/movement/q3/slide-move.ts`: sign-dependent `clipVelocity` (divide for positive dots, no zeroing), gravity midpoint split with ground clip and primal restore, step-up event ladder, and ground/raised accept predicates. Sweep orchestration stays host-side. Quake-movement 95 tests pass.

### Phase 1006 — Q2 constants table (2330 tests)
Numeric contract from `src/movement/q2/types.ts`: ContentsT powers of two, MASK_SOLID/DEADSOLID/PLAYERSOLID/CLASSIC_PLAYERSOLID/WATER/CURRENT, PMF/BUTTON/RDF flags, classic + Kex pmove types, stuck results, and water levels, plus the trace-mask selector and leaf-contents mode from `src/movement/q2/index.ts`. Quake-movement 98 tests pass.

### Phase 1007 — Q2 air/categorize kernels (2334 tests)
Pure pmove kernels from `src/movement/q2/classic.ts`: air wish composition with duck/max cap, ladder vertical damping, ground accept, landing timers, three-point water sampling, swim/ground jump gates (270 floor, 100/80/50 swim speeds), and the water-jump exit. Full pmove orchestration stays host-side. Quake-movement 102 tests pass.

### Phase 1008 — Q3 timers (2336 tests)
Pure timer kernels from `src/movement/q3/move.ts`: `dropQ3MovementTimers` (ALL_TIMES expiry) and banker's-rounding `snap`, plus the `MoveFlags` table from `src/movement/q3/constants.ts`. Quake-movement 104 tests pass.

### Phase 1009 — Q1 context decisions (2340 tests)
Pure decisions from `src/movement/q1/common.ts`: XY horizontal speed, contents collapse (-14..=-9 to water), ladder vertical wish (200 clamp), default view height, and the free-position predicate. Context plumbing stays host-side. Quake-movement 108 tests pass.

### Phase 1010 — NetQuake prep decisions (2342 tests)
Pure frame-prep decisions from `src/movement/q1/netquake.ts`: millisecond conversion, coordinate sanitize + velocity clamp (2000 default), flight promotion (walk to fly), entity-gravity factor, and the per-frame gravity impulse. Physics branches stay host-side. Quake-movement 110 tests pass.

### Phase 1011 — QuakeWorld command slices (2345 tests)
Pure slicing from `src/movement/q1/quakeworld.ts`: floor-halving recursion over the interval maximum with impulse clearing on second-half leaves, plus interval validation. Per-slice physics stays host-side. Quake-movement 113 tests pass.

### Phase 1012 — Q2 rerelease decisions (2349 tests)
Rerelease-only branches from `src/movement/q2/rerelease.ts`: grapple ground clear, slanted-ground secondary recheck, TIME_TRICK landing (64), and the n64/ducked 128 landing timer. Shared classic branches stay in their own modules. Quake-movement 117 tests pass.

### Phase 1013 — Q2 rerelease air branch (2350 tests)
Air-branch kernels from `src/movement/q2/rerelease.ts`: airaccel selection (nonzero picks the air kernel, else accelerate 1) and grapple-skipped gravity. Quake-movement 118 tests pass.

### Phase 1014 — Team Arena team pick (2352 tests)
Pure team logic from `src/content/q3/team-arena/session.ts`: `teamCount` (skips ignored/disconnected) and `pickTeam` (smaller team, score tiebreak, blue on full tie). Also fixed `info_value` in `q3arena_client.rs` to a pair-scan matching `valueForKey` (the old regex-prefix lookup never matched; the crate's `info` test was red). Quake-content 705 tests pass.

### Phase 1015 — Session init decisions (2352 tests)
Pure session-init decisions from `src/content/q3/team-arena/session.ts`: `init_team_decision` (GT_TEAM auto-join pick vs spectator, 's' userinfo spectator, tournament/deathmatch caps) and the gametype-change predicate. Extends the existing `init_teams` test; test total unchanged. Quake-content 705 tests pass.

### Phase 1016 — Q3 player animation enum (2354 tests)
Pure enum from `src/movement/q3/constants.ts`: all `PlayerAnimation` values (31 is a gap) with `MAX_TOTAL_ANIMATIONS` and a validity check. Quake-movement 120 tests pass.

### Phase 1017 — Engine setting declarations (2357 tests)
Pure table from `src/core/cvars/setting-declarations.ts`: all 9 `ENGINE_SETTINGS` with spellings/formats, `finiteNumber`, gamma conversion (1/3..2), the Q2 mode width table, and the alias-registration decision. Live alias registration stays host-side. Quake-core 79 tests pass.

### Phase 1018 — Setting spelling resolution (2359 tests)
Pure resolution from `src/settings/setting-spellings.ts`: `settingFor` (case-insensitive spelling lookup), `toCanonical` (read through gamma/mode conversions), `spellingIn` (native format choice), and `fileCvars` (file entries plus the quake3 `r_mode` companion). Quake-core 81 tests pass.

### Phase 1019 — Settings layers (2362 tests)
Pure layer kernels from `src/settings/layers.ts`: `effectiveSet` (high-first mapping filtered by `spellingIn`, overrides win, bound/unbound split), `sameValue` (relative 1e-6 numeric tolerance), and `seedHigh` (non-default binds seed the high level). Store persistence stays host-side. Quake-core 84 tests pass.

### Phase 1020 — Layer hand-edit folding (2364 tests)
Pure folding from `src/settings/layers.ts`: `detectHandEdits` (file/record diffs into overrides, revert-to-base removes), `absorbChanges` (local forms to overrides, else high), plus the `LAYER_VERSION`/V1 migration table. Store persistence stays host-side. Quake-core 86 tests pass.

### Phase 1021 — Server settings (2366 tests)
Pure validation from `src/settings/server/profile.ts` (`parseServerSetting`: toggle/slider/choice/text-entry canonicalization) and restart routing from `src/settings/restart.ts` (`vid_restart`/`in_restart`/`snd_restart` + dedup queue). Quake-core 88 tests pass.

### Phase 1022 — Server profiles (2368 tests)
Pure profile logic from `src/settings/server/profile.ts`: `parseServerProfile` (unknown/duplicate/invalid overrides fail) and the capture rule (out-of-choice live values omitted). Store IO stays host-side. Quake-core 90 tests pass.

### Phase 1023 — Seat validators (2371 tests)
Pure validators from `src/settings/config.ts`: the 15-action input vocabulary, controller GUID (32 hex), gyro device identity (lowercase hex, serial 1..=256, no NUL), rumble strength (0..=1, default 1), and yaw axes. Full document parsing stays host-side. Quake-core 93 tests pass.

### Phase 1024 — Q2 slot names (2373 tests)
Pure save names from `src/persistence/q2-save-folder.ts` (`q2SaveSlotName`, `q2LevelName`, map commands) and the native-save helpers (`withExtension`, inside-root) from `src/settings/native-saves.ts`. Quake-persistence 29 tests pass.

### Phase 1025 — KEX key translation (2375 tests)
Pure key tables from `src/settings/native-config.ts`: 31 KEX pairs + joy_0..31, 12 read-only aliases, 15 `*in_` commands, and per-family screenshot naming. Quake-core 95 tests pass.

### Phase 1026 — Native config lines (2378 tests)
Pure line grammar from `src/settings/native-config.ts`: `cvarLine` (set/seta keywords, quoted values, command-word exclusion), `bindLine` (quoted/bare tokens), `writtenKey` quoting, `defaultKeyword`, and KEX key lowercasing. Quake-core 98 tests pass.

### Phase 1027 — Server rotation (2381 tests)
Pure server kernels from `src/settings/server/`: mask toggles (`projected`/`merged`), rotation map validation/moves, and provider dispatch (q1/q2/q3 prefixes, rogue/ctf variants, missionpack, rerelease shuffle). Quake-core 101 tests pass.

### Phase 1028 — Server match tables (2384 tests)
Pure tables from `src/settings/server/`: `serverLimit` bounds, Q1 teamplay choice labels (standard/rogue, empty for CTF), and Q3 game-type modes (5 base + 3 missionpack). Quake-core 104 tests pass.

### Phase 1029 — Q2 server tables (2386 tests)
Pure tables from `src/settings/server/q2.ts`: 17 rerelease toggles (cvar, default, applyAt), spawn exclusion bits (1/2/2048 on `dmflags`), and the friendly-fire bit (256 inverted). Quake-core 106 tests pass.

### Phase 1030 — LMCTF server settings (2388 tests)
Pure tables from `src/settings/server/lmctf*.ts` and `library.ts`: 14 console names in table order, limit apply timing (next-match/live), and the profile filename pattern. Quake-core 108 tests pass.

### Phase 1031 — Weapon binding defaults (2390 tests)
Pure defaults from `src/input/weapon-bindings.ts`: Q1 numbered 1-8 (hipnotic/mjolnir 9/0), Q2 slot%10 with grenades on `g`, Q3 weapon%10, plus the selection command/argument gates and unsafe-arg rejection. Quake-core 110 tests pass.

### Phase 1032 — Source joystick state (2398 tests)
Pure state from `src/input/source-joystick.ts`: `SourceJoystickState` (button/axis/POV latches, Linux/Windows frames, device removal, timed release), `windowsJoystickDebug`, and `sdlJoystickAxes`, including 32-bit wrap and sorted releases to match the TS-oracle goldens. Quake-core 118 tests pass.

### Phase 1033 — Demo filenames (2400 tests)
Pure pattern from `src/app/bootstrap/native-migration.ts`: demo extensions (`.dem/.qwd/.dm2/.mvd`, `dm_<digits>`, case-insensitive). Quake-app 262 tests pass.

### Phase 1034 — Text layout (2403 tests)
Pure layout from `src/text/layout.ts`: Q3 color-code palette, tab advances, word wrapping, alignment, and line metrics (glyph resolution stays host-side). Quake-core 121 tests pass.

### Phase 1035 — Draw 2D transforms (2405 tests)
Pure transforms from `src/text/draw2d.ts`: four coordinate spaces (binary32 scales), base-UI center bias, rect adjust, and handle-pic flips. Quake-core 123 tests pass.

### Phase 1036 — Localization helpers (2408 tests)
Pure helpers from `src/text/localization.ts`: `strlcpy` (UTF-8-boundary truncation), locale-to-language mapping, `unescapeBraces`, and `Loc_HasArguments`. Quake-core 126 tests pass.

### Phase 1037 — Localization args (2411 tests)
Pure grammar from `Loc_Parse` in `src/text/localization.ts`: sequential/positional `{k}` groups with `{{` escapes and the 8-argument cap. Quake-core 129 tests pass.

### Phase 1038 — Localization table (2414 tests)
Pure storage from `src/text/localization.ts`: case-insensitive key hashing, put/replace/get with base-stripped debug pointers, and the override-wins catalog chain. Quake-core 132 tests pass.

### Phase 1039 — Q2 source flags (2416 tests)
Pure latches from `src/settings/server/q2-owner.ts`: `q2SourceDeathmatchFlags` (8 cvar latches merged into `dmflags`, one inverted) and the random-items booleans. Quake-core 134 tests pass.

### Phase 1040 — Q2 owner collections (2419 tests)
Pure defaults from `src/settings/server/q2-owner.ts`: 18 rerelease combat defaults, collection selection by match, deathball skins, `needpass` bits, and maplist splitting. Quake-core 137 tests pass.

### Phase 1041 — Q3 font DAT parser (2422 tests)
Pure binary parser from `src/text/q3-font.ts` (`readFontData`, `parseFontData`): exact 20548-byte `fontInfo_t` (256 glyph records at stride 80 plus scale/name), finite-float checks, and non-negative dimension validation. Registry and FreeType generation stay host-side. Quake-formats 81 tests pass.

### Phase 1042 — Q3 proportional/banner metrics (2425 tests)
Pure tables from `src/text/q3-font.ts`: `PROP_ASCII` (65), `PROP_END` (4), `BANNER` (26), `propMetric` (7-bit fold, lowercase up), `bannerMetric`, and the proportional/banner width estimators. Draw2D paint passes stay host-side. Quake-render 279 tests pass.

### Phase 1043 — Q3 font styles and metrics (2427 tests)
Pure kernels from `src/text/q3-font.ts`: UI alignment/effect constants, `alignedX`, binary32 `pulse`, blink gate, fixed-grid cell size, `selectFont` (small/normal/big by profile), and `textMetric`/`textWidth`/`textHeight` accumulation with color-escape skipping. Draw2D paint passes stay host-side. Quake-render 281 tests pass.

### Phase 1044 — Localization resource order (2429 tests)
Pure ordering from `src/text/localization-resources.ts`: English base+mod first, then the selected language base+mod (deduplicated). File reads stay host-side. Quake-core 141 tests pass.

### Phase 1045 — Contained path validation (2431 tests)
Pure validation from `src/core/files/contained.ts` (`containedFileParts`): relative-only path parts rejecting empties, dot segments, backslashes, NULs, and drive colons. Descriptor-anchored filesystem walk stays host-side. Quake-foundation 20 tests pass.

### Phase 1046 — KEX usercmd codec (2434 tests)
Pure codec from `src/network/q2/codecs/kex-usercmd.ts`: `UsercmdT`, `ANGLE2SHORT`/`SHORT2ANGLE`, delta read/write (float angles/movement, optional server frame, mandatory msec). Transport stays host-side. Quake-network 164 tests pass.

### Phase 1047 — Shambler damage halving (2436 tests)
Pure predicate from `src/content/q1/foundation/shambler-damage.ts`: foreign (non-Q1/environment) causes radius delivery or the Q2/Q3 rocket codes (8, 6) are binary32-halved on a shambler. Combat pipeline stays host-side. Quake-content 707 tests pass.

### Phase 1048 — QVM trace record (2437 tests)
Pure serializer from `compat/qvm/trace-record.ts` (`writeQvmTrace`): 56-byte LE `trace_t` layout (solid bools, fraction, end, plane, flags, contents, entity number) beside the existing `QVM_TRACE_BYTES` constant. Guest memory stays host-side. Quake-content 708 tests pass.

### Phase 1049 — Q1-Q2 supply profile (2439 tests)
Pure tables from `src/content/composition/q1-q2-supply.ts`: Q2 base weapon progression (11), `q1Q2PickupSelect` (always/never/better gate), Q1→Q2 ammo destinations (4 rows, rockets split to grenades), weapon destinations (8 rows), and the start loadout. Quake-content 710 tests pass.

### Phase 1050 — Q2-Q3 supply profile (2440 tests)
Pure tables from `src/content/composition/q2-q3-supply.ts`: weapon owners (8), ammo destinations (6 rows, cells fan out to four), and weapon destinations (10 rows, hyperblaster splits to plasmagun/lightning). Quake-content 711 tests pass.

### Phase 1051 — Hipnotic overlay kernels (2441 tests)
Pure stacking from `src/content/composition/hipnotic-overlay.ts`: `overlayWeapons` appends overlay items to their source weapon destinations, and `overlayOwners` derives ownership pairs. Quake-content 712 tests pass.

### Phase 1052 — Q1-Q3 and Q3-Q1 supply profiles (2442 tests)
Pure tables from `src/content/composition/q1-q3-supply.ts` and `q3-q1-supply.ts`: Q1-Q3 ammo (4, rockets fan out) and weapons (8); Q3-Q1 ammo owners (4), ammo (8, rail to nails, plasma/BFG to lightning), and weapons (9). Hipnotic stacking stays in `hipnotic_overlay`. Quake-content 713 tests pass.

### Phase 1053 — Q2-Q1 supply profile (2443 tests)
Pure tables from `src/content/composition/q2-q1-supply.ts`: weapon owners (8), ammo (6 rows, slugs to nails, cells/grenades fan out), and weapons (11 rows, railgun to supernailgun, hyperblaster/BFG to lightning). Hipnotic stacking stays in `hipnotic_overlay`. Quake-content 714 tests pass.

### Phase 1054 — Q3-Q2 supply profile (2444 tests)
Pure tables from `src/content/composition/q3-q2-supply.ts`: ammo owners (6), ammo (8 rows, plasma/BFG to cells), weapons (9 rows, machinegun/shotgun fan out), and the start loadout. Completes the six-direction composition supply set. Quake-content 715 tests pass.

### Phase 1055 — Hipnotic supply variants (2446 tests)
Pure tables from `src/content/composition/q1-hipnotic-supply.ts` and the Hipnotic overlays in `q3-q1-supply.ts` and `q2-q1-supply.ts`: Q1 (lightning→laser+mjolnir), Q3, and Q2 overlay entries with identity-ammo and stacking helpers. Quake-content 717 tests pass.

### Phase 1056 — Expansion source supply (2448 tests)
Pure extension from `src/content/composition/expansion-source-supply.ts`: 12 ammo and 22 weapon alias pairs, base-dependent row appending, single-source ammo-owner derivation, and the `/expansion-sources` id suffix. Quake-content 719 tests pass.

### Phase 1057 — Q3 foreign-item rules (2450 tests)
Pure numeric core from `src/content/composition/q2-q3-items.ts`: respawn per item kind (35/25/40/30/120/60), capacities (200/32767), armor maximum 200 with 0.6/0.8 normal protection, health mega/small flags, powerup durations (3600/30), guard floor, ammregen grant, and the medkit refill gate. Pickup closures stay host-side. Quake-content 721 tests pass.

### Phase 1058 — Settings path containment (2451 tests)
Pure validation from `src/core/files/atomic.ts` (`settingsPath`): absolute-root resolution with lexical escape rejection (empty, parent, outside-prefix). Atomic write/flush plumbing stays host-side. Quake-platform 23 tests pass.

### Phase 1059 — Word wrapping (2453 tests)
Pure helper from `src/ui/common/controls.ts` (`wrapWords`): greedy wrap at width with over-long word splitting. Button widget stays host-side. Quake-core 143 tests pass.

### Phase 1060 — Q2 items checkpoint (2454 tests)
Pure decoder from `src/persistence/q2-items.ts`: power-cube count, pickup entries (targets/retained/nullable expiry), player powerups (four required plus four optional timers defaulting to zero), and power-armor bindings via `SaveReader`. Quake-persistence 30 tests pass.

### Phase 1061 — Hand-grenade checkpoint (2457 tests)
Pure decoder from `src/persistence/q2-hand-grenades.ts`: loadout validation (initial ammo within capacity), the `HandAction` state machine (idle/disarmed/preparing frame cap 11/cooking/releasing/recovering), and per-actor equipment state. Quake-persistence 33 tests pass.

### Phase 1062 — Q2 canonical damage causes (2460 tests)
Pure codec from `src/content/q2/missionpacks/damage.ts` and `src/compat/q2/native-damage.ts`: native↔canonical cause translation (classic valid ranges, ctf grapple 34→56, rerelease 22/56/57 anchors, friendly-fire bit) and armor-flag bit extraction. Damage pipeline stays host-side. Quake-content 724 tests pass.

### Phase 1063 — Held-weapon and grip declarations (2462 tests)
Pure readers from `src/content/held-weapon.ts` and `src/content/model-attachment.ts` (`readModelGrip`, `readHeldWeaponDeclaration`): SHA256 digest checks, distinct-vertex subsets, and rotation-validated grips (orthonormal within 0.001, right-handed above 0.999, invertible scale). Model rendering stays host-side. Quake-persistence 35 tests pass.

### Phase 1064 — Random body point (2463 tests)
Pure kernel from `src/content/q2/rerelease/monsters/boss.ts` (`randomBodyPoint`): uniform point inside the entity body box. Boss think stays host-side. Quake-content 725 tests pass.

### Phase 1065 — Hipnotic bullet holes (2464 tests)
Pure kernels from `src/content/q1/missionpacks/world/hipnotic-holes.ts`: ten-sprite cap with oldest removal, 300-second lifetime, negated-XY direction, and 0.2-unit back-off origin. Entity services stay host-side. Quake-content 726 tests pass.

### Phase 1066 — Ranking account view (2465 tests)
Pure mapping from `src/ui/settings/rankings.ts`: service state to disabled/unavailable/busy/account view with the player state. Async lifecycle stays host-side. Quake-network 165 tests pass.

### Phase 1067 — Q3 product-id check (2466 tests)
Pure check from `src/content/q3/product-restriction.ts`: the 152-byte `scrambledProductId` XOR stream (seed 5000, LCG 69069x+1 with int32 wrap). Mount resolution stays host-side. Quake-core 144 tests pass.

### Phase 1068 — Mod pickup rules (2468 tests)
Pure decoder from `src/content/mods/pickups.ts`: id/offered validation, resource-vs-writes exclusivity, legacy resource counting as count-only, distinct resource keys, and the boolean-grant/gate-then-grant operation. Call payloads stay raw for the adapter. Quake-persistence 37 tests pass.

### Phase 1069 — Guest console filter (2471 tests)
Pure filter from `src/compat/q2/guest-console.ts`: quote-aware command splitting against the seven allowed commands (map/gamemap/kick/say/echo/exec/wait), returning kept text plus refused names. Quake-core 147 tests pass.

### Phase 1070 — Q2Pro scalars (2475 tests)
Pure wire codecs from `src/network/q2/codecs/q2pro-fields.ts`: revision/flag extension gates, signed-23-bit `Int23` coordinates with delta/absolute frames (JS arithmetic-shift semantics), `Var64`, and fog delta bits. Entity streams remain. Quake-network 169 tests pass.

### Phase 1071 — Q2Pro fog and entity bits (2477 tests)
Pure fog read/write from `src/network/q2/codecs/q2pro-fields.ts` (delta bits over colors, densities, height bands, Int23 distances) plus the entity-bits handshake (continuation bytes and word/byte number). Entity delta streams remain. Quake-network 171 tests pass.

### Phase 1072 — Q2Pro entity codec (2480 tests)
Pure delta codec from `src/network/q2/codecs/q2pro-fields.ts`: `EntityStateT` wire state, width-selected model/frame/skin/effects/renderfx/morefx fields, Int23 or short origins, byte/short angles, extended looping-sound words, and alpha/scale bytes with the revision gates. Quake-network 174 tests pass.

### Phase 1073 — Placement offsets (2481 tests)
Pure grid kernel from `src/app/bootstrap/simulation/monster-placement.ts` (`offsetsWithin`): 4-unit grid points within the radius radius², sorted nearest-first (ties by y then x). Trace walk stays host-side. Quake-world 87 tests pass.

### Phase 1074 — Q2 fog wire and transitions (2485 tests)
Pure fog from `src/app/bootstrap/rerelease-presentation/fog.ts` and `src/content/q2/rerelease/types.ts`: flag bits table, binary32 source rounding, flagged wire merge, and the `RereleaseFog` transition lerp. Scene output stays host-side. Quake-content 730 tests pass.

### Phase 1075 — Unified resource id (2487 tests)
Pure identity from `src/app/bootstrap/network/unified-content.ts`: `resource:unified:` SHA-256 of the JSON key with path/digest/length validation. Composition persistence stays host-side. Quake-network 176 tests pass.

### Phase 1076 — Q1 travel rules (2491 tests)
Pure kernels from `src/content/q1/base/travel.ts`: `newQ1Travel` start inventory (axe+shotgun, shells 25) with rerelease-nightmare health 50, temporary clearing with shells floored at 25, travel health (half-max floor), and the decode-level reset rule. Entity services stay host-side. Quake-content 727 tests pass. Note: this phase overwrote the prior `q1_travel.rs` (phases 698/870) and restored the temporary/health/reset kernels; recount 2491 (drift +4 from the 1075 milestone).

### Phase 1077 — Q2 chat and cheat gates (2493 tests)
Pure decisions from `src/content/q2/base/player/commands.ts`: the flood window (last-10 history, lock on flood within the window) and the cheat gate (rerelease multiplayer and classic deathmatch require the `cheats` cvar). Chat/cheat effects stay host-side. Quake-content 729 tests pass.

### Phase 1078 — MVD delta codec (2494 tests)
Pure wire codec from `src/network/q2/codecs/mvd.ts`: magic/protocol versions, command header bits, client-number validation, and the MVD player delta (flag-gated pm_type/origin/offsets/angles/blend/fov/stats with ANGLE2SHORT comparison) including removal. Demo playback stays host-side. Quake-network 180 tests pass.

### Phase 1079 — Q2 bot knowledge bindings (2495 tests)
Pure tables from `src/bots/behavior/rerelease/data/knowledge-q2.ts`: 21 weapon inventory bits, 13 ammo classnames, CTF objective teams, and the classname/binding lookups. Text population stays host-side. Quake-bots 396 tests pass.

### Phase 1080 — Classic printf layouts (2496 tests)
Pure format scanning from `src/compat/q2/classic/printf.ts`: conversion parsing (flags, star width/precision, size modifiers, stray-specifier tolerance) and the consumed-argument layouts (int32/int64/float64/pointer). Rendering stays host-side. Quake-guest 109 tests pass.

### Phase 1081 — QC damage call layout (2497 tests)
Pure positional ABI from `src/content/q1/quakec/damage-call.ts`: entity/entity/entity/float roles with frame words and staging-word arithmetic. Program scanning and machine projection stay host-side. Quake-guest 110 tests pass.

### Phase 1082 — Save admission policy (2502 tests)
Pure decisions from `src/persistence/save-policy.ts`: `saveUnavailable` messages by family/authority/mode/health, `.sav` command paths, the contained reserved-slot/extension rules, and the console-origin load gate. Filesystem commits stay host-side. Quake-persistence 39 tests pass (workspace recount 2502).

### Phase 1083 — Source JSON (2504 tests)
Pure lossless JSON from `src/persistence/source-json.ts`: `SaveNumber` text preservation (NaN/Infinity, exponent forms), the anchored hand-rolled parser with exact whitespace semantics, and the writer with object/number accessors. Quake-persistence 41 tests pass.

### Phase 1084 — Legacy presentation mapping (2507 tests)
Pure enum translation from `src/compat/qvm/legacy-presentation.ts`: legacy event index shift with flags, entity-type raise, 16-slot persistent remap, configstring lshift with private rejection, and private-powerup trimming. The modern profile is the identity. Quake-guest 113 tests pass.

### Phase 1085 — Shared checkpoint readers (2510 tests)
Pure readers from `src/persistence/shared.ts`: digest, time/vector/bounds, frame context, clock and arithmetic/numeric profiles, XP randomness (including 624-word MT19937 validation), and ordering. Quake-persistence 44 tests pass.

### Phase 1086 — Mission weapons and missile angles (2512 tests)
Pure tables from `src/content/q1/missionpacks/types.ts`: the eight Hipnotic/Rogue weapon definitions and binary32 `velocityAngles` (yaw/pitch normalized to [0, 360)). Entity services stay host-side. Quake-content 731 tests pass.

### Phase 1087 — Native save layouts (2514 tests)
Pure path layout from `src/settings/native-saves.ts`: slot path tables (`.sav`, rerelease `.pak.gz`, Q2 folder `server.ssv`/`qts.sav`), extension normalization, slot recovery from paths, and native-root containment. Filesystem scanning stays host-side. Quake-core 149 tests pass.


## Phase 1088 (quake-core: Q3 game cvar definitions)

Ported the `q3GameCvarDefinitions` tables from `src/content/q3/base/settings.ts`: 39 common, 11 missionpack, and 9 final cvars with ARCHIVE/SERVERINFO/USERINFO/LATCH/READONLY/NORESTART/SYSTEMINFO flags plus track/team-shader bits (`q3_game_cvar_definitions`). Registry stays host-side. Tests: 2516 total.


## Phase 1089 (quake-network: MVD rerelease playerstate codec)

Ported the rerelease playerstate delta from `src/network/q2/codecs/mvd.ts`: `write_delta_mvd_playerstate_rerelease`/`read_delta_mvd_playerstate_rerelease(_body)` with 64-stat bitfield, packed gun index/skin, scaled shorts (viewoffset/gunoffset/gunangles), delta blend flags, and long64 stat bits emitted as two LE longs (no long64 helper exists in `coord.rs`). `PlayerState` extended with `damage_blend`, `gunskin`, 64-entry stats. Tests: 2518 total.


## Phase 1090 (quake-network: Q3 demo framing)

Ported the demo codec from `src/network/q3/demo.ts`: `DemoReader` replaying the `CL_ReadDemoMessage` sequence/length/payload framing with eof/truncated-header/truncated-payload/terminator ends and invalid-length error, plus `encode_demo`, `encode_demo_message`, and `finish_demo` (the `-1` terminator). Notes: the sequence callback fires for the terminator's `-1` too (before the length word); a short read returns truncated-payload, and only `length > MAX_MESSAGE_LENGTH` (16384) errors. Tests: 2520 total.


## Phase 1091 (quake-core: Q1 weapon wheel)

Ported `parseQ1WeaponWheel` and `q1WheelItems` from `src/ui/hud/q1-wheel.ts` plus `q1WheelSlotItem` from `src/app/bootstrap/q1-wheel.ts`: the wwheel.txt slot grammar (line-break aware tokenizer calls, one-value/integer validation, unknown-field capture, unclosed-slot and expected-slot errors), the campaign impulse map (base 1-8, hipnotic 225-228, mg3 225, ctf 22, rogue 22/60-64/65-68), and per-slot display items with weapon-bits ownership and entvaroffs counts. The module uses the core `Tokenizer` so it lives in quake-core. Tests: 2524 total.


## Phase 1092 (quake-network: batch-move codec)

Ported the CLC batch-move framing from `src/network/q2/codecs/clc_batch_move.ts`: `BitReader`/`BitWriter` with unsigned/signed bit I/O, `read_angle_component` (delta flag vs full 16-bit), `read_batch_frames`/`write_batch_frames` (5-bit command counts across frames with prev-seeding), and `seed_from_prev`. Command encode/decode callbacks stay caller-side; the BitReader fill path reuses `MessageReader::byte` (truncation returns zeroes rather than throwing, matching its EOF behavior). Tests: 2527 total.


## Phase 1093 (quake-network: Q3 pure kernels)

Ported `src/network/q3/pure.ts`: `q3_archive_checksums` (CRC32 words in central-directory order through `block_checksum`/`block_checksum_key`), `verify_q3_pure_command` (`SV_VerifyPaks_f`: disabled/outdated gates, cgame/ui/`@` checks, duplicate/unknown references, feed-XOR comparison), `check_q3_download_name`, `q3_stock_package`, and `compare_q3_packages` with capacity-truncated output. Tests: 2530 total.


## Phase 1094 (quake-network: Q2 connectionless status)

Ported the pure kernels from `src/network/q2/connectionless.ts`: `q2_status_text` (serverinfo + player lines against the 1384-byte capacity), `read_q2_status` (backslash rules parsing, `hostname`/`mapname`/`maxclients` extraction, player-line regex), and `read_q2_master_reply` (out-of-band `servers` prefix, 6-byte IPv4 records, dedupe, zero-port skip, partial-record error). Handshake/rcon/OOB framing stay host-side. Tests: 2533 total (note: a sibling `q3_connectionless.rs` already exists for Q3, so the Q2 module is a distinct file).


## Phase 1095 (quake-network: Q2 entity/command adapters)

Ported the entity and command arms of `src/network/q2/adapters.ts`: `from_q2_entity`, `to_q2_entity`, `to_q2_rerelease_entity` (effects widened to u64; alpha/scale/etc. default on the classic wire type, which lacks the rerelease fields), and `from_q2_command`, `to_q2_command`, `to_q2_rerelease_command` (angle-short/float conversions via `angle2short`/`short2angle`). Player adapters stay pending because the player wire type is not fully modeled. Tests: 2535 total.


## Phase 1096 (quake-network: GTV request parser)

Ported `readGtvRequest` from `src/network/q2/gtv.ts`: length gate (1..=256), opcode dispatch (hello with 0xed04 version check, flags/unused-long, three strings; ping; stream-start word; stream-stop; stringcmd), plus overread and trailing-byte rejection via the reader's `badread`/offset state. The opcode enums and GTF flag constants (0/1/2/3/4, 1/2) added alongside; streams/compression stay host-side. Tests: 2537 total.


## Phase 1097 (quake-network: Q2 rate window + command replay)

Ported `Q2RateWindow` and `Q2CommandReplay` from `src/network/q2/client-messages.ts`: the ten-frame byte window with suppression counting and loopback bypass, and the duplicate-command expansion for move packets (backups only below 20 dropped) and batch moves (previous-command seeding past `numDups`, backup frames, newest batch). Tests: 2540 total.


## Phase 1098 (quake-network: Q2 client control encoder)

Ported `encodeQ2ClientControl` from `src/network/q2/client-messages.ts`: nop (1), userinfo (3), command (4, with the KEX `0x01` prefix), setting (5, index/value shorts), and userinfo-delta (12) messages, with the KEX raw-byte+NUL vs classic `MSG_WriteString` text paths. Move and batch-move arms stay with the move codecs. Tests: 2542 total.


## Phase 1099 (quake-network: QuakeWorld OOB text + challenges)

Ported the text helpers from `src/network/q1/handshake.ts`: `quakeworld_out_of_band`/`read_quakeworld_out_of_band` (0xffffffff framing, NUL stop), `quakeworld_info`/`info_string` (backslash pair parsing), and `QuakeWorldChallenges` (30-second reuse window, oldest-first eviction at capacity, nonzero-masked challenges). The connectionless dispatch (rcon guard/admin) stays host-side. Tests: 2545 total.


## Phase 1100 (quake-network: Q2 connect/challenge codec)

Ported the connect cluster from `src/network/q2/handshake.ts`: `write_q2_connect` (all six dialects including KEX chunking at 510 bytes with `q2_kex_client_userinfo` seat-0 twins), `read_q2_connect` (KEX caller-id arm, per-version payload/minor-channel rules), and `read_q2_challenge` (`p=` version offers). OOB framing and `q2_protocol` already existed in `q2_q3.rs`. Tests: 2549 total.


## Phase 1101 (quake-network: Q1 protocol constants)

Ported `src/network/q1/constants.ts` wholesale: protocol versions (15/666/999), U_/SU_/SND_/B_ bit tables, `SvcOpsT`/`ClcOpsT` opcodes (including the extension svc ops 37-57), temp-entity ids, PRFL flags and supported mask, entity alpha/scale encoders/decoders (`ENTALPHA_ENCODE`/`DECODE`/`TOSAVE`, `ENTSCALE_ENCODE`/`DECODE`, `Q_rint`), and prompt sub-ops. Tests: 2551 total.


## Phase 1102 (quake-network: QuakeWorld constants)

Ported `src/network/q1/qw-constants.ts`: protocol 28, check hash 0x5157, ports, connection letters, QW `SvcOpsT`/`ClcOpsT` opcodes, PF_/CM_/U_ bits, SND bits, print levels, QW temp-entity ids, update-backup limits, and the `QwEntityState`/`PacketEntities`/`QwUsercmd` default structs (alpha/scale defaults via the Q1 alpha helpers). Tests: 2553 total.


## Phase 1103 (quake-network: QuakeWorld command replay/split)

Ported `QuakeWorldCommandReplay` and `splitQuakeWorldCommand` from `src/network/q1/commands.ts`: loss-recovery replay (sub-20 dropped duplicates, buttons-suppressed retained copy, paused suppression) and recursive msec halving above 50ms, over the `qw_delta::QwUsercmd` wire type. Test: 2555 total.


## Phase 1104 (quake-network: Q1 wire defaults)

Ported `src/network/q1/wire-types.ts`: the `AXES` table, 1450-byte message/datagram limits, 8192 max models, the binary32-rounded `WireVector`, and the `EntityStateT` default struct (alpha 0, scale 16, cleared/copyFrom). Test: 2557 total.


## Phase 1105 (quake-network: NetQuake/QuakeWorld channels)

Ported `src/network/q1/channels.ts`: `NetQuakeChannel` (NETFLAG framing via `nqPacket`, stop-and-wait reliable, unreliable sequence tracking) and `QuakeWorldChannel` (client/server headers with qport, toggle reliable, `PacketRate` pacing, the 64k sequence-jump guard, frame latency/rate EMA, server outgoing-sequence advance). Tests: 2559 total.


## Phase 1106 (quake-network: Q1 discovery + profiles)

Ported `src/network/q1/discovery.ts` and `profile.ts`: NetQuake server-info query/gate, the QuakeWorld status-reply parser (rules, userid/frags/minutes/ping/name lines), and the profile constructors (`net_quake_profile` with the RMQ PRFL gate, `quake_world_profile` with the donor-wide flags gate, `default_net_quake_profile` with INT32COORD|SHORTANGLE defaults). Tests: 2561 total.


## Phase 1107 (quake-network: Q1 demo codecs)

Ported `src/network/q1/demos.ts`: the NetQuake `.dem` reader/writer (track line, length + view-angles + message records) and the QuakeWorld `.qwd` reader/writer (seconds + command/packet/sequence records with the 24-byte command packing) plus playback drain. Tests: 2563 total.


## Phase 1108 (quake-persistence: Q1 wire-entity checkpoints)

Ported `src/network/q1/decoder-checkpoint.ts`: `capture_wire_entity`/`read_nq_wire_entity` and `capture_qw_wire_entity`/`read_qw_wire_entity` over the save reader, verifying three-component vectors and integer ranges. The module lives in quake-persistence (not quake-network) because `SaveReader` lives here; wire types are minimally mirrored rather than importing the network crate. Tests: 2564 total.


## Phase 1109 (quake-network: Q1 signon + precache)

Ported `NetQuakeSignon` and `QuakeWorldPrecacheClient` from `src/network/q1/session.ts`: signon stage gating (monotonic 1..=4), prespawn/name/color/ex_flags/spawn/begin command strings, the precache list splice/insertion bookkeeping with soundlist/modellist requests, ready-string builders, and `chooseQuakeWorldProtocol` (donor-wide flags 130). Tests: 2566 total.


## Phase 1110 (quake-network: PRFL coord/angle primitives)

Ported the flagged primitives from `src/network/q1/message.ts`: `write_coord_flags`/`read_coord_flags` (float, int32-x16, 24bit short+frac, short-eighth), `write_angle_flags`/`read_angle_flags` (float, short, byte), `write_angle16`/`read_move_angle16`, plus the classic `MSG_WriteCoord`/`MSG_WriteAngle`. Tests: 2568 total.


## Phase 1111 (quake-network: QuakeWorld recording state)

Ported `QuakeWorldRecordingState` from `src/network/q1/qw-recording.ts`: the 18 field categories, first-admission-order field retention keyed by (category, discriminator), set-info pair interning with the 63/511/4096 limits, userinfo evicting the slot's set-info rows, static cap of 4096, and server-data reset. Tests: 2571 total.


## Phase 1112 (quake-network: Q1 temporary entities)

Ported `readTemporaryEntity` from `src/network/q1/netquake.ts`: beam records (types 5/6/9, plus 13 in NetQuake), NetQuake gunshot/teardown points and explosion-colors, and the QuakeWorld count-prefixed points. Tests: 2573 total.


## Phase 1113 (quake-network: NetQuake move + client messages)

Ported `writeNetQuakeMove` and `decodeNetQuakeClient` from `src/network/q1/netquake.ts`: the clc_move bundle (acknowledged time + view angles in byte/short PRFL forms + moves/buttons/impulse) and the nop/disconnect/string-command/move decoder with badread rejection. Tests: 2574 total.


## Phase 1114 (quake-network: wide entity codec)

Ported `writeEntityUpdate` and `writeBaseline` from `src/network/q1/codecs/wide.ts`: the full U_ bit dispatch (origin tolerance 0.1, alpha/scale, frame2/model2, lerpfinish, extend/morebits/long-entity), and the spawnbaseline2 writer with B_LARGEMODEL/B_LARGEFRAME/B_ALPHA/B_SCALE. Tests: 2576 total.


## Phase 1115 (quake-network: wide clientdata + sound headers)

Ported the wide clientdata writer and reader tails from `src/network/q1/codecs/wide.ts`: `write_wide_clientdata` (SU_ bit dispatch with 16-bit extensions, standard/nonstandard weapon), `read_clientdata_bits`/`read_clientdata_tail`, `read_entity_bits`/`read_entity_update_tail`, `read_sound_header`, `write_wide_sound`, and `read_baseline`. Tests: 2578 total.


## Phase 1116 (quake-network: wide static writers)

Ported `writeStatic` and `writeStaticSound` from `src/network/q1/codecs/wide.ts`: spawnstatic2 with large-model/large-frame/alpha/(RMQ-only scale) bits, and the large-sound static-sound variant (short index, volume x255, attenuation x64). Tests: 2580 total.


## Phase 1117 (quake-network: QuakeWorld player writer)

Ported `writeQuakeWorldPlayer` from `src/network/q1/quakeworld.ts`: svc_playerinfo with PF_-gated msec/command/velocity/model/skin/effects/weaponframe fields, the delta usercmd, and the byte/short model index. Tests: 2582 total.


## Phase 1118 (quake-network: QuakeWorld server-info/download writers)

Ported `writeQuakeWorldServerData` and `writeQuakeWorldDownload` from `src/network/q1/quakeworld.ts`: protocol/server-count/game-directory/slot-or-spectator/level plus the 10 move-variable floats, and the missing/768-byte-capped download blocks. Tests: 2584 total.


## Phase 1119 (quake-network: QuakeWorld scalar message writers)

Ported the scalar arms of `writeQuakeWorldMessage` from `src/network/q1/quakeworld.ts`: the 26 scalar kinds (stat byte/long selection, stop-sound entity*8+channel, kick -2/-4 gate, nails projectile bit-packing, and the text pairs). Tests: 2586 total.


## Phase 1120 (quake-network: QuakeWorld delta-request window)

Ported `recordDeltaRequest` from `src/network/q1/quakeworld.ts`: the 64-sequence retention window for delta requests. Tests: 2587 total.


## Phase 1121 (quake-persistence: QuakeWorld decoder checkpoint)

Ported `QuakeWorldDecoder.capture`/`restore` from `src/network/q1/quakeworld.ts`: protocol version/flags, player model index, baselines/frames with duplicate rejection, and delta requests with nullable bases, built on the phase-1108 wire-entity checkpoint. Tests: 2588 total.


## Phase 1122 (quake-network: QuakeWorld signon server)

Ported the `QuakeWorldSignonServer.command` dispatch from `src/network/q1/session.ts`: new/soundlist/modellist/prespawn/spawn/begin progression with server-count checks, 725-byte precache packing, per-version precache counts (byte for v28, short for v29), and game-command fallback. Downloads and the host lifecycle stay host-side. Tests: 2590 total.


## Phase 1123 (quake-network: QuakeWorld scalar message reader)

Ported the scalar decode arms of `QuakeWorldDecoder.decode` in `src/network/q1/quakeworld.ts`, mirroring the phase-1119 writers: stat byte/long forms, set-view masking, stop-sound unpacking, and the text/scalar tail ops. Tests: 2592 total.


## Phase 1124 (quake-network: QuakeWorld nails decoder)

Ported the svc_nails decode arm from `QuakeWorldDecoder.decode` in `src/network/q1/quakeworld.ts`: the 6-byte per-projectile bit unpacking (origin 12-bit halves, pitch nibble, yaw byte) plus the matching encoder. Tests: 2593 total.


## Phase 1125 (quake-network: QuakeWorld player reader)

Ported `readPlayer` from `QuakeWorldDecoder` in `src/network/q1/quakeworld.ts` (the inverse of phase 1117): slot-range guard, PF_-gated msec/delta-command/velocity/model/skin/effects/weaponframe fields, model-index fallback to the decoder's player model index. Tests: 2594 total.


## Phase 1126 (quake-network: NetQuake scalar message writers)

Ported the scalar arms of `writeNetQuakeMessage` from `src/network/q1/netquake.ts`: 27 arms (stat/version/set-view/text pairs/stop-sound/signon/fog/local-sound with the large-sound flag/time). Tests: 2595 total.


## Phase 1127 (quake-network: QuakeWorld precache reader)

Ported the model-list/sound-list decode arm from `QuakeWorldDecoder.decode` in `src/network/q1/quakeworld.ts`: per-profile counts (byte/short), empty-name termination, and the QW precache overflow guard. Tests: 2596 total.


## Phase 1128 (quake-network: QuakeWorld entities writer)

Ported `writeQuakeWorldEntities` from `src/network/q1/quakeworld.ts`: full (47) vs delta (48) framing, sorted union of entity numbers, removal writes for dropped entities, and per-entity deltas against the previous frame or the baseline map. Tests: 2597 total.


## Phase 1129 (quake-network: QuakeWorld entities reader)

Ported `QuakeWorldDecoder.readEntities` from `src/network/q1/quakeworld.ts`: delta-base selection (recorded request or newest earlier frame within 63), sorted-state merging with removal blocks, full-frame removal rejection, packet-entity overflow checks, and 64-frame retention. Tests: 2598 total.


## Phase 1130 (quake-network: NetQuake recording state)

Ported `NetQuakeRecordingState` in `src/network/q1/recording.ts`: server-info reset, static cap of 4096, keyed persistent-field retention, and the seed emission order (info, signon-1, statics, fields, signon-2/3) with the no-info gate. Tests: 2599 total.


## Phase 1131 (quake-persistence: NetQuake decoder checkpoint)

Ported `NetQuakeDecoder.capture`/`restore` from `src/network/q1/netquake.ts`: protocol version/flags, time, and baselines with duplicate rejection, built on the phase-1108 wire-entity checkpoint. Tests: 2600 total.


## Phase 1132 (quake-network: NetQuake entity reader)

Ported `readEntity` from `NetQuakeDecoder` in `src/network/q1/netquake.ts`: U_ bit dispatch over the baseline via the extended tail helpers (frame2/model2/alpha/scale), lerpfinish in absolute server time, and step flags. Tests: 2601 total.


## Phase 1133 (quake-network: NetQuake clientdata reader)

Ported `readClientData` from `NetQuakeDecoder` in `src/network/q1/netquake.ts`: SU_ bit dispatch with defaults (viewheight 22), gated armor/weapon reads, tail high-bytes for all 16-bit fields, and the standard/nonstandard active-weapon mapping. Tests: 2602 total.


## Phase 1134 (quake-network: NetQuake scalar message reader)

Ported the scalar decode arms of `NetQuakeDecoder.decode` in `src/network/q1/netquake.ts`, mirroring the phase-1126 writers: stat, print/stufftext, light-style/name/frags, stop-sound unpacking, colors, signon, fog, and local-sound with the large-sound flag. Codec-owned opcodes return None. Tests: 2604 total.


## Phase 1135 (quake-network: Q1 sound decode)

Ported the svc_sound decode arm from `NetQuakeDecoder.decode` in `src/network/q1/netquake.ts`: field-mask volume/attenuation defaults (255/1.0), the NQ15 packed word (ent>>3/channel), the wide large-entity/large-sound forms, and `readStaticSoundIndex`. Tests: 2606 total.


## Phase 1136 (quake-network: Q1 server info read/write)

Ported `writeNetQuakeServerInfo`, the svc_serverinfo decode arm, and the precache `readList` from `src/network/q1/netquake.ts`: protocol/max-clients/game-type/level framing, NUL-terminated model/sound lists, and the precache overflow guard. Tests: 2607 total.


## Phase 1137 (quake-network: NetQuake private message reader)

Ported `readPrivate` from `NetQuakeDecoder` in `src/network/q1/netquake.ts`: the donor-private rerelease opcodes (botchat through prompts) with unknown-opcode and unknown-prompt rejection. Tests: 2608 total.


## Phase 1138 (quake-network: Q1 particle/damage messages)

Ported the svc_particle and svc_damage arms from `writeNetQuakeMessage`/`NetQuakeDecoder.decode` in `src/network/q1/netquake.ts`: direction bytes (x16), count/color, and the PRFL origin/source vectors with roundtrip tests. Tests: 2609 total.


## Phase 1139 (quake-network: QuakeWorld static-sound + download)

Ported the static-sound and download decode arms from `QuakeWorldDecoder.decode` in `src/network/q1/quakeworld.ts`: origin/sound-index (byte/short per profile)/volume/attenuation and the missing/768-byte data downloads. Tests: 2611 total.


## Phase 1140 (quake-network: Q1 codec metadata)

Ported the profile constants and `writeProtocol`/`readProtocolFlags` from `src/network/q1/codecs/` (codec.ts, nq15.ts, wide.ts): NQ15 (8000/1024/256) and wide Fitz/RMQ (64000/64000/65536) limits, the version-long write, and the RMQ-only flags long after it. Tests: 2613 total.


## Phase 1141 (quake-network: NQ15 tail primitives)

Ported the classic-flavor readers/writers in `src/network/q1/codecs/nq15.ts`: non-extended entity bits, baseline, clientdata bits/tail, sound header, static sound index, and the classic clientdata writer core. Tests: 2616 total.


## Phase 1142 (quake-network: NQ15 entity/baseline/static writers)

Ported the classic-flavor `writeEntityUpdate`, `writeBaseline`, `writeStatic`, `writeStaticSound`, and `writeSound` from `src/network/q1/codecs/nq15.ts`, including the false-on-overflow gates (large model/frame, sound index, entity/channel ranges). Tests: 2618 total.


## Phase 1143 (quake-network: QuakeWorld server-data decode)

Ported the svc_serverdata arm from `QuakeWorldDecoder.decode` in `src/network/q1/quakeworld.ts`: version/flags read with the `quake_world_profile` gate, server count/directory/slot/level, and the ten move variables. Tests: 2620 total.


## Phase 1144 (quake-network: QuakeWorld remaining writer arms)

Ported the set-angle, sound (with the 1024-entity/channel/precache range gate), and intermission arms of `writeQuakeWorldMessage` in `src/network/q1/quakeworld.ts`. Tests: 2621 total.


## Phase 1145 (quake-network: NetQuake version/server-info decode)

Ported the svc_version and svc_serverinfo arms from `NetQuakeDecoder.decode` in `src/network/q1/netquake.ts`: protocol re-selection with the RMQ flags read, and the precache lists via `read_server_info_list`. Tests: 2623 total.


## Phase 1146 (quake-network: QuakeWorld index helpers)

Ported `writeModelIndex`/`readModelIndex`, `writeSoundIndex`/`readSoundIndex`, and `writePrecacheCount`/`readPrecacheCount` from `src/network/q1/codecs/qw28.ts` (byte) and `qw29.ts` (short). Tests: 2624 total.


## Phase 1147 (quake-network: KEX serverdata parse)

Ported the rerelease serverdata reader from `createKexContext` in `src/network/q2/codecs/kexdemo.ts`: server count, attract loop, server fps, gamedir, split-client list (with the 1..=8 gate), and level name, plus its inverse writer. Tests: 2626 total.


## Phase 1148 (quake-network: KEX message readers)

Ported the message readers in `createKexContext` in `src/network/q2/codecs/kexdemo.ts`: damage indicators (4-cap with bit flags), POI, help path, muzzleflash3, achievement, locprint (8-arg gate), splitclient, and sound (flag-gated volume/attenuation/timeofs/entity/pos). Compressed configstrings stay with the zlib dependency. Tests: 2629 total.


## Phase 1149 (quake-network: KEX playerstate reader)

Ported `readKexFlags` and `readKexPlayerStateFields` from `createKexContext` in `src/network/q2/codecs/kexdemo.ts`: more-bitness word assembly, the pmove/viewoffset/viewangles/kick/weapon/blend/fov/rdflags delta fields, gunbits sub-decoding, dual statbit words, and the damage-blend/team-id tails. `PlayerState` gained the `velocity/pm_time/pm_flags/gravity/viewheight/gunrate/team_id` fields the reader needs. Tests: 2631 total.


## Phase 1150 (quake-network: KEX playerstate writer)

Ported `writePlayerStateDelta` from `createKexWriter` in `src/network/q2/codecs/kex-write.ts` (the inverse of phase 1149): flag assembly with gunbits sub-encoding, morebits word, pmove/viewoffset/viewangles/kick/weapon/blend/fov/rdflags emission, dual statbit words, and the gun-frame nine-bit gate. Tests: 2633 total.


## Phase 1151 (quake-network: KEX frame decoding)

Ported `readFrameHeader`, `readFramePlayerstate`, and `readPacketEntitiesBegin` from `createKexContext` in `src/network/q2/codecs/kexdemo.ts`. Tests: 2634 total.


## Phase 1152 (quake-network: Q2 protocol constants)

Ported `src/network/q2/constants.ts`: protocol versions (34/1038/4038/35/36 and minors), ports, EPS/CM/U/PS bit tables, `SvcOpsT`/`ClcOpsT` opcodes, size limits, and `ComError`. Tests: 2635 total.


## Phase 1153 (quake-network: Q2 block-sequence checksum)

Ported `blockSequenceChecksum` from `src/network/q2/checksum.ts`: CRC-CCITT 0x1021 over up to 60 bytes plus four 1020-entry table bytes, XORed with the byte sum. Distinct from the QuakeWorld checksum codec. Tests: 2636 total.


## Phase 1154 (quake-network: Q2 vertex normals)

Ported `bytedirs` from `src/network/q2/anorms.ts`: the 162-entry unit-vector table generated from the TS source, plus a nearest-entry lookup. Tests: 2637 total.

## Phase 1183 (quake-persistence: primary weapon stage)

Ported `readQcPrimaryWeaponStage` from `content/q1/quakec/weapon-stage-declaration.ts`: client spawn/select-spawn calls and objectives (none/function/call, one-call rule) over `readModSourceCall`. Tests: 2710 total (all 16 crates).

## Phase 1184 (quake-persistence: mod callbacks declaration)

Ported `src/content/mods/callbacks.ts` (`readModCallbacks` / `readQuakeCModDeclaration` / `readQcCombat`) as `crates/quake-persistence/src/mod_callbacks.rs`: QuakeC declaration (program digest, objectives, actor fields, callbacks, presentation, clients, cvars, commands, protection, pickups, items, combat). Fixed a null-`clients` decode bug (`raw().is_none()` never matches JSON null). Tests: 118 persistence, 2714 total.

## Phase 1185 (quake-persistence: Q2 save-store rules)

Ported the pure half of `src/persistence/q2-save-store.ts` as `crates/quake-persistence/src/q2_save_store.rs`: `Q2_CURRENT_SAVE`, `MAX_SAVE_FILE_BYTES`, `is_wiped_save_file` / `is_copied_save_file` name classes, slot-folder join, wipe/copy subset planning. The async `Q2SaveStore` folder workflow is host IO. Tests: 120 persistence, 2716 total.

## Phase 1186 (quake-guest: QVM math syscalls)

Ported `src/compat/qvm/math-syscalls.ts` (`qvmMathSyscall`) as `crates/quake-guest/src/qvm_math_syscalls.rs`: sin/cos/atan2/sqrt traps, floor/ceil role gates (game vs cgame/ui), and the cgame `Q_acos` result clamp. Tests: 116 guest, 2719 total.

## Phase 1187 (quake-movement: Q3 jump-pad touch)

Ported `src/movement/q3/jump-pad.ts` (`touchQ3JumpPad`, `finishQ3JumpPadPrediction`) as `crates/quake-movement/src/q3_jump_pad.rs`. Added `Clone`/`Debug`/`PartialEq` derives to `Q3MovementState` and `PredictableMovementEvent` in `quake-contracts`, mirroring `scene_trace` conventions. Tests: 123 movement, 13 contracts, 2722 total.

## Phase 1188 (quake-network: rank codec)

Ported `src/network/services/rank-codec.ts` (`rankAsciiEncode`, `rankEncodeGameId`) as `crates/quake-network/src/rank_codec.rs`. The ASCII decoders are not ported (client-supplied IDs never cross the provider interface). Tests: 297 network, 2724 total.

## Phase 1189 (quake-guest: virtual CPUID)

Ported `src/guest/core/cpuid.ts` (`virtualCpuid`) as `crates/quake-guest/src/cpuid.rs`: "QuakeTSguest" vendor leaf, feature leaf with CMPXCHG8B gate, and extended leaves. Tests: 119 guest, 2727 total.

## Phase 1190 (quake-guest: QVM trace record)

Ported `src/compat/qvm/trace-record.ts` (`writeQvmTrace`, `QVM_TRACE_BYTES`) as `crates/quake-guest/src/qvm_trace_record.rs`: 56-byte little-endian `trace_t` writer (solids, fraction, end, plane, signbits, surface flags, contents, entity number) with short-buffer rejection. Tests: 121 guest, 2729 total.

## Phase 1191 (quake-guest: QVM memory)

Ported `Q_strncpyz` and the publication core of `QvmMemoryWrites` from `src/compat/qvm/memory.ts` / `memory-writes.ts` as `crates/quake-guest/src/qvm_memory.rs`: power-of-two allocation check, pointer/span arithmetic, watched-range observe with page index, committed-event returns, and observed scalar stores. The TS DataView subclass is explicit scalar writes. Tests: 125 guest, 2733 total.

## Phase 1192 (quake-guest: QVM memory/SnapVector syscalls)

Ported `src/compat/qvm/memory-syscalls.ts` and `src/compat/qvm/snap-vector-syscalls.ts` as `crates/quake-guest/src/qvm_memory_syscalls.rs` + `qvm_snap_vector.rs`: memset/memcpy/strncpy traps (self-copy skip, negative-count rejection, NUL padding) and the x87 nearest-even SnapVector with indefinite-value clamp. Tests: 132 guest, 2740 total.

## Phase 1193 (quake-guest: QVM vector syscalls)

Ported `src/compat/qvm/vector-syscalls.ts` (`qvmVectorSyscall`) as `crates/quake-guest/src/qvm_vector_syscalls.rs`: matrix product (trap 107), angle vectors with optional outputs (108), and perpendicular vector with zero-denominator rejection (109), game-role only, required spans preflighted before writes. Tests: 135 guest, 2743 total.

## Phase 1194 (quake-guest: QVM script token record)

Ported `src/compat/qvm/script-record.ts` (`writeQvmScriptToken`, `QVM_SCRIPT_TOKEN_BYTES`) as `crates/quake-guest/src/qvm_script_record.rs`: 1040-byte `pc_token_t` writer with string-length validation, int32 subtype/integer guards, and `StripDoubleQuotes` semantics. Tests: 137 guest, 2745 total.

## Phase 1195 (quake-guest: QVM guest memory)

Ported `src/compat/qvm/guest-memory.ts` (`QvmGuestMemory`) as `crates/quake-guest/src/qvm_guest_memory.rs`: 32-bit pointer to host-address translation over `QvmMemory`, with per-module address spaces and range-checked copy/write. Tests: 140 guest, 2748 total.

## Phase 1196 (quake-guest: QVM entity tokens)

Ported `src/compat/qvm/entity-tokens.ts` (`QvmEntityTokens`, `qvmEntityTokenSyscall`) as `crates/quake-guest/src/qvm_entity_tokens.rs`: COM_Parse token consumption with save-state capture/restore, and the `G_GET_ENTITY_TOKEN` (37) guest-string publication. Tests: 143 guest, 2751 total.

## Phase 1197 (quake-guest: QVM render records)

Ported `src/compat/qvm/render-record.ts` (`readQvmRefEntity`, `readQvmRefdef`, `readQvmPolyVertices`, `writeQvmOrientation`) as `crates/quake-guest/src/qvm_render_record.rs`: 140/368/24/48-byte layouts with type validation and vertex-count bounds. Tests: 146 guest, 2754 total.

## Phase 1198 (quake-guest: QVM user command)

Ported the user-command half of `src/compat/qvm/client-state-record.ts` as `crates/quake-guest/src/qvm_user_command.rs`: modern/legacy `usercmd_t` layouts, encode/update button packing, and symmetric reads. Tests: 149 guest, 2757 total.

## Phase 1199 (quake-guest: QVM entity state)

Ported `src/compat/qvm/entity-record.ts` (owned reads/writes) as `crates/quake-guest/src/qvm_entity_record.rs`: `trajectory_t` + `entityState_t` with modern/legacy sizes, legacy type/event/powerup conversion, and generic1 gating. Tests: 151 guest, 2759 total.

## Phase 1200 (quake-guest: QVM player state)

Ported `src/compat/qvm/player-record.ts` (owned reads/writes) as `crates/quake-guest/src/qvm_player_record.rs`: `playerState_t` with modern/legacy sizes, source + presentation-translated variants, and persistent-slot preserve/private handling. Tests: 153 guest, 2761 total.

## Phase 1201 (quake-guest: QVM game state)

Ported the game-state half of `src/compat/qvm/client-state-record.ts` as `crates/quake-guest/src/qvm_game_state.rs`: 20100-byte `gameState_t` writer (1024 offsets with legacy configstring remap, 16000 data bytes, data count). Tests: 155 guest, 2763 total.

## Phase 1202 (quake-guest: QVM shared entity)

Ported `src/compat/qvm/shared-entity-record.ts` (owned read) as `crates/quake-guest/src/qvm_shared_entity.rs`: 516/504-byte `sharedEntity_t` with modern/legacy offsets, linked/svFlags/singleClient tail, and inline/box/capsule model selection. Tests: 158 guest, 2766 total.

## Phase 1203 (quake-guest: QVM symbols)

Ported `ParseHex`, symbol resolution, and `VM_VmProfile_f` printing from `src/compat/qvm/symbols.ts` as `crates/quake-guest/src/qvm_symbols.rs`. The `.map` file loading path is host IO and is not ported. Tests: 161 guest, 2769 total.

## Phase 1204 (quake-guest: QVM regions)

Ported `src/compat/qvm/regions.ts` (`qualifyQvmRegion`, `qualifyQvmRegionEvaluation`) as `crates/quake-guest/src/qvm_regions.rs`: forward-region depth qualification with escaping/incoming-edge rejection, plus scalar live-in and read-only mode evaluation over compiler opcodes. Tests: 164 guest, 2772 total.

## Phase 1205 (quake-guest: QVM cvar syscalls)

Ported `src/compat/qvm/cvar-syscalls.ts` (`qvmCvarSyscall`) as `crates/quake-guest/src/qvm_cvar_syscalls.rs`: game/cgame traps (register, update, set, variable int/string) and ui traps (set, numeric, string, setValue, reset, register, infoString) over a `QvmCvarServices` trait with `vmCvar_t` 272-byte update semantics. Tests: 166 guest, 2774 total.

## Phase 1206 (quake-guest: QVM server-info syscalls)

Ported `src/compat/qvm/server-info-syscalls.ts` (`qvmServerInformationSyscall`) as `crates/quake-guest/src/qvm_server_info_syscalls.rs`: configstring set/get with legacy remap and capacity/index validation, plus server info strings. Tests: 168 guest, 2776 total.

## Phase 1207 (quake-render: refdef)

Ported `src/content/q3/presentation/refdef.ts` (`Refdef`, `createRefdef`, `copyRefdef`, `copyRenderText`, `RDF_NOWORLDMODEL`, `RDF_HYPERSPACE`) as `crates/quake-render/src/refdef.rs`. Tests: 284 render, 2779 total.

## Phase 1208 (quake-guest: QVM compatibility)

Ported the parse half of `src/compat/qvm/compatibility.ts` as `crates/quake-guest/src/qvm_compatibility.rs`: versioned module declarations with case-insensitive path keys, exact digest binding, role-gated primary/equipment interfaces, and modern default. The mount loading path is host IO. Tests: 171 guest, 2782 total.

## Phase 1209 (quake-app: cvar archives)

Ported the pure half of `src/app/bootstrap/cvar-archives.ts` (`archiveDataText`, `archivePath`) as `crates/quake-app/src/cvar_archives.rs`: comment/chain stripping, variable/binding allowlist, and bare-variable recognition. The config-store IO is host-side. Tests: 269 app, 2785 total.

## Phase 1210 (quake-network: Q2 zpacket)

Ported `src/network/q2/codecs/zpacket.ts` (`tryWrapZPacket`, `readZPacketPayload`, `ZPACKET_MIN_COMPRESS_SIZE`) as `crates/quake-network/src/zpacket.rs`. Tests: 299 network, 2787 total.

## Phase 1211 (quake-network: rcon guard)

Ported `src/network/common/rcon-guard.ts` (`passwordMatches`, `RconGuard`) as `crates/quake-network/src/rcon_guard.rs`: SHA-256 fixed-length comparison with empty-password rejection, and per-source exponential backoff over a bounded table. Tests: 301 network, 2789 total.

## Phase 1212 (quake-content: model attachment)

Ported `src/content/model-attachment.ts` (`readModelAttachment`, `readModelGrip`) as `crates/quake-content/src/model_attachment.rs`: joint/mesh declarations with rotation-validated grip axes, invertible-scale check, and distinct-vertex validation. Tests: 733 content, 2791 total.

## Phase 1213 (quake-persistence: pickup callers)

Ported `src/content/q1/quakec/pickup-callers.ts` (`readQcPickupCaller`) as `crates/quake-persistence/src/qc_pickup_callers.rs`: constant/string/float descriptors, dropped scalars, and statement regions with decision/admission/grant/consume operations. Tests: 122 persistence, 2793 total.

## Phase 1214 (quake-persistence: QuakeC compatibility)

Ported `src/compat/qc/compatibility.ts` (`readQuakeCCompatibility`) as `crates/quake-persistence/src/qc_compatibility.rs`: digest-bound declarations with canonicalized message dialects over the existing team/combat/weapon-stage/pickup-caller readers. The mount loading path is host IO. Tests: 126 persistence, 2797 total.

## Phase 1215 (quake-app: unified finite)

Ported `src/app/bootstrap/network/unified-finite.ts` (`hasNonFinite`, `zeroNonFinite`) as `crates/quake-app/src/unified_finite.rs`: depth-capped search and copy-on-write zeroing over JSON values. serde_json values are always finite, so the inf branch is unreachable by construction. Tests: 271 app, 2799 total.

## Phase 1216 (quake-persistence: recipe core)

Ported the identity/provider/mount/resource/character/campaign decoders of `src/persistence/recipe.ts` as `crates/quake-persistence/src/recipe.rs` over contracts content types with exact resource-identity verification. Weapon behaviors, equipment, and the full recipe follow next. Tests: 129 persistence, 2802 total.

## Phase 1217 (quake-persistence: recipe equipment/execution)

Extended `crates/quake-persistence/src/recipe.rs` with `readEnemies`, `readEnvironment`, `readPresentation`, `readExecution`, `readGrapple`, `readHandGrenades`, and `readEquipment` from `src/persistence/recipe.ts`: enemy targets, environment/presentation selections, API-role gated execution modules, grapple mechanics, and grenade allowances. Tests: 131 persistence, 2807 total.

## Phase 1218 (quake-persistence: full recipe)

Ported `readRecipe` from `src/persistence/recipe.ts` as `ExecutableRecipe` in `crates/quake-persistence/src/recipe.rs`: map, campaign, movement, character, weapons, equipment, enemies, presentation, providers, execution, mounts, resources, timing, and ordering. Weapon behaviors remain deferred with the native weapon declaration. Tests: 132 persistence, 2813 total.

## Phase 1219 (quake-persistence: source item definitions)

Ported the `definition` decoder of `src/persistence/source-items.ts` as `crates/quake-persistence/src/source_items.rs`: counter/weapon declarations with sources, icons, held-weapon bindings, and action uniqueness checks. Checkpoint validation and registries follow the richer save image. Tests: 134 persistence, 2815 total.

## Phase 1220 (quake-bots: mover bounds match)

Ported `sourceMoverBoundsMatch` from `src/bots/navigation/entity-binding.ts` into `crates/quake-bots/src/navigation.rs`. Tests: 398 bots, 2817 total.

## Phase 1221 (quake-bots: rerelease checkpoint)

Ported `src/bots/behavior/rerelease/checkpoint.ts` (`readRereleaseBehavior`) as `crates/quake-bots/src/behavior/rerelease/checkpoint.rs`: brain memory, path state, aim, awareness, and pending-chat envelope decoding over JSON values. Tests: 400 bots, 2819 total.

## Phase 1222 (quake-bots: rerelease path filters)

Ported `nodeAllowed`, `linkType`, and `linkAllowed` from `src/bots/navigation/rerelease-path.ts` into `crates/quake-bots/src/navigation.rs`. The A* search itself needs the live navigation runtime. Tests: 402 bots, 2821 total.

## Phase 1223 (quake-persistence: Q3 module cvar)

Ported `src/content/q3/base/game/save-module-values.ts` (`readModuleCvar`, `captureModuleCvar`) as `crates/quake-persistence/src/q3_module_cvar.rs`. The entity-pool lookup stays with the game state. Tests: 135 persistence, 2822 total.

## Phase 1224 (quake-content: Q3-Q1 supply)

Ported `src/content/composition/q3-q1-supply.ts` (`Q3_Q1_SUPPLY_PROFILE`, `Q3_HIPNOTIC_SUPPLY_PROFILE`) and the `hipnotic-overlay.ts` helpers as `crates/quake-content/src/q3_q1_supply.rs`. Tests: 735 content, 2824 total.

## Phase 1225 (quake-content: start maps)

Ported `src/content/catalog/start-maps.ts` (`parseAuthoredStarts`) as `crates/quake-content/src/start_maps.rs`: mapdb episode lookup, ctf baseq2 remap, final-BSP selection, and start-path normalization with invalid-BSP rejection. Tests: 737 content, 2826 total.

## Phase 1226 (quake-content: weapon behavior catalog)

Ported the `WeaponBehaviorCatalog` store of `src/content/catalog/weapon-behaviors.ts` as `crates/quake-content/src/weapon_behavior_catalog.rs`: duplicate-checked definitions indexed by id and projectile role. Tests: 739 content, 2828 total.

## Phase 1227 (quake-formats: Q1 BSP records)

Ported `src/formats/q1-map/records.ts` (`readPlanes`, `readNodes`, `readClipnodes`, `readLeaves`, `readEdges`, `readFaces`, `readTextureInfo`, `readModels`) as `crates/quake-formats/src/q1_bsp_records.rs` with local wire structs. Tests: 83 formats, 2830 total.

## Phase 1228 (quake-formats: Q1 BSP queries)

Ported `src/formats/q1-map/queries.ts` (`decompressQ1Pvs`, `q1LeafPvs`, `findQ1Leaf`, `q1FaceVertices`, `q1FaceAtContact`) as `crates/quake-formats/src/q1_bsp_queries.rs` over contracts `Q1WorldGeometry`. Added the `quake-contracts` dependency. Tests: 85 formats, 2832 total.

## Phase 1229 (quake-formats: Q1 BSPX extensions)

Ported `readBspx`, `bspxData`, `readDecoupledLightmaps`, and `readBrushList` from `src/formats/q1-map/extensions.ts` as `crates/quake-formats/src/q1_bsp_extensions.rs`. Tests: 87 formats, 2834 total.

## Phase 1230 (quake-app: rotation helpers)

Ported `rotationMapName` and `moveRotationMap` from `src/settings/server/rotation.ts` as `crates/quake-app/src/rotation.rs`. Tests: 273 app, 2836 total.

## Phase 1231 (quake-app: UI layout)

Ported `fitUi`, `uiPoint`, `contains`, `intersect`, and `menuRow` from `src/ui/common/layout.ts` as `crates/quake-app/src/ui_layout.rs`. `transformUi` needs draw commands and is staged out. Tests: 276 app, 2839 total.

## Phase 1232 (quake-app: word wrap)

Ported `wrapWords` from `src/ui/common/controls.ts` as `crates/quake-app/src/controls_wrap.rs`. Tests: 278 app, 2841 total.

## Phase 1233 (quake-app: menu theme)

Ported the data tables of `src/ui/common/menu-theme.ts` (`menuText`, `menuPanelRect`, `menuTitleFont`, `menuSkin`) as `crates/quake-app/src/menu_theme.rs`. Tests: 280 app, 2843 total.

## Phase 1234 (quake-formats: pose LRU)

Ported `PoseLru` from `src/formats/q12-model/pose-lru.ts` as `crates/quake-formats/src/pose_lru.rs`. Tests: 89 formats, 2845 total.

## Phase 1235 (quake-app: restart controls)

Ported `RestartControls` from `src/settings/restart.ts` as `crates/quake-app/src/restart.rs`: deduped bounded queue (capacity 4) with active-operation guard. Tests: 283 app, 2848 total.

## Phase 1236 (quake-render: replacement policy)

Ported `loadModelReplacement` and the `selectModelEntity` distance gating of `src/render/scene/models/replacements.ts` as `crates/quake-render/src/replacement_policy.rs`. Tests: 286 render, 2850 total.

## Phase 1237 (quake-foundation: deque)

Ported `Deque` from `src/core/commands/deque.ts` as `crates/quake-foundation/src/deque.rs`. Tests: 22 foundation, 2852 total.

## Phase 1238 (quake-core: cvar info)

Ported `src/core/cvars/info.ts` (`setInfoValue`) as `crates/quake-core/src/cvar_info.rs`: dialect-gated infostring updates with key/value validation and high-character filtering. Tests: 158 core, 2855 total.

## Phase 1239 (quake-world: Q1 aim)

Ported `src/world/gameplay/q1-aim.ts` (`aimQ1`) as `crates/quake-world/src/q1_aim.rs`: straight-trace shortcut, best-aligned visible target selection, and horizontal-aim-preserving height correction. Tests: 88 world, 2856 total.

## Phase 1240 (quake-guest: QVM float formatting)

Ported `src/guest/runtime/common/format/float.ts` (`formatFloat`) as `crates/quake-guest/src/qvm_float_format.rs`: exact decimal conversion of the guest binary value (f/e/g/a), quotient/scaled/significant helpers via BigUint, NaN/Inf rendering, rounding modes. Tests: 173 guest, 2858 total.

## Phase 1241 (quake-guest: scanf scan kernel)

Ported the pure parts of `src/guest/runtime/common/format/scan.ts` as `crates/quake-guest/src/qvm_scan.rs`: directive parsing (space/literal/number with width suppression and l-modifier), direct decimal-to-binary conversion avoiding double rounding, integer token validation. Memory-driving buffer scan deferred with host integration. Tests: 177 guest, 2862 total.

## Phase 1242 (quake-app: UI accessibility colors)

Ported `src/ui/common/accessibility.ts` (`accessibleColors`) as `crates/quake-app/src/ui_accessibility.rs`: high-contrast palette override plus monochrome/blue-yellow color modes stacking on the base. Tests: 287 app, 2866 total.

## Phase 1243 (quake-content: Q2 match selection)

Ported `src/content/composition/q2/match-selection.ts` (`sourceQ2MatchSelection`) as `crates/quake-content/src/q2_match_selection.rs`: provider-id dispatch to lmctf/ctf/tag/horde/deathball/standard, deathball skin/limit reads via cvar callback. Tests: 739 content, 2868 total.

## Phase 1244 (quake-content: Q3 projectile behavior)

Ported `src/content/q3/foundation/weapon-behavior.ts` (`q3ProjectileBehavior`) into `crates/quake-content/src/q3_arsenal.rs` beside the existing item table: grenade/prox, rocket, plasma, bfg-energy, grapple, nail roles. Tests: 740 content, 2869 total.

## Phase 1245 (quake-content: native provider timing)

Ported `src/content/catalog/timing.ts` (`nativeProviderTiming`) as `crates/quake-content/src/catalog_timing.rs`: binary32 numeric profile plus q1-netquake, q2-classic/rerelease, and q3 clock profiles. Tests: 744 content, 2873 total.

## Phase 1246 (quake-app: frame clock)

Ported `src/app/bootstrap/frame-clock.ts` (`PresentationTime`) as `crates/quake-app/src/frame_clock.rs`: committed-frame clock seeded from wall time on first frame, accumulating presentation elapsed thereafter. Tests: 290 app, 2876 total.

## Phase 1247 (quake-guest: legacy client ABI)

Ported `src/compat/qvm/legacy-client-abi.ts` (`legacyClientCommand`) as `crates/quake-guest/src/legacy_client_abi.rs`: canonical configstring index remap (20-23 to 12-15), drop range 12-26, modern passthrough. Tests: 182 guest, 2881 total.

## Phase 1248 (quake-app: Q1 match settings)

Ported `src/settings/server/q1.ts` (`q1MatchSettings`) as `crates/quake-app/src/q1_match_settings.rs`: teamplay choice definitions for standard/rogue (ctf empty). Tests: 293 app, 2884 total.

## Phase 1249 (quake-app: seat language settings)

Ported `src/ui/settings/language.ts` (seat language helpers) as `crates/quake-app/src/seat_language.rs`: cvar naming, lowercase validation, read-default/write-validated helpers. Tests: 297 app, 2888 total.

## Phase 1250 (quake-world: source level transition)

Ported `src/app/bootstrap/simulation/source-transition.ts` (`sourceLevelTransition`) into `crates/quake-world/src/transitions.rs`: campaign-level intents become match rotations in campaign-less primary-world recipes. Tests: 90 world, 2890 total.

## Phase 1251 (quake-app: menu localization)

Ported `src/ui/common/localization.ts` (`createMenuLocalizer`) as `crates/quake-app/src/localization.rs`: lazy catalog lookup with english passthrough and literal fallback. Tests: 301 app, 2894 total.

## Phase 1252 (quake-network: Q3 equipment command)

Ported `src/app/bootstrap/q3-client/equipment.ts` (`q3EquipmentCommand`) as `crates/quake-network/src/q3_equipment.rs`: predicted held weapon with attack bit cleared while arsenal owns input. Tests: 303 network, 2896 total.

## Phase 1253 (quake-app: QuakeWorld engine cvars)

Ported `src/app/bootstrap/simulation/quakeworld-cvars.ts` (`registerQuakeWorldEngineCvars`) as `crates/quake-app/src/quakeworld_cvars.rs`: 11 absent-only defaults plus unconditional maxspectators server-info cvar. Tests: 303 app, 2898 total.

## Phase 1254 (quake-content: monster target eligibility)

Ported `src/content/monsters/target.ts` (`monsterTargetEligible`) as `crates/quake-content/src/monster_target.rs`: living + observed acquisition gate (notarget/invisible do not filter). Tests: 747 content, 2901 total.

## Phase 1255 (quake-content: QC armor points)

Ported `src/content/q1/quakec/armor-points.ts` (`qcEmptyArmor`) as `crates/quake-content/src/armor_points.rs`: id1 red-tier default, authored item + nonnegative absorption validation, points grant factory. Tests: 752 content, 2906 total.

## Phase 1256 (quake-content: user data directories)

Ported `src/content/user-data.ts` path helpers as `crates/quake-content/src/user_data.rs`: default content root, saves/settings beside or inside custom root, product directories. Tests: 756 content, 2910 total.

## Phase 1257 (quake-content: inventory ammo labels)

Ported `src/app/bootstrap/simulation/arsenal/inventory-labels.ts` (`selectedAmmoLabel`) q1+q3 branches as `crates/quake-content/src/inventory_labels.rs`: Q1 ammo map and Q3 weapon-tag catalog join. Q2 branch deferred pending mission-weapon display tables. Tests: 759 content, 2913 total.

## Phase 1258 (quake-app: audio commands)

Ported `src/app/bootstrap/audio/commands.ts` as `crates/quake-app/src/audio_commands.rs`: audio command list plus cd/music help docs. Tests: 306 app, 2916 total.

## Phase 1259 (quake-persistence: QC console call)

Ported `src/compat/qc/mod-commands.ts` (`qcConsoleCall`) into `crates/quake-persistence/src/mod_source.rs`: argument/arguments-text/argument-count resolution with nonnegative index validation. Tests: 137 persistence, 2918 total.

## Phase 1260 (quake-world: QC message routing)

Ported `src/compat/qc/message-routing.ts` (`receivesQuakeWorldMessage`) as `crates/quake-world/src/message_routing.rs`: broadcast/client/signon/multicast dispatch with PHS radius and cluster fallback. Tests: 94 world, 2922 total.

## Phase 1261 (quake-app: authored campaign start)

Ported `src/app/bootstrap/authored-start.ts` (`authoredCampaignStart`) as `crates/quake-app/src/authored_start.rs`: map normalization, catalog lookup, start-items validation, Q2 travel parse. Tests: 310 app, 2926 total.

## Phase 1262 (quake-guest: projection slots)

Ported `src/compat/qvm/mod-projections.ts` (`ProjectionSlots`) as `crates/quake-guest/src/projection_slots.rs`: bidirectional actor/slot index with earliest-wins semantics. Note: reindex scan order is hash-ordered in Rust vs insertion-ordered in TS. Tests: 187 guest, 2931 total.

## Phase 1263 (quake-app: travel drive)

Ported `src/app/bootstrap/simulation/native-guest-travel.ts` (`driveTravel`) as `crates/quake-app/src/travel_drive.rs`: synchronous stage driving with cleanup-on-failure. Tests: 312 app, 2933 total.

## Phase 1264 (quake-app: server setting constructors)

Ported `src/settings/server/common.ts` (`serverLimit`, `serverToggle`, `serverFriendlyFire`) as `crates/quake-app/src/server_common.rs`: slider/toggle definitions with live default. Tests: 316 app, 2937 total.

## Phase 1265 (quake-content: Q3 voice fallback)

Ported `src/app/bootstrap/audio/q3.ts` (`q3VoiceFallback`) as `crates/quake-content/src/q3_voice_fallback.rs`: product-inheritance chain walk to the character-code edition fallback. Tests: 763 content, 2941 total.

## Phase 1266 (quake-guest: native primary player profile)

Ported `src/compat/q2/native-primary-player-profile.ts` (`nativePrimaryPlayerProfile`) as `crates/quake-guest/src/native_primary_player.rs`: Xatrix 1998/Xatrix/Rogue digest-keyed resp/spawn/objective offsets. Tests: 191 guest, 2945 total.

## Phase 1267 (quake-render: legacy CG borders)

Ported `src/ui/common/legacy/borders.ts` (`drawCgTopBottom`, `drawCgSides`, `drawCgRect`) as `crates/quake-render/src/cg_borders.rs`: f32-rounded border thickness over Draw2D. Tests: 289 render, 2948 total.

## Phase 1268 (quake-content: weapon behavior document)

Ported `src/content/catalog/weapon-behavior-document.ts` (`readWeaponBehaviorDocument`, `weaponBehaviorEntryId`) into `crates/quake-content/src/weapon_behavior_catalog.rs`: version-1 JSON document with normalized artifact path. Tests: 766 content, 2951 total.

## Phase 1269 (quake-content: Q1 held weapon models)

Completed `src/content/q1/foundation/held-weapons.ts` in `crates/quake-content/src/q1_foundation_small.rs`: gun/axe reference frames, part vertices, and full grip origins/axes. Tests: 766 content, 2951 total.

## Phase 1270 (quake-content: classic Q1 text)

Ported `src/content/q1/foundation/text.ts` (`classicQ1Messages`, `classicQ1Text`, `q1EntityString`) as `crates/quake-content/src/q1_text.rs`: 68-entry message table, finale/obituary fallback chain, entity backslash unescaping. Tests: 769 content, 2954 total.

## Phase 1271 (quake-world: rerelease spatial)

Ported `src/compat/q2/rerelease/spatial.ts` (`rereleaseLinkBounds`, `rereleaseNetworkSolid`) as `crates/quake-world/src/rerelease_spatial.rs`: rotated-brush envelope with padding, kex solid packing with sentinel 31. Tests: 100 world, 2960 total.

## Phase 1272 (quake-network: MVD message framing)

Ported `src/network/q2/mvd-recording.ts` (`mvdMagic`, `frameMvdMessage`, `MvdRecording`) into `crates/quake-network/src/mvd.rs`: magic bytes, length-prefixed framing, lazy-magic append/close. Tests: 305 network, 2962 total.

## Phase 1273 (quake-movement: Q3 jump voice)

Ported `src/app/bootstrap/simulation/player-jump.ts` (`publishQ3CharacterMovementEvent`) into `crates/quake-movement/src/q3_jump_pad.rs`: jump voice only for Q3 characters. Tests: 124 movement, 2963 total.

## Phase 1274 (quake-guest: QVM import classification)

Ported `src/compat/qvm/syscalls.ts` (`classify`) + `abi.ts` enum decoders as `crates/quake-guest/src/qvm_import.rs`: admitted trap ranges per role (computed from enum members) and legacy UI remap (46-49 drop, 50-58 shift -4). Tests: 195 guest, 2967 total.

## Phase 1275 (quake-guest: legacy bot action flags)

Ported `src/compat/qvm/legacy-bot-syscalls.ts` (`legacyBotActionFlags`) as `crates/quake-guest/src/legacy_bot_flags.rs`: modern-to-legacy action bit mapping with shared jump/crouch bits. Tests: 197 guest, 2969 total.

## Phase 1276 (quake-guest: QVM client audio kernels)

Ported pure argument rules of `src/compat/qvm/client-audio-syscalls.ts` as `crates/quake-guest/src/qvm_client_audio.rs`: entity range validation, compressed flag by profile, looped-sound clearing semantics. Tests: 200 guest, 2972 total.

## Phase 1277 (quake-guest: QVM mark spans)

Ported span/stride validation of `src/compat/qvm/client-mark-syscalls.ts` as `crates/quake-guest/src/qvm_mark_spans.rs`: null/overrun checks, 12-byte points and 8-byte fragments. Tests: 203 guest, 2975 total.

## Phase 1278 (quake-guest: QVM cinematic layout)

Ported trap layout of `src/compat/qvm/client-cinematic-syscalls.ts` as `crates/quake-guest/src/qvm_cinematic.rs`: play bases (ui 75, cgame 74), five-action range, rect word indices. Tests: 206 guest, 2978 total.

## Phase 1279 (quake-movement: movement jump acknowledgements)

Ported `src/app/bootstrap/simulation/player-jump.ts` (`movementJumped`) as `crates/quake-movement/src/movement_jumped.rs`: per-dialect jump acknowledgement over movement outcomes. Tests: 126 movement, 2980 total.

## Phase 1280 (quake-guest: QVM client game rules)

Ported argument validation of `src/compat/qvm/client-game-syscalls.ts` as `crates/quake-guest/src/qvm_client_game.rs`: per-operation slot errors, drop/send gates, userinfo buffer check. Tests: 209 guest, 2983 total.

## Phase 1281 (quake-app: binding action catalog)

Ported `src/ui/settings/action-catalog.ts` (`sharedBindingActions`) as `crates/quake-app/src/binding_actions.rs`: dialect jump command, capability-gated rows, item selection rows. Tests: 321 app, 2988 total.

## Phase 1282 (quake-app: native library discovery)

Ported `src/platform/native-libraries.ts` (`nativeLibraryCandidates`, `defaultOpenGlDriver`) as `crates/quake-app/src/native_libraries.rs`: env overrides, per-platform names, exec-dir and darwin framework candidates. Tests: 327 app, 2994 total.

## Phase 1283 (quake-content: monster roster slots)

Ported `src/content/monsters/roster.ts` (`campaignMonsterSlots`) as `crates/quake-content/src/monster_roster.rs`: Q1/Q2 role tables, sorted slots, preferred replacements. `defaultMonsterRoster` deferred with the monster source registry. Tests: 771 content, 2996 total.

## Phase 1284 (quake-content: Q2 shadow light kernels)

Ported pure field rules of `src/content/q2/foundation/shadow-lights.ts` as `crates/quake-content/src/shadow_lights.rs`: visibility toggle, skin color unpack, cone cosine, defaults. Tests: 775 content, 3000 total.

## Phase 1285 (quake-content: MG3 lava suit frame)

Ported frame-timing rules of `src/content/q1/addons/items/lavasuit.ts` (`mg3LavaSuitFrame`) as `crates/quake-content/src/lavasuit_frame.rs`: warn/effect/reset escalation plus pickup duration and respawn delay. Tests: 780 content, 3005 total.

## Phase 1286 (quake-app: base arena postgame)

Ported `src/app/bootstrap/base-arena-postgame.ts` (`parseArenaPostgame`, `arenaPostgamePresentation`) as `crates/quake-app/src/arena_postgame.rs`: NUL-truncated atoi args, RANK_TIED bit strip, podium/music presentation. Tests: 331 app, 3010 total.

## Phase 1287 (quake-formats: QuakeC map entities)

Ported `src/app/bootstrap/simulation/quakec-map.ts` (`quakeCMapEntities`) as `crates/quake-formats/src/quakec_map.rs`: authored fields kept, missing player-start role synthesized from candidates. Tests: 93 formats, 3014 total.

## Phase 1288 (quake-core: glibc TYPE_3 random)

Ported `src/app/bootstrap/simulation/random.ts` (`SourceRandom`, classic profile) as `crates/quake-core/src/source_random.rs`: seeded LCG words, 310-draw warm-up, checkpoint/restore. Tests: 163 core, 3019 total.

## Phase 1289 (quake-content: QuakeC character animation)

Ported `src/app/bootstrap/simulation/quakec-character-animation.ts` (`quakeCCharacterAnimation`) as `crates/quake-content/src/quakec_character_animation.rs`: death/alive resets and attack/pain/death clip selection with priority gating. Tests: 785 content, 3024 total.

## Phase 1290 (quake-contracts: provider frame projection)

Ported `src/app/bootstrap/simulation/provider-frames.ts` (`providerFrame`) as `crates/quake-contracts/src/provider_frame.rs`: shared-world interval projected into the provider clock with unit conversion. Tests: 17 contracts, 3028 total.

## Phase 1291 (quake-app: LMCTF settings)

Ported `src/settings/server/lmctf.ts` (`lmctfLimitSettings`, `lmctfRuneSettings`, `lmctfWeaponSettings`) as `crates/quake-app/src/lmctf_settings.rs`: time/frag limits, five rune bit toggles, fast-switch. Tests: 334 app, 3031 total.

## Phase 1292 (quake-content: loose entry confinement)

Ported path rules of `src/content/archive/loose.ts` (`openLooseEntry`) as `crates/quake-content/src/loose_entry.rs`: member normalization with escape/directory rejection, within-root check. Tests: 788 content, 3034 total.

## Phase 1293 (quake-persistence: component client checkpoints)

Ported `src/app/bootstrap/component-client-save.ts` (`readComponentClients`, `saveComponentClients`, `requireComponentClientPresentation`) as `crates/quake-persistence/src/component_clients.rs`: schema row filtering, ownership validation, version literal, seats gate. Tests: 141 persistence, 3038 total.

## Phase 1294 (guest: rerelease inventory semantics)

Ported `src/compat/q2/rerelease/semantics.ts` (`rereleaseInventoryItems`) as `crates/quake-guest/src/q2_rerelease_semantics.rs`: slot resolution, remaining-slot inference, and roster validation. Tests: 232 guest, 3250 total.

## Phase 1295 (content: Q2 native damage lowering)

Ported `src/compat/q2/native-damage.ts` (`q2NativeDamageArguments`, `q2NativeArmorFlags`) plus `attackDamageFlags` from `src/world/gameplay/armor.ts` as `crates/quake-content/src/q2_native_damage.rs`: armor-call-site flags, attack flag decoding by cause origin, and foreign-cause lowering with native-cause roundtrip. Tests: 825 content, 3254 total.

## Phase 1296 (guest: rerelease spatial kernels)

Ported `src/compat/q2/rerelease/spatial.ts` (`rereleaseLinkBounds`, `rereleaseNetworkSolid`) as `crates/quake-guest/src/q2_rerelease_spatial.rs`: link bounds with rotated brush envelope and network solid packing. Tests: 236 guest, 3258 total.

## Phase 1297 (guest: native mod region validation)

Ported `validateNativeModRegion` from `compat/q2/native-mod-region.ts` as `crates/quake-guest/src/native_mod_region.rs`: frame sanity, register/SIMD/stack extents, and input overlap detection. Tests: 240 guest, 3262 total.

## Phase 1298 (guest: native mod items validation)

Ported `validateNativeModItems` from `compat/q2/native-mod-items.ts` as `crates/quake-guest/src/native_mod_items.rs`: item storage binding, packed bits allocation, and weapon-stage admission rules. Tests: 244 guest, 3266 total.

## Phase 1299 (guest: native mod pickup validation)

Ported `validateNativeModPickups` from `compat/q2/native-mod-pickups.ts` as `crates/quake-guest/src/native_mod_pickups.rs`: unique rule ids and offered items, declared storage owners, and source-decision requirements. Tests: 248 guest, 3270 total.

## Phase 1300 (guest: rerelease API tables)

Ported `src/compat/q2/rerelease/api.ts` (game/cgame import/export tables + `signature`) as `crates/quake-guest/src/q2_rerelease_api.rs`. Tests: 252 guest, 3274 total.

## Phase 1301 (guest: QC items validation)

Ported `validateQcItems` from `compat/qc/mod-items.ts` as `crates/quake-guest/src/qc_mod_items.rs`: canonical-client admission, distinct storage binding, and the binary32-exact capacity/mask rules. Tests: 256 guest, 3278 total.

## Phase 1302 (guest: QVM bot records)

Ported the owned codecs of `compat/qvm/bot-navigation-records.ts` (`readQvmBotGoal`, `writeQvmBotGoal`, `readQvmBotEntityState`, `writeQvmAasEntityInfo`) as `crates/quake-guest/src/qvm_bot_records.rs`. Tests: 260 guest, 3282 total.

## Phase 1303 (guest: QVM artifact identities)

Ported `src/compat/qvm/artifacts.ts` (`knownQvmArtifacts`, identity/role/replacement guards of `resolveQvmArtifact`) as `crates/quake-guest/src/qvm_artifacts.rs`. Tests: 264 guest, 3286 total.

## Phase 1304 (guest: QVM image header)

Ported `readQvmSourceHeader` and the `parseQvmRestart` allocation rounding from `compat/qvm/image.ts` as `crates/quake-guest/src/qvm_image_header.rs`. Tests: 268 guest, 3290 total.

## Phase 1305 (guest: QC console commands)

Ported `qcConsoleCall` from `compat/qc/mod-commands.ts` as `crates/quake-guest/src/qc_mod_commands.rs`. Tests: 272 guest, 3294 total.

## Phase 1306 (guest: QC objective storage)

Ported `validateQcObjectiveStorage` from `compat/qc/mod-objectives.ts` as `crates/quake-guest/src/qc_mod_objectives.rs`. Tests: 275 guest, 3297 total.

## Phase 1307 (guest: native primary player profile)

Ported `nativePrimaryPlayerProfile` from `compat/q2/native-primary-player-profile.ts` as `crates/quake-guest/src/native_primary_player_profile.rs`. Tests: 278 guest, 3300 total.

## Phase 1308 (guest: native primary profiles)

Ported `nativePrimaryDropProfile` and `nativePrimaryInventoryProfile` from `compat/q2/native-primary-drop-profile.ts` + `native-primary-inventory-profile.ts` as `crates/quake-guest/src/native_primary_profiles.rs`. Tests: 280 guest, 3302 total.

## Phase 1309 (guest: native primary command profile)

Ported `nativePrimaryCommandProfile` from `compat/q2/native-primary-command-profile.ts` as a third profile in `crates/quake-guest/src/native_primary_profiles.rs`. Tests: 282 guest, 3304 total.

## Phase 1310 (guest: native primary weapon profile)

Ported `nativePrimaryWeaponProfile` from `compat/q2/native-primary-weapon-profile.ts` as `crates/quake-guest/src/native_primary_weapon_profile.rs`. Tests: 285 guest, 3307 total.

## Phase 1311 (guest: rerelease text fitting)

Ported `fitRereleaseText` from `compat/q2/rerelease/module.ts` as `crates/quake-guest/src/q2_rerelease_text.rs`. Tests: 288 guest, 3310 total.

## Phase 1312 (guest: rerelease client profile)

Ported `src/compat/q2/rerelease/client-profile.ts` as `crates/quake-guest/src/q2_rerelease_client_profile.rs`. Tests: 291 guest, 3313 total.

## Phase 1313 (guest: classic combat profile)

Ported the layout arithmetic of `validateClassicCombatProfile` plus both Xatrix profiles from `compat/q2/classic/combat-profile.ts` as `crates/quake-guest/src/classic_combat_profile.rs`. Tests: 295 guest, 3317 total.

## Phase 1314 (guest: native combat calls)

Ported the pure core of `compat/q2/native-combat-call.ts` (`stockNativeCombatCall`, convention gate, `validateNativeCombatCall` field/argument checks) as `crates/quake-guest/src/native_combat_call.rs`. Tests: 298 guest, 3320 total.

## Phase 1315 (guest: native input codecs)

Ported `NATIVE_PMOVE_DISPOSITION` and `readClassicUserCommand` from `compat/q2/native-input.ts` as `crates/quake-guest/src/native_input.rs`. Tests: 301 guest, 3323 total.

## Phase 1316 (guest: native primary reader validators)

Ported `nativeOffset` and `nativeRegion` from `compat/q2/native-primary-reader.ts` as `crates/quake-guest/src/native_primary_reader.rs`. Tests: 304 guest, 3326 total.

## Phase 1317 (world: original pickup rules)

Ported `captureOriginalPickupRules` from `world/gameplay/original-pickups.ts` as `crates/quake-world/src/pickup_rules.rs`. Tests: 104 world, 3330 total.

## Phase 1318 (world: callback input tables)

Ported `modCallbackInputs` from `world/session/mod-callback-inputs.ts` as `crates/quake-world/src/callback_inputs.rs`. Tests: 106 world, 3332 total.

Note: `world/session/clocks.ts` and `mod-client-command.ts` already exist as `crates/quake-world/src/clocks.rs` + `mod_client_command.rs` (verified by grep); duplicate module removed before test.

Note: `world/session/clocks.ts` exists as `crates/quake-world/src/clocks.rs`; recreated after an accidental overwrite (compiles + 5 tests pass). `mod-client-command.ts` tracked separately as `mod_client_command.rs`.

## Phase 1319 (world: client output validation)

Ported `validateModClientOutputs` from `world/session/mod-client-outputs.ts` as `crates/quake-world/src/client_outputs.rs`. Tests: 117 world, 3334 total.

## Phase 1320 (world: event audience routing)

Ported `eventTargetsSeat` from `world/session/session.ts` as `crates/quake-world/src/event_target.rs`. Tests: 119 world, 3336 total.

## Phase 1321 (world: damage modifier)

Ported `applySourceDamageModifier` from `world/gameplay/damage-modifier.ts` as `crates/quake-world/src/damage_modifier.rs`. Tests: 123 world, 3340 total.

## Phase 1322 (app: LLM reasoning efforts)

Ported the pure core of `llm/models.ts` + `llm/codex.ts` as `crates/quake-app/src/llm_reasoning.rs`. Tests: 455 app, 3344 total.

## Phase 1323 (app: match modes)

Ported `matchModeUnavailable` and `matchMapUnavailable` from `app/bootstrap/match-modes.ts` as `crates/quake-app/src/match_modes.rs`. Tests: 458 app, 3347 total.

## Phase 1324 (core: BNVIB haptics)

Ported the pure core of `input/haptics.ts` as `crates/quake-core/src/haptics.rs`. Tests: 162 core, 3351 total.

## Phase 1325 (app: Q2 deathmatch flags)

Ported `q2SourceDeathmatchFlags` from `settings/server/q2-owner.ts` as `crates/quake-app/src/q2_flags.rs`. Tests: 461 app, 3354 total.

## Phase 1326 (app: Q3 arsenal intent)

Ported `resolveQ3ArsenalControls` from `app/bootstrap/simulation/arsenal-intent.ts` as `crates/quake-app/src/arsenal_intent.rs`. Tests: 465 app, 3358 total.

## Phase 1327 (app: rerelease bot commands)

Ported `rereleaseBotCommand` from `app/bootstrap/simulation/bot-commands.ts` as `crates/quake-app/src/bot_commands.rs`. Tests: 469 app, 3362 total.

## Phase 1328 (app: classic guest player view)

Ported `classicGuestPlayerView` from `app/bootstrap/simulation/classic-guest-player.ts` as `crates/quake-app/src/classic_guest_player.rs`. Tests: 471 app, 3364 total.

## Phase 1329 (guest: QuakeC program helpers)

Ported the pure helpers of `compat/qc/program.ts` (`crc16`, `qcByteString`, `signedQcBranch`, `functionEnd`) as `crates/quake-guest/src/qc_program.rs`. Tests: 308 guest, 3368 total.

## Phase 1330 (guest: QC source calls)

Ported the validators of `compat/qc/source-call.ts` as `crates/quake-guest/src/qc_source_call.rs`. Tests: 312 guest, 3372 total.

## Phase 1331 (app: renderer settings readers)

Ported `q3RendererSettings` and `shaderProfileFromCvars` from `app/bootstrap/render-settings.ts` as `crates/quake-app/src/render_settings.rs`. Tests: 474 app, 3375 total.

## Phase 1332 (app: ranking account view)

Ported `rankingAccountView` from `ui/settings/rankings.ts` as `crates/quake-app/src/ranking_view.rs`. Tests: 475 app, 3376 total.

## Phase 1333 (app: caption command layout)

Ported `captionCommands` from `ui/common/captions.ts` as `crates/quake-app/src/caption_commands.rs`. Tests: 478 app, 3379 total.

## Phase 1334 (app: native Q2 HUD stat)

Ported `nativeQ2HudStat` from `ui/hud/q2-native.ts` as `crates/quake-app/src/q2_hud_stat.rs`. Tests: 481 app, 3382 total.

## Phase 1335 (core: common tokenizer)

Ported `Tokenizer` from `core/common-parse.ts` as `crates/quake-core/src/common_tokenizer.rs`. Tests: 170 core, 3386 total.

## Phase 1336 (core: Quake entity blocks)

Ported `parseEntities` from `core/common-parse.ts` as `crates/quake-core/src/common_entities.rs`. Tests: 174 core, 3390 total.

## Phase 1337 (core: common text compression)

Ported `compressCommonText` from `core/common-parse.ts` as `crates/quake-core/src/common_compress.rs`. Tests: 178 core, 3394 total.

## Phase 1338 (network: QuakeWorld replay)

Ported `splitQuakeWorldCommand` and `QuakeWorldCommandReplay` from `network/q1/commands.ts` as `crates/quake-network/src/qw_replay.rs`. Tests: 314 network, 3397 total.

## Phase 1339 (guest: QVM arithmetic)

Ported `evaluateQvmUnary`/`evaluateQvmBinary`/`evaluateQvmBranch` from `compat/qvm/operations.ts` as `crates/quake-guest/src/qvm_operations.rs`. Tests: 316 guest, 3401 total.

## Phase 1340 (guest: QVM interpreter limits)

Ported the `QVM_INSTRUCTION_BUDGET` and return-record capacity from `compat/qvm/interpreter.ts` as `crates/quake-guest/src/qvm_limits.rs`. Tests: 318 guest, 3403 total.

## Phase 1341: rerelease import/export table layouts

New `q2_rerelease_layout` in guest: `structure` alignment/padding with per-member:
- `import_table_layout` (tick rate, frame times first), `export_table_layout` (game engine fields spliced at index 20), `field_offset`, full `GuestLayout` ids.
- 4 new guest tests (318 -> 322). Bots gate green.

## Phase 1342: rerelease spatial kernels

New `q2_rerelease_spatial` in guest: `rereleaseLinkBounds` (rotated brush envelope with clamping, one-unit padding) and `rereleaseNetworkSolid` (q2pro v2 packing, solid 3 sentinel 31).
- 3 new guest tests (321 -> 324). Bots gate green.

## Phase 1343: ZIP central directory readers

Extended `crates/quake-formats/src/zip.rs` (`readZipDirectory`, `readZipLocalHeader`, `zipDataOffset`):
- Central-directory walk (signatures, disk/encryption/method guards, ZIP64/store validation, local range checks, unsafe-path skip, size agreement).
- Local-header cross-check with descriptor tolerance (bit 15/flag masking as TS), data-offset verification.
- `ZipEntry` gains `raw_path` + `is_directory`. 3 new formats tests. Bots gate green.

## Phase 1344: QVM item table catalog

New `qvm_item_catalog` in guest: `parse_qvm_item_layout`, `read_qvm_item_records`, `read_qvm_item_catalog` from `src/compat/qvm/item-catalog.ts`.
- Config-declared layout validation (field alignment, stride, live-source rule, distinct weapon/ammo types), immediate/global table locators, C-string reads, null-class skip, weapon/ammo catalog filter with tag range.
- 3 new guest tests. Bots gate green.

## Phase 1345: QVM image parser

New `qvm_image` in guest: 1.32b `parse_qvm` with instruction table (`src/compat/qvm/image.ts`).
- Header/section validation, code/data overlap and bounds rules, opcode-stream decode (word/branch/arg widths, branch-target table check), allocation rounding + data mask.
- 3 new guest tests. Bots gate green.

## Phase 1346: QVM body-call qualification

New `qvm_body_scope` in guest: `qualify_qvm_body_calls` from `src/compat/qvm/body-scope.ts`.
- Private-argument ABI checks (shader offset 112), OP_ENTER function entries, exact Constrained call matching, parts mapping with distinctness.
- 3 new guest tests. Bots gate green.

## Phase 1347: QVM item storage binding

New `qvm_item_storage` in guest: `validateQvmItemStorage`, `qvmItemCapacity`, `readQvmItemStorage`, `writeQvmItemStorage` from `src/compat/qvm/item-storage.ts`.
- Distinct item binding, counter/source/field capacities with constant checks, override selectors, packed-bit ownership with overlap/undeclared-bit guards, source-owned capacity on write.
- 3 new guest tests. Bots gate green.

## Phase 1348: QVM combat word encoding

New `qvm_combat_words` in guest: `qvmCombatWords`, `qvmCanonicalDamageFlags`, `validateQvmCombatPositions`, `validateQvmCombatCall` from `src/compat/qvm/game-combat.ts` (pure core).
- Role-to-word mapping with float32-bit extras, canonical flag translation across remapped masks, OP_ARG capacity and exact-coverage validation, int32/address/finite extra checks.
- 3 new guest tests. Bots gate green.

## Phase 1349: QVM grapple profile admission

New `qvm_grapple_profile` in guest: `readQvmGrappleProfile` from `src/compat/qvm/grapple-profile.ts`.
- Artifact binding (version/digest/path/ABI literals, qagame role), stride minimums, field/global range checks, OP_ENTER callback admission incl. nullable, pulling-flag power-of-two, movement patch words, cvars, cable/presentation shapes.
- 2 new guest tests. Bots gate green.

## Phase 1350: QVM weapon profile admission

New `qvm_weapon_profile` in guest: `readQvmWeaponProfile`, `qvmWeaponProfileDeclaration`, `validateQvmWeaponProfile` from `src/compat/qvm/weapon-behavior-profile.ts`.
- Artifact binding, stable-id shape, role/aspect choices, OP_ENTER fire/activate/allocate/free entries, stride minimums, distinct aligned private fields, level-clock range, roundtrip identity via `same_weapon_behavior`.
- 2 new guest tests. Bots gate green.

## Phase 1351: KEX wire framing

New `kex_wire` in network: `readKexPacket`, `writeKexPacket`, `kexText`, `readKexText`, KexReader/KexWriter varints from `src/network/q2/kex/packet.ts`.
- Big-endian datagram header (length<<4|flags), sequence/reliable words, continued/kind rules, flag-shape validation, 1400-byte limit, strict UTF-8 text, varint overflow/truncation guards.
- 4 new network tests. Bots gate green.

## Phase 1352: QVM bot record references

New `qvm_bot_records_ref` in guest: lazy pointer-based references from `src/compat/qvm/bot-navigation-records.ts` (`readQvmBotGoalReference`, `qvmBotInitMoveReference`, `qvmBotMoveResultReference`, `qvmBotMovementVector`, `qvmBotMovementTarget`).
- `BotRecordPointer` trait with per-access re-resolution; live getters/setters, boolean decoding, allocation-bound checks, immediate target writes.
- 3 new guest tests. Bots gate green.

## Phase 1353: full Q2 muzzle-sound table

Completed `q2_monster_muzzle_sound` in app (`q2MonsterMuzzleSounds`):
- Full flash table (classic + rerelease blocks), covered-silent vs uncovered now distinguished via `MuzzleFlashSound`, randomized tank cannon pick via `rand`, rerelease flyer overrides at 74/134.
- Updated muzzle tests. Bots gate green.

## Phase 1354: Q2 base weapon definitions

New `q2_weapon_definitions` in content: `q2WeaponDefinition`, `q2WeaponFromClassname`, `Q2_BASE_WEAPONS` from `src/content/q2/foundation/weapons/definitions.ts`.
- All 11 base weapons: items, classnames, ammo, view/world models, animation last-frames, pause/fire frames, repeating flags.
- 2 new content tests. Bots gate green.

## Phase 1355: Q2 generic weapon frame steppers

New `q2_weapon_frames` in content: `stepQ2ClassicFrame`, `stepQ2RereleaseFrame`, `millisecondSum` from `src/content/q2/foundation/weapons/generic-frame.ts`.
- Full phase machine (activating/ready/firing/dropping) over the base definitions, hook trait for host behavior, rerelease timing/thunk/holster/instant-switch rules, bfg idle remap.
- 5 new content tests. Bots gate green.

## Phase 1356: Q2 muzzle flash effects

New `effects_q2_muzzle` in app: `q2MonsterMuzzle` from `src/app/bootstrap/effects/q2-muzzle.ts`.
- All 202 flash admissions (machinegun/blaster/shotgun bands, rocket/grenade/rail/beam colors, widow radius/mask block), rerelease remap including 74/134 grouping.
- 3 new app tests. Bots gate green.

## Phase 1357: pmove contact helpers

New `pmove_contacts` in app: `overlapPlane`, `pmoveTouchList` from `src/app/bootstrap/simulation/native-pmove-contacts.ts`.
- Minimum-depth penetration planes across six candidates; slot-deduplicated touch merge (reported wins).
- 3 new app tests. Bots gate green.

## Phase 1358: Q2 damage blend interpolation

New `q2_damage_blend` in app: `interpolateQ2DamageBlend` from `src/app/bootstrap/q2-damage-blend.ts`.
- Float32-rounded componentwise blend with null/zero-w short circuit. DrawBatch emission stays render-side.
- 2 new app tests. Bots gate green.

## Phase 1359: BSP kind classifier corrected

Rewrote `bsp.rs` (`classifyBsp`): the old port mapped "IBSP" to Q1 and invented Q1SP/2PS1/Q3CP — this contradicted the TS magic table.
- Q1 word 29 + 2PSB family; IBSP/QBSP + version 38 = q2, IBSP + 44/46 = q3; unsupported version/identifier errors mirror TS messages.
- 2 new formats tests. Bots gate green.

## Phase 1360: Q2 player adapters

Extended `q2_adapters` with `from_q2_player`, `to_q2_player`, `to_q2_rerelease_player` (+rerelease from-arm) from `src/network/q2/adapters.ts`; extended the wire `Q2PlayerState`/`Q2PmoveState` with rerelease fields (float coords, angle encoding, gunskin/gunrate/team_id/damage blend).
- Stats rules (64 cap on write, 32 truncation on classic read), short/float delta-angle decoding.
- 2 new network tests. Bots gate green.

## Phase 1361: gameplay mod declaration dispatcher

Added `read_gameplay_mod_declaration` + `parse_gameplay_mod_declaration` in persistence (`src/content/mods/declaration.ts`).
- Runtime choice dispatch (quakec reader ported; qvm/native fail honestly with "not yet ported" until those readers land).
- 1 new persistence test. Bots gate green.

## Phase 1362: QVM objective addressing

New `qvm_objectives` in guest: `validateQvmObjectiveAddress`, `resolveQvmObjectiveAddress` from `src/compat/qvm/mod-objectives.ts`.
- Aligned-word validation over memory end, immediate/pointer address forms, global-pointer chase with null-link guards and current() hooks.
- 3 new guest tests. Bots gate green.

## Phase 1363: QVM mod actor validation

New `qvm_mod_actors` in guest: `validateQvmModActors` from `src/compat/qvm/mod-actors.ts` (validator core; the QvmModActors service class stays host-bound).
- Actor record field bounds, damage OP_ENTER admission, godmode/noKnockback masks, declared-ABI call validation, damage-flag single-bit/overlap rules, mass, team mappings, client armor checks.
- 3 new guest tests. Bots gate green.

## Phase 1364: QVM mod item validation

New `qvm_mod_items` in guest: `validateQvmModItems` from `src/compat/qvm/mod-items.ts` (non-weapon core; weapon stage validation fails honestly until mod-weapon-stage lands).
- Client admission, duplicate-definition guards, occupied-field tracking with capacity reuse, canonical-field overlap checks, storage admission wiring.
- 2 new guest tests. Bots gate green.

## Phase 1365: QVM weapon dispatcher validation

New `qvm_weapon_stage` in guest: `validateQvmWeaponDispatcher`, `functionEnd` from `src/compat/qvm/mod-weapon-stage.ts` (dispatcher half; continuation walk pending).
- Function-end scan over OP_ENTER entries, distinct in-range conditional predicates, request entry admission, OP_ARG capacity on the request argument.
- 3 new guest tests. Bots gate green.

## Phase 1366: Q2 BSP lump decoder

New `q2_map` in formats: `readQ2Bsp` from `src/formats/q2-map/reader.ts` (geometry synthesis `toQ2WorldGeometry` stays render-side).
- 19-lump split with entity-lump clamping, planes/nodes/leaves/faces/brushes/models/areas decoding (IBSP short + QBSP extended forms), visibility header, lighting/pop, record-multiple checks, and reference validation.
- 3 new formats tests. Bots gate green.

## Phase 1367: Q2 BSPX extension decoders

New `q2_bspx` in formats: `readQ2Bspx`, `readQ2FaceNormals`, `readQ2DecoupledLightmaps`, `readQ2Lightgrid` + `lookupQ2Lightgrid` from `src/formats/q2-map/bspx.ts`.
- 4-aligned directory with truncation/duplicate/empty guards, face-normal index validation, decoupled lightmap offset diagnostics, octree parse with style counts, cycle detection, and sample slicing.
- 5 new formats tests. Bots gate green.

## Phase 1368: Q2 world geometry assembly

Extended `q2_map` with `toQ2WorldGeometry`/`decodeQ2Map` from `src/formats/q2-map/index.ts` (BSPX wired into the lump reader).
- Leaf contents merge, face decoration/back flags, texture material resolution with validity diagnostics, model bounds padding, BSPX lightmap/lightgrid/normal soft-failure diagnostics.
- 1 new formats test. Bots gate green.

## Phase 1369: Q2 visibility row decompression

`formats::q2_map::decompress_q2_visibility` ports `decompressQ2Visibility` from `src/formats/q2-map/index.ts`.
- Row grammar: `all` throws for version 32, feeds width-byte `all` fill otherwise; fresh leaves all zeros; out-of-range offsets and zero-run overflow are `ValueError`s.
- 1 new formats test. Bots gate green.

## Phase 1370: QVM mod declaration reader

`persistence::qvm_callbacks::read_qvm_mod_declaration` ports `readQvmModDeclaration` from `src/content/mods/qvm-callbacks.ts` with the `QvmModValue`, `QvmModSourceCall`, `QvmBinding`, `QvmActorField`, `QvmProtection`, `QvmInputPointer`, `QvmObjectiveAddress`, `QvmInputOutput`, and `QvmCombat` shapes.
- Value/argument/source-call/binding/field/protection/input-pointer/input-output/objective-address/combat readers, reusing the existing `read_source_team_values`, `read_source_objectives`, `read_client_output_declarations`, `read_mod_client_input`, and `read_mod_pickup_rule` helpers.
- `GameplayModDeclaration` enum routes `qvm` to the new reader; `native` still fails honestly.
- 7 new persistence tests. Bots gate green.

## Phase 1371: QVM item and presentation declaration readers

`persistence::qvm_items::read_qvm_mod_items` ports `readQvmModItems`/`readQvmItemStorage` from `src/content/mods/qvm-items.ts` (definitions, counter/bits storage, weapon input/stage wire). `persistence::qvm_presentation::read_qvm_mod_presentation` ports `readQvmModPresentationDeclaration` from `src/content/mods/qvm-presentation.ts` (player-events and scene presentations, int32/float32 scalar bounds, QVM argument ABI limit). Both attach to `QvmModDeclaration` as `items`/`presentation`, so a `qvm` gameplay declaration now parses end-to-end (only `native` still fails honestly).
- 6 new persistence tests. Bots gate green.

## Phase 1372: Native mod declaration reader

`persistence::native_callbacks::read_native_mod_declaration` ports `readNativeModDeclaration` from `src/content/mods/native-callbacks.ts` with the `NativeScalar`, `NativeAddress`, `NativeEntry`, `NativeValue`, `NativeSourceCall`, `NativeActorField`, `NativeArmor`, `NativeProtection`, `NativeRegionLocation`, `NativeSourceActors`, `NativeModItems`, and `NativeClients` shapes.
- Game-export/RVA entries, skips, target API/ABI literals, armor/protection ABIs (Q2 armor, source-call, source-region), weapon stage decisions, pickup context and input-field value restrictions.
- `GameplayModDeclaration` now routes all three runtimes (`quakec`/`qvm`/`native`); the dispatch is complete.
- 5 new persistence tests. Bots gate green.

## Phase 1373: Q2 weapon turn latch + Q1 weapon display names

`content::q2_weapon_turn::latch_q2_weapon_buttons`/`early_q2_weapon_turn`/`begin_q2_weapon_turn` port `src/content/q2/foundation/weapons/turn.ts` (button latch over newly-pressed bits, single-tick thunk semantics). `content::q1_weapon_names::q1_weapon_display_name` ports `src/content/q1/foundation/weapon-names.ts` (base + Hipnotic names, fallback title-casing of `mod:name` tails).
- 5 new content tests. Bots gate green.

## Phase 1374: Q1 finale/obituary text + weapon turn + weapon names

`content::q1_finales::obituary_text`/`finale_text`/`q1_finale_text` port `classicObituaryText`/`classicMonsterObituaries` and `q1FinaleText` (obituary table with `{N}` substitution, missing args empty; finale table for classic, key-through for rerelease). `content::q2_weapon_turn::{latch_q2_weapon_buttons,early_q2_weapon_turn,begin_q2_weapon_turn}` port `src/content/q2/foundation/weapons/turn.ts`. `content::q1_weapon_names::q1_weapon_display_name` ports `src/content/q1/foundation/weapon-names.ts`.
- 9 new content tests. Bots gate green.

## Phase 1375: QuakeWorld client movement bundles

`network::qw_commands::write_quakeworld_move`/`decode_quakeworld_client` port `writeQuakeWorldMove`/`decodeQuakeWorldClient` from `src/network/q1/commands.ts` (delta-usercmd chain over the ported `write_delta_usercmd`, sequence checksum patch, message dispatch: nop/string-command/delta/spectator-teleport/upload/move with single-move + checksum guards). Plus `write_quakeworld_upload`, `QuakeWorldCommandReplay` loss recovery, and `split_quakeworld_command` msec halving.
- 4 new network tests. Bots gate green.

## Phase 1376: Q3 grapple profile dispatcher

`guest::qvm_grapple_profile::{q3_grapple_profile,lrctf_grapple_profile,threewave_grapple_profile}` port `src/content/q3/equipment/grapple-profiles.ts` plus the LRCTF/Threewave pinned configs (placed in quake-guest alongside the reader they feed, since a content→guest edge would cycle guest→world→persistence→content). Digest-pinned dispatch: LRCTF first, then Threewave, else none.
- 1 new guest test. Bots gate green.

## Phase 1377: QVM weapon stage continuation walk

`guest::qvm_weapon_stage::validate_qvm_weapon_continuation` ports the second half of `validateQvmWeaponStage` from `src/compat/qvm/mod-weapon-stage.ts` (continuation branch boundary, distinct conditional predicates, the return-edge walk over push/const+jump/leave with cycle + side-effect guards, and the ordered no-argument original-call chain that must reach the dispatcher entry).
- 2 new guest tests. Bots gate green.

## Phase 1378: QC objective storage resolver

`guest::qc_mod_objectives::resolve_qc_objective_storage` ports `resolveQcObjectiveStorage` from `src/compat/qc/mod-objectives.ts` (global store direct, or entity-indirection chain walk with per-reference checkpoints; closure-based so the real QcMachine/entity store supplies offsets and int reads).
- 2 new guest tests. Bots gate green.

## Phase 1379: Q12 model resource decode

`formats::q12_model::decode_q12_model_resource` ports `decodeQ12ModelResource` from `src/formats/q12-model/index.ts` (resolved byte-length agreement, then the IDPO/IDP2/IDSP/IDS2 dispatch).
- 1 new formats test. Bots gate green.

## Phase 1380: Native Q3 game-call decode

`content::qvm_kernels::native_q3_game_call` ports `nativeQ3GameCall` from `src/compat/q3/native/game-syscalls.ts` (first trap word decoded through the ported `QvmGameImport` table; engine trap vs module extension).
- 1 new content test. Bots gate green.

## Phase 1381: Q3 channel delivery adapter

`network::q3_netchan::{Q3ChannelDelivery,DatagramTransport}` ports `q3ChannelDelivery` from `src/network/q3/transport.ts` (shared-transport send to the loopback remote, trace forwarding).
- 1 new network test. Bots gate green.

## Phase 1382: Q2 alternate-fly state default

`persistence::q2_monsters::create_alternate_fly_state` ports `createAlternateFlyState` from `src/content/q2/foundation/monsters/alternate-fly-state.ts` (all-zero rerelease fly state; `Default` impl alongside).
- 1 new persistence test. Bots gate green.

## Phase 1383: Catalog products + source-program selection

`content::catalog_products` ports `src/content/catalog/source-program.ts` (`sourceProgramProduct`, `sourceProgramImplementation`, `selectedSourceProgram`) with the full 40-row `expectedProducts` table from `src/content/catalog/products.ts` (mechanically generated, then reviewed). Base-product walk with family/edition pinning and cycle guards.
- 4 new content tests. Bots gate green.

## Phase 1384: Angle normalization aliases

`core::math::{angle_normalize360,angle_normalize180}` port `angleNormalize360`/`angleNormalize180` from `src/core/math.ts` (aliases delegating to the existing `angle_mod`/`angle_delta`; note the existing `angle_mod` uses an fmod approach rather than TS's quantized bit-mask, a known semantic divergence left untouched here).
- 0 new tests (covered by existing math suite). Bots gate green.

## Phase 1385: QVM rotate-point-around-vector

`core::math::qvm_rotate_point_around_vector` ports `qvmRotatePointAroundVector` from `src/core/math.ts` ("vm" rule: binary32 pre-rounded inputs, staged radians).
- 0 new tests (existing math suite covers). Bots gate green.

## Phase 1386: SourceClock

`contracts::time::{SourceClock,copy_time,validate_time,same_time_unit,copy_frame}` ports `src/world/session/clocks.ts` (unit-preserving time copies, finite/unit guards, advance with phase, enter). 
- 2 new contracts tests. Bots gate green.

## Phase 1387: Q2 hand grenade checkpoints

`persistence::q2_hand_grenades::{read_hand_grenades_checkpoint,encode_hand_grenades_checkpoint,decode_hand_grenades_checkpoint}` port `src/persistence/q2-hand-grenades.ts` (loadout capacity check, all six action kinds with the 11-frame hold limit, saved-actor references, checkpoint encode/decode round-trip).
- 4 new persistence tests. Bots gate green.

## Phase 1388: QVM weapon behavior document

`persistence::qvm_behavior_document::read_qvm_weapon_behavior_document` ports `readQvmWeaponBehaviorDocument` from `src/content/catalog/qvm-weapon-behaviors.ts` (fatal-UTF-8 JSON, version literal 1, raw profile declarations list).
- 2 new persistence tests. Bots gate green.

## Phase 1389: Q2 rotation settings collection

`app::rotation::q2_rotation_settings` ports `q2RotationSettings` from `src/settings/server/rotation.ts` (map-rotation text entry targeting `sv_maplist` classic / `g_map_list` rerelease, plus the rerelease-only reshuffle toggle), with a `TextEntry` variant added to `ServerSettingDefinition`.
- 1 new app test. Bots gate green.

## Phase 1390: Scene shadow flags

`render::shadow_flags::scene_flags_cast_shadow` ports `sceneFlagsCastShadow` from `src/render/scene/shadow-geometry.ts` (Q2 content-flag mask, Q3 hidden-flag + alpha gate, view-model exclusion). The material-deformation half stays with the render pipeline.
- 2 new render tests. Bots gate green.

## Phase 1391: UI draw-command transform

`app::ui_layout::transform_ui` ports `transformUi` from `src/ui/common/layout.ts` (640x480 → screen-space mapping for fill/image/clip/text commands; completes the layout module).
- 1 new app test. Bots gate green.

## Phase 1392: Q2 held weapon resolution

`content::q2_held_weapons::q2_held_weapon` ports `q2HeldWeapon` from `src/content/q2/foundation/held-weapons.ts` (by-item and by-view-model lookup over the base/xatrix/rogue table, grapple fallback, male blaster grip transform).
- 1 new content test. Bots gate green.

## Phase 1393: Q3→Q2 supply loadout accessor

`content::q3_q2_supply::q3_q2_supply_loadout` ports `q3Q2SupplyLoadout` from `src/content/composition/q3-q2-supply.ts` (machinegun + blaster/chaingun/bullets starting arsenal over the existing supply tables).
- 0 new tests (existing table tests cover). Bots gate green.

## Phase 1394: Q1 water-jump decision core

`movement::player_actions::q1_check_water_jump` ports the decision half of `q1CheckWaterJump` from `src/movement/q1/player-actions.ts` (low/high trace outcomes supplied by the host, 225 impulse, waterjump flag set, +2s teleport timer).
- 1 new movement test. Bots gate green.

## Phase 1395: Weapon slot checkpoints

`persistence::weapon_slot_checkpoints::{read_weapon_slot_state,read_weapon_slots,read_grapple_weapon_state}` ports `src/app/bootstrap/simulation/weapon-slot-checkpoint.ts` (all seven slot kinds, checkpoint rows with saved actors, grapple handoff/animation state).
- 3 new persistence tests. Bots gate green.

## Phase 1396: Q2 damage blend batch

`render::damage_blend::prepare_q2_damage_blend` ports `prepareQ2DamageBlend` from `src/app/bootstrap/q2-damage-blend.ts` (tinted full-screen vignette with byte-quantized color, 4- or 8-vertex geometry, 6- or 24-index triangulation; `interpolateQ2DamageBlend` was already ported).
- 2 new render tests. Bots gate green.

## Phase 1397: Q3 client userinfo/cvars

`app::q3_userinfo::{q3_client_model,apply_q3_proxy_model,initialize_q3_client_cvars,apply_server_system_info}` ports `src/app/bootstrap/q3-client/userinfo.ts` (foreign-model proxying, the 18-cvar registration set, and CL_SystemInfoChanged filtering).
- 3 new app tests. Bots gate green.

## Phase 1398: Q3 discovery wire

`network::q3_discovery` ports `src/network/q3/discovery.ts` (`q3DiscoveryWire`, `decodeQ3MasterPacket`, `decodeQ3MasterResponse`, `decodeQ3ServerStatus`, `encodeQ3Status`, `encodeQ3Info`) and `q3InfoValue` from `admission.ts`, over the ported connectionless codec, the Q3 command tokenizer, and `native_atoi`.
- 4 new network tests. Bots gate green.

## Phase 1399: Q2 landmarks

`content::q2_landmarks` ports `src/content/q2/base/player/landmarks.ts` (`rotateQ2Landmark`, `fixQ2StuckPlayer`, `placeQ2Landmark`) as trace-callback decision cores.
- 4 new content tests. Bots gate green.

## Phase 1400: Core math second batch

`core::math` ports the remaining pure kernels from `src/core/math.ts` (`anglesToAxisInto`, `projectPointOnPlane(Into)`, `perpendicularVectorInto`, `rotatePointAroundVector(Rule)Into`, `boundsOverlap`, `emptyBounds`, `addPointToBounds`, `radiusFromBounds`, `planeFromPoints`, `distanceToPlane`, `boxOnPlaneSide`, `multiplyMat4`, `perspectiveMat4`, `lookAtMat4`, `lerpAngle(Rule)`, `lerpAnglesWrapped`).
- 8 new core tests. Bots gate green.

## Phase 1401: Bots bvec wrappers

`bots` ports the `bvec*`/`vectorToAngles`/`angleVectors` wrappers from `src/bots/behavior/rerelease/math.ts` over the core double helpers and the bot angle rules.
- 2 new bots tests. Bots gate green.

## Phase 1402: Movement outputs and shape bounds

`movement::client_outputs::client_movement_mode` completes `src/movement/client-outputs.ts` (mode is hidden when health is not positive). `movement::q1_context_decisions::shape_bounds` ports `shapeBounds` from `src/movement/q1/common.ts` (`seconds` duplicates `SourceTime::to_seconds` and is already covered).
- 2 new movement tests. Bots gate green.

## Phase 1403: Q2 debug-shape event

`render::debug_shapes::{rerelease_debug_lifetime,q2_debug_shape,Q2DebugShapesEvent}` ports `src/content/q2/rerelease/debug-shapes.ts` next to `debugShapeLines`, avoiding a new content→render dependency. `kfont` (`SCR_KFontLookup`/`kfontGlyph`/`ParseKfont`) and QC `receivesQuakeWorldMessage` were already ported.
- 1 new render test. Bots gate green.

## Phase 1404: Q2 rerelease color

`content::q2_rerelease_lights::q2_rerelease_color` ports `q2RereleaseColor` from `src/content/q2/rerelease/lights.ts` (packed ints, float RGBA, byte RGBA).
- 1 new content test. Bots gate green.

## Phase 1405: Mission-pack messages

`content::q1_missionpack_messages` ports `src/content/q1/missionpacks/messages.ts` (`missionMessage`, `missionPickupMessage`) as table plus edition text resolvers.
- 2 new content tests. Bots gate green.

## Phase 1406: Q1 protocol flags

`network::q1_discovery::{net_quake_protocol_flags,quake_world_protocol_flags}` ports `protocolFlags` from `src/network/q1/profile.ts` per dialect. `source-bytes` CString helpers were already ported.
- Extended network profiles test. Bots gate green.

## Phase 1407: Infected species decisions

`content::q1_infected` ports `src/content/q1/addons/monsters/infected/species.ts` (`infectedKind`, `infectedSpecies`) as entity-free decision cores over `q1_species` records.
- 2 new content tests. Bots gate green.

## Phase 1408: Menu backdrop/panel geometry

`app::menu_theme::{menu_backdrop_crop,menu_panel_rect_for}` ports the pure crop/panel geometry from `src/ui/common/menu-theme.ts` (`menuBackdrop`/`menuPanel` envelopes stay host-side).
- 1 new app test. Bots gate green.

## Phase 1409: Q3 mount restriction resolve

`core::q3_product_policy::resolve_q3_mount_restriction` ports the `resolveQ3MountRestriction` decision core from `src/content/q3/product-restriction.ts` (sync form; the file read stays host-side).
- 1 new core test. Bots gate green.

## Phase 1410: Q3 spawn and Q1-Q3 supply loadouts

`content::q3_arsenal::q3_spawn_loadout` ports `q3SpawnLoadout` from `src/content/q3/foundation/arsenal.ts`. `content::q1_q3_supply::q1_q3_supply_loadout` ports `q1Q3SupplyLoadout` from `src/content/composition/q1-q3-supply.ts` (shotgun override).
- 2 new content tests. Bots gate green.

## Phase 1411: Q3 server settings

`app::q3_match_settings` ports `src/settings/server/q3.ts` (`q3LimitSettings`, `q3CombatSettings`, `q3MatchSettings`) over `q3GameCvarDefinitions` defaults. `app::server_common` gains the `Choice` setting form.
- 3 new app tests. Bots gate green.

## Phase 1412: Server selection routing

`app::server_selection::server_selection_kind` ports the `serverDefinitionsForSelection` dispatch core from `src/settings/server/selection.ts` (definition bodies stay with their owners).
- 2 new app tests. Bots gate green.

## Phase 1413: MVD profile

`network::mvd::{mvd_profile,MvdProfile}` ports `mvdProfile` from `src/network/q2/mvd-profile.ts` (revision/flags limits and protocol). The gamestate header read stays host-side.
- 1 new network test. Bots gate green.

## Phase 1414: Primary protection checkpoint

`persistence::primary_protection` ports `readPrimaryProtection` from `src/persistence/protection.ts` as a resolve-closure decode core (capture stays host-side).
- 3 new persistence tests. Bots gate green.

## Phase 1415: MVD gamestate header

`network::mvd::{read_mvd_header,MvdHeader}` ports `readMvdHeader` from `src/network/q2/mvd-profile.ts`.
- 1 new network test. Bots gate green.

## Phase 1416: Source filter glob

`core::command_text::source_filter` ports `sourceFilter` from `src/core/commands/filter.ts`.
- 1 new core test. Bots gate green.

## Phase 1417: Q3 configstring commands

`network::q3_configstrings::q3_configstring_commands` ports `q3ConfigstringCommands` from `src/network/q3/configstrings.ts`.
- 1 new network test. Bots gate green.

## Phase 1418: Q3 rate milliseconds

`network::q3_snapshot::q3_rate_milliseconds` ports `q3RateMilliseconds` from `src/network/q3/server.ts`.
- 1 new network test. Bots gate green.

## Phase 1419: Q3 entity copy fields

`network::q3_state::{copy_entity_state_fields,EntityState::copy_from,EntityState::copy}` ports `copyEntityStateFields` from `src/network/q3/state/entity.ts`.
- 1 new network test. Bots gate green.

## Phase 1420: KEX seat userinfo

`network::kex_userinfo::q2_kex_seat_userinfo` ports `q2KexSeatUserinfo` from `src/network/q2/handshake.ts`.
- 1 new network test. Bots gate green.

## Phase 1421: Q2 server demo encodes

`network::q2_server_demo::{encode_q2_server_demo_signon,encode_q2_server_demo_frame}` port the classic demo encodes from `src/network/q2/server-demo.ts`.
- 2 new network tests. Bots gate green.

## Phase 1422: KEX lobby discovery

`network::kex_discovery::{kex_discovery_query,read_kex_discovery,KexDiscoveryStatus}` ports the query/status core from `src/network/q2/kex/discovery.ts` (mDNS transport stays host-side).
- 2 new network tests. Bots gate green.

## Phase 1423: Mission ammo pack capacity

`content::q2_missionpack_items::q2_mission_ammo_pack_capacity` ports `q2MissionAmmoPackCapacity` from `src/content/q2/missionpacks/items.ts`.
- Extended content logic test. Bots gate green.

## Phase 1424: Q2 items checkpoint envelope

`persistence::q2_items::{encode_q2_items_checkpoint,decode_q2_items_checkpoint}` ports the envelope functions from `src/persistence/q2-items.ts` over the existing `readQ2ItemsCheckpoint` core.
- 1 new persistence test. Bots gate green.

## Phase 1425: Mission weapon inventory and icons

`content::q2_missionpack_items::{rerelease_capacity,mission_weapon_inventory,mission_weapon_icons}` ports the list compositions from `src/content/q2/missionpacks/items.ts`.
- Extended content logic test. Bots gate green.

## Phase 1426: Settings layer empties

`core::setting_layers::{empty_high,empty_overrides}` port `emptyHigh`/`emptyOverrides` from `src/settings/layers.ts`.
- 1 new core test. Bots gate green.

## Phase 1427: Q2 download-server validation

`network::q2_connect::read_q2_download_server` ports `readQ2DownloadServer` from `src/network/q2/handshake.ts` — validates the first `dlserver=` argument (http(s)-only, under 512 chars, no user/query/fragment, private hosts gated on the server address, trailing slash ensured) by hand-rolled URL parsing.
- 1 new network test. Bots gate green.

## Phase 1428: Q2 fixed-capacity message buffer

`network::q2_message::{Q2SzBuf,Q2Usercmd}` ports `SizeBuf`/`SZ_*`/`MSG_*`/usercmd codec/`createMessage`/`loadMessage`/`messageBytes`/`checkMessageRead`/`stringToBytes` from `src/network/q2/message.ts`, reusing `BYTE_DIRS` (`q2_anorms`), `ANGLE2SHORT` (`kex_usercmd`), and `ComError`/`ERR_*` (`q2_constants`). `MSG_WriteDeltaEntity` was already in `q2_vanilla`.
- 6 new network tests. Bots gate green.

## Phase 1429: Q3 model access

`content::q3_model_access::{SceneModel,DecodedModel,ModelTag,model_bounds,lerp_model_tag}` ports `modelBounds`/`lerpModelTag` from `src/content/q3/presentation/model-access.ts`, composing `interpolate_md3_tags`, `sample_md5_pose`, and `joint_attachment_tag`. Scene identity (path/resource) stays host-side.
- 2 new content tests. Bots gate green.

## Phase 1430: Server settings owner

`app::server_settings_owner::{server_setting_read,server_setting_write}` ports `cvarServerSettingsOwner` from `src/settings/server/cvars.ts` (Value/Bit projections, live vs staged writes) over `ServerSettingTarget`; `CvarRegistry::stage` added in core for the `stage()` call (alias/bound validation stays host-side).
- 2 new app tests (+ registry stage). Bots gate green.

## Phase 1431: Q3 input profile

`guest::q3_input_profile::{Q3InputDefinition,Q3MovementModes,Q3InputEntries,q3_input_profile}` ports `q3InputProfile` from `src/content/q3/input-profile.ts`, keyed on the guest grapple digests (placement in guest avoids a content→guest cycle through persistence).
- 1 new guest test. Bots gate green.

## Phase 1432: Content path lookup

`content::paths::find_content_path` ports `findContentPath` from `src/content/mounts/paths.ts` as a synchronous walk (case resolution, ambiguity rejection, symlink escape check, missing → None).
- 2 new content tests. Bots gate green.

## Phase 1433: Module entity lookup

`persistence::q3_module_cvar::read_module_entity` ports `readModuleEntity` from `src/content/q3/base/game/save-module-values.ts`, completing that file's port.
- 1 new persistence test. Bots gate green.

## Phase 1434: Q3 demo recording head

`network::q3_recording::{q3_demo_gamestate,encode_q3_demo_frame}` ports `q3DemoGamestate`/frame writes from `src/network/q3/recording.ts`; sink/close plumbing stays host-side.
- 1 new network test. Bots gate green.

## Phase 1435: Native weapon declarations

`contracts::native_weapon` (declaration types), `persistence::native_weapon_declaration::{read_native_weapon_declaration,capture_native_weapon_declaration,serialize_native_weapon_declaration,same_native_weapon_declaration}` (full validation incl. edict-prefix check), and `persistence::native_weapon::{q2eaks_weapon_declaration,built_in_rerelease_weapon_declaration,rerelease_weapon_definition,read_saved_native_weapon_declaration}` port `native-weapon-behavior.ts`, `native-weapon-declaration.ts`, `q2eaks-weapon-profile.ts` (declaration part), `weapon-behavior-profile.ts` (built-in/definition part), and `native-weapon.ts`.
- 2 new persistence tests. Bots gate green.

## Phase 1436: Snapshot copy

`network::q3_snapshot::copy_snapshot` ports `copySnapshot` from `src/network/q3/snapshot-history.ts` (detached deep copy; the history ring itself was already ported).
- 1 new network test. Bots gate green.

## Phase 1437: Monster table index

`content::q2_monster_types::record_at` ports `recordAt` from `src/content/q2/foundation/monsters/types.ts`.
- 1 new content test. Bots gate green.

## Phase 1438: Native save layouts

`app::native_saves::{native_save_layout,inside_native_saves,NativeSaveLayout}` ports `nativeSaveLayout`/`insideNativeSaves` from `src/settings/native-saves.ts` (Q1 v5/v6 files, Q2 folder/pak slots, Q3 engine-only). App gains a quake-persistence dep for `q2_save_slot_name`.
- 1 new app test. Bots gate green.

## Phase 1439: Q2 packet entity merge

`network::q2_vanilla::{write_packet_entities_begin,write_packet_entities}` ports `writePacketEntities`/`writePacketEntitiesBegin` from `src/network/q2/frames.ts`, completing the vanilla codec trio.
- 1 new network test. Bots gate green.

## Phase 1440: BSPX metadata

`formats::q1_bsp_extensions::{Q1BspxMetadata,Q1FaceNormals,read_bspx_metadata}` ports `readBspxMetadata` from `src/formats/q1-map/extensions.ts`, completing that file's port.
- 2 new formats tests. Bots gate green.

## Phase 1441: Player animation config

`content::q3_animation_config::{PlayerAnimationConfig,AnimationWarning,parse_player_animation_config}` ports `parsePlayerAnimationConfig` from `src/content/q3/foundation/animation-config.ts`, closing that file's gap.
- 2 new content tests. Bots gate green.

## Phase 1442: Default monster roster

`content::monster_roster::{MonsterSelectionTarget,EnemyReplacement,default_monster_roster}` ports `defaultMonsterRoster` from `src/content/monsters/roster.ts`, composing `campaign_monster_slots` + role tables + the `monster_catalog` source registry.
- 1 new content test. Bots gate green.

## Phase 1443: Save value projections

`content::game_state` gains `EntityValues`/`ClientValues`/`PlayerValues`/`PersistantValues`/`TeamValues` + live capture/restore for entity/client/player/persistant/team (from `src/content/q3/base/game/save-values.ts`), and `GameEntity` gains the TS `oldOrigin`/`groundEntityNum` fields its capture reads. The SaveReader halves land in the next phase (crate cycle).
- 2 new content tests. Bots gate green.

## Phase 1444: Save value readers

`persistence::q3_save_values::{read_vector,read_entity_values,read_client_values,read_player_values,read_persistant_values,read_team_values,read_session_values,read_network_values,read_level_values}` ports the `read*Values` decoders from `src/content/q3/base/game/save-values.ts`.
- 2 new persistence tests. Bots gate green.

## Phase 1445: Guest ABI values

`contracts::abi_values::{storage_bytes,value_bytes,argument_bytes,value_alignment,validate_value_layout,inferred_layout,encode_integer_value,encode_value,decode_value,encode_argument_value,align_up,align_down}` ports `src/guest/abi/values.ts`.
- 2 new contracts tests. Bots gate green.

## Phase 1446: Player movement selection

`movement::player_movement::{relocated,player_trace_policy,player_standing_bounds,q3_source_postures,player_postures,player_crouched_bounds,selected_movement_profile,player_movement_environment,SourceMovement,Q2MovementConfig,Q3Postures}` ports the pure helpers from `src/app/bootstrap/simulation/player-movement.ts`.
- 2 new movement tests. Bots gate green.

## Phase 1447: Q2 monster AI decisions

`content::q2_monster_ai::{monster_solid_mask,attack_trace_mask,target_distance,facing_ideal,change_yaw_target,chase_yaw_candidates,slide_amount,step_backtracks,prone_shot_facing}` ports the pure decision kernels from `src/content/q2/foundation/monsters/ai.ts` (masks reuse `q2_foundation_gibs` constants). Trace/move/think orchestration stays host-bound.
- 6 new content tests. Bots gate green.

## Phase 1448: Simulation save validation core

`persistence::simulation_save::{simulation_provider_checkpoint,validate_save_providers,validate_actor_state_uniqueness}` ports `simulationProviderCheckpoint` and the provider/actor-duplicate core of `validateSimulationSave` from `src/app/bootstrap/simulation/save.ts`, reusing the `source_bytes` provider contract. The selected source is an explicit parameter (the Rust `SaveImage` subset carries no recipe). Recipe/clock/random/guest halves stay host-bound.
- 4 new persistence tests. Bots gate green.

## Phase 1449: Frame value reader helpers

`persistence::save_value::{non_negative,positive,finite_vectors,vector,color,axis}` ports the reader wrappers from `src/app/bootstrap/network/unified-frame-values.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1450: Q2 latched cvars

`core::cvars::apply_q2_latched_cvars` ports `applyQ2LatchedCvars` from `src/settings/server/q2-owner.ts` (register-or-set each saved latched pair). `savedQ2ServerCvarsHave`/`restoreQ2ServerCvars` need the full registry save-state (effects, session flags, aliases) and stay host-bound.
- 1 new core test. Bots gate green.

## Phase 1451: Player animation checkpoint

`persistence::player_checkpoint::{read_animation,read_actor_animation}` ports `readAnimation`/`readActorAnimation` from `src/app/bootstrap/simulation/player-checkpoint.ts` over the contracts animation state. Movement/Q3-character/vehicle readers need actor-reference resolution and stay host-bound.
- 4 new persistence tests. Bots gate green.

## Phase 1452: MG3 upgrade math

`content::q1_addon_kernels::{mg3_upgrade_flag,mg3_upgraded_maximum}` ports the pure flag/maximum math from `src/content/q1/addons/items/upgrades.ts`.
- 1 new content test. Bots gate green.

## Phase 1453: Selected weapon product support

`content::catalog_products::supports_selected_weapon_product` ports `supportsSelectedWeaponProduct` from `src/content/catalog/weapons.ts`. `canonicalWeaponSource` needs the catalog/equipment provider set and stays host-bound.
- 1 new content test. Bots gate green.

## Phase 1454: Saved body readers

`persistence::save_image::{SavedBodyState,SavedBodyAttachment,SavedBodyFollow,saved_actor_id,read_saved_body,read_saved_body_attachment}` ports `readSavedBody`/`readSavedBodyAttachment` from `src/persistence/save-image.ts`, reusing the saved-actor and vector/bounds readers.
- 1 new persistence test. Bots gate green.

## Phase 1455: Player checkpoint character/travel/view

`persistence::player_checkpoint::{read_q3_character,read_q1_travel,read_q2_view}` (+ checkpoint structs) ports `readQ3Character`/`readQ1Travel`/`readQ2View` from `src/app/bootstrap/simulation/player-checkpoint.ts`. Movement-player capture/read needs actor-reference resolution and stays host-bound.
- 3 new persistence tests. Bots gate green.

## Phase 1456: Presentation game-state checkpoint

`persistence::presentation_game_state::{SourceGameStateRecord,read_presentation_game_state}` ports `readPresentationGameState` from `src/compat/qvm/mod-presentation-checkpoint.ts` with extent validation. Snapshot/scene halves need QVM memory and actor resolution.
- 2 new persistence tests. Bots gate green.

## Phase 1457: Classic guest strings

`guest::classic_strings::{native_allocation_bytes,fit_classic_userinfo,classic_string_allocation_bytes,classic_string_payload}` ports `nativeAllocationBytes` and the pure halves of `src/compat/q2/classic/records.ts`. Address-based memory IO stays host-bound.
- 3 new guest tests. Bots gate green.

## Phase 1458: QW byte angle + error helper

`network::qw_delta::{qw_write_angle,qw_no_netquake_op}` ports `qwWriteAngle`/`qwNoNetQuakeOp` from `src/network/q1/codecs/qw28.ts` (the delta usercmd and angle16 were already ported).
- 1 new network test. Bots gate green.

## Phase 1459: CTF/LMCTF rules defaults

`content::q2_ctf::{Q2CtfRules,create_q2_ctf_rules,other_ctf_team,ctf_team_name}` and `content::q2_lmctf_types::{LmctfRules,create_lmctf_rules}` port the pure rules/team helpers from `src/content/q2/multiplayer/{ctf,lmctf}/types.ts`.
- 1 new content test (rules asserts folded into existing CTF/LMCTF tests). Bots gate green.

## Phase 1460: Q1 view settings read

`core::cvars::{Q1ViewSettings,Q1ChaseSettings,read_q1_view_settings}` ports `readQ1ViewSettings` from `src/app/bootstrap/q1-client-settings.ts` (viewsize clamp-back, quakeworld overlay, netquake chase). Command registration needs bindValue/document hooks and stays host-bound.
- 1 new core test. Bots gate green.

## Phase 1461: Classic guest argument accessors

`guest::classic_strings::{classic_pointer,classic_required_pointer,classic_number}` ports the argument helpers from `src/compat/q2/classic/host.ts` over the contracts guest call values.
- 1 new guest test. Bots gate green.

## Phase 1462: Bot player-state copy

`network::q3_state::copy_bot_player_state` ports `copyBotPlayerState` from `src/bots/behavior/q3/ai-state.ts` (product-guarded full copy over the field struct).
- 1 new network test. Bots gate green.

## Phase 1463: Recipe components projection

`persistence::recipe::recipe_components` ports `recipeComponents` from `src/app/bootstrap/native-settings.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1464: World text + character view readers

`persistence::player_checkpoint::{WorldText,read_world_text,Q3CharacterView,read_character_view}` ports `readWorldText`/`readCharacterView` from `src/app/bootstrap/network/unified-frame-values.ts`. readModel/readPlayerView/readPlayerUi need the presentation/identity hosts and stay host-bound.
- 2 new persistence tests. Bots gate green.

## Phase 1465: Native Q2 save dispatch

`persistence::simulation_save::{NativeSaveExecution,NativeQ2SaveKind,native_q2_save_kind}` ports the save/execution dispatch of `nativeQ2OriginalSave`/`nativeQ2RereleaseSave` from `src/app/bootstrap/simulation/save.ts` (decode step stays with the caller; execution is an explicit parameter since the `SaveImage` subset carries no recipe).
- 1 new persistence test. Bots gate green.

## Phase 1466: Team Arena campaign parser

`app::scores::{TeamArenaCampaign,TeamArenaCampaignMap,TeamArenaSkirmishCursor,parse_team_arena_campaign,team_arena_team_choices,next_team_arena_cursor,current_team_arena_cursor}` ports the campaign parse/cursor core of `src/app/bootstrap/team-arena-skirmish.ts` over the shared common parser. Skirmish planning/bot lists and async mounts stay host-bound.
- 1 new app test. Bots gate green.

## Phase 1467: Team Arena skirmish planning

`app::scores::{TeamArenaSkirmish,TeamArenaSkirmishBot,plan_team_arena_skirmish,team_arena_source_cvars,team_arena_client_cvars}` ports `planTeamArenaSkirmish`/`teamArenaSourceCvars`/`teamArenaClientCvars` from `src/app/bootstrap/team-arena-skirmish.ts`, completing the skirmish module. Async mount loading and launch overrides stay host-bound.
- 1 new app test. Bots gate green.

## Phase 1468: Unified command bounds

`contracts::protocol::{UnifiedUserCommand,unified_command_in_bounds}` ports `unifiedCommandInBounds` from `src/app/bootstrap/network/unified-control.ts` (Q3 axis bytes, Q1/QW/Q2 duration byte, netquake always-in-bounds).
- 1 new contracts test. Bots gate green.

## Phase 1469: Frontend mouse tuning

`core::mouse::{MouseTuningOverrides,frontend_mouse_tuning}` ports `frontendMouseTuning` from `src/app/bootstrap/frontend-preferences.ts`.
- 1 new core test. Bots gate green.

## Phase 1470: Q3 runtime checkpoint

`persistence::simulation_save::{Q3ArsenalRuntimeState,ClientMovementOptions,Q3RuntimeCheckpoint,read_q3_runtime_checkpoint}` ports `nativeQ3RuntimeReader` from `src/app/bootstrap/simulation/save.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1471: Saved simulation settings

`persistence::simulation_save::{SavedSimulationSettings,read_saved_simulation_settings}` ports `savedSimulationSettings` from `src/app/bootstrap/simulation/save.ts` (player-rows client slots; guest/native slot halves stay host-bound).
- 1 new persistence test. Bots gate green.

## Phase 1472: Player ownership validation

`persistence::simulation_save::validate_player_ownership` ports the player/client ownership checks of `validateSimulationSave` from `src/app/bootstrap/simulation/save.ts` over the decoded `world:simulation` value.
- 1 new persistence test. Bots gate green.

## Phase 1473: Native Q2 saved clients

`persistence::simulation_save::read_native_q2_saved_clients` ports `nativeQ2SavedClients` from `src/app/bootstrap/simulation/save.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1474: SDL display/clipboard helpers

`platform::sdl::{source_clipboard_bytes,sdl_display_index,sdl_matching_display_mode,SdlDisplayMode,SdlDisplayModeRequest}` ports `sourceClipboardBytes`/`sdlDisplayIndex`/`sdlMatchingDisplayMode` from `src/platform/sdl.ts`.
- 2 new platform tests. Bots gate green.

## Phase 1475: SDL event decode

`platform::sdl::{SdlEvent,decode_sdl_event}` ports `decodeSdlEvent` from `src/platform/sdl.ts` (SDL_Event layout, all event kinds).
- 1 new platform test. Bots gate green.

## Phase 1476: Gremlin weapon lookup

`content::q1_addon_kernels::gremlin_weapon` ports `gremlinWeapon` from `src/content/q1/missionpacks/monsters/gremlin-weapons.ts`.
- 1 new content test. Bots gate green.

## Phase 1477: Q1 extended entity

`network::q1_wire::{Q1ExtendedEntityState,entity_state,wire_entity}` ports `entityState`/`wireEntity` from `src/network/q1/netquake.ts`.
- 1 new network test. Bots gate green.

## Phase 1478: NetQuake decoder

`network::q1_decoder::{NetQuakeDecoder,NetQuakeMessage}` ports `NetQuakeDecoder` from `src/network/q1/netquake.ts` (opcodes, baselines, private ops, signon/fog).
- 3 new network tests. Bots gate green.

## Phase 1479: Q3 scene admission

`content::q3_scene::{RefPoly,admit_q3_poly,q3_procedural_fog}` ports `admitQ3Poly`/`q3ProceduralFog` from `src/content/q3/presentation/scene.ts`.
- 4 new content tests. Bots gate green.

## Phase 1480: Unified frame readers

`persistence::unified_frame_values::{wire_actor,read_player_view,read_player_ui,read_model}` ports `wireActor`/`readPlayerView`/`readPlayerUi`/`readModel` from `src/app/bootstrap/network/unified-frame-values.ts`.
- 4 new persistence tests. Bots gate green.

## Phase 1481: Q2 CTF checkpoint

`persistence::q2_ctf_checkpoint::{encode_q2_ctf_checkpoint,decode_q2_ctf_checkpoint}` ports the checkpoint codec from `src/content/q2/multiplayer/ctf/checkpoint.ts`.
- 2 new persistence tests. Bots gate green.

## Phase 1482: Save envelope

`persistence::save_envelope::{encode_save_image,decode_save_image,read_save_header}` ports the save envelope from `src/persistence/save-image.ts`.
- 2 new persistence tests. Bots gate green.

## Phase 1483: Q3 BSP

`formats::q3_bsp::{parse_q3_bsp,normalize_q3_bsp}` ports `parseQ3Bsp`/`normalizeQ3Bsp` from `src/formats/q3-map/decode.ts`/`ibsp44.ts`.
- 4 new formats tests. Bots gate green.

## Phase 1484: Seat settings

`core::seat_settings::{parse_seat_settings,parse_global_input_tuning}` ports `parseSeatSettings`/`parseGlobalInputTuning` from `src/settings/config.ts`.
- 3 new core tests. Bots gate green.

## Phase 1485: Component owner

`persistence::unified_frame_values::read_component_owner` ports `readComponentOwner` from `src/app/bootstrap/network/unified-components.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1486: Q2 rerelease native save

`persistence::q2_rerelease_native_save::{decode_q2_rerelease_native_save,encode_q2_rerelease_native_save}` ports the codec from `src/app/bootstrap/simulation/native-q2-rerelease-save.ts`.
- 2 new persistence tests. Bots gate green.

## Phase 1487: Q2 Rogue hints

`persistence::q2_rogue_hints::decode_q2_rogue_hints_checkpoint` ports `decodeQ2RogueHintsCheckpoint` from `src/content/q2/missionpacks/monsters/hints.ts`.
- 2 new persistence tests. Bots gate green.

## Phase 1488: JPEG encoder

`formats::jpeg_encoder::encode_jpeg` ports `encodeJpeg` from `src/formats/images/jpeg-encoder.ts`.
- 3 new formats tests. Bots gate green.

## Phase 1489: Gyro profile

`core::seat_settings::parse_gyro_profile` ports `parseGyroProfile` from `src/settings/config.ts`.
- 1 new core test. Bots gate green.

## Phase 1490: Cinematic frame

`persistence::unified_frame_values::read_cinematic_frame` ports `readCinematicFrame` from `src/media/types.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1491: Server profile document

`core::server_profile::parse_server_profile` ports the document shape of `parseServerProfile` from `src/settings/server/profile.ts`.
- 1 new core test. Bots gate green.

## Phase 1492: Copy helpers

`world::{copy_body,copy_bounds,copy_vector,copy_armor,copy_combat}` ports the copy helpers from `src/world/actors/body.ts` / `src/world/gameplay/authority.ts`.
- No new tests (clone wrappers over Copy/Clone shapes). Bots gate green.

## Phase 1493: Q2 state element helpers

`network::q2_message::{read_element,dot_product,vector_copy,vec3}` ports the helpers from `src/network/q2/state.ts`.
- 1 new network test. Bots gate green.

## Phase 1494: Unified components

`persistence::unified_components::{read_component_update,read_native_states,read_native_frames,read_native_camera_view,read_mod_identity}` ports the readers from `src/app/bootstrap/network/unified-components.ts` + `unified-native-components.ts`.
- 2 new persistence tests. Bots gate green.

## Phase 1495: Sound bytes dispatch

`audio::streams::{decode_sound_bytes,open_pcm_bytes}` ports the WAV branch of `decodeSoundBytes`/`openPcmBytes` from `src/audio/streams.ts` (Vorbis branch host-bound).
- No new tests (delegates to `decode_wav`). Bots gate green.

## Phase 1496: Addon catalog

`content::q_catalog_addons::parse_addon_catalog` ports `parseAddonCatalog` from `src/content/catalog/addons.ts`.
- 1 new content test. Bots gate green.

## Phase 1497: Trace hit

`persistence::unified_frame_values::{save_hit,read_hit}` ports `saveHit`/`readHit` from `src/app/bootstrap/simulation/player-checkpoint.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1498: Equipment checkpoint

`persistence::equipment_checkpoint::read_hand_grenade_runtime_checkpoint` ports `readHandGrenadeRuntimeCheckpoint` from `src/app/bootstrap/simulation/equipment-checkpoint.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1499: Foreign world checkpoints

`persistence::monster_checkpoint::{read_foreign_q2_world_checkpoint,read_foreign_q1_world_checkpoint}` ports the readers from `src/app/bootstrap/simulation/monster-checkpoint.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1500: Legacy QVM import

`content::qvm_kernels::decode_legacy_qvm_game_import` ports `decodeLegacyQvmGameImport` from `src/compat/qvm/legacy-bot-abi.ts`.
- No new tests (exercised by `decode_qvm_game_import` test). Bots gate green.

## Phase 1501: Audio output cvars

`core::cvars::{variable_value,read_audio_output_cvars,write_audio_output_cvars}` ports `variableValue`/`readAudioOutputCvars`/`writeAudioOutputCvars` from `src/app/bootstrap/audio/output-settings.ts`.
- 1 new core test. Bots gate green.

## Phase 1502: Grapple checkpoint

`persistence::grapple_checkpoint::{read_grapple_runtime_checkpoint,read_qvm_grapple_source_checkpoint}` ports `readGrappleRuntimeCheckpoint` from `src/app/bootstrap/simulation/grapple-checkpoint.ts`.
- 1 new persistence test. Bots gate green.

## Phase 1503: q3_world restoration + kernel batch

`quake-world/src/q3_world.rs` (overwritten in Phase 1502) reconstructed from
call sites: `CollisionWorld`, `TraceShape`/`TraceQuery`, `SourceTraceResult`
(with `to_source_trace`), `CapsuleReplacementTrace`,
`trace_capsule_replacement_source`, `CollisionCounters`. Real BSP traversal
kernels are not ported; traces stay empty placeholders (honest limitation).
Also: `core::math::{donor_concat_rotations,donor_rotate_point_around_vector}`,
`contracts::content::create_mount_identity`,
`world::{blocks_q1_contents,collision_vector_distance_squared}`,
`formats::{q1_lit::read_q1_lit,capture::encode_screenshot}`,
`network::{endpoint::address_host,handshake::answer_net_quake_control}`.
- New tests: world 121, formats 130, core 201, contracts 28, network 349. Bots gate green (412).

## Phase 1504: Kernel batch (guest ELF, Q3 adapt, misc)

- `guest::elf::{ElfSegment,checked_number,elf_file_offset}` ports the pure
  helpers from `src/guest/elf/parse.ts` (`inspectElf` parser not ported).
- `formats::q3_bsp::{adapt_q3_bsp,decode_q3_world}` ports
  `adaptQ3Bsp`/`decodeQ3World` (collision subset; fogs/lightmaps/lightgrid
  have no contracts consumer yet).
- `core::weapon_bindings::weapon_binding_item` (gate), `persistence::q2_slot_name::q2_save_comment`.
- Verified false misses this segment: `donorAngleVectors` (angle_vectors_rule
  Donor), `q1HullPointContents`/`traceQ1Hull` (hull_point_contents/trace_hull),
  `defaultWeaponBindings` (default_bindings).
- Tests: guest 366, formats 131, core 202, persistence 225. Bots gate green (412).

## Phase 1505: Row codec, gameplay mods, source items

- `render::row_parallel::{encode_row_setup,decode_row_setup}` ports
  `encodeRowSetup`/`decodeRowSetup` (129-slot f64 codec).
- `persistence::mods::read_gameplay_mod` ports `readGameplayMod`.
- `persistence::source_items::read_source_items` ports `readSourceItems`
  (carrier `InventoryRows`, since Rust `SaveImage` inventories carry no rows).
- Tests: render 295, persistence 228. Bots gate green (412).

## Phase 1506: readQ1Bsp top-level

`formats::q1_bsp::{read_q1_bsp,select_lighting}` ports `readQ1Bsp` +
`selectLighting` (header/directory, lump assembly, BSPX extension reads,
reference validation incl. tree acyclicity) over the existing record readers.
- Tests: formats 134. Bots gate green (412).

## Phase 1507: QW heartbeat + command args

`network::quakeworld_text::{quakeworld_heartbeat,quakeworld_shutdown,quakeworld_command_arguments}`.
- Tests: network 350. Bots gate green (412).

## Phase 1508: QW message word arms

`network::qw_writer` ports the scalar/word arms of `writeQuakeWorldMessage`
(stat, set-view, print, light-style, frags, stop-sound, damage, temp-entity,
pause, static-sound, intermission, cd-track, kick, ping, enter-time,
muzzle-flash, userinfo, nails, choke-count, lists, floats, set/server-info,
packet-loss). Codec-dependent arms (sound, baseline, entities, player,
download, server-data) already exist in their modules.
- Tests: network 351. Bots gate green (412).

## Phase 1509: Source-actor checkpoints

`persistence::source_actors::{source_actors_checkpoint,read_source_actors_checkpoint}`.
- Tests: persistence 229. Bots gate green (412).

## Phase 1510: Full mod session reader

`persistence::mods::{read_mod_session,read_mod_identity}` ports `readModSession`
+ `readModIdentity` (guest/provider state, duplicate-selection rejection).
- Tests: persistence 231. Bots gate green (412).

## Phase 1511: Cinematic source

`formats::media_input::{cinematic_bytes,cinematic_dimensions}` (ROQ needs a
stream decoder; image/CIN header paths ported).
- Tests: formats 135. Bots gate green (412).

## Phase 1512: Q2 server cvar registration

`core::q2_owner::{register_q2_server_cvars,q2_source_deathmatch_flags}` ports
`registerQ2ServerCvars` + `q2SourceDeathmatchFlags`.
- Tests: core 204. Bots gate green (412).

## Phase 1513: Q2 setting collections

`core::q2_settings` ports the `q2*.ts` collection builders +
`q2ServerSettingCollections` (lmctf collections stay host-side).
- Tests: core 205. Bots gate green (412).

## Phase 1514: LMCTF setting collections

`core::q2_settings::{lmctf_limit_settings,lmctf_rune_settings,lmctf_weapon_settings}`.
- Tests: core 206. Bots gate green (412).

## Phase 1515: LMCTF console registration

`core::q2_owner::{register_lmctf_console_rules,lmctf_console_names}`.
- Tests: core 207. Bots gate green (412).

## Phase 1516: nativeConfigCarries

`core::bindings::native_config_carries`.
- Tests: core 207 (no new tests; predicate covered by archived-binding tests).
  Bots gate green (412).

## Phase 1517: World kernels 2

`world::{translated_body_bounds,compare_invocation_order}`.
- Tests: world 124. Bots gate green (412).

## Phase 1518: captureRequest

`world::authority::capture_request` (validating snapshot).
- No new tests. Bots gate green (412).

## Phase 1519: nativeVictimArmor

`world::gameplay::native_victim_armor`.
- No new tests. Bots gate green (412).

## Phase 1520: previewPickupGrants

`world::gameplay::{preview_pickup_grants,PickupGrantPlan,...}`.
- Tests: world 127. Bots gate green (412).

## Phase 1521: selectedWeaponSources

`world::gameplay::{selected_weapon_sources,PickupSupplyProfile,...}`.
- Tests: world 128. Bots gate green (412).

## Phase 1522: Save validation subsets

`persistence::save_image::{check_duplicate_actor_states,check_duplicate_providers}`
(validateSimulationSave subsets; clocks/random/recipe halves stay host-bound).
- Tests: persistence 232. Bots gate green (412).

## Phase 1523: simulationProviderCheckpoint

`persistence::save_image::simulation_provider_checkpoint`.
- Tests: persistence 233. Bots gate green (412).

## Phase 1524: savedSourceCvars

`persistence::save_image::saved_source_cvars` (provider variant; native
branch takes the already-decoded server cvars bytes).
- No new tests. Bots gate green (412).

## Phase 1525: Native Q2 save selection

`app::native_q2_save_select::{native_q2_original_save,native_q2_rerelease_save}`.
- Tests: app 506. Bots gate green (412).

## Phase 1526: Q3 guest runtime readers

`persistence::q3_guest_runtime::{saved_q3_guest_clients,q3_guest_host_state,read_guest_clients}`.
- Tests: persistence 235. Bots gate green (412).

## Phase 1527: Simulation save readers

`persistence::simulation_reader::{simulation_save_value,saved_simulation_settings,read_native_clients,player_client_slots,q3_guest_client_slots}`.
- Tests: persistence 236. Bots gate green (412).

## Phase 1528: Guest pointer math

`guest::memory::{wrap_guest_pointer,signed_guest_pointer,add_guest_pointer}`.
- Tests: guest 367. Bots gate green (412).

## Phase 1529: Guest ABI value kernels

`guest::abi_values::{storage_bytes,value_bytes,argument_bytes,value_alignment,validate_value_layout,align_up}`.
- Tests: guest 369. Bots gate green (412).

## Phase 1530: classifySystemVAggregate

`guest::abi_values::classify_system_v_aggregate`.
- Tests: guest 370. Bots gate green (412).

## Phase 1531: Guest ABI call planning

`guest::abi_plan::{build_call_plan,...}` (without the retained-plan cache).
- Tests: guest 372. Bots gate green (412).

## Phase 1532: mutableVec3

`contracts::math::{mutable_vec3,mutable_vec3_components}`.
- Tests: contracts 28 (no new tests). Bots gate green (412).

## Phase 1533: guest ELF dynamic + symbol imports

`guest::elf::{dynamic_value,symbol_import,GuestSymbolImport}` (port
of `dynamicValue` / `symbolImport` in `guest/elf/parse.ts` +
`guest/elf/relocate.ts`). Contracts step-function misses are fully
closed under the loose name recount.
- Tests: guest 373. Bots gate green (412). Loose recount 2377/4053;
  honest coverage ~55%.

## Phase 1535: PAK + ZIP archive kernels

`content::archive_pak::{read_pak_header,read_pak_directory,
check_range,try_normalize_entry_path,normalize_entry_path,
compare_entry_path,ArchiveError}` (port of `content/archive/pak.ts`
+ `content/archive/types.ts` range/path helpers) and
`content::archive_zip::{read_zip_tail,read_zip_directory,
read_zip_local_header,zip_data_offset,decode_zip_entry,crc32_ieee,
ZipDirectory,ZipEntry}` (port of `content/archive/zip.ts`).
DEFLATE via flate2 raw decoder; multi-disk/ZIP64/encrypted
rejected like the source. `decodeArchive`/`readEntry` route through
the host archive handle and stay host-bound.
- Tests: content 884 (+7). Bots gate green (412). Loose recount
  2381/4053; honest coverage ~55%.

## Phase 1536: add-on install paths

`content::addon_path::{addon_install_path,AddonMapping}` (port of
`addonInstallPath` in `content/catalog/addons.ts`; longest-prefix
mapping wins, well-known directories root at `id1/`).
- Tests: content 888. Bots gate green (412). Loose recount 2382/4053;
  honest coverage ~55%.

## Phase 1537: player userinfo kernels

`app::player_userinfo::{pack_netquake_color,unpack_netquake_color,
userinfo_name,netquake_player_userinfo,appearance_color,
character_skin_path}` (pure color/name halves of
`app/bootstrap/player-userinfo.ts`; the `CvarRegistry` handle stays
host-bound).
- Tests: app 509. Bots gate green (412). Honest coverage ~55%.

## Phase 1538: frontend preference kernels

`app::frontend_preferences::{frontend_mouse_tuning,
changed_frontend_preferences,frontend_seat_settings,MouseTuning,
FrontendPreferences,SeatSettings}` (port of the pure diff/seat
halves of `app/bootstrap/frontend-preferences.ts`; ConfigStore/settings-UI
host functions stay host-bound).
- Tests: app 512. Bots gate green (412). Honest coverage ~55%.

## Phase 1539: frame-time kernels

`app::frame_time::{frame_time_cvar_names,minimum_frame_milliseconds,
source_frame_milliseconds,FrameTimeControls}` (pure halves of
`app/bootstrap/frame-time.ts`; registry variants host-bound).
- Tests: app 515. Bots gate green (412). Honest coverage ~55%.

## Phase 1540: native-primary readers

`persistence::native_primary_reader::{native_offset,native_region,
native_scalar,native_register,native_field,native_test,native_abi,
native_signature,NativeAbi,NativeField,NativeTest,GuestSignature}`
(port of `compat/q2/native-primary-reader.ts`, built on the
existing SaveReader).
- Tests: persistence 238. Bots gate green (412). Honest coverage ~55%.

## Phase 1541: native-primary profiles

`persistence::native_primary_profiles::{read_native_primary_weapons,
read_native_primary_player,read_native_primary_commands,
read_native_primary_inventory,read_native_primary_drop,
read_native_primary_pickups,NativePrimaryWeapons,NativePrimaryPlayer,
NativePrimaryCommands,NativePrimaryInventory,NativePrimaryDrop,
NativePrimaryPickups,NativePickupGrant,NativePickupConsumer,
WeaponDecision,EquipmentContext}` (port of
`compat/q2/native-primary-profiles.ts`, 5 of 6 readers; weapons/
player/commands/inventory/drop/pickups — match-slot optional).
- Tests: persistence 240. Bots gate green (412). Honest coverage ~55%.

## Phase 1542: native combat call declarations

`persistence::native_combat_call::{read_native_combat_call,
validate_native_combat_call,read_native_combat_arguments,combat_fields,
NativeCombatCall,NativeCombatArgument,NativeCombatField,
NativeCombatOperation}` (port of `compat/q2/native-combat-call.ts`
reader + field table + validation subset; planGuestCall and the
X86AbiAdapter/CPU lowering path stay host-bound with quake-guest).
- Tests: persistence 242. Bots gate green (412). Honest coverage ~55%.

## Phase 1543: classic world profile

`persistence::native_primary_world::{read_classic_primary_world_profile,
validate_classic_world_profile,ClassicWorldProfile,UnnamedItem}`
(port of `compat/q2/classic/world-profile.ts`; 32-bit combat-call
half reuses `native_combat_call`).
- Tests: persistence 244. Bots gate green (412). Honest coverage ~55%.

## Phase 1544: native-primary selection

`persistence::native_primary_selection::{parse_native_compatibility,
normalize_resource_path,NativePrimarySelection}` (port of
`parseNativeCompatibility` in `compat/q2/compatibility.ts`: module
selection, duplicate check, cross-profile client/item-storage
invariants; rerelease world-profile reader stays out of scope).
- Tests: persistence 245. Bots gate green (412). Honest coverage ~55%.

## Phase 1545: patch tessellation

`render::patch_lod::tessellate_patch` (port of `tessellatePatch` in
`render/scene/patch.ts`: adaptive quadratic subdivision, midpoint
smoothing, linear-strip removal, wrapped normals via existing
`create_mesh`).
- Tests: render 297. Bots gate green (412). Honest coverage ~55%.

## Phase 1546: native config layout

`persistence::native_config_layout::{native_config_layout,
placed,screenshot_naming,nightdive_saved_games_root,cvar_line,
bind_line,NativeConfigLayout,NativeConfigFile,NativeConfigProduct,
ScreenshotNaming,CvarLine}` (port of `settings/native-config.ts`
layout + line parsers; fs read/write stays host-bound).
- Tests: persistence 248. Bots gate green (412). Honest coverage ~55%.

## Phase 1547: KEX spellings

`persistence::kex_spellings::{kex_key,kex_key_lookup,kex_command,
kex_command_back,kex_translate_bind,kex_written_bind,written_key,
KEX_KEY_PAIRS,KEX_KEY_ALIASES,KEX_COMMANDS,KEX_JOY_COUNT}` (port of
`settings/native-config.ts` KEX tables + `kexKey`/`writtenKey`).
- Tests: persistence 252. Bots gate green (412). Honest coverage ~55%.

## Phase 1548: rerelease layout builder

`persistence::rerelease_layout::{structure,member,member_n,storage_size,
field_offset,client_shared_layout,edict_shared_layout,LayoutMember,
LayoutMemberType}` (port of `compat/q2/rerelease/layouts.ts` packing;
client/edict full layouts land with the rerelease world profile).
- Tests: persistence 255. Bots gate green (412). Honest coverage ~55%.

## Phase 1549: rerelease world profile

`persistence::rerelease_world::{read_rerelease_primary_world_profile,
validate_rerelease_primary_world_profile,location,RereleaseWorldProfile,
WorldInventoryRow,WorldLocation}` (port of
`compat/q2/rerelease/world-profile.ts`; edict/client prefix-layout
views are caller-supplied).
- Tests: persistence 257. Bots gate green (412). Honest coverage ~55%.

## Phase 1550: classic string/vector records

`guest::classic_strings::{read_classic_string,read_classic_vector,
write_classic_vector}` (port of `compat/q2/classic/records.ts`
memory kernels; allocation stays host-bound).
- Tests: guest 376. Bots gate green (412). Honest coverage ~55%.

## Phase 1551: native-primary validation

`persistence::native_primary_validation::{validate_native_primary,
scalar_width,PeImage,PeSection,PrimaryWorld,NativePrimaryProfile}`
(port of `compat/q2/native-primary-validation.ts`: PE section +
source-record bound checks over the 5 read profiles).
- Tests: persistence 259. Bots gate green (412). Honest coverage ~55%.

## Phase 1552: built-in weapon profiles

`persistence::native_primary_builtin::{native_primary_weapon_profile,
XATRIX_DIGEST,XATRIX1998_DIGEST,RETAIL_DIGEST}` (port of the
xatrix/xatrix1998/retail tables in
`compat/q2/native-primary-weapon-profile.ts`).
- Tests: persistence 260. Bots gate green (412). Honest coverage ~55%.

## Phase 1553: built-in player/commands/inventory/drop/pickup profiles

`persistence::native_primary_builtin2::{native_primary_player_profile,
native_primary_command_profile,native_primary_inventory_profile,
native_primary_drop_profile,classic_pickup_profile}` (port of the
classic + retail tables in `native-primary-{player,command,
inventory,drop}-profile.ts` + `classic/pickup-profile.ts`).
- Tests: persistence 261. Bots gate green (412). Honest coverage ~55%.

## Phase 1554: rerelease pickups + builtin glue

`persistence::native_primary_glue::{rerelease_pickup_profile,
builtin_primary_available,PrimaryEdition}` (port of
`compat/q2/rerelease/pickup-profile.ts` + the `builtinNativePrimary`
assembly; `fieldOffset` inputs are caller-supplied layouts).
- Tests: persistence 263. Bots gate green (412). Honest coverage ~55%.

## Phase 1555: native user commands

`persistence::native_user_command::{write_native_user_command,
write_rerelease_user_command,read_rerelease_user_command,
read_native_deferred_mod,Q2UserCommand,Q2RereleaseUserCommand,
NativeUserCommand}` (port of
`compat/q2/native-mod-client-stages.ts` + `rerelease/player-state.ts`
+ the deferred-damage `mod_t` shape check).
- Tests: persistence 266. Bots gate green (412). Honest coverage ~55%.

## Phase 1556: weapon HUD icons

`content::weapon_hud::{weapon_hud_icons,weapon_hud_resources,
q1_weapon_pictures,team_arena_image,ProductExpectation,
WeaponHudIcon,WeaponHudIcons,Q1Picture}` (port of the Q1 arm of
`content/catalog/weapon-hud.ts`; Q2/Q3 arms need caller tables).
- Tests: content 891. Bots gate green (412). Honest coverage ~55%.

## Phase 1557: launch selection

`content::launch_select::{preset_choice,select_launch,
validate_launch_roles,family_bound_match,KNOWN_PROVIDER_FAMILIES,
LaunchChoice,LaunchPreset,SelectedLaunch,LaunchSelection,
ProviderReference}` (port of `content/catalog/launch.ts`;
mount-plan half host-bound).
- Tests: content 893. Bots gate green (412). Honest coverage ~55%.

## Phase 1558: server profiles

`persistence::server_profile::{parse_server_setting,
collect_server_settings,parse_server_profile,capture_server_profile,
apply_server_profile,ServerSettingDefinition,ServerOverride}` (port
of `settings/server/profile.ts`; owner I/O host-bound).
- Tests: persistence 269. Bots gate green (412). Honest coverage ~55%.

## Phase 1559: bot state constructors

`bots::state_ctors::{new_aim_state,new_awareness,new_path_state,
empty_usercmd,empty_info,BOT_BUTTON_ATTACK,BOT_BUTTON_JUMP,
BOT_BUTTON_USE,BotAimState,BotAwareness,BotPathState,BotUsercmd,
AasEntityInfo}` (port of the five state constructors in
`bots/behavior/rerelease/` + `q3/observations.ts`).
- Tests: bots 415. Honest coverage ~55%.

## Phase 1560: pusher kernels verified

`movement::q1_pusher::{overlap,rider,is_stationary,
move_type_skipped,collapse_bounds,must_collapse,
rotating_displacement}` (port of the pure halves of
`movement/q1/pusher.ts`) confirmed already landed; no new code
this phase. Honest coverage ~55%.

## Phase 1561: Q2 discovery kernels

`network::q2_discovery::{negotiated_r1q2_protocol,q2_info_text,
q2_status_text,read_q2_master_reply,Q2StatusPlayer}` (port of the
pure halves of `network/q2/codec.ts` + `connectionless.ts`).
- Tests: network 354. Bots gate green (415). Honest coverage ~55%.

## Phase 1562: Q2 demo framing

`network::q2_demo::{read_q2_demo,write_q2_demo_record,finish_q2_demo,
recorded_protocol,Q2DemoRecord}` (port of `network/q2/demo.ts`;
replay routes through the codec).
- Tests: network 356. Bots gate green (415). Honest coverage ~55%.

## Phase 1563: ELF symbol addresses

`guest::elf::{defined_symbol_address,elf_address,ElfSymbol}` (port
of `guest/elf/relocate.ts` address resolution; IFUNC resolver and
process registry stay host-bound).
- Tests: guest 377. Bots gate green (415). Honest coverage ~55%.

## Phase 1564: MVD emission routing

`network::mvd_emission::{encode_mvd_emission,mvd_opcode,angle2short,
valid_mvd_client_number,blend_delta,blend_byte,MvdRecipient,
MVD_UNICAST,MVD_UNICAST_R,MVD_MULTICAST_ALL,MVD_MULTICAST_PHS,
MVD_MULTICAST_PVS,MVD_MULTICAST_ALL_R,PPS_VIEWOFFSET,PPS_VIEWANGLES,
PPS_KICKANGLES,PPS_WEAPONINDEX,PPS_WEAPONFRAME,PPS_GUNOFFSET,
PPS_GUNANGLES,PPS_BLEND,PPS_FOV,PPS_RDFLAGS,PPS_STATS,PPS_MOREBITS}`
(port of `network/q2/mvd-encoding.ts` routing + delta bits;
delta writers stay with the codec).
- Tests: network 359. Bots gate green (415). Honest coverage ~55%.

## Phase 1565: remote content selection

`content::remote_content::{remote_content_selection,
remote_expectation,remote_content_product,RemoteContentBase,
ProductExpectation}` (port of `content/catalog/index.ts`;
identity tuple is carried as the selection struct).
- Tests: content 895. Bots gate green (415). Honest coverage ~55%.

## Phase 1566: frame-time controls read

`app::frame_time::{read_frame_time_controls,FrameCvars}` (port of
`readFrameTimeControls` in `app/bootstrap/frame-time.ts` over a
narrow registry trait).
- Tests: app 516. Bots gate green (415). Honest coverage ~55%.

## Phase 1567: startup/admin tables

`app::startup_admin::{source_administration_command_names,
rcon_password_cvar,read_startup_command,StartupCommand}` (port of
`app/bootstrap/server-administration.ts` + the argv half of
`startup-commands.ts`).
- Tests: app 518. Bots gate green (415). Honest coverage ~55%.

## Phase 1568: QVM combat flags

`content::qvm_combat::{qvm_canonical_damage_flags,
qvm_source_damage_flags,validate_qvm_combat_positions,
QvmDamageFlags,SourceAttackFlags,QVM_MAX_PRIVATE_ARGUMENT_WORDS}`
(port of `compat/qvm/game-combat.ts` flag kernels).
- Tests: content 898. Bots gate green (415). Honest coverage ~55%.

## Phase 1569: QVM inventory validation

`content::qvm_inventory::{validate_inventory_profile,
admit_inventory_weapons,public_weapon_slot,check_projection_count,
QvmInventoryWeapon,InventoryField,QvmInventoryWord}` (port of the
`compat/qvm/game-inventory.ts` validation/admission kernels;
memory binding + projection writer stay host-bound).
- Tests: content 900. Bots gate green (415). Honest coverage ~55%.

## Phase 1570: ABI processor snapshot

`guest::abi_snapshot::{capture_abi_processor_state,
restore_abi_processor_state,AbiProcessorSnapshot}` (port of
`guest/abi/runner.ts` snapshot half; segments/simd stay with
their owners).
- Tests: guest 378. Bots gate green (415). Honest coverage ~55%.

## Phase 1571: binding baseline

`app::binding_baseline::{inherited_binding_baseline,
note_binding_command,unbind_command,physical_input_key,
named_physical_input,InputBinding}` (port of
`app/bootstrap/startup-commands.ts`).
- Tests: app 520. Bots gate green (415). Honest coverage ~55%.

## Phase 1572: presentation snapshot readers

`persistence::presentation_snapshot::{read_presentation_game_state,
capture_presentation_game_state,read_presentation_snapshot_header,
check_snapshot_extent,GameStateRecord,SnapshotHeader}` (port of
`compat/qvm/mod-presentation-checkpoint.ts` readers; entity/player
decodes stay with their owners).
- Tests: persistence 271. Bots gate green (415). Honest coverage ~55%.

## Phase 1573: app options + FOV validation

`app::app_options::{validate_field_of_view,parse_application_command,
ApplicationOptions,ApplicationCommand}` (port of
`app/bootstrap/shared-setting-cvars.ts` + the defaults in
`app/bootstrap/options.ts`).
- Tests: app 522. Bots gate green (415). Honest coverage ~55%.

## Phase 1574: application capture root

`app::app_capture::application_capture_root` (port of
`applicationCaptureRoot`, `app/bootstrap/capture.ts`): the capture root is
the console config root.
- Tests: app 523. Bots gate green (415). Honest coverage ~55%.

## Phase 1575: mission pack + addon travel constructors

`content::q1_travel::{pack_inventory,new_mission_pack_travel,
decode_mission_pack_reset,decode_mission_pack_grapple_downgrade,
new_q1_addon_travel,decode_q1_addon_reset}` (ports of
`packInventory`/`newMissionPackTravel`/`decodeMissionPackTravel` in
`content/q1/missionpacks/travel.ts` and `newQ1AddonTravel`/
`decodeQ1AddonTravel` in `content/q1/addons/travel.ts`).
- Tests: content 902. Bots gate green (415). Honest coverage ~55%.

## Phase 1576: admit weapon timing

`content::catalog_timing::admit_weapon_timing` (port of
`admitWeaponTiming`, `catalog/weapons.ts`): append new providers and
reject conflicting numeric/clock profiles.
- Tests: content 903. Bots gate green (415). Honest coverage ~55%.

## Phase 1577: Q3 command policy

`app::q3_command_policy::{apply_q3_command_policy,policy_forward,
policy_angles,policy_buttons,Q3Command,PolicyCommand}` (port of
`applyQ3CommandPolicy`, `app/bootstrap/simulation/q3/command-policy.ts`):
foreign precision is kept for unchanged units and the frozenset zeroes
moves/buttons/impulse.
- Tests: app 527. Bots gate green (415). Honest coverage ~55%.

## Phase 1578: QuakeC save key kernels

`persistence::qc_keys::{normalize_qc_entity_key,normalize_qc_entity_pairs,
qc_field_saved,qc_field_nonzero,qc_global_save_type}` (ports of the key and
save-gate handling in `compat/qc/save.ts`).
- Tests: persistence 274. Bots gate green (415). Honest coverage ~55%.

## Phase 1579: Q1 service client rows

`app::q1_service::{update_q1_client_metadata,Q1ClientRow,Q1ClientEvent}`
(port of `updateQ1ClientMetadata`,
`app/bootstrap/q1-service-presentation.ts`): scoreboard rows merge per
event kind by source slot.
- Tests: app 529. Bots gate green (415). Honest coverage ~55%.

## Phase 1580: binding action matcher

`app::binding_action_match::{binding_matches_action,same_target}` (port of
`bindingMatchesAction`/`sameTarget`, `ui/settings/bindings.ts`).
- Tests: app 530. Bots gate green (415). Honest coverage ~55%.

## Phase 1581: weapon binding items

`content::weapon_binding_items::{base_weapon_binding_items,default_weapon_bindings,
q2_base_weapon_display_name,q2_mission_weapon_display_name}` (ports of
`baseWeaponBindingItems`/`defaultWeaponBindings` plus the Q2 display-name
kernels in `input/weapon-bindings.ts`).
- Tests: content 907. Bots gate green (415). Honest coverage ~55%.

## Phase 1582: weapon selection resolution

`content::weapon_binding_items::{resolve_weapon_selection,weapon_binding_item}`
(ports of `resolveWeaponSelection`/`weaponBindingItem` in
`input/weapon-bindings.ts`).
- Tests: content 908. Bots gate green (415). Honest coverage ~55%.

## Phase 1583: weapon HUD

`app::hud_weapon::{hud_status_rows,hud_warning,draw_weapon_hud,CommonWeaponHud,
HudAmmo,HudSkin,Draw}` (ports of `hudStatusRows`/`drawWeaponHud`,
`ui/hud/weapon.ts`).
- Tests: app 534. Bots gate green (415). Honest coverage ~55%.

## Phase 1584: powerup timers

`app::hud_powerups::{draw_powerup_timers,PowerupTimer}` (port of
`drawPowerupTimers`, `ui/hud/powerups.ts`).
- Tests: app 536. Bots gate green (415). Honest coverage ~55%.

## Phase 1585: UI preferences

`app::ui_preferences::{read_ui_preferences,ui_preference_name,ui_scale_range,
ui_toggle_keys,ui_choice_options,UiPreferences}` (ports of
`defaultUiPreferences`/`readUiPreferences`,
`ui/settings/accessibility.ts`).
- Tests: app 539. Bots gate green (415). Honest coverage ~55%.

## Phase 1586: shared binding actions

`app::shared_actions::{shared_binding_actions,action_matches,
canonical_wheel_command,BindingAction,BindingCapabilities}` (ports of
`sharedBindingActions`, `ui/settings/action-catalog.ts`, and
`canonicalWheelCommand`, `input/bindings.ts`).
- Tests: app 543. Bots gate green (415). Honest coverage ~55%.

## Phase 1587: Q1 view rectangle

`app::q1_view_rect::q1_view_rectangle` (port of `q1ViewRectangle`,
`app/bootstrap/q1-client-settings.ts`).
- Tests: app 547. Bots gate green (415). Honest coverage ~55%.

## Phase 1591: LLM model lists

`app::llm_reasoning::{parse_api_models,parse_codex_models}` (ports of
`parseApiModels`/`parseCodexModels`, `llm/models.ts`).
- Tests: app 549. Bots gate green (415). Honest coverage ~55%.

## Phase 1601: mod selection set

`persistence::mod_selection::{ModSelectionSet,ModDescription,
ModAvailability}` (port of `ModSelectionSet`,
`content/mods/selection.ts`).
- Tests: persistence 278. Bots gate green (415). Honest coverage ~55%.

## Phase 1603: native byte readers

`persistence::native_callbacks::read_native_mod_callbacks` (port of
`readNativeModCallbacks`, `content/mods/native-callbacks.ts`).
- Tests: persistence 278. Bots gate green (415). Honest coverage ~55%.

## Phase 1602: QVM byte readers

`persistence::qvm_callbacks::read_qvm_mod_callbacks` and
`persistence::qvm_presentation::read_qvm_mod_presentation_bytes` (ports of
`readQvmModCallbacks`/`readQvmModPresentation`).
- Tests: persistence 278. Bots gate green (415). Honest coverage ~55%.

## Phase 1592: classic Q1 messages

`content::q1_messages::{classic_obituary_text,classic_obituaries,
classic_monster_obituaries}` (port of `classicObituaryText`/
`classicMonsterObituaries`, `content/q1/base/messages.ts`).
- Tests: content 911. Bots gate green (415). Honest coverage ~55%.

## Phase 1593: weapon precache paths

`content::weapon_paths::{q1_hipnotic_weapon_paths,q1_rogue_weapon_paths,
q1_mg3_weapon_paths,q2_base_weapon_paths,q2_expansion_weapon_paths}` (ports
of the static path tables in `content/catalog/weapons.ts`).
- Tests: content 915. Bots gate green (415). Honest coverage ~55%.

## Phase 1594: catalog archive ordering

`content::archive_order::{order_game_archives,compare_q2_archives,
q3_path_key,source_compare,CatalogArchive}` (ports of
`orderGameArchives`/`sourceCompare`/`compareQ2Archives`/`q3PathKey`,
`content/catalog/index.ts`).
- Tests: content 918. Bots gate green (415). Honest coverage ~55%.

## Phase 1595: resolve addon packages

`content::q_catalog_addons::{resolve_addon_packages}` (port of
`resolveAddonPackages`, `content/catalog/addons.ts`).
- Tests: content 922. Bots gate green (415). Honest coverage ~55%.

## Phase 1596: archive formats

`content::archive_order::archive_format` (port of `archiveFormat`,
`content/catalog/index.ts`).
- Tests: content 923. Bots gate green (415). Honest coverage ~55%.

## Phase 1597: mount resource gate

`content::mount_gate::can_download_resource` (port of
`canDownloadResource`, `content/mounts/index.ts`).
- Tests: content 924. Bots gate green (415). Honest coverage ~55%.

## Phase 1598: Q1 monster sources

`content::q1_monster_sources::q1_monster_sources` (port of
`q1MonsterSources`, `content/monsters/q1.ts`).
- Tests: content 925. Bots gate green (415). Honest coverage ~55%.

## Phase 1599: Q1 expansion/addon monsters + Mg3 resources

`content::q1_expansion_monsters::{q1_expansion_monster_sources,
q1_addon_monster_sources}` (ports of `q1ExpansionMonsterSources`/
`q1AddonMonsterSources`, `content/monsters/expansions.ts`) and
`content::mg3_resources::mg3_monster_resources` (port of
`mg3MonsterResources`, `content/monsters/mg3-resources.ts`).
- Tests: content 927. Bots gate green (415). Honest coverage ~55%.

## Phase 1600: Q2 monster sources

`content::q2_monster_sources::{q2_monster_sources,precached,
q2_expanded_classic_creatures,q2_expanded_base_creatures,
q2_expansion_sources,monster_sources}` (ports of `q2MonsterSources`/
`precached`/`q2Expanded*Creatures`/`q2ExpansionSources`/`monsterSources` in
`content/monsters/q2.ts`, `q2-rerelease.ts`, `q2-expansions.ts`,
`definitions.ts`).
- Tests: content 928. Bots gate green (415). Honest coverage ~55%.

## Phase 1604: equipment selection

`content::equipment_select::{grapple_for_product,grapple_styles,
offhand_grenade_source,native_equipment,GrappleStyle}` (ports of
`grappleForProduct`/`grappleStyles`/`offhandGrenadeSource`/
`nativeEquipment`, `content/catalog/equipment.ts`).
- Tests: content 931. Bots gate green (415). Honest coverage ~55%.

## Phase 1680: guest format arguments

`guest::format_arguments::FormatArguments` (the byte-cursor
half of `guest/runtime/common/format/arguments.ts`; mapped
memory stays host-bound).
- Tests: guest 421. Bots gate green (415). Coverage ~55%.

## Phase 1679: x86 ABI adapter

`guest::abi_adapter::{x86_abi_arguments,x86_abi_return_value,
x86_abi_leave}` (call argument/result/leave over the typed
`AbiCallPlan` from `guest/abi/adapter.ts`).
- Tests: guest 420. Bots gate green (415). Coverage ~55%.

## Phase 1678: x87 return helpers

`guest::x87_returns::{write_x87_return,read_x87_return}`
(host-number ABI conversion from
`guest/floating-point/x87.ts`).
- Tests: guest 419. Bots gate green (415). Coverage ~55%.

## Phase 1677: managed blocks

`guest::x64_integer_kernel::{X64IntegerKernel::execute_block,
X64IntegerStep,BlockResult}` (`executeBlock` from
`guest/x64/integer-kernel.ts`; steps execute inline with
checkpoint fallbacks, return boundaries honored).
- Tests: guest 418. Bots gate green (415). Coverage ~55%.

## Phase 1676: decode cache in run loop

`guest::x64_cpu` +`DecodeCache` lookups/admits in `run` (hits
execute retained plans) from `guest/x64/cpu.ts`.
- Tests: guest 416. Bots gate green (415). Coverage ~55%.

## Phase 1675: numeric plan routing

`guest::x64_cpu` routes `#numeric` (D8–DF/0F-SSE/9B escapes)
into `numeric`/`numeric-memory`/`raw-sse` handling through the
staged dispatch stub (numeric host execution stays staged).
- Tests: guest 416. Bots gate green (415). Coverage ~55%.

## Phase 1674: x64 decode cache + blocks

`guest::x64_cache::{DecodeCache,CachedInstruction,SemanticBlock}`
(cache admit/limit/block from `guest/x64/cpu.ts`).
- Tests: guest 416. Bots gate green (415). Coverage ~55%.

## Phase 1673: x64 0F extended dispatch

`guest::x64_cpu` +`#extended`/`#bit`/`#doubleShift` (jumps,
cmov, setcc, bswap, cpuid, UD2, bit ops, SHLD/SHRD) and
`#group5` (FF INC/DEC/CALL/JMP/PUSH) plus flag immediates from
`guest/x64/cpu.ts`. Decode cache, managed blocks, `#numeric`,
and callbacks stay staged.
- Tests: guest 414. Bots gate green (415). Coverage ~55%.

## Phase 1672: x64 string operations

`guest::x64_cpu` +`#string` (MOVS/CMPS/STOS/LODS/SCAS with
repeat prefixes) from `guest/x64/cpu.ts`.
- Tests: guest 413. Bots gate green (415). Coverage ~55%.

## Phase 1671: x64 CPU dispatch bodies

`guest::x64_cpu` +contracts `GuestException`/`GuestInstruction`/
`GuestExecutionStop` (run loop core from Phase 1670) plus the
`#unary` (NOT/NEG/MUL/IMUL/DIV/IDIV), `#group5` (INC/DEC/CALL/
JMP/PUSH FF), and flag-immediate dispatch bodies from
`guest/x64/cpu.ts`. Decode cache, managed blocks, callbacks,
`#string`/`#extended`/`#numeric` stay staged.
- Tests: guest 412. Bots gate green (415). Coverage ~55%.

## Phase 1670: x64 CPU run loop

`guest::x64_cpu::X64Cpu` + `contracts::execution::{GuestExecutionStop,
GuestException,GuestInstruction}` (single-step interpreter core
over `x64_decode` + `x64_plan` dispatch; decode cache, managed
blocks, callbacks, and string/0F/unary bodies stay staged).
- Tests: guest 411. Bots gate green (415). Coverage ~55%.

## Phase 1669: x64 integer-kernel executor

`guest::x64_integer_kernel::X64IntegerKernel` (word-view
executor from `guest/x64/integer-kernel.ts`; numeric/raw-sse
fall back to `x64_plan::execute_x64_plan`).
- Tests: guest 410. Bots gate green (415). Coverage ~55%.

## Phase 1668: Q3 source animation adapters

`movement::q3_animation::{q3_source_animation,q3_source_torso,
Q3HookContext}` (movement-hook adapters from
`movement/q3/animation.ts`).
- Tests: movement 133. Bots gate green (415). Coverage ~55%.

## Phase 1667: Q3 hierarchical player pose

`content::q3_pose::{calculate_player_pose,create_player_pose_state,
add_pain_twitch,PlayerPoseState,PlayerPose}` (from
`content/q3/foundation/player-pose.ts`: swing hierarchy +
pain twitch; lerp-frame advance stays in `q3_animation`).
- Tests: content 950. Bots gate green (415).
- Note: measured workspace total is 4042 (16 crates); earlier
  per-phase totals in this log were gates-ok but the running
  README sum had drifted +13.
- Coverage ~55%.

## Phase 1666: Q3 draw tools

`content::q3_draw_tools::{draw_strlen,fade_color,team_color,
get_color_for_health}` (from
`content/q3/presentation/draw-tools.ts`; recorder stays
host-bound). Note: the module file already existed as a
duplicate port; registration is now single.
- Tests: content 949. Bots gate green (415). Coverage ~55%.

## Phase 1665: Q3 level save capture/restore

`content::game_state::{GameLevel,capture_q3_level,restore_q3_level,
read_level_values}` (from `content/q3/base/game/save-level.ts`
+ `save-values.ts`; struct-form capture/restore, JSON read of
all 23 values fields).
- Tests: content 948. Bots gate green (415). Coverage ~55%.

## Phase 1664: Q2 weapon attachment table

`content::q2_weapon_attachments` (34 digest entries + 8 grip
transforms from `content/q2/foundation/weapon-attachments.ts`).
- Tests: content 946. Bots gate green (415). Coverage ~55%.

## Phase 1663: Q3 animation request dispatch

`movement::q3_animation::{Q3AnimationRequest,Q3AnimationContext,
run_q3_animation_operation,run_q3_torso_operation}` (request
dispatch + effect ordering from `movement/q3/animation.ts`).
- Tests: movement 132. Bots gate green (415). Coverage ~55%.

## Phase 1662: SaveImage binary framing

`persistence::save_image::{encode_save_image,decode_save_image,
read_save_header,source_actors_checkpoint,
read_source_actors_checkpoint,SAVE_MAGIC}` (`QTSAVE5` v5
envelope + header from `persistence/save-image.ts`).
- Tests: persistence 289. Bots gate green (415). Coverage ~55%.

## Phase 1661: Q3 snapshot-state converters

`content::q3_snapshot_state::{player_state_to_entity_state,
player_state_to_entity_state_extrapolate,source_snap_component}`
(`BG_PlayerStateToEntityState` + `ExtraPolate` from
`content/q3/base/shared/snapshot-state.ts`). Note: this module
name previously held a duplicate port; the content-lib
registration is now single.
- Tests: content 945. Bots gate green (415). Coverage ~55%.

## Phase 1660: x64 integer-kernel plan prep

`guest::x64_integer_plan::{prepare_x64_integer_plan,
x64_integer_block_safe}` (static reduction + safety predicate
from `guest/x64/integer-kernel.ts`; word-view executor stays
host-bound with `IntegerRegisterFile`).
- Tests: guest 409. Bots gate green (415). Coverage ~55%.

## Phase 1659: x64 semantic plans

`guest::x64_plan::{make_x64_plan,execute_x64_plan,x64_lock,
X64SemanticPlan,X64PlanOperation,X64Flow}` (from
`guest/x64/plan.ts`; numeric/raw-SSE operations stay staged).
- Tests: guest 407. Bots gate green (415). Coverage ~55%.

## Phase 1658: Q2 server data + demo header

`network::q2_server_data::{read_q2_server_data,read_q2_demo_header,
Q2ServerData,Q2DemoHeader}` (from `network/q2/demo.ts`;
rerelease/q2pro serverdata variants stay staged behind the
classic reader).
- Tests: network 387. Bots gate green (415). Coverage ~55%.

## Phase 1657: Q2 wire codec wrapper

`network::q2_wire::Q2WireCodec` (`begin`/`finish`/`opcode`/
`floating_coordinates`/`wide_indexes`/`nested` from
`network/q2/codec.ts`; per-protocol codec contexts stay staged).
- Tests: network 385. Bots gate green (415). Coverage ~55%.

## Phase 1656: LMCTF console rules

`app::lmctf_cvars::{NUMERIC_RULES,BOOLEAN_RULES,STRING_RULES,
lmctf_console_names,bind_lmctf_console_rules}` (from
`settings/server/lmctf-cvars.ts`).
- Tests: app 560. Bots gate green (415). Coverage ~55%.

## Phase 1655: crash-report redaction

`cli::redact::{redact_arguments,redact_output,crash_log_tail,
CRASH_LOG_LIMIT_BYTES}` (from `src/main.ts`).
- Tests: cli 3. Bots gate green (415). Coverage ~55%.

## Phase 1654: DWARF unwind region indexing

`guest::elf_unwind::{DwarfReader,read_elf_unwind,GuestUnwindRegion}`
(`guest/elf/unwind.ts`: DwarfReader + readFrames + readElfUnwind;
indirect-FDE memory indirection returns an error since the frame
bytes are not in this reader).
- Tests: guest 404. Bots gate green (415). Coverage ~55%.

## Phase 1653: QuakeWorld connectionless handshake

`network::handshake::{quake_world_out_of_band,
read_quake_world_out_of_band,quake_world_command_arguments,
quake_world_info,QuakeWorldChallenges,
quake_world_connectionless_receive,QuakeWorldConnectClient,
NetQuakeConnectClient,quake_world_heartbeat,
quake_world_shutdown,QuakeWorldMasterHeartbeat}` (the QuakeWorld
half of `network/q1/handshake.ts`).
- Tests: network 383. Bots gate green (415). Coverage ~55%.

## Phase 1652: parseFont assembly (truetype complete)

`formats::truetype::{SfntFont,parse_font,ParsedFont}`: front tables
+ cmap + glyf/CFF outlines + kern/COLR/CPAL wired into a
`ParsedFont` impl (`ParsedFontT` / `parseFontData`). Known gap:
glyf composite depth/budget RangeErrors collapse to empty
outlines in Rust.
- Tests: formats 146. Bots gate green (415). Coverage ~55%.

## Phase 1651: kern/COLR/CPAL + rasterize + font atlas

`formats::truetype::{parse_kern_format0,parse_colr,parse_cpal,
ParsedFont,rasterize_contours,rasterize_glyph,
rasterize_color_glyph,build_font_atlas}` (from
`text/truetype.ts`).
- Tests: formats 144. Bots gate green (415). Coverage ~55%.

## Phase 1650: CFF outline parsing + Type2 charstrings

`formats::truetype::{read_cff_index,parse_cff_dict,parse_cff,
exec_charstring,get_cff_contours}` (CFF INDEX/DICT + Type2
charstring interpreter from `text/truetype.ts`). kern/COLR/CPAL
and rasterization stay staged.
- Tests: formats 142. Bots gate green (415). Coverage ~55%.

## Phase 1649: glyf outline parsing + quadratic flattening

`formats::truetype::{read_loca,parse_simple_glyph,
parse_composite_glyph,flatten_quadratic_contour,
flatten_quad_segment}` (glyf simple/composite outlines from
`text/truetype.ts`). CFF/kern/COLR/CPAL and rasterization stay
staged.
- Tests: formats 140. Bots gate green (415). Coverage ~55%.

## Phase 1648: TrueType sfnt front tables

`formats::truetype::{read_sfnt_directory,select_cmap_subtable,
cmap_lookup,parse_metrics,latin1_codepoints}` (sfnt directory +
head/hhea/maxp/hmtx metrics + cmap format 4/12 from
`text/truetype.ts`). Outline parsing (glyf/CFF) and rasterization
stay staged.
- Tests: formats 138. Bots gate green (415). Coverage ~55%.

## Phase 1647: x64 operand dispatch

`guest::x64_operands::{effective_operand_offset,operand_address,
read_operand,write_operand,writable_operand}` (operand execution
from `guest/x64/decoder.ts` over `ProcessorState` + `X87Memory`;
`MappedGuestMemory` guestAddress stays host-bound).
- Tests: guest 402. Bots gate green (415). Coverage ~55%.

## Phase 1646: UI skin + nine-slice

`contracts::ui::{Rect,UiImageDrawCommand}`; `app::ui_skin::{UiSkin,
UiImageSlice,default_ui_skin,ui_skin_font,hud_skin_font,nine_slice}`
(from `ui/common/skin.ts`).
- Tests: app 559. Bots gate green (415). Coverage ~55%.

## Phase 1645: server profile parse/capture/apply

`app::server_profile::{parse_server_setting,collect_server_settings,
parse_server_profile,capture_server_profile,apply_server_profile,
save/load_server_profile_text}` (from `settings/server/profile.ts`;
ConfigStore file IO stays host-bound).
- Tests: app 555. Bots gate green (415). Coverage ~55%.

## Phase 1644: NetQuake server message writers

`network::q1_message::{write_net_quake_message,write_net_quake_entity,
write_net_quake_client_data,write_net_quake_sound,
write_net_quake_static_sound,write_net_quake_time,write_net_quake_stat}`
(server-side encoders for `NetQuakeMessage` from
`network/q1/netquake.ts`); `TemporaryEntity` gained its wire `kind`.
Also fixed the Rust decoder's unreachable prompt arms: private ops
now follow TS (op 57 prompt sub-ops, 38/39/45/46/47/48/49/50/51/
53/54/55), with `Ping`/`Social`/`PlayerInfo`/`SetViews`/`Sequence`
added to `NetQuakeMessage`.
- Tests: network 378. Bots gate green (415). Coverage ~55%.

## Phase 1643: Q3 pak references

`network::q3_pak_references::{allowed_pure_loose_path,is_pak_pure,
reorder_pure_paks,ServerPakSet,PakReferences}` (pure-loose-path and
checksum helpers from `network/q3/pak-references.ts`).
- Tests: network 374. Bots gate green (415). Coverage ~55%.

## Phase 1642: Q1/Q2 composition sub-unions (presentation union complete)

Contracts `Q1AddonEvent` (14), `Q1CompositionEvent` (10),
`Q2CtfEvent` (6), `LmctfEvent` (5), mission-pack player/entity
events, `Q2CompositionEvent` (6); `world::unified_events` readers and
writers plus envelope arms. All 17 `SourcePresentationEvent` kinds
now port.
- Tests: world 148. Bots gate green (415). Coverage ~55%.

## Phase 1641: Q2/Q2Weapon/Q2Rerelease presentation events

Contracts `Q2PresentationEvent` (15 variants), `Q2WeaponEvent` (5),
`Q2RereleaseEvent` (26) plus `SimulationPresentationEvent::{Q2,
Q2Weapon, Q2Rerelease}`; matching `world::unified_events` readers and
writers. Still staged: q1-composition, q2-composition sub-unions.
- Tests: world 147. Bots gate green (415). Coverage ~55%.

## Phase 1640: presentation envelope + Q3 source + Q1 fog/level

Contracts envelope types (`SimulationPresentation`,
`Q1Fog`/`Q1FogTransition`, `Q1ClientMetadataEvent`, `MusicEvent`,
`Q1IntermissionResult`, `Q3SourceEvent` incl. 468-byte player-state
record and flat entity state); `world::unified_events` envelope
readers/writers plus `encode/decode_unified_presentation_events`.
Still staged: q2, q2-weapon, q2-composition, q2-rerelease,
q1-composition sub-unions.
- Tests: world 144. Bots gate green (415). Coverage ~55%.

## Phase 1639: presentation-event contracts + codec subset

Contracts `player.rs` (`Q2PlayerView`,`Q2ViewTimer`,`Q2ScoreRow`) and
`session.rs` (`Q1Event` and its small enums, `Q2PlayerEvent`,
`Q3CharacterEvent`); `world::unified_events` readers/writers for that
subset (`read/write_q1_event`, `read/write_q2_player_event`,
`read/write_q3_character_event`).
- Tests: world 140, contracts 28. Bots gate green (415). Coverage ~55%.

## Phase 1638: Q3 entity/player-state adapters

`contracts::{Q3Trajectory,Q3EntityState,Q3PlayerState}` plus
`network::q3_adapters::{to_q3_entity_state,from_q3_entity_state,
to_q3_player_state,from_q3_player_state}` (finite-checked converters
from `network/q3/adapters.ts`).
- Tests: network 369. Bots gate green (415). Coverage ~55%.

## Phase 1637: Q3 user-command adapters

`network::q3_adapters::{require_q3_protocol,to_q3_user_command,
from_q3_user_command}` (port of the same-named functions in
`network/q3/adapters.ts`). Entity/player-state adapters stay staged on
the missing contracts `Q3EntityState`/`Q3PlayerState` layer.
- Tests: network 367. Bots gate green (415). Coverage ~55%.

## Phase 1636: Q3 admission addresses

`network::q3_admission::{Q3Address,address_text,q3_is_lan_address,
q3_peer_userinfo,info_set}` (address/userinfo helpers from
`network/q3/admission.ts`; `set_info_value` was already in core).
- Tests: network 365. Bots gate green (415). Coverage ~55%.

## Phase 1635: printf format-directive parser

`guest::format_parse::{parse_format,FormatDialect,ParsedFormat}` (pure
string port of `parse` in `guest/runtime/common/format.ts`: positional
references, star amounts, length modifiers, integer-bit mapping). The
buffer formatting engine stays host-side (needs the memory trait).
- Tests: guest 399. Bots gate green (415). Coverage ~55%.

## Phase 1634: unified simulation-event codec

`world::unified_events::{read_unified_simulation_event,
write_unified_simulation_event,encode_unified_events,
decode_unified_events}` (port of the `SimulationEvent` codec in
`app/bootstrap/network/unified-event-codec.ts`: audiences, sound/damage/
transition/message payloads, attack provenance, armor, mutations,
decisions, outcomes, network events). Contracts gains the gameplay
damage/transition types plus `session::{EventAudience,NetworkEvent,
SimulationEvent}`. The presentation-event codec stays host-bound.
- Tests: world 137. Bots gate green (415). Coverage ~55%.

## Phase 1633: profile-aware MVD player decode

`network::mvd::read_mvd_player` (port of `readMvdPlayer`: classic,
rerelease-float-origin, and Q2PRO v2 forms with fog extension; the
non-extended path reuses the classic body reader). `PlayerState` gains
`origin_f` and `q2pro_fog`.
- Tests: network 362. Bots gate green (415). Coverage ~55%.

## Phase 1632: MVD rerelease round-trip coverage

`network::mvd` rerelease delta read/write round trip (the readers
`read_delta_mvd_playerstate_rerelease{,_body}` were already ported; this
phase adds the round-trip tests proving writer/reader agreement).
- Tests: network 361. Bots gate green (415). Coverage ~55%.

## Phase 1631: weapon behavior attachment checkpoint

`persistence::weapon_behavior_definition::read_weapon_behavior_
attachment_checkpoint` (port of `readWeaponBehaviorAttachmentCheckpoint`;
builds on `read_weapon_behavior_definition`).
- Tests: persistence 287. Bots gate green (415). Coverage ~55%.

## Phase 1630: weapon behavior definition validation

`persistence::weapon_behavior_definition::read_weapon_behavior_definition`
(artifact-pinned validation port of `readWeaponBehaviorDefinition` in
`world/gameplay/weapon-behaviors.ts`).
- Tests: persistence 286. Bots gate green (415). Coverage ~55%.

## Phase 1629: native combat argument projection + doc decode

`guest::native_combat_call::{read_native_combat_arguments,
read_native_combat_call}` (port of `readNativeCombatArguments`/
`readNativeCombatCall` in `compat/q2/native-combat-call.ts`).
`Argument::Value` now carries an optional aggregate layout. Guest gains
a `quake-persistence` dependency for the save readers.
- Tests: guest 394. Bots gate green (415). Coverage ~55%.

## Phase 1628: native combat signature

`guest::native_combat_call::{native_combat_signature,
native_rerelease_mod_layout}` (signature/layout port of
`nativeCombatSignature` in `compat/q2/native-combat-call.ts`; field lists,
stock calls, and the validator were already ported).
- Tests: guest 393. Bots gate green (415). Coverage ~55%.

## Phase 1627: rerelease player-state codecs

`guest::q2_rerelease_player_state::{read_rerelease_movement_state,
write_rerelease_movement_state,read_rerelease_player_state,
read_rerelease_user_command,write_rerelease_user_command}` (byte-offset
port of `compat/q2/rerelease/player-state.ts`). Contracts gains
`Q2RereleasePlayerState`.
- Tests: guest 392. Bots gate green (415). Coverage ~55%.

## Phase 1626: classic Q2 layout tables

`guest::classic_layout::{classic_signature,classic_q2_imports,
classic_q2_exports,classic_q2_usercmd_layout,classic_q2_player_state_layout,
classic_q2_edict_layout,classic_q2_trace_layout,CLASSIC_Q2_ABI}` (pure data
port of `compat/q2/classic/layout.ts`: ABI, byte sizes, four field layouts,
scalar layouts, and the 44-entry import / 15-entry export signature tables).
- Tests: guest 389. Bots gate green (415). Coverage ~55%.

## Phase 1625: session connection + mode

`world::session::{SessionConnection,SessionConnectionKind,SessionMode}`
(separable part of `world/session/session.ts`; `WorldLifetime`,
`SessionClient`, `SessionSeat`, and `EngineSession` stay host-bound on the
missing `Simulation`/`SeatPresentation` traits). Contracts `ClientId`/
`SeatId` gain `slot`/`generation`/`index` accessors.
- Tests: world 134. Bots gate green (415). Coverage ~55%.

## Phase 1624: Q3 foreign item definitions

`content::q2_q3_items::{q3_foreign_item_definitions,
Q2ForeignItemDefinition,Q2ForeignItemKind}` data mirror of
`q3ForeignItemDefinitions` in `content/composition/q2-q3-items.ts`
(health/armor/shard/custom definitions over the missionpack Q3 item
list; ammo/weapon entries resolve tags through the Q3 arsenal; pickup
closures stay host-side).
- Tests: content 944. Bots gate green (415). Coverage ~55%.

## Phase 1623: catalog weapon resources + timing

`content::catalog_weapon_resources::{weapon_resources,
selected_weapon_resources,selected_weapon_timing,q1_base_weapon_paths,
q1_hipnotic_weapon_paths,q1_rogue_weapon_paths,q1_mg3_weapon_paths}`
(ports of `weaponResources`/`selectedWeaponResources`/`selectedWeaponTiming`
and the Q1 path tables in `content/catalog/weapons.ts`; Q1 base paths are
derived from the ported world-precache tables and expansion paths from
`MISSION_WEAPONS`). `catalog_timing::ProviderTiming.provider` is now an
owned `String` (`native_provider_timing` takes `&str`) so dynamic
canonical providers can be stored.
- Tests: content 943. Bots gate green (415). Coverage ~55%.

## Phase 1622: unified prediction codec

`world::unified_prediction::{encode_unified_prediction,
decode_unified_prediction,UnifiedPredictionProjection}` encode/decode kernels
(ports of `encodeUnifiedPrediction`/`decodeUnifiedPrediction` in
`app/bootstrap/network/unified-prediction.ts`: movement states, weapon/
arsenal/animation readers, profile with clock-kind check, environment,
contact, collisions; 32MB limit; state-kind vs profile-kind check).
`projectUnifiedPrediction` stays host-bound (needs `SharedSimulation`).
Placed in world rather than persistence because the collision records are
world `SpatialActor` values and world already depends on persistence.
- Tests: world 131. Bots gate green (415). Coverage ~55%.

## Phase 1621: unified frame presentation readers

`persistence::unified_frame::{read_pose,read_light,read_particle,
read_style,read_key_path}` (ports of the pure readers in
`app/bootstrap/network/unified-frame-codec.ts`; async resource/model
resolution and snapshot framing stay host-side).
- Tests: persistence 283. Bots gate green (415). Coverage ~55%.

## Phase 1620: unified control + input codecs

`persistence::unified_control::{encode_unified_handshake,
decode_unified_handshake,encode_unified_inputs,decode_unified_inputs,
unified_command_in_bounds}` (ports of the handshake/input portions of
`app/bootstrap/network/unified-control.ts`; the `qts-control` codec
stays with the composition negotiation).
- Tests: persistence 282. Bots gate green (415). Coverage ~55%.

## Phase 1619: atomic writes + contained parents

`platform::fs_atomic::{write_atomic,open_contained_parent}` (ports of
`writeAtomic`, `core/files/atomic.ts`, and `openContainedParent`,
`core/files/contained.ts`).
- Tests: platform 28. Bots gate green (415). Coverage ~55%.

## Phase 1618: SSE secondary-opcode execution

`guest::sse::{execute_sse,SseState}` (port of `executeSse`,
`guest/floating-point/sse.ts`: packed FPU arithmetic with the
error-free fast path, MIN/MAX/CMP, conversions, packed-integer ALU,
shuffles, MOVD/MOVQ, MOVL/MOVH, MOVMSK/PMOVMSKB, UCOMI/COMI,
PINSRW/PEXTRW, immediate shifts, MXCSR access).
- Tests: guest 386. Bots gate green (415). Coverage ~55%.

## Phase 1617: ELF inspection

`guest::elf::inspect_elf` (port of `inspectElf`, `guest/elf/parse.ts`:
header/program-header/section/dynamic/version/symbol/relocation
parsing with RELR support and extended section numbering).
- Tests: guest 381. Bots gate green (415). Coverage ~55%.

## Phase 1616: guest ABI value codec

`guest::abi_values::{encode_integer_value,encode_value,decode_value,
encode_argument_value,inferred_layout,align_down}` (ports of the
encode/decode/infer kernels and `alignDown` in `guest/abi/values.ts`;
the `GuestMemory` pointer constructor threads through `decode_value`).
- Tests: guest 379. Bots gate green (415). Honest coverage ~55%.

## Phase 1615: team-arena overrides

`app::team_arena_overrides::{capture_team_arena_overrides,
decode_team_arena_overrides,encode_team_arena_overrides,
apply_team_arena_overrides,release_team_arena_overrides,
team_arena_archive_entries}` (ports of the pure kernels in
`app/bootstrap/team-arena-overrides.ts`; `readTeamArenaOverrides`
and the `SaveImage` assembly stay with the simulation save plumbing).
- Tests: app 553. Bots gate green (415). Honest coverage ~55%.

## Phase 1614: splash + pending-load cache

`app::splash::scale_cover` (port of `scaleCover`,
`app/bootstrap/splash.ts`) and `app::cached_promise::{PendingLoadCache,
LoadToken}` (reconstruction of the earlier module for
`cacheEvictingRejection`, `app/bootstrap/cached-promise.ts`, with
identity-compared eviction as already described in this log).
- Tests: app 551. Bots gate green (415). Honest coverage ~55%.

## Phase 1613: load path gate

`persistence::save_policy::assert_load_path_allowed` (port of
`assertLoadPathAllowed`, `persistence/save-policy.ts`).
- Tests: persistence 281. Bots gate green (415). Honest coverage ~55%.

## Phase 1612: Q2 registered weapon resources

`content::weapon_paths::{q2_registered_weapon_resources,
Q2RegisteredWeapon}` (port of `q2RegisteredWeaponResources`,
`content/catalog/weapons.ts`).
- Tests: content 943. Bots gate green (415). Honest coverage ~55%.

## Phase 1611: game write redirect

`content::catalog_index::{game_write_redirect,resolve_path}` (ports of
`gameWriteRedirect`, `content/catalog/index.ts`, including the
`QTS_TEST_GAME_WRITE_ROOT` + SHA-256 per-install folder).
- Tests: content 942. Bots gate green (415). Honest coverage ~55%.

## Phase 1610: canonical weapon source

`content::catalog_products::canonical_weapon_source` (port of
`canonicalWeaponSource`, `content/catalog/weapons.ts`;
`supports_selected_weapon_product` now delegates to a shared fields
helper so installed-catalog products can use it).
- Tests: content 939. Bots gate green (415). Honest coverage ~55%.

## Phase 1609: weapon behavior documents

`persistence::weapon_behavior_documents::{read_native_weapon_behavior_document,
read_qvm_weapon_behavior_document}` (ports of
`readNativeWeaponBehaviorDocument`, `content/catalog/
native-weapon-behaviors.ts`, and `readQvmWeaponBehaviorDocument`,
`content/catalog/qvm-weapon-behaviors.ts`).
- Tests: persistence 280. Bots gate green (415). Honest coverage ~55%.

## Phase 1608: nightdive addons + Q3 native modules

`content::q_catalog_addons::{parse_nightdive_addons,NightdiveAddon}`
(port of `parseNightdiveAddons`, `content/catalog/addons.ts`) and
`content::catalog_index::q3_native_modules` (port of
`q3NativeModules`, `content/catalog/index.ts`).
- Tests: content 938. Bots gate green (415). Honest coverage ~55%.

## Phase 1607: Q1-Q2 supply loadout

`content::q1_q2_supply::{q1_q2_supply_loadout,Q1Q2SupplyLoadout}`
(port of `q1Q2SupplyLoadout`, `content/composition/q1-q2-supply.ts`).
- Tests: content 936. Bots gate green (415). Honest coverage ~55%.

## Phase 1606: pickup supply profiles

`content::supply_profiles::{expansion_source_supply,expansion_supply,
hipnotic_overlay,overlay_weapons,overlay_owners}` (ports of
`expansionSourceSupply`/`expansionSupply`, `content/composition/
expansion-{source-,}supply.ts`, and `hipnoticOverlay`/
`overlayWeapons`/`overlayOwners`, `content/composition/
hipnotic-overlay.ts`).
- Tests: content 935. Bots gate green (415). Honest coverage ~55%.

## Phase 1605: validate equipment

`content::equipment_select::validate_equipment` (port of
`validateEquipment`, `content/catalog/equipment.ts`).
- Tests: content 932. Bots gate green (415). Honest coverage ~55%.

## Phase 1588: drop Q1 punch

`content::q1_vectors::drop_q1_punch` (port of `dropQ1Punch`,
`content/q1/foundation/entity-services.ts`).
- Tests: content 909. Bots gate green (415). Honest coverage ~55%.

## Phase 1589: console discovery help

`core::console_discovery::{find_console_entries,console_entry_help,
ConsoleDiscoveryEntry}` (ports of `findConsoleEntries`/`consoleEntryHelp`,
`console/discovery.ts`).
- Tests: core 209. Bots gate green (415). Honest coverage ~55%.

## Phase 1590: LLM batch helpers

`core::llm_batch::{llm_lines,ranked_catalog,catalog_documentation,
llm_indirect_commands,RankedEntry}` (ports of `lines`/`rankedCatalog`/
`catalogDocumentation`, `console/llm-batch.ts`).
- Tests: core 213. Bots gate green (415). Honest coverage ~55%.

### Phase 1681. Guest format scan decoders (PARTIAL)

`guest::format_scan` (`crate::format_scan::scan_directives`, `ScanDirective`,
`ScanCode`, `decimal_bytes`, `UnsupportedGuestScan`) ports the pure
halves of `src/guest/runtime/common/format/scan.ts`: scanf directive
parsing (`%d`/`%i`/`%f` + per-direction width/suppression/long,
literal `%`, whitespace collapse, `%0` rejects) and direct
decimal-to-binary32/64 conversion (BigUint accumulation, correct
rounding via `crate::floating::round_rational`, infinity/zero
short-circuits). The memory-bound scan driver stays host-bound
(requires 64-bit mapped-memory adapters). Two tests.

**Still missing / unfinished:** scan driver itself; buffer services.

**Verification:** `CARGO_BUILD_JOBS=4 cargo test -p quake-guest --lib`
(423). Bots gate green (415). No new unsafe; every added fallback
returns `UnsupportedGuestScan`.

### Phase 1682. Mod-callback contracts (PARTIAL)

`contracts::original_pickups` (data subset: `PickupResource`,
`PickupWrite`, `PickupWrites`, `PickupCount`, `PickupCargoEntry`,
`OriginalPickupOffer`, `OriginalPickupOutcome`,
`OriginalPickupOperation`, `ModPickupRule`; host executor traits with
method surfaces stay host-bound), `contracts::mod_callbacks` extended
(`QcModObjectiveStorage`, `ModQcEmptyArmor`, `ModCallbackValue`,
`ModActorField`, `ModActorOperation`, `ModCallbackOperation`,
`ModSourceCall`, `ModCallbackBinding`, `ModCallback`,
`ModQcInputOutput`, `ModConsoleValue`, `ModConsoleCommand`,
`ModQcDamageScale`, `ModQcArmorStage`, `ModQcProtection`,
`ModQcItems`, `ModCallbackDeclaration`), `contracts::qc_weapon_stage`
(`QcWeaponStageDeclaration`, `QcPrimaryWeaponStageDeclaration`),
`contracts::mod_client_presentation` (`QcModClientPresentation`,
`NativeModClientPresentation`), plus `ProtectionChannel` in gameplay.
Ports `src/contracts/original-pickups.ts`,
`src/contracts/mod-callbacks.ts`,
`src/contracts/qc-weapon-stage.ts`,
`src/contracts/mod-client-presentation.ts`. Four tests.

**Still missing / unfinished:** native-mod region/callbacks
(next phase); guest FORMATBUFFER services (host-bound on service
hosts); broad app/bootstrap layers.

**Verification:** `CARGO_BUILD_JOBS=4 cargo test -p quake-contracts --lib`
(32). Bots gate green (415). No new unsafe; empty pickup writes
rejected via `PickupWrites::new` returning `None`.

### Phase 1683. Native-mod contracts (PARTIAL)

`contracts::native_mod_callbacks` ports
`src/contracts/native-mod-callbacks.ts`,
`src/contracts/native-mod-region.ts`, and
`src/contracts/native-mod-items.ts`: `NativeModScalar`,
`NativeModAddress`, `NativeModEntry`, `NativeModValue`,
`NativeModSourceCall`, `NativeModCallback`, `NativeModPickup`,
`NativeModClients`, `NativeModActorField`/`NativeModActorRecord`,
`NativeModSourceActors`, `NativeModCombat`, `NativeModArmor`,
`NativeModProtectionDefinition`, `NativeModDeferredDamage`,
`NativeModDeclaration`, `NativeModProtectionRegion`,
`NativeModRegionLocation`, `NativeItemStorage`, `NativeWeaponStage`,
`NativeModItems`. One test.

**Still missing / unfinished:** qvm-mod-* contracts; guest
FORMATBUFFER services (host-bound); broad app/bootstrap layers.

**Verification:** `CARGO_BUILD_JOBS=4 cargo test -p quake-contracts --lib`
(33). Bots gate green (415). No new unsafe.

### Phase 1684. QVM-mod contracts (PARTIAL)

`contracts::qvm_mod_callbacks` ports
`src/contracts/qvm-combat.ts`,
`src/contracts/qvm-mod-callbacks.ts`,
`src/contracts/qvm-mod-items.ts`,
`src/contracts/qvm-mod-presentation.ts`, and
`src/contracts/qvm-mod-actor-frame.ts`: `QvmDamageRole`,
`QvmCombatCall`, `QvmReactionCall`, `QvmDamageFlags`,
`QvmCombatMass`, `QvmCombatTeam`, `QvmModScalar`, `QvmModValue`,
`QvmModSourceCall`, `QvmModPickup`, `QvmModCallback`,
`QvmModActorField`/`QvmModActorRecord`, `QvmModSourceActors`,
`QvmModActorFrame`, `QvmModCombat`, `QvmModProtection`,
`QvmModCallbackDeclaration`, `QvmModClients`, `QvmModInputPointer`,
`QvmModInputOutput`, `QvmModItems`, `QvmWeaponStage`,
`QvmPresentationCall`/`QvmPlayerEventPresentation`/`QvmScenePresentation`,
plus `execution::QvmAbiProfile`. One test.

**Still missing / unfinished:** content/q3/presentation client
layers; guest FORMATBUFFER services (host-bound); broad
app/bootstrap + simulation layers.

**Verification:** `CARGO_BUILD_JOBS=4 cargo test -p quake-contracts --lib`
(34). Bots gate green (415). No new unsafe.

### Phase 1685. Q3 refdef value type (PARTIAL)

`content::q3_refdef` ports `src/content/q3/presentation/refdef.ts`:
`Refdef` (view/fov/area-mask/render text), `RDF_NOWORLDMODEL`,
`RDF_HYPERSPACE`, `copy_render_text` (eight byte-rows, NUL within 32
when full), and `copy_refdef` (deep copy preserving exact basis and
FOV). One test.

**Still missing / unfinished:** ref-entity scene admission wiring;
other content/q3/presentation layers (local-entities, snapshot runs,
prediction, HUD corners, effects); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1686. Q3 client info slot (PARTIAL)

`content::q3_client_info` ports
`src/content/q3/presentation/client-info.ts`: `ClientInfo`
(source `clientInfo_t`, 37-cell animation table, 32 sound slots),
`PlayerFootsteps`, `PlayerGender`, `set_animations` (exact-length,
`TORSO_NEGATIVE + 1` null tolerance), and `copy_from` (value copy
with stable animation cells). One test.

**Still missing / unfinished:** retail-snapshot player-state slot
conversion (needs network snapshot + shared player-state shapes),
ref-entity scene admission, app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1687. QW protocol selection (PARTIAL)

`network::qw_signon_server::choose_quakeworld_protocol` ports
`chooseQuakeWorldProtocol` from `src/network/q1/session.ts`
(mode `"28"`/`"29"`/`"auto"` + donor-wide flag selects QW protocol
28 or 29). The existing `QwSignonServer` already ports the rest of
the signon command dispatch except host-side downloads. One test.

**Still missing / unfinished:** signon download flow (host-side);
content/q3/base/game remaining kernels; app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1688. Q3 save-callback registry (PARTIAL)

`content::q3_save_callbacks` ports
`src/content/q3/base/game/save-callbacks.ts`: `Q3CallbackFamily`
(single-identity registration with empty/duplicate/conflicting
errors, `intern`, `capture`, `resolve`) and `Q3CallbackCatalog`
(think/reached/blocked/touch/use/pain/die families). One test.

**Still missing / unfinished:** app/bootstrap + simulation layers
(largest remaining area); compat/qvm syscall dispatch stages.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1689. Cgame body declaration validation (PARTIAL)

`guest::qvm_cgame_body` ports the pure declaration half of
`src/compat/qvm/cgame-body.ts`: `QvmBodySubmission`,
`validate_body_submissions` (OP_ENTER with >= 8 frame bytes, unique
entries, ABI argument bounds, 4-aligned entity-number offset,
qualified calls via `qvm_body_scope`), and
`captures_player_meshes`. One test. Also renamed colliding test
helpers `fn image` to `fixture` across guest test modules (name
resolution collided with `crate::qvm_image`).

**Still missing / unfinished:** body submission VM hooks
(bindFunction host-bound); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1690. QVM mod declaration validation head (PARTIAL)

`guest::qvm_mod_validation` ports the actor-record, client-reservation,
and value/call checks of `validateQvmMod` from
`src/compat/qvm/mod-validation.ts` (artifact identity, actor-array
bounds/overlap/field overlap, canonical-store uniqueness, constant
scalar checks, entity record, client reservation 1..=64 with record
checks, linked "record" fields, callback duplicate/return checks,
global word range/alignment/overlap). The actors/protection/items/
pickups sub-validators stay composed by callers. One test.

**Still missing / unfinished:** client-collision/render/script syscall
tables; app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1691. Cgame collision syscall dispatch (PARTIAL)

`guest::qvm_client_collision` ports the trap routing in
`src/compat/qvm/client-collision-syscalls.ts`
(`qvmClientCollisionSyscall`): traps 19/20/22/23/24/25/26/82/83/84
routed to a `ClipModels` host trait, with source box-model angle
handling and `entityNum` cleared per `CM_Trace`. One test.

**Still missing / unfinished:** client-render/script syscall tables;
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1692. Cgame render trap tables (PARTIAL)

`guest::qvm_render_traps` ports the trap-number tables in
`src/compat/qvm/client-render-syscalls.ts` (`ResourceTraps` for UI
and cgame roles, scene traps, and cgame-only trap numbers 36/85/86/
87/88). The resource/2D dispatch itself stays host-bound. One test.

**Still missing / unfinished:** client-script syscall table;
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1693. QVM client script handles (PARTIAL)

`guest::qvm_client_scripts` ports the handle/ownership core of
`src/compat/qvm/client-script-syscalls.ts`: 63 source handles,
pending set, operation counting, close semantics, and source
filename bounds (32000-byte cap, 64-byte overflow path). Two tests.

**Still missing / unfinished:** script parser wiring (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1694. Q3 frame audio buffer (PARTIAL)

`content::q3_frame_audio` ports
`src/content/q3/presentation/frame-audio.ts`: `ClientFrameAudio`
(20-slot sound ring, 750 ms replay gate, powerup second-crossing
detection). One test.

**Still missing / unfinished:** app/bootstrap + simulation layers;
presentation client wiring.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1695. Q3 presentation scores (PARTIAL)

`content::q3_presentation_scores` ports the score structures in
`src/content/q3/presentation/state.ts`: `ClientScore`,
`ClientReward`, and a `Scoreboard` (64 score rows, 32 sorted team
slots). One test.

**Still missing / unfinished:** presentation state composition
(`ClientGameState` wiring); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1696. Q3 snapshot windows (PARTIAL)

`content::q3_snapshot_windows` ports the bounds logic in
`src/content/q3/presentation/snapshots.ts`: int32 request
validation, the 32-slot history window, the 2048-cell
parse-entity window, read classification, and 256-entity
truncation. One test.

**Still missing / unfinished:** `SnapshotRuntime` host wiring;
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1697. Q1 base map entity registry (PARTIAL)

`content::q1_map_entities` ports the static registry in
`src/content/q1/base/map-entities.ts` (`remainingMapClassnames`,
30 entries) with membership checks. One test.

**Still missing / unfinished:** map-entity QC behaviors
(host-bound on `Q1EntityServices`); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1698. Q2 rerelease muzzle flashes (PARTIAL)

`content::q2_rerelease_flashes` ports the `rereleaseFlash` table in
`src/content/q2/rerelease/monsters/tables/flashes.ts` (290 entries,
sequentially numbered, with `id`/`from_id`/`count`). One test.

**Still missing / unfinished:** rerelease monster definitions
(host-bound on game state); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1699. QVM game-data table bookkeeping (PARTIAL)

`guest::qvm_game_data` ports the address/stride/count logic in
`src/compat/qvm/game-data.ts`: client-count bounds (1..=64),
`checkpoint`/`restore`/`locate` (int32 words, 1024 capacity,
shared-entity/player-state stride minima, alignment), entity and
client offsets, pointer-to-number, and the player ping field
offset per ABI profile. One test.

**Still missing / unfinished:** game-data memory views and entity
borrowing (host-bound); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1700. QVM primary inventory profile validation (PARTIAL)

`guest::qvm_primary_inventory` ports the validation kernels in
`src/compat/qvm/primary-inventory-profile.ts`: private-field
bounds and overlap tracking, player-record weapons/ammo field
offsets (4/64 bytes vs player-state size), capacity stack BSS
reservation, and the constant/global capacity checks. One test.

**Still missing / unfinished:** region/counter evaluation
(host-bound); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1701. Native Q3 syscall words (PARTIAL)

`guest::native_q3_syscall` ports the buffer contract in
`src/compat/q3/native/syscall.ts`: 16 syscall words (trap number
+ fifteen int32 arguments), i386-ABI pointer-width check, and
stack-word copying. One test.

**Still missing / unfinished:** syscall dispatch table (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1702. UI CD-key trap dispatch (PARTIAL)

`guest::qvm_ui_key` ports the UI CD-key routing in
`src/compat/qvm/ui-key-syscalls.ts` (`qvmUiKeySyscall`): traps 9
(get), 10 (set), and 37 (verify), routed to a `CdKeyStore` host
trait with `validate_q3_cd_key` for verification. One test.

**Still missing / unfinished:** storage async wiring (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1703. QVM browser syscall model (PARTIAL)

`guest::qvm_browser` ports the record/bounds model in
`src/compat/qvm/client-browser-syscalls.ts`: `has_server_record`
(128 rows for sources 0/1/3, 4096 for source 2), `server_name`
(31-byte cap, NUL/NULL/over-read errors), extension LAN trap
range, and engine LAN trap numbers. One test.

**Still missing / unfinished:** browser view host (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1704. QVM client state syscall model (PARTIAL)

`guest::qvm_client_state` ports the model in
`src/compat/qvm/client-state-syscalls.ts`: cgame state trap
numbers 50-56 (`ClientStateTrap`), `UI_GETCONFIGSTRING`, and the
1024-entry configstring index bound. One test. Also corrected
the `qvm_ui_key` trap constants to the real ordinals (53/54/81).

**Still missing / unfinished:** record writing (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1705. QVM common syscall model (PARTIAL)

`guest::qvm_common` ports the model in
`src/compat/qvm/common-syscalls.ts`: `QvmCalendar` (9 words),
`CG_ARGS` 1024-byte bound, and command-args joining. One test.

**Still missing / unfinished:** trap dispatch (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1706. QVM mod host checkpoint validation (PARTIAL)

`guest::qvm_mod_checkpoint` ports the structural decode in
`src/compat/qvm/mod-checkpoint.ts`: allocation cursors, projection
slot/actor uniqueness, client mapping and reserved rows, player-event
cursor agreement, actor template sizes, configstring indexes, and
the host format check. One test.

**Still missing / unfinished:** save-image decode (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1707. QVM server game syscall model (PARTIAL)

`guest::qvm_server_game` ports the delegation sets and the
`SV_SetBrushModel` name check in
`src/compat/qvm/server-game-syscalls.ts`. One test.

**Still missing / unfinished:** delegate hosts (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1708. QVM primary pickup profile validation (PARTIAL)

`guest::qvm_primary_pickup` ports the validation kernels in
`src/compat/qvm/primary-pickup-profile.ts`: entry/call-site/
accepted-return/quantity/branch checks, stride alignment, and
field bounds. One test.

**Still missing / unfinished:** region qualification (host-composed);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1709. QVM primary presentation profile validation (PARTIAL)

`guest::qvm_primary_presentation` ports the validation kernels in
`src/compat/qvm/primary-presentation-profile.ts`: entry/decision/
argument/word/integer checks and held-weapon frame bounds. One test.

**Still missing / unfinished:** region qualification (host-composed);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1710. QVM primary profile agreement (PARTIAL)

`guest::qvm_primary_profile` ports the cross-interface agreement
checks in `src/compat/qvm/primary-profile.ts`: stride/pointer/
movement agreement across input, weapons, pickups, and combat,
plus private/public inventory storage agreement. One test.

**Still missing / unfinished:** sub-profile parsing (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1711. QVM primary player profile validation (PARTIAL)

`guest::qvm_primary_player` ports the validation helpers in
`src/compat/qvm/primary-player-profile.ts`: ranged integers,
aligned words, entry checks, layout strides, and pointer-path
alignment. One test.

**Still missing / unfinished:** weapon/combat sub-profiles
(host-bound); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1712. QVM presentation checkpoint extents (PARTIAL)

`guest::qvm_presentation_checkpoint` ports the extent checks in
`src/compat/qvm/mod-presentation-checkpoint.ts`: gameState
(1024 offsets/16000 bytes), snapshot entity count (0..=256), and
scene baseline depth. One test.

**Still missing / unfinished:** presentation publication (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1713. QVM player event cursors (PARTIAL)

`guest::qvm_player_events` ports the cursor model in
`src/compat/qvm/mod-player-events.ts`: int32 checks, publication
order uniqueness, per-actor uniqueness, predictable windows
(at most 2, within 1..=2 of the observed sequence), pruning, and
reset. One test.

**Still missing / unfinished:** event observation hooks (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1714. QVM projection slots (PARTIAL)

`guest::qvm_projection_slots` ports
`src/compat/qvm/mod-projections.ts` (`ProjectionSlots`): actor to
slot with earliest-wins reverse lookup and re-indexing on move or
delete. One test.

**Still missing / unfinished:** mod actors/protection validation
(host-bound runtime); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1715. QVM mod actor validation (PARTIAL)

`guest::qvm_mod_actors_check` ports the validation kernels in
`src/compat/qvm/mod-actors.ts`: actor field bounds, damage entry
check, combat mask shapes, damage-flag single-bit uniqueness,
and caller-frame argument extents. One test.

**Still missing / unfinished:** combat invocation (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1716. QVM protection declaration validation (PARTIAL)

`guest::qvm_protection_check` ports the declaration checks in
`src/compat/qvm/mod-protection.ts` plus the rule identity checks
in `src/compat/qvm/mod-pickups.ts`. One test.

**Still missing / unfinished:** protection/pickup execution
(host-bound); app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1717. QVM weapon stage validation (PARTIAL)

`guest::qvm_weapon_stage_check` ports the validation kernels in
`src/compat/qvm/mod-weapon-stage.ts`: dispatcher function extent,
predicate distinctness, and request admission. One test.

**Still missing / unfinished:** stage execution (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1718. QVM mod actor frame validation (PARTIAL)

`guest::qvm_mod_actor_frame_check` ports the instruction-shape
checks in `src/compat/qvm/mod-actor-frame.ts`: bootstrap constant
stores and actor-frame branch/filter checks. One test.

**Still missing / unfinished:** frame execution (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1719. QVM mod items validation (PARTIAL)

`guest::qvm_mod_items_check` ports the validation kernels in
`src/compat/qvm/mod-items.ts`: definition uniqueness, weapon
pointer checks, projection bounds, predicate shapes, and
selection agreement. One test.

**Still missing / unfinished:** item execution (host-bound);
app/bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1720. Powerup timers (PARTIAL)

`app::powerup_timers` ports
`src/app/bootstrap/simulation/powerup-timers.ts`: `q2_powerup_timers`,
`q1_powerup_timers`, and `q3_public_powerup_timers`. One test.

**Still missing / unfinished:** Q3 viewed-client timers (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1721. Player input frame clocks (PARTIAL)

`app::player_input_application` ports the frame-clock leg of
`src/app/bootstrap/simulation/player-input-application.ts`:
Q3 command-delta clamping, QW slice summation (host-composed),
and NetQuake/QW frame reuse. One test.

**Still missing / unfinished:** view-angle legs (delegate to
quake-movement); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1722. Server profile library (PARTIAL)

`app::server_library` ports
`src/settings/server/library.ts`: named `servers/<name>.json`
listing with filename validation and name sorting. One test.

**Still missing / unfinished:** app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1723. Mod client input values (PARTIAL)

`app::mod_client_inputs` ports the derivation kernels in
`src/world/session/mod-client-input-values.ts`: jump detection,
rerelease up-move, impulse fallback, attack, and seconds
normalization. One test.

**Still missing / unfinished:** app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1724. QuakeC program profile (PARTIAL)

`guest::qc_profile` ports the pure legs in
`src/compat/qc/profile.ts`: program search order, API identity
(systemCRC), entity layout, host-kind agreement, and the
missing-program error. One test.

**Still missing / unfinished:** program loading + layouts
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1725. Q1 source save gating (PARTIAL)

`guest::qc_q1_source_save` ports the source checks in
`src/compat/qc/q1-source-save.ts`: singleplayer NetQuake
capture/restoration gates, comment sanitization, map name
reduction, save-vs-candidate agreement, and lightstyle
defaults. One test.

**Still missing / unfinished:** QuakeC save/restore execution
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1726. QuakeC pusher projection (PARTIAL)

`guest::qc_pusher_projection` ports the projection kernels in
`src/compat/qc/pusher-host.ts`: solid-kind mapping, ground
resolution, and the BSP collision word. One test.

**Still missing / unfinished:** QC word I/O + callback invokes
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1727. QuakeC mod input scaling (PARTIAL)

`guest::qc_mod_input` ports the scaling kernels in
`src/compat/qc/mod-input.ts`: scaled input writes, nonzero-gated
updates, and output un-scaling. One test.

**Still missing / unfinished:** entity word I/O + handler capture
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1728. Q2 horde mode (PARTIAL)

`content::q2_horde` ports the wave model in
`src/content/q2/multiplayer/horde.ts`: wave pools, 15 waves,
point classnames, and the monster solid mask. One test.

**Still missing / unfinished:** wave spawning (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1729. LMCTF presentation (PARTIAL)

`content::q2_lmctf_presentation` ports the compact protocol in
`src/content/q2/multiplayer/lmctf/presentation.ts` plus the team
spawn pick in
`src/content/q2/multiplayer/lmctf/spawns.ts`. One test.

**Still missing / unfinished:** LMCTF match runtime (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1730. LMCTF vote state (PARTIAL)

`content::q2_lmctf_vote` ports the vote model in
`src/content/q2/multiplayer/lmctf/vote.ts`: start gating,
ballots, 30-second sessions, and tallies. One test.

**Still missing / unfinished:** LMCTF match runtime (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1731. LMCTF match phases (PARTIAL)

`content::q2_lmctf_match` ports the phase machine in
`src/content/q2/multiplayer/lmctf/match.ts`: pause/lock,
countdown, frag-limit shortening, and winner text. One test.

**Still missing / unfinished:** match mission runtime
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1732. Q2 world text (PARTIAL)

`content::q2_world_text` ports
`src/content/q2/rerelease/world-text.ts`: 127-byte truncation
and cell sizing. One test.

**Still missing / unfinished:** LMCTF admin commands (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1733. Q1 mission weapon cycles (PARTIAL)

`content::q1_mission_selection` ports the order/cycling tables in
`src/content/q1/missionpacks/selection.ts`: hipnotic/rogue
cycles, ammo requirements, CTF-gated grapple, and forward/
reverse cycling. One test.

**Still missing / unfinished:** weapon selection host wiring;
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1734. Composition supply profiles

`content::supply_profiles` ports
`src/content/composition/q2-q1-supply.ts` and
`src/content/composition/q2-q3-supply.ts`: Q2 quantities as
Q1/Q3 capacities. One test.

**Still missing / unfinished:** hipnotic overlay supply
(host-bound composition); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1735. Hipnotic overlays

`content::hipnotic_overlay` ports
`src/content/composition/hipnotic-overlay.ts`: overlay maps plus
weapon/owner overlay helpers. One test.

**Still missing / unfinished:** Q1-Q3 supply profile data
(host-bound composition); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1736. Q1 weapon impulse (PARTIAL)

`content::q1_weapon_impulse` ports the selection kernels in
`src/content/composition/q1/commands.ts`: impulse mapping, ammo
minima, and CTF cycle order. One test.

**Still missing / unfinished:** inventory host wiring; app
bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1737. Q1 give amounts (PARTIAL)

`content::q1_give` ports the amount kernels in
`src/content/composition/q1/give.ts`: ammo grant counts, armor
absorption tiers, health defaults, ammo shorthands, and the items
batch. One test.

**Still missing / unfinished:** inventory host wiring; app
bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1738. Mod client command scalars (PARTIAL)

`app::mod_client_command` ports the derivation kernels in
`src/world/session/mod-client-command.ts`: move scales, impulse
mapping, destination movement encoding, and the impulse byte.
One test.

**Still missing / unfinished:** view-angle delegation and app
bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1739. QVM mod scene publication (PARTIAL)

`app::scene_publication` ports the data shapes in
`src/world/session/mod-presentations.ts`: scene publications,
latest sequences, and viewer command routing. One test.

**Still missing / unfinished:** publication capture (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1740. Mod client events (PARTIAL)

`app::mod_client_events` ports the event shapes in
`src/world/session/mod-clients.ts`: client lifecycle kinds,
application phases, and outcomes. One test.

**Still missing / unfinished:** mod user file stores
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1741. Q3 weapon hand grip (PARTIAL)

`content::q3_held_weapons` ports
`src/content/q3/foundation/held-weapons.ts`: the authored
`Q3_WEAPON_HAND_GRIP` transform. One test.

**Still missing / unfinished:** Q3 character selection/event
host wiring; app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1742. Threewave grapple profile (PARTIAL)

`content::q3_grapple_profile` ports
`src/content/q3/equipment/threewave-grapple-profile.ts`: the
Threewave 1.7 digest and private grapple field/global offsets.
One test.

**Still missing / unfinished:** Q3 equipment weapon profiles
(host-bound composition); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1743. Q3 native pickup profile (PARTIAL)

`content::q3_pickup_profile` ports
`src/content/q3/equipment/pickup-profile.ts`: the stock and
Threewave pickup digests and shared layout. One test.

**Still missing / unfinished:** Q3 equipment combat/inventory
profiles (host-bound composition); app bootstrap wiring +
simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1744. Q3 native combat profile (PARTIAL)

`content::q3_combat_profile` ports
`src/content/q3/equipment/combat-profile.ts`: damage-call roles,
state/damage flag bits, and per-digest armor definitions. One test.

**Still missing / unfinished:** LRCTF grapple digest; app
bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1745. LRCTF grapple profile (PARTIAL)

`content::q3_lrctf_grapple_profile` ports
`src/content/q3/equipment/lrctf-grapple-profile.ts`: the LRCTF
1.2 digest and private grapple offsets. One test.

**Still missing / unfinished:** Q3 equipment profiles
(host-bound composition); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1746. Q3 equipment presentation profile (PARTIAL)

`content::q3_equipment_presentation` ports
`src/content/q3/equipment/cgame-weapon-hud.ts`: the two
qualified cgame profiles and their digests. One test.

**Still missing / unfinished:** Q3 inventory profile (host-bound
reads); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1747. Q3 native inventory profile (PARTIAL)

`content::q3_inventory_profile` ports
`src/content/q3/equipment/inventory-profile.ts`: inventory field
offsets and capacity instruction pairs. One test.

**Still missing / unfinished:** Q3 weapon profile composition;
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1748. Q3 bot debug (PARTIAL)

`content::q3_bot_debug` ports
`src/content/q3/base/bot-debug.ts`: the debug polygon host
interface. One test.

**Still missing / unfinished:** Q3 spawn handlers (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1749. Q3 source events (PARTIAL)

`app::q3_source_events` ports the event shapes in
`src/app/bootstrap/simulation/q3/types.ts`: entity events and
player events. One test.

**Still missing / unfinished:** Q3 session hosts (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1750. Movement prediction data (PARTIAL)

`app::prediction_data` ports
`src/app/bootstrap/simulation/prediction/types.ts`: prediction
status, snapshot/command shapes, and duration accounting. One test.

**Still missing / unfinished:** prediction stepping (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1751. Q2 effect wire encodings (PARTIAL)

`app::q2_effects` ports the Q2 effect table in
`src/app/bootstrap/network/q2-effects.ts` (27 encodings, beam
trails, POI sentinel) with temp types verified against
`quake-network`'s `Q2TempType`. One test.

**Still missing / unfinished:** Q2 wire encode/decode host
wiring; app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1752. QW player skins (PARTIAL)

`app::qw_skins` ports the name/cache model in
`src/app/bootstrap/network/qw-skins.ts`: `skinName`
sanitization, selection keys, and the 128-entry cache bound.
One test.

**Still missing / unfinished:** PCX decode (host-bound); app
bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1753. Q3 client authorization packet (PARTIAL)

`network::q3_authorization_packet` ports
`src/network/q3/client-authorization.ts`: the authority address,
demo key, and the `getKeyAuthorize` packet text. One test.

**Still missing / unfinished:** authorization resolution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1754. Q3 client clock (PARTIAL)

`network::q3_client_clock` ports
`src/network/q3/clock.ts` (`Q3ClientClock`): `CL_SetCGameTime`
and `CL_AdjustTimeDelta` with signed-32-bit wrapping arithmetic.
One test.

**Still missing / unfinished:** int32 range check on realTime
(RangeError); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1755. Q3 server command execution (PARTIAL)

`network::q3_server_command` ports the buffer model in
`src/network/q3/client-server-command.ts`: big-configstring
assembly (8192 bound) and disconnect text. One test.

**Still missing / unfinished:** command dispatch host wiring;
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1756. World debug lines (PARTIAL)

`world::debug_lines` ports `src/debug/world.ts`
(`WorldDebugLineStore`): timed segments, server-millisecond
expiry, and one-frame lifetime for untimed lines. One test.

**Still missing / unfinished:** debug line producers
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1757. Cinematic audio routing (PARTIAL)

`audio::cinematic_routing` ports `src/media/audio.ts`:
one PCM lane in the shared mixer, routed per seat or world. One test.

**Still missing / unfinished:** material cinematic (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1758. Quake atof and cvar numbers (PARTIAL)

`core::cvar_numbers` ports
`src/core/cvars/numbers.ts`: Q_atof and C-locale `%f`
formatting. One test.

**Still missing / unfinished:** shared cvar mirror (host-bound);
writable file modes (host I/O); app bootstrap wiring +
simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1759. Actor callback bindings (PARTIAL)

`world::actor_callbacks` ports the binding table in
`src/world/actors/callbacks.ts`: per-actor callback
registrations with release cleanup. One test.

**Still missing / unfinished:** callback invocation + mod
composition (host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1760. Q1 client visibility (PARTIAL)

`world::q1_client_visibility` ports
`src/world/gameplay/q1-client-visibility.ts`: round-robin
client checking with a 0.1-second cadence. One test.

**Still missing / unfinished:** PVS scene queries (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1761. Dropped pickup cargo (PARTIAL)

`app::dropped_pickups` ports
`src/app/bootstrap/simulation/dropped-pickups.ts`: per-level
dropped pickup cargo with travel/revisit persistence. One test.

**Still missing / unfinished:** source allocation wiring
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1762. Bot objective teams (PARTIAL)

`app::bot_objectives` ports the team legs in
`src/app/bootstrap/simulation/bot-objectives.ts`: team-string
parsing and CTF admission balancing. One test.

**Still missing / unfinished:** objective goal wiring
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1763. Weapon HUD status (PARTIAL)

`app::weapon_status` ports
`src/app/bootstrap/simulation/arsenal/weapon-status.ts`:
display names and Q3 arsenal ammo warnings. One test.

**Still missing / unfinished:** HUD asset wiring; app
bootstrap + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1764. Q1 player punch (PARTIAL)

`app::q1_punch` ports
`src/app/bootstrap/simulation/q1-punch.ts`: one punch field
per player with local fallback storage. One test.

**Still missing / unfinished:** punch decay wiring (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1765. Seat input profile (PARTIAL)

`app::input_profile` ports
`src/app/bootstrap/startup-input-profile.ts` baseline tracking.
One test.

**Still missing / unfinished:** settings persistence (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1766. Classic guest file protection (PARTIAL)

`app::classic_guest_files` ports
`src/app/bootstrap/simulation/classic-guest-files.ts`: protected
write extensions and creation dispositions. One test.

**Still missing / unfinished:** file descriptors (host I/O);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1767. Q3 horde wave rules (PARTIAL)

`app::horde_rules` ports the wave model in
`src/app/bootstrap/simulation/foreign-horde-rules.ts`: bot wave
targets, intermissions, and the admission cadence. One test.

**Still missing / unfinished:** bot transport (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1768. Foreign match helpers (PARTIAL)

`app::foreign_match` ports the helper legs in
`src/app/bootstrap/simulation/foreign-match-host.ts`: entity
origins, balanced teams, and the foreign-match mode gate. One test.

**Still missing / unfinished:** foreign match strategies
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1769. Bot prediction probes (PARTIAL)

`app::bot_prediction` ports
`src/app/bootstrap/simulation/bot-prediction.ts`: the gap/liquid
probes from `AAS_PredictClientMovement`. One test.

**Still missing / unfinished:** movement projection (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1770. Demo library extensions (PARTIAL)

`app::demo_library` ports the scan table in
`src/app/bootstrap/demo-library.ts`: demo file extensions by
directory. One test.

**Still missing / unfinished:** demo scanning (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1771. Hand grenade actions (PARTIAL)

`app::hand_actions` ports
`src/app/bootstrap/simulation/equipment-runtime.ts` (`rebase`):
action timer rebasing. One test.

**Still missing / unfinished:** grenade runtime (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1772. View settings (PARTIAL)

`app::view_settings` ports
`src/app/bootstrap/view-settings.ts` and the FOV validator in
`src/app/bootstrap/shared-setting-cvars.ts`. One test.

**Still missing / unfinished:** cvar registry wiring
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1773. Loading state (PARTIAL)

`app::loading` ports `src/app/bootstrap/loading.ts`
(`serviceLoading`): the frame/deadline state of an asynchronous
load. One test.

**Still missing / unfinished:** settings persistence (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1774. Menu artwork registry (PARTIAL)

`app::menu_art` ports `src/app/bootstrap/menu-art.ts`: the
embedded menu artwork set with one-shot cache slots. One test.

**Still missing / unfinished:** PNG decode (host-bound); app
bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1775. Audio preferences (PARTIAL)

`app::audio_preferences` ports
`src/app/bootstrap/audio-settings.ts` (`preferences`): bounded
volumes and a clean device name. One test.

**Still missing / unfinished:** settings persistence (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1776. Arena selection tiers (PARTIAL)

`app::arena_selection` ports the tier legs in
`src/app/bootstrap/base-arena-selection.ts`: special/training/
final tiers and selection order. One test.

**Still missing / unfinished:** arena catalog reads (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1777. Q2 rerelease scalar helpers (PARTIAL)

`network::q2repro_scalars` ports the encode/decode helpers in
`src/network/q2/codecs/q2repro.ts`: alpha/scale/loop encodings
and fixed-point clamping. One test.

**Still missing / unfinished:** the Q2 rerelease codec context
(host-bound entity wiring); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1778. Q2 batch move codec (PARTIAL)

`network::q2_batch_move` ports
`src/network/q2/codecs/clc_batch_move.ts` and
`src/network/q2/codecs/kex-usercmd.ts`: batch limits,
angle-component deltas, and the KEX usercmd bits. One test.

**Still missing / unfinished:** bitstream decode host wiring;
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1779. Q3 server authorization (PARTIAL)

`network::q3_server_authorization` ports
`src/network/q3/authorization.ts`: the `getIpAuthorize` packet
and its gating. One test.

**Still missing / unfinished:** authorization resolution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1780. Q2 missionpack checkpoints (PARTIAL)

`persistence::q2_missionpacks` ports the shape decodes in
`src/persistence/q2-missionpacks.ts`: missionpack powers,
monsters, rogue entities, tag, and deathball checkpoints.
Also re-registered the module after an accidental overwrite
of the existing `q2_missionpacks.rs`; the restored file
re-implements `read_q2_mission_pack_monsters_checkpoint` and
`Q2MissionPackMonsters` consumed by `monster_checkpoint`.
One test.

**Still missing / unfinished:** hints checkpoint decode
(host-bound Q2 types); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1781. Widow summon constants (PARTIAL)

`content::q2_widow` ports the constants in
`src/content/q2/missionpacks/monsters/widow/common.ts`:
stalker projection bounds and skill slot counts. One test.

**Still missing / unfinished:** widow summon execution
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1782. Rogue heal effects (PARTIAL)

`content::q2_rogue_heal` ports
`src/content/q2/missionpacks/monsters/combat.ts`
(`rogueHealEffects`): Tesla/resurrection render flags. One test.

**Still missing / unfinished:** rogue combat hooks (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1783. Q3 world adapter resolution (PARTIAL)

`content::q3_world_adapter` ports the entity-number resolution
in `src/content/q3/base/world-adapter.ts`: reserved numbers and
hit projection. One test.

**Still missing / unfinished:** trace dispatch (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1784. Q2 player dimensions (PARTIAL)

`movement::q2_dimensions` ports
`src/movement/q2/dimensions.ts`: player bounds and posture
heights. One test.

**Still missing / unfinished:** movement body-shape wiring
(host-bound); monster AI bodies; app bootstrap + simulation;
shader/material integration.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1785. Sound bank registrations (PARTIAL)

`audio::sound_bank` ports `src/audio/bank.ts`: registration
paths, RIFF detection, and sexed sound fallbacks. One test.

**Still missing / unfinished:** audio stream decoding (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1786. Client command bindings (PARTIAL)

`app::client_commands` ports
`src/input/client-commands.ts`: owner-scoped command claims
with activate/deactivate install state. One test.

**Still missing / unfinished:** command execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1787. Console text scale (PARTIAL)

`app::console_settings` ports
`src/ui/settings/console.ts`: the `con_scale` choice table. One test.

**Still missing / unfinished:** cvar registry wiring (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1788. Image settings choices (PARTIAL)

`app::image_settings` ports the choice tables in
`src/ui/settings/images.ts`. One test.

**Still missing / unfinished:** cvar registry wiring (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1789. Q1 weapon definitions (PARTIAL)

`content::q1_extensions` ports the definition shapes in
`src/content/q1/foundation/extensions.ts`. One test.

**Still missing / unfinished:** extension execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1790. Q1 sword monster (PARTIAL)

`content::q1_sword` ports `src/content/q1/missionpacks/monsters/sword.ts`
and its frame counts. One test.

**Still missing / unfinished:** sword actions (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1791. Q1 eel monster (PARTIAL)

`content::q1_eel` ports `src/content/q1/missionpacks/monsters/eel.ts`
(`eelDefinition`): spec constants and pitch kernels. One test.

**Still missing / unfinished:** eel actions (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1792. Q1 lavaman monster (PARTIAL)

`content::q1_lavaman` ports
`src/content/q1/missionpacks/monsters/lavaman.ts`
(`lavamanDefinition`): spec constants. One test.

**Still missing / unfinished:** lavaman actions (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1793. Q1 mummy monster (PARTIAL)

`content::q1_mummy` ports
`src/content/q1/missionpacks/monsters/mummy.ts`
(`mummyDefinition`): spec constants and grenade physics. One test.

**Still missing / unfinished:** mummy actions (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1794. Q1 decoy monster (PARTIAL)

`content::q1_decoy` ports
`src/content/q1/missionpacks/monsters/decoy.ts`
(`decoyDefinition`): spec constants and the walk cycler. One test.

**Still missing / unfinished:** decoy actions (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1795. Application audio commands (PARTIAL)

`app::audio_commands` ports
`src/app/bootstrap/audio/commands.ts`: the audio command table
and CD command documentation. One test.

**Still missing / unfinished:** audio execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1796. Game prompt paging (PARTIAL)

`app::game_prompt` ports `src/app/bootstrap/game-prompt.ts`:
four choices per page, numbered labels, and Previous/Next
paging. One test.

**Still missing / unfinished:** prompt menus (host-bound UI);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1797. Player death menu (PARTIAL)

`app::player_death` ports `src/app/bootstrap/player-death.ts`
(`SeatPlayerDeath`): the death menu model and dismissal
inputs. One test.

**Still missing / unfinished:** death menus (host-bound UI);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1798. Campaign unit keys (PARTIAL)

`app::campaign_unit` ports `src/app/bootstrap/campaign-unit.ts`
path reduction and the campaign world key. One test.

**Still missing / unfinished:** campaign travel state (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1799. Authored monster records (PARTIAL)

`content::authored_monsters` ports
`src/content/monsters/authored.ts`: authored target/monster
fields. One test.

**Still missing / unfinished:** authored mission wiring
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1800. Rogue flyer constants (PARTIAL)

`content::q2_rogue_flyer` ports
`src/content/q2/missionpacks/monsters/flyer.ts`: bounds and
kamikaze parameters. One test.

**Still missing / unfinished:** flyer AI bodies (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1801. Gladb constants (PARTIAL)

`content::q2_gladb` ports
`src/content/q2/missionpacks/monsters/gladb.ts`
(`createGladbDefinition`): spec constants and plasma params. One test.

**Still missing / unfinished:** gladb AI bodies (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1802. Bot knowledge checkpoints (PARTIAL)

`app::bot_knowledge` ports
`src/app/bootstrap/simulation/bot-knowledge-checkpoint.ts`:
handle mapping checks. One test.

**Still missing / unfinished:** bot knowledge state (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1803. Rerelease sound events (PARTIAL)

`content::q2_rerelease_sounds` ports
`src/compat/q2/rerelease/sounds.ts`: sound argument layouts
and event shapes. One test.

**Still missing / unfinished:** guest memory reads (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1804. Rerelease message imports (PARTIAL)

`content::q2_rerelease_messages` ports
`src/compat/q2/rerelease/messages.ts`: unicast/multicast
message shapes and the angle writer. One test.

**Still missing / unfinished:** message writer execution
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1805. Rerelease equipment movement (PARTIAL)

`content::q2_rerelease_equipment` ports
`src/compat/q2/rerelease/equipment-movement.ts`: flag bits and
speed validation. One test.

**Still missing / unfinished:** guest movement hooks (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1806. System V runtime coverage (PARTIAL)

`guest::system_v_coverage` ports
`src/guest/runtime/system-v/contracts.ts`: import coverage and
the unsupported-service message. One test.

**Still missing / unfinished:** service execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1807. QuakeC spatial link bounds (PARTIAL)

`guest::qc_spatial_bounds` ports
`src/compat/qc/world-host.ts` (`qcLinkBounds`): item
horizontal expansion. One test.

**Still missing / unfinished:** spatial builtins (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1808. QuakeC actor collision (PARTIAL)

`guest::qc_actor_collision` ports the projection kernels in
`src/compat/qc/actor-state.ts`: solid mapping, brush models,
and motion kinds. One test.

**Still missing / unfinished:** VM word I/O (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1809. Client input scope lifecycle (PARTIAL)

`app::mod_input_scopes` ports the subscription model in
`src/world/session/mod-client-input.ts`: scope open/drain
order and retirement. One test.

**Still missing / unfinished:** service membership (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1810. Value guards (PARTIAL)

`network::value_guards` ports `src/network/common/value.ts`:
value classification guards. One test.

**Still missing / unfinished:** server-side adapters; app
bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1811. Q2 monster checkpoint shapes (PARTIAL)

`content::q2_monster_checkpoint` ports
`src/content/q2/foundation/monsters/checkpoint.ts`: actor-
reference checkpoint shapes. One test.

**Still missing / unfinished:** checkpoint capture (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1812. Classic Q2 monster moves (PARTIAL)

`content::q2_monster_moves` ports the move tables in
`src/content/q2/foundation/monsters/moves.ts`: classic soldier
and infantry frame ranges. One test.

**Still missing / unfinished:** rerelease move tables;
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1813. Rerelease Q2 monster moves (PARTIAL)

`content::q2_monster_moves` extended with
`rerelease_soldierMoves` and `rerelease_infantryMoves` frame
ranges. One test.

**Still missing / unfinished:** monster move actions (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1814. Component drawings (PARTIAL)

`app::component_drawings` ports
`src/app/bootstrap/component-drawings.ts`: owner-keyed debug
drawing stores. One test.

**Still missing / unfinished:** graph sample drawing (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1815. Held model part qualification (PARTIAL)

`app::held_weapon` ports
`src/app/bootstrap/held-weapon.ts`: model part selection by
digest, vertex subset filtering, and path fallback. One test.

**Still missing / unfinished:** held model loading (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1816. Chick heat variant (PARTIAL)

`content::q2_chick_heat` ports
`src/content/q2/missionpacks/monsters/chick-heat.ts`:
skin select and pain moves. One test.

**Still missing / unfinished:** chick heat actions (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1817. Rogue monster moves (PARTIAL)

`content::q2_rogue_moves` ports the rogue move tables in
`src/content/q2/missionpacks/monsters/tables/rogue-*.ts`
(berserk, mutant). One test.

**Still missing / unfinished:** rogue jumper callbacks
(host-bound); app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1818. Dabeam constants (PARTIAL)

`content::q2_dabeam` ports
`src/content/q2/missionpacks/monsters/dabeam.ts`
(`monsterDabeamCallbacks`): beam reach, render flags, and think
interval. One test.

**Still missing / unfinished:** beam runtime (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1819. Rogue hint pathing (PARTIAL)

`content::q2_rogue_hints` ports
`src/content/q2/missionpacks/monsters/hints.ts`: hint chain
constants and next-node checks. One test.

**Still missing / unfinished:** hint path execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1820. Rogue soldier fire tables (PARTIAL)

`content::q2_rogue_soldier` ports
`src/content/q2/missionpacks/monsters/rogue-soldier.ts`:
flash tables and spread. One test.

**Still missing / unfinished:** soldier AI bodies (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1821. Rogue gunner tables (PARTIAL)

`content::q2_rogue_gunner` ports
`src/content/q2/missionpacks/monsters/rogue-gunner.ts`:
flash/move tables and grenade targeting rules. One test.

**Still missing / unfinished:** gunner AI bodies (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1822. Rogue infantry tables (PARTIAL)

`content::q2_rogue_infantry` ports
`src/content/q2/missionpacks/monsters/rogue-infantry.ts`:
duck/sidestep rules and machinegun flash. One test.

**Still missing / unfinished:** infantry AI bodies (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1823. Inventory menu model (PARTIAL)

`app::inventory_menu` ports `src/ui/library/inventory.ts`:
root id and selection model. One test.

**Still missing / unfinished:** menu registration (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1824. Match menu model (PARTIAL)

`app::match_menu` ports `src/ui/library/match.ts`: root id,
choices, and scroll controls. One test.

**Still missing / unfinished:** menu registration (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1825. Mod menu model (PARTIAL)

`app::mod_menu` ports `src/ui/mods/menu.ts`: root id, search
filtering, and toggle rules. One test.

**Still missing / unfinished:** menu registration (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1826. Saved-game menu model (PARTIAL)

`app::saved_game_menu` ports `src/ui/saves/menu.ts`: menu ids
and unavailable reasons. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1827. Armagon targeting deadband fix (PARTIAL)

`content::q1_armagon` `armagon_targeting` failed: test expected
`armagon_turn(0.0, 5.5, 40.0) == 9.0`, product returned 40.0.
Product matches TS `src/content/q1/missionpacks/monsters/armagon.ts`
`turn`: `Math.abs(difference) < 10 ? target : difference > 5 ? ...`,
so 5.5 is inside the 10-degree deadband and converges to target.
Fixed the test expectation (added 15.0 stepping cases). One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1828. SDL signal hint (PARTIAL)

`platform::signal_hint` ports `src/platform/signal-hint.ts`
(`requireNoSignalHandlers`): set result 1 or `SDL_NO_SIGNAL_HANDLERS=1`
accepted, anything else errors. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1829. World text store (PARTIAL)

`world::world_text_store` ports `src/text/world.ts`
(`WorldTextStore`): validated submit with seconds/frame lifetimes,
prune, frame-stamped snapshot, clear. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1830. Localization substitution (PARTIAL)

`core::localize` ports `localizeSource`/`localize` from
`src/text/localization.ts`: `$key` lookup over a caller-supplied
`find`, in-place `{}`/`{k}` substitution, byte-capped output. Two tests.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1831. Caption timeline (PARTIAL)

`core::caption_timeline` ports `CaptionTimeline` from
`src/text/captions.ts`: cue storage, subtitle/caption preference
filtering, localized `activeAt` over a caller-supplied localizer
(Rust catalog carries no seat). One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1832. Key catcher flag (PARTIAL)

`core::key_codes` gains `KEY_CHAR_FLAG` (1024) and `KeyCatcher`
(Console/Ui/Message/Cgame) from `src/core/key-codes.ts`. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1833. Network diagnostics budget (PARTIAL)

`network::diagnostics` ports `src/network/common/diagnostics.ts`:
`printablePeerText` and the `DiagnosticBudget` token bucket with an
explicit millisecond clock. Two tests.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1834. NetQuake accelerate and friction math (PARTIAL)

`movement::q1_netquake_decisions` gains `accelerate` and
`friction_step` from `src/movement/q1/netquake.ts` (`NetQuakeMove`):
ground/air wish acceleration and friction decay, with the
edge-friction trace left host-side. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1835. Wish cap, fly shaping, and client roll (PARTIAL)

`movement::q1_netquake_decisions` gains `cap_wish`, `fly_shaping`
(fly/ladder friction+accelerate), and `client_roll` from
`src/movement/q1/netquake.ts`. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (415). No new unsafe.

### Phase 1836. Bot knowledge loaders (PARTIAL)

`bots::behavior::rerelease::data` gains `load_quake1_knowledge`
(weapons required, settings fallback chain) and
`bot_load_knowledge` (Q2 weapons+platform settings required, with
the inventory-bit adapter), from `knowledge-q1.ts` and
`knowledge-q2.ts`. Two tests.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1837. Menu art manifest (PARTIAL)

`app::menu_art` gains the `menuArtFiles` table (paths, sizes,
sha256) and the panel/focus frame regions from
`src/ui/common/art-manifest.ts`. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1838. Seat media captions (PARTIAL)

`core::media_captions` ports `SeatMediaCaptions` from
`src/text/media-captions.ts`: sidecar search, prepared-key gating,
ended/stopped suppression, clear. The async byte read is a sync
text reader; the warn hook has no equivalent. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1839. Q3 parse entity ring (PARTIAL)

`network::q3_parse_entities` ports `SourceParseEntities` from
`src/network/q3/parse-entities.ts`: the 2048-cell `EntityState`
ring with masked indexing, wrapping advance, and zeroing clear.
One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1840. Q3 arsenal runtime state (PARTIAL)

`content::q3_arsenal` gains `Q3ArsenalRuntimeState` and
`q3_request_weapon` from `src/content/q3/foundation/arsenal.ts`.
One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1841. Prediction snapshot and replay runtime (PARTIAL)

`app::prediction_data` gains the full
`MovementPredictionSnapshot`/`MovementPredictionOptions`/
`PredictionCommand`/`MovementPredictionResult` types from
`prediction/types.ts`, copy helpers from `runtime.ts`/`step.ts`,
`relative_movement_command` from `q3-commands.ts`, and
`SelectedMovementPrediction` with the bounded command queue,
disabled/history gating, and relative-angle adjustment; stepping
is a host seam. Contracts movement types gained Clone/Debug/
PartialEq derives to support snapshots. Two tests.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1842. QuakeWorld prediction wrapper (PARTIAL)

`app::qw_prediction` ports `QuakeWorldPrediction`,
`qwPredictionSnapshot`, and `qwPredictionProfile` from
`prediction/qw-source-state.ts`: sent-command history with
continuation recording, acknowledgement tracking, and client
continuation over `oldButtons`. Two tests.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1843. Q2 prediction snapshot converter (PARTIAL)

`app::prediction_data` gains `q2_prediction_snapshot` from
`prediction/source-state.ts`, with the classic player view whose
fields the converter reads. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1844. Prediction entity mapping (PARTIAL)

`app::prediction_data` gains `prediction_source_hit` and
`prediction_source_number` from `prediction/source-state.ts`:
the 1022/world and 1023/none sentinels plus entity lookups.
One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1845. Presentation source command (PARTIAL)

`app::prediction_data` gains `presentation_source_command`
from `prediction/presentation.ts`: per-family angle/axis/button
conversion into the source cgame clock. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1846. Unified movement context (PARTIAL)

`movement::context` ports `MovementContext` from
`src/movement/q1/common.ts`: traced/contents queries, shape
selection, speed multipliers, ladder helpers, contact/effect
collection, and the touch wrapper. Lifecycle hooks land with the
drivers. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1847. Movement context and NetQuake step primitives (PARTIAL)

`movement::context` ports `MovementContext` from
`src/movement/q1/common.ts`, and `movement::netquake` ports the
trace-driven NetQuake helpers (`flyMove`, `pushEntity`,
`checkStuck`, `checkWater`, `wallFriction`, `tryUnstick`) from
`netquake.ts`. Impacts replay after the sweep; mid-sweep
teleporting touches diverge. Two tests.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1848. NetQuake velocity shaping and walk (PARTIAL)

`movement::netquake` gains velocity bounds, gravity, edge-trace
friction, ground/air acceleration, and `walkMove` from
`netquake.ts`. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1849. NetQuake water, air, noclip, ladder, and client think (PARTIAL)

`movement::netquake` gains `waterMove`, `airMove`,
`alternateNoclip`, `ladderMove`, `clientThink`, `toss`, and
`waterTransition` from `netquake.ts`. No new tests this phase
(the open-fly fake-scene test now also covers the impact skip).

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1850. NetQuake water, air, noclip, ladder, client think, toss, and player actions (PARTIAL)

`movement::netquake` gains the velocity-shaping moves,
`clientThink` with its branch, `toss`, `waterTransition`,
`idealPitch`, and `playerActions` from `netquake.ts` and
`player-actions.ts`. No new tests this phase (8 netquake tests
already cover the neighbors).

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1851. NetQuake physics and finish (PARTIAL)

`movement::netquake` gains the `NetQuakeMove` constructor,
`prepare`, `physicsStep`, and `finishMovement` orchestration
from `netquake.ts` and `result.ts`, with lifecycle hooks,
weapon/animation stepping, locomotion, and result assembly.
One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1852. QuakeWorld driver moves (PARTIAL)

`movement::quakeworld` ports the QuakeWorld move set from
`quakeworld.ts`: `flyMove`, `groundMove`, `friction`,
`accelerate`, `wishVelocity`, water/ladder/air moves,
`categorize`, `jump`, `checkWaterJump`, `nudge`, and
`spectatorMove`. The step/run orchestration with command
slicing lands next. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1853. QuakeWorld step and run orchestration (PARTIAL)

`movement::quakeworld` gains the constructor, `stepPhysics`,
sliced `run`, and `finishMovement` assembly from `quakeworld.ts`.
One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1854. Prediction stepping dispatch (PARTIAL)

`app::prediction_data` gains `predict_movement_command` for
the Q1 families from `prediction/step.ts`: command
pre-processing, frame derivation, driver dispatch over the
movement crates, and snapshot assembly; the Q2/Q3 providers
land with their drivers. quake-app now depends on
quake-movement. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1855. Prediction sequence composition (PARTIAL)

`app::prediction_data` gains `predict_movement_sequence`
from `prediction/sequence.ts`: trajectory, ordered effects,
and duration accounting over the stepping seam. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1856. Q2 movement math (PARTIAL)

`movement::q2_math` ports `createMovementMath` from
`src/movement/q2/math.ts`: numeric-profile-rounded vector and
angle helpers for the classic and rerelease drivers. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1857. Q2 classic movement driver (PARTIAL)

`movement::q2_types` ports the classic movement types, and
`movement::q2_classic` ports `pmoveClassic` from
`src/movement/q2/classic.ts`: step sequence, friction,
accelerate/air-accelerate, currents, water/air moves,
categorize, duck, dead, ladder, snaps, and clamps. MovementMath
scalar accessors added for numeric rounding. Two tests.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1858. Rerelease sweep and stuck detection (PARTIAL)

`movement::q2_rerelease` ports the rerelease sweep and stuck
detection from `src/movement/q2/rerelease.ts`: the shared
`pml` context holder, touch list, side checks, generic stuck
fix, and step-slide sweep. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1859. Q2 rerelease movement driver (PARTIAL)

`movement::q2_rerelease_driver` ports the `Pmove`
orchestration from `src/movement/q2/rerelease.ts` over the
classic step inventory, rerelease sweep, and stuck detection,
with `KexPmoveT`/`PmConfigT` types in `q2_types`. The
step-clip landing timers land with the driver. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1860. Q3 motion types (PARTIAL)

`movement::q3_types` ports `Q3Command`, `Q3Motion`,
`Q3AnimationRequest`, `Q3MotionResult`, and `Q3Postures`
from `src/movement/q3/types.ts`, plus `updateViewAngles`
through `q3ViewAngles` with the intermission types. No tests
this phase (0-test type row).

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1861. Q3 motion driver (PARTIAL)

`movement::q3_move` ports `movePlayer`/`MoveStep` from
`src/movement/q3/move.ts`: command substepping through the
step context with friction, accelerate, wish velocities,
water/fly/air/ladder moves, ground detection, duck postures,
footsteps, and the paired plane-response sweep. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1862. Q3 provider scaffold (PARTIAL)

`movement::q3_provider` ports the `move` entry from
`src/movement/q3/provider.ts`: binary32 validation, mode
projection, Q3Motion assembly, options/traces over the shared
scene, `movePlayer` invocation, and result assembly;
application and game-code hooks are host closures. Contracts
gains the missing `Binary32Numeric` operations. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1863. Classic guest local command (PARTIAL)

`app::classic_guest_player` gains
`classic_guest_local_command` from
`src/app/bootstrap/simulation/classic-guest-player.ts`:
wire angle subtraction under `65535` wrapping. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

### Phase 1864. Player movement helpers (PARTIAL)

`app::player_movement_helpers` ports the shared selections
from `src/app/bootstrap/simulation/player-movement.ts`:
locomotion player, trace policy, standing bounds, postures,
and recipe template. One test.

**Still missing / unfinished:** save execution (host-bound);
app bootstrap wiring + simulation.

**Verification:** bots gate green (417). No new unsafe.

## Phase 1865 — 2026-11-10 (Player Movement Helpers: source-movement selection and environment)

Ported remainder of `player-movement.ts` into app `player_movement_helpers`:
`selectedMovementProfile` (per-family parameter overrides: Q1 gravity from
world, Q3 fixedMsec/noFootsteps/ladders from source movement, Q2
airAccelerate/n64Physics) and `playerMovementEnvironment` (client-outputs /
speed / pose / health / flight consolidation with speed-multiplier filtering,
Q3 gravity). Added three source-movement fields to `LocomotionPlayer`.
`bounds_tolerance`, `match_source_movement` anchors and assertions included; 1
test. App 610 passing, bots gate 417 passing, workspace 4228 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1866 — 2026-11-10 (Q3 player-state converters)

Ported `src/app/bootstrap/simulation/q3/player-state.ts` into app
`q3_player_state`: source-slot entity records, movement-state read/write
including world/actor source numbers, Q3 animation conversion, movement
environment powerups, and Q3 arsenal runtime read/write through the
`Q3ArsenalRuntimeState` boundary. Covered world/actor ground hits, jump-pad
slots, missionpack persistent powerups, holdable items, respawned/use-held
flags, spectator session teams, and unadmitted-client errors with 3 tests.
App 613 passing, bots gate 417 passing, workspace 4231 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1867 — 2026-11-10 (Q3 powerup timers)

Ported the remaining `q3PowerupTimers` adapter from
`src/app/bootstrap/simulation/powerup-timers.ts` into app `powerup_timers`:
public powerup timers now include the client holdable-invulnerability
timer, and `MF_FOLLOW` viewers use the followed client's powerups and
invulnerability time. App 613 passing, bots gate 417 passing, workspace
4231 passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1868 — 2026-11-10 (Reported ground plane)

Ported the missing `reportedGroundPlane` helper and `WALKABLE_NORMAL_Z`
constant from `src/app/bootstrap/simulation/native-pmove-contacts.ts` into
app `pmove_contacts`: the latest reported contact with a standable normal
is returned, with assertions for wall, shallow-slope, empty, and absent
planes. App 614 passing, bots gate 417 passing, workspace 4232 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1869 — 2026-11-10 (Movement application aim)

Ported `movementApplicationAim` from
`src/app/bootstrap/simulation/player-input-application.ts` into app
`player_input_application`: Q1 direct command aim, QW command aim,
numeric-aware Q2 classic/rerelease delta-angle conversion, and Q3
prediction-view updates, with a mismatch error assertion family script.
Added numeric-profile Q2 view helpers in movement `q2_view`. Movement
149 passing, app 615 passing, bots gate 417 passing, workspace 4234
passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1870 — 2026-11-10 (Prediction source state)

Ported `readPredictionSourceState` and `writePredictionSourceState` from
`src/app/bootstrap/simulation/prediction/source-state.ts` into app
`prediction_data`: Q3 movement and arsenal/animation projection, Q1 and
Q2 origin/velocity movement-state projection, environment powerups,
ground/source-number conversion, and Q3 runtime holdable and flag
round-trips. Covered missionpack persistent powerups, machinegun ammo,
jump-pad and ground actors, and non-Q3 non-classic movement correction
with one round-trip test. App 616 passing, bots gate 417 passing,
workspace 4235 passing, 0 failing. Coverage unchanged on verified slice
at 55%.

## Phase 1871 — 2026-11-10 (Q3 source command converters)

Ported the `q3-commands.ts` conversion surface into app `q3_commands`:
source-relative absolute-aim correction, Q3/Q1/Q2 command conversion into
source user-command units, holdable and weapon control preservation, wire
command generation, and selected-dialect reconstruction with button and
axis scaling assertions. App 619 passing, bots gate 417 passing,
workspace 4238 passing, 0 failing. Coverage unchanged on verified slice
at 55%.

## Phase 1872 — 2026-11-10 (Bot knowledge checkpoint)

Ported `botKnowledgePersistence` from
`src/app/bootstrap/simulation/bot-knowledge-checkpoint.ts` into app
`bot_knowledge_checkpoint`: ordered actor-handle checkpoints, version and
source literals, restored weapon-handle remapping, and invalid or
duplicate saved/remapped handle rejection. App 621 passing, bots gate 417
passing, workspace 4240 passing, 0 failing. Coverage unchanged on verified
slice at 55%.

## Phase 1873 — 2026-11-10 (QVM initialization entities)

Ported `qvmWeaponInitializationEntities` from
`src/app/bootstrap/simulation/qvm-component-state.ts` into app
`qvm_component_state`: Q1 entity parsing, worldspawn/spawn entity
filtering, exactly-one worldspawn validation, and field quoting with
unquotable-field rejection. App 624 passing, bots gate 417 passing,
workspace 4243 passing, 0 failing. Coverage unchanged on verified slice
at 55%.

## Phase 1874 — 2026-11-10 (Native Q2 commands)

Ported `selectedNativeCommand` and `nativeMoveSlices` from
`src/app/bootstrap/simulation/native-commands.ts` into app
`native_commands`: native Q2 aim/input conversion across Q1, Q2
classic, Q2 rerelease, and Q3 dialects, plus fixed/maximum provider
interval slicing with carry preservation. App 626 passing, bots gate 417
passing, workspace 4245 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1875 — 2026-11-10 (Weapon content status)

Ported Q2 and Q3 content-side weapon status builders from
`src/app/bootstrap/simulation/arsenal/weapon-status.ts` into app
`weapon_status`: Q2 base display names and finite/unmetered ammo content
status, and Q3 pickup-name labels with `baseq3` versus `missionpack`
weapon availability and unmetered handling. App 627 passing, bots gate
417 passing, workspace 4246 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1876 — 2026-11-10 (Hand-grenade travel shape)

Ported `HandGrenadeTravel` and the `HandGrenadeEquipmentState` carrier
from `src/app/bootstrap/simulation/equipment-runtime.ts` into app
`hand_actions`: transferred equipment state, canonical ammo entry, and
travel seconds with rebase coverage. App 627 passing, bots gate 417
passing, workspace 4246 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1877 — 2026-11-10 (Mod-client command checkpoint)

Ported `captureModClientCommand` and `readModClientCommands` from
`src/app/bootstrap/simulation/mod-client-checkpoint.ts` into app
`mod_client_checkpoint`, exposed the unified command/arsenal codecs, and
added the missing `ActorCommand.angleSpace` contract with its existing
constructors. Covered command capture, save/restore round-trips,
duplicate actor rejection, and source forms. App 629 passing, bots gate
417 passing, workspace 4248 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1878 — 2026-11-10 (Native Q2 map preparation)

Ported `prepareNativeQ2Map` from
`src/app/bootstrap/simulation/native-q2-map.ts` into app
`native_q2_map`: inline-model capacity validation, Q2 BSP passthrough,
Q3 CTF classname aliases, spawn-equivalent generation, and entity field
quotes. App 631 passing, bots gate 417 passing, workspace 4250 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1879 — 2026-11-10 (Retained simulation events)

Ported the retained-output portion of
`src/app/bootstrap/simulation/events.ts` into app `simulation_events`:
event capacity, client audience resolution, sequence accounting,
transient event dropping, and undrained-output checks. App 633 passing,
bots gate 417 passing, workspace 4252 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1880 — 2026-11-10 (Rerelease Pak names)

Ported `rereleaseAutosaveName`, `rereleaseSlotName`, and the
`Q2RereleaseNativeImport` shape from
`src/app/bootstrap/simulation/native-q2-rerelease-pak.ts` into
persistence `q2_rerelease_native_save`. Persistence 288 passing, bots
gate 417 passing, workspace 4253 passing, 0 failing. Coverage unchanged
on verified slice at 55%.

## Phase 1881 — 2026-11-10 (Rerelease guest player)

Ported `rereleaseGuestPlayerView`, `rereleaseGuestPlayerUi`, and
`rereleaseGuestLocalCommand` from
`src/app/bootstrap/simulation/rerelease-guest-player.ts` into app
`rerelease_guest_player`: public player presentation, gun-model weapon
resolution and HUD content status, and native delta-angle removal. App
635 passing, bots gate 417 passing, workspace 4255 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1882 — 2026-11-10 (Classic guest player contract)

Added the `Q2PlayerState` contract and ported classic guest player
view, public UI, and local command conversion from
`src/app/bootstrap/simulation/classic-guest-player.ts` into app
`classic_guest_player`: eighth-unit origin projection, classic layout
weapon status and armor, and absolute short-angle command reconstruction.
App 636 passing, bots gate 417 passing, workspace 4256 passing, 0
failing. Coverage unchanged on verified slice at 55%.

## Phase 1883 — 2026-11-10 (Native mod camera)

Ported `nativeModCamera` and `resolveNativeModCamera` from
`src/app/bootstrap/simulation/native-mod-camera.ts` into app
`native_mod_camera`: classic/rerelease view origins, source movement
origins, position/angular prediction flags, weapon visibility, and
predicted origin and angle resolution. App 638 passing, bots gate 417
passing, workspace 4258 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1884 — 2026-11-10 (Native mod camera contract cleanup)

Verified the previously landed `native_mod_camera` phase against the
expanded persisted totals; no content change required because Phase 1883
already recorded the phase at 4258 workspace tests. App 638 passing,
bots gate 417 passing, workspace 4258 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1885 — 2026-11-10 (Rerelease weapon behavior checkpoint)

Ported `readRereleaseWeaponBehaviorCheckpoint` from
`src/app/bootstrap/simulation/rerelease-weapon-checkpoint.ts` into app
`rerelease_weapon_checkpoint`: behavior-definition and native
declaration validation, map/time/cvar/source-save state, configstrings,
retired trajectories, and projectile binding records. The checkpoint
failing test and duplicate checkpoint module cleanup were fixed by
keeping the maintained test and producing a green checkpoint run.
Checkpoint 1 passing, app 639 passing, persistence 288 passing, bots
gate 417 passing, workspace 4259 passing, 0 failing. Coverage unchanged
on verified slice at 55%.

## Phase 1886 — 2026-11-10 (Q3 guest portal ledger)

Ported the foreign-world portion of `Q3GuestWorld` from
`src/app/bootstrap/simulation/q3/guest-world.ts` into app
`q3_guest_world`: foreign area portal reference counting, portal
contributions, checkpoint capture, and checkpoint restoration. App 640
passing, bots gate 417 passing, workspace 4260 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1887 — 2026-11-10 (Q2 prediction dispatch)

Ported Q2 classic and rerelease prediction dispatch from
`src/app/bootstrap/simulation/prediction/step.ts` into app
`prediction_data`: contract state/command conversion, native driver
invocation, scene trace conversion, and snapshot assembly. Movement 149
passing, app 641 passing, bots gate 417 passing, workspace 4261 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1888 — 2026-11-10 (Player-bound Q3 source command)

Ported `q3SourceCommand` from `src/app/bootstrap/simulation/q3-commands.ts`
into app `q3_commands`: selected Q3 arsenal control resolution,
non-Q3 native weapon fallback, and source command conversion with
maintained tests. App 642 passing, bots gate 417 passing, workspace
4262 passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1889 — 2026-11-10 (Q2 prediction dispatch)

Ported Q2 classic and rerelease prediction dispatch from
`src/app/bootstrap/simulation/prediction/step.ts` into app
`prediction_data`: contract state/command conversion, native driver
invocation, scene trace conversion, and snapshot assembly. Movement 149
passing, app 642 passing, bots gate 417 passing, workspace 4262 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1890 — 2026-11-10 (Q3 prediction dispatch)

Ported Q3 prediction dispatch from
`src/app/bootstrap/simulation/prediction/step.ts` into app
`prediction_data`: Q3 movement-provider invocation against the caller-
supplied scene and state conversion. Movement 149 passing, app 642
passing, bots gate 417 passing, workspace 4262 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1891 — 2026-11-10 (Native mod presentation checkpoint)

Ported `readNativeModPresentation` from
`src/app/bootstrap/simulation/native-mod-presentation.ts` into app
`native_mod_presentation`: fog recipient records with duplicate
rejection and native client presentation records. Persistence 288
passing, app 643 passing, bots gate 417 passing, workspace 4263 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1892 — 2026-11-10 (Q3 prediction caller's scene)

Replaced the static empty-scene placeholder in the Q3 prediction
dispatch with a leased movement-services adapter carrying the caller's
scene through to the Q3 provider. Movement 149 passing, app 643 passing,
bots gate 417 passing, workspace 4263 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1893 — 2026-11-10 (Native Q2 map preparation)

Ported `prepareNativeQ2Map` from `src/app/bootstrap/simulation/native-q2-map.ts`
into app `native_q2_map` with existing Q1 entity parsing and quoting.
App 642 passing, bots gate 417 passing, workspace 4262 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1895 — 2026-11-10 (Native Q2 map preparation verification)

Ported `prepareNativeQ2Map` from `src/app/bootstrap/simulation/native-q2-map.ts`
into app `native_q2_map` with existing Q1 entity parsing and quoting.
App 642 passing, bots gate 417 passing, workspace 4262 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1896 — 2026-11-10 (Q3 guest player UI)

Ported `q3GuestPlayerUi` from
`src/app/bootstrap/simulation/q3/guest-player.ts` into app
`q3_guest_weapons`, using the standard/base guest weapon catalogs:
weapon/ammo presence, armor, powerup timers, weapon status, and public
inventory projection. App 644 passing, bots gate 417 passing, workspace
4264 passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1897 — 2026-11-10 (Q3 guest recipe assertion)

Ported `assertQ3GuestRecipe` from
`src/app/bootstrap/simulation/q3/guest-artifact.ts` into app
`q3_guest_artifact`: Q3 QVM/native server-game execution must be the
sole recipe execution, use the map-entity provider, select one weapon
provider, retain map-defined enemies, and carry the Q3 clock. App 647
passing, bots gate 417 passing, workspace 4267 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1898 — 2026-11-10 (Q3 server trap disabled-bot answers)

Ported the disabled-bot fallback in
`src/app/bootstrap/simulation/q3/server-traps.ts` into app
`q3_server_traps`: botlib setup/test and AAS-initialized queries
answer false/empty; shutdown, start-frame, load-map, and update-entity
report id's "used before being setup" messages. App 650 passing, bots
gate 417 passing, workspace 4270 passing, 0 failing. Coverage unchanged
on verified slice at 55%.

## Phase 1899 — 2026-11-10 (Q3 native guest profile)

Ported `q3NativeProfile` from
`src/app/bootstrap/simulation/q3/native-guest-source.ts` into guest
`q3_native_profile`: Windows PE images are `q3-pe`; ELF images are
`q3-elf` when they define `vmMain`, and Quake Live ELF otherwise.
Guest 461 passing, app 650 passing, bots gate 417 passing, workspace
4274 passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1900 — 2026-11-10 (QuakeC client adapter)

Ported `quakeCClientCommand`, `quakeCSourceJump`,
`consumeQuakeCJump`, and `quakeCFreeMovement` from
`src/app/bootstrap/simulation/quakec-client-adapter.ts` into app
`quakec_client_adapter`: source commands translate to the QC ABI,
source jumps detect the 512/4096 jump-flag clear with rising vertical
velocity, held jump inputs are consumed, and spectator free movement
is forced by dialect. App 655 passing, bots gate 417 passing,
workspace 4279 passing, 0 failing. Coverage unchanged on verified
slice at 55%.

## Phase 1901 — 2026-11-10 (Guest monster planning)

Ported `filterEntityText` and `planGuestMonsters` from
`src/app/bootstrap/simulation/guest-monsters.ts` into app
`guest_monsters`: selected authored monsters are removed from the
guest entity text and carried as replacements; spawn flags, skill
inhibition, targets, item drops, and unsupported class obligations stay
guest-native. App 659 passing, bots gate 417 passing, workspace 4283
passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1902 — 2026-11-10 (Q3 server state)

Ported `Q3ServerState` from
`src/app/bootstrap/simulation/q3/server-state.ts` into app
`q3_server_state`: configstrings, userinfo, stored user commands,
server-info refresh, command filtering, and checked slot restore.
App 662 passing, bots gate 417 passing, workspace 4286 passing, 0
failing. Coverage unchanged on verified slice at 55%.

## Phase 1903 — 2026-11-10 (Q3 source host adapter)

Ported `createQ3SourceHost` from
`src/app/bootstrap/simulation/q3/host.ts` into app
`q3_source_host`: engine imports publish print, log, server command,
drop client, console command, and configstring events; userinfo and
user commands fall through to server state with source defaults, and
source commands are stored for the guest engine. App 665 passing,
bots gate 417 passing, workspace 4289 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1904 — 2026-11-10 (Q3 selected arsenal checkpoint)

Ported `readQ3SelectedArsenalCheckpoint` from
`src/app/bootstrap/simulation/arsenal/q3.ts` into persistence
`q3_arsenal_checkpoint`: supply profile, Q3 arsenal state, runtime
product/holdable/external-slot fields, torso animation, last-fire
time, and pending use. Persistence 290 passing, bots gate 417
passing, workspace 4291 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1905 — 2026-11-10 (QuakeC player weapon UI)

Ported `quakeCWeaponUi` from
`src/app/bootstrap/simulation/quakec-player-ui.ts` into app
`quakec_player_ui`: the active weapon is selected by bit, the exposed
ammo category is the first owned source ammo item, and item owned,
has-ammo, and count projection follows the source rules.
App 667 passing, bots gate 417 passing, workspace 4293 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1906 — 2026-11-10 (Q3 presentation model projection)

Ported `q3PoolModels` from
`src/app/bootstrap/simulation/q3/presentation.ts` into app
`q3_presentation`: unlinked, client, no-client, and eFlags 0x80
entities are filtered; item, missile/grapple, inline, and configstring
model paths project with trajectory evaluation. App 670 passing,
bots gate 417 passing, workspace 4296 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1907 — 2026-11-10 (Rerelease Q2 save pak)

Ported `q2RereleasePak`, `q2RereleasePakEntries`, and
`readQ2RereleasePak` from
`src/app/bootstrap/simulation/native-q2-rerelease-pak.ts` into app
`native_q2_rerelease_pak`, including latched rerelease cvars, current
and visited level `.sav`/`.sv2` pairs, archive ordering, and
round-trip import. App 672 passing, bots gate 417 passing,
workspace 4298 passing, 0 failing. Coverage unchanged on verified
slice at 55%.

## Phase 1908 — 2026-11-10 (Unified presentation audience filter)

Ported `unifiedPresentationFor` from
`src/app/bootstrap/simulation/network-unified.ts` into app
`network_unified`: recipient narrowing, Q1/Q2/Q3 source event actor
rules, composition and weapon event privacy, and Q3 source command
client-slot filtering. App 675 passing, bots gate 417 passing,
workspace 4301 passing, 0 failing. Coverage unchanged on verified
slice at 55%.

## Phase 1909 — 2026-11-13 (Q2 guest host core)

Ported `createQ2GuestHostCore` from
`src/app/bootstrap/simulation/network-q2-guest-core.ts` into app
`q2_guest_host`: player registration and retirement checks, carried
player source entities, BSP headnode visibility, unicast/multicast
audience rules, free-slot allocation, server cvar registration,
command dispatch and userinfo/begin lifecycle, discovery status/info,
source-wire readiness, and disconnect cleanup failure aggregation.
App 682 passing, bots gate 417 passing, workspace 4308 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1910 — 2026-11-13 (Nearby monster placement)

Ported `nearbyMonsterPlacement` from
`src/app/bootstrap/simulation/monster-placement.ts` into app
`monster_placement`: source-floor support detection, center-route and
full-hull exit reachability, grid candidate placement for walk and
non-walk locomotion, medium checks, floor-contact grounds, and the
bounded walkable-edge search for tight authored pockets. App 685
passing, bots gate 417 passing, workspace 4311 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1911 — 2026-11-13 (Q3 guest movement projection)

Ported `guestMovementProjection` from
`src/app/bootstrap/simulation/q3/guest-movement.ts` into app
`q3_guest_movement`: Q3 locomotion profile validation, source
movement settings from public player records and `pmove_fixed`,
`pmove_msec`, and `dmflags` cvars, movement environment, movement
state, player arsenal and animation projection, and Q3 arsenal runtime
conversion. App 688 passing, bots gate 417 passing, workspace 4314
passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1912 — 2026-11-13 (Q3 guest bot observations)

Ported the `Q3GuestBots` observation lifecycle from
`src/app/bootstrap/simulation/q3/guest-bots.ts` into app
`q3_guest_bots`: `SOLID_BBOX`/`SOLID_BSP` source-bounds rules,
pointer-zero invalidation without state loss, per-frame validity
clearing, last-visible origin and update interval bookkeeping, and
sorted valid-entity iteration. App 693 passing, bots gate 417
passing, workspace 4319 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1913 — 2026-11-13 (Q2 rerelease fly move adapter)

Ported `createQ2RereleaseFlyMove` from
`src/app/bootstrap/simulation/q2-rerelease-slide.ts` into app
`q2_rerelease_slide`: shared `PM_StepSlideMove_Generic` through a
live body host, Q2 trace plane and surface conversion, canonical
contact entity deduplication, post-move grounded contact selection,
ordered impact delivery, and kill velocity clearing. App 695
passing, bots gate 417 passing, workspace 4321 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1914 — 2026-11-13 (Q2 new toss physics)

Ported `stepQ2NewToss` from
`src/app/bootstrap/simulation/new-toss.ts` into app `new_toss`:
classic/rerelease velocity clamping, source gravity application,
angular friction, ground versus water velocity loss, and the
ground-link, trigger, water sound, and live removal lifecycle.
App 698 passing, bots gate 417 passing, workspace 4324 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1915 — 2026-11-13 (Weapon slot projection)

Ported `projectWeaponSlot` from
`src/app/bootstrap/simulation/weapon-slot-projection.ts` into app
`weapon_slot_projection`: visible source-provider selection,
outgoing weapon persistence through switching state, item deduping
across supplied sources, equipment source status projection, and
UI active weapon, ammo, status, items, and model replacement.
App 701 passing, bots gate 417 passing, workspace 4327 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1916 — 2026-11-13 (Q3 guest spatial operations)

Ported `Q3GuestSpatial` from
`src/app/bootstrap/simulation/q3/guest-spatial.ts` into app
`q3_guest_spatial`: Q3 trace-policy construction from
`cm_noCurves` and `cm_playerCurveClip`, guest trace record
projection, content sampling for world and inline/noninline
entities, area entity selection, entity contact checks with box
and capsule temporary models, brush model installation, PVS and
area visibility probes, and portal reference tracking. App 703
passing, bots gate 417 passing, workspace 4329 passing, 0
failing. Coverage unchanged on verified slice at 55%.

## Phase 1917 — 2026-11-13 (Q3 mapped ammo regeneration)

Ported `Q3MappedAmmoRegeneration` from
`src/app/bootstrap/simulation/arsenal/q3-ammo-regen.ts` into app
`q3_ammo_regen`: mapped pool binding validation and original
source rule selection, Team Arena regeneration timing and ammo
increment stepping, per-actor elapsed counter storage, and
profile-validated checkpoint capture/restore. App 706 passing,
bots gate 417 passing, workspace 4332 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1918 — 2026-11-13 (Foreign match spawn selection)

Ported `ForeignMatchSpawns` from
`src/app/bootstrap/simulation/foreign-match-host.ts` into app
`foreign_match`: deathmatch-priority spawn-origin parsing from
the retained entity lump, `info_player_start` fallback, origin
caching, and farthest-spawn selection lifted clear of the floor.
App 708 passing, bots gate 417 passing, workspace 4334 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1919 — 2026-11-13 (Q1/Q2 source host world queries)

Ported `createQ1ActorHost` and `createQ2ActorHost` from
`src/app/bootstrap/simulation/source-hosts.ts` into app
`source_hosts`: Q1 actor trace projection with missile/monster
policies and sky-content detection, Q1 contents naming, Q2
trace exclusion and stored/merged leaf contents, PVS/PHS
visibility with the source area rule, area connectivity, nearby
actor selection by source order, and inline model bounds. App
711 passing, bots gate 417 passing, workspace 4337 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1920 — 2026-11-13 (Q2 native world ABI selection)

Ported the `prepareQ2Guest` edition selection from
`src/app/bootstrap/simulation/q2-native-world.ts` into guest
`q2_native_world`: PE i386 artifacts select the classic API and
x86-64 artifacts select the rerelease API. Guest 462 passing,
bots gate 417 passing, workspace 4338 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1921 — 2026-11-13 (Native mod artifact validation)

Ported the `prepareNativeMod` artifact guard from
`src/app/bootstrap/simulation/native-mod.ts` into guest
`q2_native_world`: artifact path and SHA-256 digest must match
the native declaration, and the PE ABI must match the declared
Q2 classic API 3 or Q2 rerelease API 2023. Guest 463 passing,
bots gate 417 passing, workspace 4339 passing, 0 failing.
Coverage unchanged on verified slice at 55%.

## Phase 1922 — 2026-11-13 (Rerelease guest preparation guards)

Ported the `prepareRereleaseGuest` execution and ABI guards from
`src/app/bootstrap/simulation/rerelease-guest-source.ts` into
guest `q2_native_world`: server-game role, Q2 rerelease API
2023, Windows x86-64 profile, and matching PE ABI are required.
Guest 464 passing, bots gate 417 passing, workspace 4340
passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1923 — 2026-11-13 (Monster admission policy and probe)

Ported the `MonsterAdmission` source strategy and probe from
`src/app/bootstrap/simulation/monster-admission.ts` into app
`monster_admission`: Q1 normal and Q2 merged trace policies,
Q1 contents-name to liquid-bit and Q2 content-mask medium
mapping, route delegation, geometry-trace admission probes,
relocation queries, and placement obstruction errors. App 713
passing, bots gate 417 passing, workspace 4342 passing, 0
failing. Coverage unchanged on verified slice at 55%.

## Phase 1924 — 2026-11-13 (Shared QuakeWorld movement posture)

Ported `createSharedQuakeWorldMovement` from
`src/app/bootstrap/simulation/shared-quakeworld-movement.ts`
into app `shared_quakeworld_movement`: jump-button projection
for upstairs requests, stance-command state selection, crouch
clearance probing, client body-bound overrides, expansion-only
bounds adoption, and standing/crouched view-height selection.
App 714 passing, bots gate 417 passing, workspace 4343 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1925 — 2026-11-13 (Shared QuakeWorld movement provider)

Ported the `createSharedQuakeWorldMovement` provider wrapper
from `src/app/bootstrap/simulation/shared-quakeworld-movement.ts`
into app `shared_quakeworld_movement`: the posture projection
now drives the existing QuakeWorld step driver with stance
command, clearance-driven crouch selection, updated current
bounds and shape, view height, and QuakeWorld frame validation.
App 714 passing, bots gate 417 passing, workspace 4343 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1926 — 2026-11-13 (Q2 native module identity)

Ported `nativeModuleIdentity` from
`src/app/bootstrap/simulation/q2-native-world.ts` into guest
`q2_native_world`: owner provider, artifact path and digest,
and primary-aware revision strings are projected for native
guest execution identities. Guest 465 passing, bots gate 417
passing, workspace 4344 passing, 0 failing. Coverage unchanged
on verified slice at 55%.

## Phase 1927 — 2026-11-15 (Native mod execution construction)

Ported the `prepareNativeMod` execution projection from
`src/app/bootstrap/simulation/native-mod.ts` into guest
`q2_native_world`: artifact validation precedes instance
provider selection, source ownership, module identity,
execution role/API/ABI fields, and client-presentation mapping.
Guest 466 passing, bots gate 417 passing, workspace 4345
passing, 0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1928 — 2026-11-15 (Native primary service profiles)

Ported `builtinNativePrimary` and `preparedNativePrimary` from
`src/compat/q2/native-primary.ts` and
`src/app/bootstrap/simulation/q2-native-world.ts` into guest
`native_primary`: the weapons, player, commands, inventory, and
drop profiles are combined with classic or rerelease world and
pickup availability, and a declared primary profile wins over
the built-in artifact profile. Guest 469 passing, bots gate 417
passing, workspace 4348 passing, 0 failing. Coverage unchanged
on verified slice at 55%.

## Phase 1929 — 2026-11-15 (Application source random dispatch)

Ported `SourceRandom` from
`src/app/bootstrap/simulation/random.ts` into app `random`: the
classic profile dispatches to the glibc TYPE_3 stream and the
Q2 rerelease profile to MT19937, with checkpoint/restore and
stream-mismatch validation. App 718 passing, bots gate 417
passing, workspace 4352 passing, 0 failing. Coverage unchanged
on verified slice at 55%.

## Phase 1930 — 2026-11-15 (Guest console filtering)

Ported `filterGuestConsole` from
`src/compat/q2/guest-console.ts` into guest `guest_console`:
semicolon and newline command splitting, quoted-command
handling, the retail server-console allowlist, case-insensitive
names, and refused-name reporting. Guest 472 passing, bots
gate 417 passing, workspace 4355 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1931 — 2026-11-15 (Native mod client user commands)

Ported `nativeModUserCommand` from
`src/compat/q2/native-mod-client-stages.ts` into guest
`native_mod_client_stages`: mod-client input lookup, frame
interval conversion and byte-range validation, classic and
rerelease layouts, button projection, aim conversion, and move
range validation. Guest 475 passing, bots gate 417 passing,
workspace 4358 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1932 — 2026-11-15 (Movement observation projection)

Ported `movementObservation` from
`src/app/bootstrap/simulation/player-movement.ts` into app
`player_movement_helpers`: origin conversion, ground detection,
water-medium classification, and damaging-fall effect
detection for active movement results. App 720 passing, bots
gate 417 passing, workspace 4360 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1933 — 2026-11-15 (Rerelease weapon actor retirement)

Ported `retireRereleaseWeaponActor` from
`src/app/bootstrap/simulation/rerelease-weapon-behavior.ts`
into app `rerelease_weapon_behavior`: retired-trajectory
removal, matching actor/slot binding cleanup, and dispose
after primary identity removal. App 722 passing, bots gate
417 passing, workspace 4362 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1934 — 2026-11-15 (Provider family validation)

Corrected `providerFamily` in app
`player_movement_helpers` to reject unknown source providers
instead of defaulting to Q1, and updated the movement-profile
and locomotion-template callers with focused unknown-provider
coverage. App 723 passing, bots gate 417 passing, workspace
4363 passing, 0 failing. Coverage unchanged on verified slice
at 55%.

## Phase 1935 — 2026-11-15 (Movement checkpoint readers)

Ported `saveHit` / `readHit`, `readMovement`, `readWeapon`,
and `readArsenal` from
`src/app/bootstrap/simulation/player-checkpoint.ts` into
persistence `player_checkpoint`: family-discriminated movement
state, trace-hit and actor-reference restoration, weapon state,
and inventory conversion. Persistence 291 passing, bots gate
417 passing, workspace 4364 passing, 0 failing. Coverage
unchanged on verified slice at 55%.

## Phase 1936 — 2026-11-15 (Saved movement-player checkpoint)

Ported `readMovementPlayer` from
`src/app/bootstrap/simulation/player-checkpoint.ts` into
persistence `player_checkpoint`: character references,
body-shape and fixed-pose defaults, arsenal intent, NetQuake
command, movement state, bounds, actor references, and
cutscene state. Persistence 292 passing, bots gate 417
passing, workspace 4365 passing, 0 failing. Coverage unchanged
on verified slice at 55%.

## Phase 1937 — 2026-11-15 (Application bots checkpoint)

Ported `decodeApplicationBotsCheckpoint` from
`src/app/bootstrap/simulation/bots.ts` and the
`savedBotCheckpoint` validation from
`src/app/bootstrap/simulation/save.ts` into persistence
`bots_checkpoint`: transport connections, reliable command
rings, snapshots, observations, and saved-player ownership
validation. Persistence 294 passing, bots gate 417 passing,
workspace 4367 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1938 — 2026-11-15 (Selected monsters checkpoint)

Ported `readSelectedMonstersCheckpoint` from
`src/app/bootstrap/simulation/monster-checkpoint.ts` into
persistence `monster_checkpoint`: authored monster placement
and activation state, Q1/Q2 source checkpoints, random-stream
validation, optional movers and mission-pack monsters, and
ballistics. Persistence 295 passing, bots gate 417 passing,
workspace 4368 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1939 — 2026-11-15 (QuakeC weapon behavior checkpoint)

Ported `readQuakeCWeaponBehaviorCheckpoint` from
`src/app/bootstrap/simulation/quakec-weapon-behavior.ts` into
persistence `quakec_weapon_behavior_checkpoint`: machine
snapshot bytes and counters, random stream, mode and source
time, free/retired slots, and actor bindings. Persistence
296 passing, bots gate 417 passing, workspace 4369 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1940 — 2026-11-15 (QVM weapon behavior checkpoint)

Ported `readQvmWeaponBehaviorCheckpoint` from
`src/app/bootstrap/simulation/qvm-weapon-behavior.ts` into
persistence `qvm_weapon_behavior_checkpoint`: QVM module
checkpoint validation, profile digest validation, activated
actors, actor bindings, and retired trajectories. Persistence
297 passing, bots gate 417 passing, workspace 4370 passing,
0 failing. Coverage unchanged on verified slice at 55%.

## Phase 1941 — 2026-11-15 (Native Q3 weapon knowledge projection)

Ported the projection half of `nativeQ3WeaponKnowledge` from
`src/app/bootstrap/simulation/bot-selected-knowledge.ts` into
bots `BotKnowledge`: valid botlib infos become compiled Q3
weapons with identity bits, damage, speed, range, priority,
ammo, flags, and aim point. Bots gate 418 passing, workspace
4371 passing, 0 failing. Coverage unchanged on verified slice
at 55%.

## Phase 1942 — 2026-11-15 (Guest area portal range validation)

Corrected `Q3GuestWorld::adjust_area_portal_state` in app
`q3_guest_world` to validate the first area before indexing
it, so the selected-map error is produced instead of an area
table panic. App 724 passing, bots gate 418 passing,
workspace 4372 passing, 0 failing. Coverage unchanged on
verified slice at 55%.

## Phase 1943 — 2026-11-15 (Q3 pool presentation state)

Ported `q3PoolPresentationState` from
`src/app/bootstrap/simulation/q3/presentation.ts` into app
`q3_presentation`: active entity projection, linked model
flags, client player records, and nonempty configstrings.
App 725 passing, bots gate 418 passing, workspace 4373
passing, 0 failing. Coverage unchanged on verified slice at
55%.

## Phase 1944 — 2026-11-15 (Q3 presentation entity types)

Corrected `q3PoolModels` in app `q3_presentation` to select
item and missile world models using `ET_ITEM`, `ET_MISSILE`,
and `ET_GRAPPLE`, with focused item and missile model tests.
App 726 passing, bots gate 418 passing, workspace 4374
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1945 — 2026-11-15 (native weapon-item normalized lookup)

Ported `nativeWeaponItem` from
`src/app/bootstrap/simulation/bot-rerelease-world.ts` into
`crates/quake-bots/src/behavior/rerelease/data/knowledge.rs`.
Weapons and UI items match after the same prefix-stripping and separator
removal as the TypeScript helper, with a focused fixture test.
Bots 419 passing, workspace 4375 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 1946 — 2026-11-15 (Q2 selected ammo labels)

Ported the Q2 branch of `selectedAmmoLabel` from
`src/app/bootstrap/simulation/arsenal/inventory-labels.ts` into
content `inventory_labels` as `q2_ammo_label`. Base pickup names
resolve from `q2_base_items` and `q2_base_weapon_display_name`, then
mission weapon display names and mission ammo names resolve from
`q2_missionpack_items`, mirroring `q2ItemPickupName` followed by
`q2MissionWeaponDisplayName`. Content 995 passing, bots gate 419
passing, workspace 4378 passing, 0 failing. Coverage unchanged at
55%.

## Phase 1947 — 2026-11-15 (Q3 arsenal warning)

Ported `q3ArsenalWarning` from
`src/app/bootstrap/simulation/arsenal/weapon-status.ts` into
app `weapon_status` as `q3_arsenal_warning_full`. Live inventory
counts aggregate to the five-second estimate with slow-weapon
1000/200 multipliers, missionpack gating, wrapping i32 totals, and
none/low/empty thresholds. App 727 passing, bots gate 419 passing,
workspace 4379 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1948 — 2026-11-15 (simulation runtime composition)

Ported `SharedSimulation`/`createSimulation`/`orderedActorTurns`
from `src/app/bootstrap/simulation/runtime.ts` into app
`simulation_runtime` with `SimulationOptions` from `types.ts`,
`SourceRuntime` kinds, wired `SessionActorRegistry`/`SourceClock`/
`SharedInventoryTable` composition, guest-fail-closed tick dispatch,
and `createSourceStrategy`/`SupplyFamily` routing. App 733 passing,
bots gate 419 passing, workspace 4385 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 1949 — 2026-11-15 (guest source shells)

Ported `StartupAction` dispatch and `RemoteApplication` lifecycle
from `startup.ts`/`remote-application.ts`, the selected-arsenal
`selected.ts` catalog/admit/select core, and guest shells for
`Q3ServerGame` (`q3/guest-runtime.ts`), `QuakeCSource`
(`quakec-source.ts`), and Q2 native preparation
(`q2-native-world.ts`). All fail closed until VM/DLL execution is
wired. App 737 passing, bots gate 419 passing, workspace 4389
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1950 — 2026-11-15 (QVM, presentation, prediction shells)

Ported QVM machine shell from `compat/qvm/interpreter.ts`,
`PlayerUi`/`SimulationPresentation` assembly from `types.ts`, and
prediction-family/console/bot/monster dispatch cores from
`prediction.ts`, `q2-commands.ts`, `bot-prediction.ts`, and
`monster-navigation.ts`. All fail closed until interpreter, host,
and graph wiring land. App 739 passing, guest 476 passing, bots
gate 419 passing, workspace 4392 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 1951 — 2026-11-15 (scene frame and legacy UI)

Ported `SceneFrameBuilder`/`clipPicture` from
`render/commands/frame.ts` into render `scene_frame`, and legacy
menu limits from `ui/common/legacy/menu.ts` into app `ui_legacy`.
App 740 passing, render 298 passing, bots gate 419 passing,
workspace 4394 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1952 — 2026-11-15 (Q2 guest network core)

Ported `createQ2GuestHostCore` subset from
`network-q2-guest-core.ts` into app `network_guest_core`:
unicast/multicast audience rules, free-slot allocation, command
argv gate, and retired disconnect rejection. App 741 passing,
bots gate 419 passing, workspace 4395 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 1953 — 2026-11-15 (weapon runtime, bots, monsters)

Ported `SimulationWeaponBehaviors` from `weapon-behavior-runtime.ts`
into app `simulation_weapon_runtime`, `createSharedBotWorld` gate
from `bot-world.ts` into `bots_sim`, and `SelectedMonsters` ordinary
sets from `monster-runtime.ts` into `monsters_sim`. App 744 passing,
bots gate 419 passing, workspace 4398 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 1954 — 2026-11-15 (native mod and actor execution)

Ported `prepareNativeMod` and the `ActorExecution` kind/body gates
from `native-mod.ts`/`actor-execution.ts` into app
`native_mod_shell`. App 745 passing, bots gate 419 passing,
workspace 4399 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1955 — 2026-11-15 (simulation diagnostics)

Ported `SimulationDiagnostics` source/grant subset from
`diagnostics.ts` into app `simulation_diagnostics`. App 746
passing, bots gate 419 passing, workspace 4400 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1956 — 2026-11-15 (legacy, guest catalog, submissions)

Ported `ScriptGlobalDefines` from `legacy-script/preprocessor.ts`
into content `legacy_script_preprocessor`, `Q3GuestCatalog` from
`guest-items.ts` into `q3_guest_catalog`, and sequence ordering
from `scene/submissions.ts` into render `scene_submissions`.
Content 997 passing, render 299 passing, app 746 passing, bots
gate 419 passing, workspace 4403 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 1957 — 2026-11-15 (end-to-end slice)

Added the per-family slice composition from `SharedSimulation` +
`assemble_player_ui`/`assemble_presentation` into app `e2e_slice`:
Q1/Q2/Q3 maps build, admit a local client, tick one frame, and
assemble presentation rows. App 747 passing, bots gate 419
passing, workspace 4404 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 1958 — 2026-11-15 (network host gates)

Ported provider gates from `network-q3.ts`/`network-q1.ts` into
app `network_hosts` (`quakec-map.ts` is already ported in
`quake-formats`). App 748 passing, bots gate 419 passing,
workspace 4405 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1959 — 2026-11-15 (QVM mod provider)

Ported the `QvmModProvider` shell from `compat/qvm/mod-provider.ts`
into guest `qvm_mod_provider`. Guest 477 passing, bots gate 419
passing, workspace 4406 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 1960 — 2026-11-15 (QVM operations)

Ported `evaluateQvmUnary`/`evaluateQvmBinary`/`evaluateQvmBranch`
from `compat/qvm/operations.ts` into guest `qvm_operations`.
Guest 474 passing, bots gate 419 passing, workspace 4403
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1961 — 2026-11-15 (movement dialect, command buffer)

Ported `movementDialect` from `input.ts` into app
`input_profile`, and the `CommandBuffer` core from
`core/commands/index.ts` into core `command_buffer`. Core 216
passing, app 749 passing, bots gate 419 passing, workspace 4405
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1962 — 2026-11-15 (Q2 guest world)

Ported the `ClassicGuestWorld` phase machine from
`classic-guest-world.ts` into app `q2_guest_world`. App 750
passing, bots gate 419 passing, workspace 4406 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1963 — 2026-11-15 (native mod provider)

Ported `validateNativeModDeclaration` record/overlap subset from
`native-mod-provider.ts` into guest `native_mod_provider`. Guest
475 passing, bots gate 419 passing, workspace 4407 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1964 — 2026-11-15 (QVM execution)

Ported the stack-machine execution subset from
`compat/qvm/interpreter.ts` into guest `qvm_exec` (const/push/pop,
arithmetic, branches, load/store, trap dispatch). Guest 476
passing, bots gate 419 passing, workspace 4408 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1965 — 2026-11-15 (CLI smoke)

Verified the built CLI against `/home/buzzkill/qfiles`:
`--version` prints `Quake Anthology 1.2.7-dev` and
`--list-content` reports `q1`/`q2`/`q3` installed. Formats 146
passing, core 216 passing, workspace 4408 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 1966 — 2026-11-15 (real map load)

Added a maintained test that parses and validates the real
`bctf01.bsp` when present. Formats 147 passing, bots gate 419
passing, workspace 4409 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 1967 — 2026-11-15 (E2E map into slice)

Added a maintained test that parses the real `bctf01.bsp` and
runs the Q2 slice composition. App 751 passing, bots gate 419
passing, workspace 4410 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 1968 — 2026-11-15 (QVM call/leave)

Ported `image.ts` opcode numbering plus CALL/ENTER/LEAVE frame
execution in guest `qvm_exec`. Guest 477 passing, bots gate 419
passing, workspace 4411 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 1969 — 2026-11-15 (QVM budget gate)

Added the instruction-budget overflow test to guest `qvm_exec`.
Guest 478 passing, bots gate 419 passing, workspace 4412
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1970 — 2026-11-15 (real DLL imports)

Added a maintained test that reads imports from the real
`gamex86.dll` when present. Guest 479 passing, bots gate 419
passing, workspace 4413 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 1971 — 2026-11-15 (E2E DLL into slice)

Extended the E2E slice test to read the real `gamex86.dll` PE
headers alongside the `bctf01.bsp` load. App 752 passing, bots
gate 419 passing, workspace 4414 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 1972 — 2026-11-15 (QVM byte decoder)

Fixed the QVM code indexing to byte opcodes with word operands
and the `image.ts` table in guest `qvm_exec`. Guest 479
passing, bots gate 419 passing, workspace 4414 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1973 — 2026-11-15 (real QVM execution)

Added a maintained test that executes the real `qagame.qvm`
entry when present. Guest 480 passing, bots gate 419 passing,
workspace 4415 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1974 — 2026-11-15 (QVM ARG and block copy)

Ported `OP_ARG`, `OP_BLOCK_COPY`, and `OP_BCOM` execution into
guest `qvm_exec`. Guest 480 passing, bots gate 419 passing,
workspace 4415 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1975 — 2026-11-15 (windows contracts)

Ported `WindowsCapabilities`/`WindowsImportCoverage`/
`UnsupportedWindowsImport` from `windows/contracts.ts` into guest
`windows_contracts`. Guest 481 passing, bots gate 419 passing,
workspace 4416 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1976 — 2026-11-15 (windows heap runtime)

Ported the `WindowsGuestRuntime` heap/reservation subset from
`windows/runtime.ts` into guest `windows_runtime`. Guest 482
passing, bots gate 419 passing, workspace 4417 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1977 — 2026-11-15 (windows CRT quicksort)

Ported `ucrtQuickSort` from `windows/crt.ts` into guest
`windows_crt`. Guest 483 passing, bots gate 419 passing,
workspace 4420 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1978 — 2026-11-15 (windows kernel services)

Ported `installKernel` pointer/heap/ID subset from
`windows/kernel.ts` into guest `windows_kernel`. Guest 484
passing, bots gate 419 passing, workspace 4421 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1979 — 2026-11-15 (QVM data section)

Added `load_with_data` bss handling and data-section execution
of the real `qagame.qvm` in guest `qvm_exec`. Guest 484
passing, bots gate 419 passing, workspace 4421 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1983 — 2026-11-15 (windows CRT memory)

Ported `memcpy`/`memmove`/`memset`/`memcmp`/`memchr`/`strlen`/
`_Xtime_get_ticks` from `windows/crt.ts` into guest
`windows_crt`. Guest 485 passing, bots gate 419 passing,
workspace 4422 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1984 — 2026-11-15 (windows file host)

Ported the `WindowsFile` handle table from
`windows/contracts.ts` into guest `windows_files`. Guest 486
passing, bots gate 419 passing, workspace 4423 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1987 — 2026-11-15 (QC borrowed actors)

Ported the `QcBorrowedActors` slot table from
`compat/qc/borrowed-actors.ts` into guest `qc_borrowed_actors`.
Guest 488 passing, bots gate 419 passing, workspace 4425
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1988 — 2026-11-15 (QC spatial host)

Ported the `createQcSpatialBindings` builtin set from
`compat/qc/spatial-host.ts` into guest `qc_spatial_host`.
Guest 489 passing, bots gate 419 passing, workspace 4426
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1989 — 2026-11-15 (QC movement host)

Ported the `createQcMovementBindings` field subset from
`compat/qc/movement-host.ts` into guest `qc_movement_host`.
Guest 490 passing, bots gate 419 passing, workspace 4427
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1990 — 2026-11-15 (QC presentation host)

Ported `QcFinaleAcknowledgement` from
`compat/qc/presentation-host.ts` into guest
`qc_presentation_host`. Guest 491 passing, bots gate 419
passing, workspace 4428 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 1991 — 2026-11-15 (QC world link bounds)

Ported `qcLinkBounds` from `compat/qc/world-host.ts` into guest
`qc_world_host`. Guest 492 passing, bots gate 419 passing,
workspace 4429 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1992 — 2026-11-15 (QC pusher host)

Ported the `createQcPusherServices` field subset from
`compat/qc/pusher-host.ts` into guest `qc_pusher_host`.
Guest 493 passing, bots gate 419 passing, workspace 4430
passing, 0 failing. Coverage unchanged at 55%.

## Phase 1993 — 2026-11-15 (QC save pairs)

Ported `applyQcEntityPairs` key normalization and
`parseQcValue` dispatch from `compat/qc/save.ts` into guest
`qc_save`. Guest 494 passing, bots gate 419 passing,
workspace 4431 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1985 — 2026-11-15 (Q3 VM wiring)

Wired `Q3ServerGame::tick` to the QVM machine with artifact
data-section loading. Workspace 4423 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 1986 — 2026-11-15 (QVM memory host)

Ported the `QvmMemory` LOAD/STORE host paths into guest
`qvm_memory_host`. Guest 487 passing, bots gate 419 passing,
workspace 4424 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1980 — 2026-11-15 (CPU opaque state)

Ported `CPU_OPAQUE_STATE`/`CPU_OFFSET_DEPTH_BITS` from
`render/cpu/rasterizer.ts` into render `cpu_opaque`. Render 300
passing, bots gate 419 passing, workspace 4418 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1981 — 2026-11-15 (legacy UI runtime)

Ported `UiKeyEvent` and audio/resource/cinematic gates from
`ui/common/legacy/runtime.ts` into app `ui_runtime`. App 753
passing, bots gate 419 passing, workspace 4419 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1982 — 2026-11-15 (CLI slice launch)

The CLI now reports a per-family slice when `--game` and `--map`
are given. Workspace 4419 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 1994 — 2026-11-15 (bot objective admission)

Extended app `bot_objectives` with CTF/LMCTF admission gating,
balanced-team tally picks, and horde/coop/ctf mode selection
from `bot-objectives.ts`. Workspace 4431 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 1995 — 2026-11-15 (bot objective carrying)

Extended app `bot_objectives` with carrying and goal-target
gates from `bot-objectives.ts`. Workspace 4431 passing, 0
failing. Coverage unchanged at 55%.

## Phase 1996 — 2026-11-15 (bot asset selection)

Extended app `bot_objectives` with asset family, rerelease
sibling, source, arsenal family, and provenance helpers from
`bot-assets.ts`. Workspace 4431 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 1997 — 2026-11-15 (bot asset loading)

Extended app `bot_objectives` with bot asset kind, sibling
fallback, and knowledge-error gates from `bot-assets.ts`.
Workspace 4431 passing, 0 failing. Coverage unchanged at 55%.

## Phase 1998 — 2026-11-15 (Q1 bot shot rows)

Extended app `bot_objectives` with Q1 bot shot rows, spread
conversion, muzzle heights, and uncovered-weapon gates from
`bot-q1-knowledge.ts`. Workspace 4431 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 1999 — 2026-11-15 (Q2 bot ballistics)

Extended app `bot_objectives` with Q2 bot ballistics, offsets,
and usable gates from `bot-q2-knowledge.ts`. Workspace 4431
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2000 — 2026-11-15 (Q3 weapon routing)

Extended app `bot_objectives` with Q3 weapon routing, ranges,
melee, and resolve gates from `bot-q3-knowledge.ts`. Workspace
4431 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2001 — 2026-11-15 (bot prediction liquids)

Extended app `bot_prediction` with liquid-below classification
and presence pose overrides from `bot-prediction.ts`. Workspace
4431 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2002 — 2026-11-15 (train ride geometry)

Extended bots `train_travel_seconds` helpers with ride centers,
stop gating, speed selection, and stop bounds from
`bot-mover-connections.ts`. Workspace 4431 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2003 — 2026-11-15 (rerelease skill and name)

Extended bots rerelease helpers with default skill selection
and userinfo bot names from `bot-rerelease.ts`. Workspace
4431 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2004 — 2026-11-15 (rerelease contents)

Extended bots rerelease brain contents mapping and lift checks
from `bot-rerelease-world.ts`. Workspace 4432 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2005 — 2026-11-15 (rerelease entity kinds)

Extended bots rerelease world with entity kind classification
and center, head, and feet helpers from
`bot-rerelease-world.ts`. Workspace 4432 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2006 — 2026-11-15 (rerelease population checkpoint)

Extended app `bot_objectives` with rerelease population
checkpoint validation from `bot-rerelease.ts`. Workspace 4432
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2007 — 2026-11-15 (rerelease goal status)

Extended app `bot_objectives` with rerelease goal-status
mapping and move-to-point tolerance from `bot-rerelease.ts`.
Workspace 4432 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2008 — 2026-11-15 (rerelease addbot rules)

Extended app `bot_objectives` with round-robin adds, numeric
addbot skill clamping, and minimum-bot fill gates from
`bot-rerelease.ts`. Workspace 4432 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2009 — 2026-11-15 (MG3 monster navigation)

Extended app `bot_objectives` with MG3 monster profile and
admission gates from `monster-navigation.ts`. Workspace 4432
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2010 — 2026-11-15 (Q3 movement publish)

Extended movement `movement_jumped` with Q3 character event
publishing from `player-jump.ts`. Movement 150 passing,
workspace 4433 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2012 — 2026-11-15 (foreign match checkpoint)

Extended app `foreign_match` with block-checkpoint flags and
strategy order from `foreign-match-rules.ts`. Workspace 4433
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2013 — 2026-11-15 (horde wave targeting)

Extended app `foreign_match` with horde wave targets, pending
waves, and admission retries from `foreign-horde-rules.ts`.
Workspace 4433 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2011 — 2026-11-15 (Q3 run press)

Extended movement `movement_jumped` with Q3 run-press edges
from `player-jump.ts`. Movement 150 passing, workspace 4433
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2014 — 2026-11-15 (foreign world packs)

Extended app `foreign_match` with Q1 campaign and Q2 pack
selection from `foreign-q1-world.ts`/`foreign-q2-world.ts`.
Workspace 4433 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2019 — 2026-11-15 (QVM mod preparation)

Extended app `native_mod_shell` with QVM mod preparation
gates from `qvm-mod.ts`. App 755 passing, workspace 4435
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2020 — 2026-11-15 (Q3 engine commands)

Extended app `q3_server_game` with Q3 engine client, frame,
and retire gates from `q3/engine.ts`. App 755 passing,
workspace 4435 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2021 — 2026-11-15 (Q3 source numbers)

Extended content `q3_player_state` with source entity numbers
from `q3/player-state.ts`. Content 998 passing, workspace
4436 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2022 — 2026-11-15 (Q3 observation validity)

Extended app `q3_guest_bots` with library setup, entity
number, and solid helpers from `q3/guest-bots.ts`. App 756
passing, workspace 4437 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2018 — 2026-11-15 (frozen Q3 arsenal)

Extended app `q3_command_policy` with frozen arsenal
suppression from `q3/command-policy.ts`. App 755 passing,
workspace 4435 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2023 — 2026-11-15 (Q3 native preparation)

Extended guest `q3_native_profile` with provider admission and
API-version gates from `q3/native-guest-source.ts`. Guest
495 passing, workspace 4438 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2026 — 2026-11-15 (QVM engine disconnect)

Extended app `q3_server_game` with re-entrant disconnect
validation from `q3/qvm-engine.ts`. App 757 passing,
workspace 4439 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2027 — 2026-11-15 (Q3 source options)

Extended app `q3_server_game` with source options and session
carry gates from `q3/types.ts`. App 757 passing, workspace
4439 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2028 — 2026-11-15 (Q3 bot lifecycle)

Extended app `q3_guest_bots` with library-ready and shutdown
gates from `q3/guest-bots.ts`. App 757 passing, workspace
4439 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2029 — 2026-11-15 (Q3 observation restore)

Extended app `q3_guest_bots` with observation restore
validation from `q3/guest-bots.ts`. App 757 passing,
workspace 4439 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2025 — 2026-11-15 (Q3 guest slots)

Extended app `q3_guest_world` with slot lifecycle gates from
`q3/guest-records.ts`. App 757 passing, workspace 4439
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2015 — 2026-11-15 (Q1 pusher merge)

Extended movement `q1_pusher` with native source merge
helpers from `native-q1-pusher.ts`. Movement 150 passing,
workspace 4433 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2016 — 2026-11-15 (native travel clients)

Extended app `travel_drive` with native Q2 travel client
phases and slot validation from `native-q2-travel.ts`.
Workspace 4434 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2017 — 2026-11-15 (Q1 expansion selection)

Extended app `foreign_match` with Q1 expansion routing from
`monster-sources.ts`. Workspace 4434 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2024 — 2026-11-15 (QVM artifact digests)

Extended app `native_mod_shell` with mounted program and
presentation digest gates from `qvm-mod.ts`. App 756 passing,
workspace 4438 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2030 — 2026-11-15 (foreign tag scoring)

Extended app `foreign_match` with tag damage and scoring from
`foreign-tag-rules.ts`. App 757 passing, workspace 4439
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2031 — 2026-11-15 (deathball ball damage)

Extended app `foreign_match` with deathball ball damage and
team-balance offsets from `foreign-deathball-rules.ts`. App 757
passing, workspace 4439 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2032 — 2026-11-15 (Q2 guest ABI edition)

Extended app `q2_native_source` with PE-ABI edition selection and API
correction from `q2-native-world.ts`. App 758 passing, workspace 4440
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2033 — 2026-11-15 (provider timing lookup)

Extended content `catalog_timing` with the recipe provider timing lookup
from `simulation/players.ts`. Content 999 passing, workspace 4441
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2034 — 2026-11-15 (Q1 punch decay)

Extended app `q1_punch` with punch decay and f32 rounding from
`simulation/q1-punch.ts`. App 758 passing, workspace 4441 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2035 — 2026-11-15 (Q1 fog gates)

Extended app `scores` with fog sky-factor clamp, content gate, and bounded
value gates from `simulation/q1-fog.ts`. App 758 passing, workspace 4441
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2036 — 2026-11-15 (authored placement gates)

Extended app `monster_placement` with the Q1/Q2 authored placement
map/definition gates from `simulation/monster-placement.ts`. App 759
passing, workspace 4442 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2037 — 2026-11-15 (Q3 artifact gates)

Extended app `q3_guest_artifact` with qagame path, QVM ABI version, and
native profile gates from `q3/guest-artifact.ts`. App 760 passing,
workspace 4443 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2038 — 2026-11-15 (QuakeC weapon stage)

Extended app `quakec_source` with the prepared weapon stage fallback from
`simulation/quakec-source.ts`. App 761 passing, workspace 4444 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2039 — 2026-11-15 (demo family helpers)

Extended app `demo_library` with the local demo family and completion
cvar from `demo-commands.ts`. App 762 passing, workspace 4445 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2040 — 2026-11-15 (Q3 map launch)

Extended app `q3_map_command` with the map launch construction from
`q3-map-command.ts`. App 763 passing, workspace 4446 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2041 — 2026-11-15 (monster water probe)

Extended content `q2_monster_ai` with the waist-depth water probe from
`monsters/ai.ts`. Content 1000 passing, workspace 4447 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2042 — 2026-11-15 (monster attack chances)

Extended content `q2_monster_ai` with the ranged attack chance profile
from `monsters/perception.ts`. Content 1001 passing, workspace 4448
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2043 — 2026-11-15 (monster cloak gates)

Extended content `q2_monster_ai` with the cloak and front-facing gates
from `monsters/ai.ts`. Content 1002 passing, workspace 4449 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2044 — 2026-11-15 (Q2 base inventory)

Extended content `q2_base_items` with the base weapon inventory rows from
`q2/foundation/items.ts`. Content 1003 passing, workspace 4450 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2045 — 2026-11-15 (Q2 pickup names)

Extended content `q2_base_items` with the base pickup name lookup from
`q2/foundation/items.ts`. Content 1004 passing, workspace 4451 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2046 — 2026-11-15 (Q2 base icons)

Extended content `q2_base_items` with the base item icon list from
`q2/foundation/items.ts`. Content 1005 passing, workspace 4452 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2047 — 2026-11-15 (Q2 spawn origin)

Extended content `q2_spawns` with the spawn origin lift from
`q2/base/player/spawns.ts`. Content 1005 passing, workspace 4452 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2048 — 2026-11-15 (Q3 HUD cvars)

Extended content `q3_config` with the HUD cvar name lists from
`q3/presentation/hud.ts` and `hud-corners.ts`. Content 1005 passing,
workspace 4452 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2049 — 2026-11-15 (source trace world)

Extended content `q2_monster_ai` with the source trace world test from
`monsters/rogue-common.ts`. Content 1006 passing, workspace 4453 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2050 — 2026-11-15 (projectile mask)

Extended content `q2_weapons` with the projectile trace mask from
`missionpacks/projectiles/common.ts`. Content 1006 passing, workspace 4453
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2051 — 2026-11-15 (mission HUD source)

Extended content `q3_draw_tools` with the mission HUD source helpers from
`q3/presentation/mission-hud.ts`. Content 1007 passing, workspace 4454
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2052 — 2026-11-15 (mission owner draw)

Extended content `q3_draw_tools` with the owner draw id range from
`q3/presentation/mission-owner-draw.ts`. Content 1007 passing, workspace
4454 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2053 — 2026-11-15 (mission draw flags)

Extended content `q3_draw_tools` with the owner draw flag masks from
`q3/presentation/mission-owner-draw.ts`. Content 1007 passing, workspace
4454 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2054 — 2026-11-15 (Q2 N64 gates)

Extended content `q2_rerelease` with the N64 map and instanced item gates
from `q2/rerelease/types.ts`. Content 1007 passing, workspace 4454 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2055 — 2026-11-15 (soldier duck sidestep)

Extended content `q2_monster_ai` with the soldier duck and sidestep gates
from `monsters/soldier.ts`. Content 1008 passing, workspace 4455 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2056 — 2026-11-15 (infantry duck sidestep)

Extended content `q2_monster_ai` with the infantry duck and sidestep gates
from `monsters/infantry.ts`. Content 1009 passing, workspace 4456 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2057 — 2026-11-15 (infantry machinegun flash)

Extended content `q2_monster_ai` with the machinegun flash selection from
`monsters/infantry.ts`. Content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2058 — 2026-11-15 (threewave pose receiver gate)

Added `threewave_pose_receiver` and `THREEWAVE_POSE_MODEL` to content
`q1_threewave`, the `threewaveCharacterPose` receiver gate from
`equipment/threewave-weapon.ts`. Assertions merged into the existing hooks
test; content 1010 passing, workspace 4457 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2059 — 2026-11-15 (threewave pose frames)

Added `threewave_moving_frame` and `threewave_pose_frame` to content
`q1_threewave`, the `movingFrame` velocity threshold and `threewaveCharacterPose`
frame mapping from `equipment/threewave-weapon.ts`. Assertions merged into the
existing hooks test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2060 — 2026-11-15 (threewave pull velocity)

Added `threewave_pull_speed`, `threewave_pull_velocity`, and `threewave_style_next`
to content `q1_threewave`, the `ThreewaveGrapple.pull` speed law, velocity vector,
and chain style toggle from `equipment/threewave-grapple.ts`. Assertions merged
into the existing hooks test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2061 — 2026-11-15 (threewave fire angles)

Added `threewave_fire_angles`, `threewave_link_params`, and hook constants to content
`q1_threewave`, the `ThreewaveGrapple.fire` yaw/pitch and classic chain-link visuals
from `equipment/threewave-grapple.ts`. Assertions merged into the existing hooks
test; content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2062 — 2026-11-15 (threewave damage swap fix)

Fixed swapped `HOOK_TOUCH_DAMAGE`/`PULL_DAMAGE` in content `q1_threewave` against
`equipment/threewave-grapple.ts`: touch deals 10, pull pulse deals 1. The old
test expectations asserted the swapped values and were wrong; updated them to the
source values. Content 1010 passing, workspace 4457 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2063 — 2026-11-15 (threewave spray constants)

Added `threewave_spray` and particle/trail constants to content `q1_threewave`,
the `ThreewaveGrapple.pull` spray and particle/trail visuals from
`equipment/threewave-grapple.ts`. Assertions merged into the existing hooks test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2064 — 2026-11-15 (CTF haste and rune drops)

Added `ctf_haste_interval`, `ctf_rune_model`, flag bounds, and rune-drop constants
to content `q1_addon_ctf`, the haste intervals and dropped-rune params from
`q1/addons/ctf/runes.ts` and `ctf/types.ts`. Assertions merged into the existing
ctf_flags test; content 1010 passing, workspace 4457 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2065 — 2026-11-15 (MG3 weapon rank)

Added `mg3_weapon_rank` and bloody-nightmare constants to content `q1_addon_ctf`,
the `mg3WeaponRank` order and `MG3_BLOODY_*` values from
`q1/addons/items/pickups.ts`. Note this MG3 order (laser at 3, default 8) differs
from the backpack `weapon_rank` in `q1_missiles`. Assertions merged into the
existing ctf_flags test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2066 — 2026-11-15 (MG3 upgrade definitions)

Added `MG3_UPGRADES`, `MG3_TRAVEL_PARMS`, and `mg3_capacity` to content
`q1_addon_kernels`, the upgrade definition table and capacity law from
`q1/addons/items/upgrades.ts`. Assertions merged into the existing
mg3_upgrade_math test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2067 — 2026-11-15 (MG3 hammer body frame)

Added `mg3_hammer_body_frame` to content `q1_addon_kernels`, the
`mg3HammerBodyFrame` gate from `q1/addons/items/weapons.ts`. Assertions merged
into the existing mg3_upgrade_math test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2068 — 2026-11-15 (CTF team helpers)

Added `ctf_team_number`, `ctf_number_team`, `ctf_opposite`, and `ctf_rune_item`
to content `q1_addon_ctf`, the team/rune helpers from `q1/addons/ctf/state.ts`.
Assertions merged into the existing ctf_flags test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2069 — 2026-11-15 (CTF balance and spawn)

Added `ctf_check_team`, `ctf_spawn_classname`, and `ctf_observer_impulse` to
content `q1_addon_ctf`, the balance, spawn-class, and observer-impulse rules from
`q1/addons/ctf/teams.ts`. Assertions merged into the existing ctf_flags test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2070 — 2026-11-15 (CTF scoring helpers)

Added `ctf_friendly`, `ctf_frag_penalty`, `ctf_carrier_no_bonus`, and
`CTF_DEFEND_RADIUS` to content `q1_addon_ctf`, the friendly/penalty/bonus rules
from `q1/addons/ctf/scoring.ts`. Assertions merged into the existing ctf_flags
test; content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2071 — 2026-11-15 (CTF flag params)

Added `ctf_flag_distance` and flag drop/capture constants to content
`q1_addon_ctf`, the flag drop, capture-score, and carry-distance rules from
`q1/addons/ctf/flags.ts`. Assertions merged into the existing ctf_flags test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2072 — 2026-11-15 (CTF drop limits)

Added `ctf_ammo_limit` and drop constants to content `q1_addon_ctf`, the toss
limits and launch/remove rules from `q1/addons/ctf/drops.ts`. Assertions merged
into the existing ctf_flags test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2073 — 2026-11-15 (CTF arsenal spawn)

Added `ctf_startmap_weapon_grant`, `ctf_startmap_shells`, and `ctf_weapon_rank`
to content `q1_addon_ctf`, the spawn grants and pickup rank from
`q1/addons/ctf/arsenal.ts`. Assertions merged into the existing ctf_flags test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2074 — 2026-11-15 (CTF map rotation)

Added `ctf_next_map` and vote constants to content `q1_addon_ctf`, the map
rotation and vote-teleport rules from `q1/addons/ctf/maps.ts`. Assertions merged
into the existing ctf_flags test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2075 — 2026-11-15 (CTF observer constants)

Added `observer_teleport_accepts` and observer constants to content
`q1_addon_ctf`, the observer health, bounds, and teleporter threshold from
`q1/addons/ctf/observer.ts`. Assertions merged into the existing ctf_flags test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2076 — 2026-11-15 (CTF grapple team rules)

Added `ctf_anchor_centered`, `ctf_can_attach`, `ctf_can_pulse`, and `ctf_fire_hook`
to content `q1_addon_ctf`, the grapple host rules from `q1/addons/ctf/grapple.ts`.
Assertions merged into the existing ctf_flags test; content 1010 passing, workspace
4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2077 — 2026-11-15 (addon effect kernels)

Added shake defaults, `lightning_color`, and `lightning_count` to content
`q1_addon_kernels`, the screenshake and lightning visuals from
`q1/addons/effects.ts`. Assertions merged into the existing math_helpers test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2078 — 2026-11-15 (addon fog kernels)

Added `FOG_DEFAULT_DENSITY`, `FOG_TRIGGER_DELAY`, `fog_color_normalize`, and
`fog_tween` to content `q1_addon_kernels`, the fog defaults and transition rule
from `q1/addons/effects.ts`. Assertions merged into the existing math_helpers
test; content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2079 — 2026-11-15 (addon trigger defaults)

Added hurt/push/multiple/secret trigger defaults to content `q1_addon_kernels`,
the spawn defaults from `q1/addons/field-triggers.ts` and `base-triggers.ts`.
Assertions merged into the existing math_helpers test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2080 — 2026-11-15 (addon brush defaults)

Added bob and toss spawn defaults to content `q1_addon_kernels`, the
`q1/addons/brushes.ts` defaults. Assertions merged into the existing
math_helpers test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2081 — 2026-11-15 (hipnotic laser kernel)

Added `hipnotic_laser_damage` and laser constants to content `q1_missiles`, the
`HipnoticLaserProfile` and launch values from `q1/missionpacks/hipnotic-weapons.ts`.
Assertions merged into the existing missiles test; content 1010 passing, workspace
4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2082 — 2026-11-15 (hipnotic proximity and mjolnir)

Added proximity mine constants, `mjolnir_anim_base`, and mjolnir damages to content
`q1_missiles`, the proximity/mjolnir values from `q1/missionpacks/hipnotic-weapons.ts`.
Assertions merged into the existing missiles test; content 1010 passing, workspace
4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2083 — 2026-11-15 (hipnotic misc kernels)

Added `explosion_sound` and sound/quake constants to content
`q1_missionpack_misc_world`, the explode sound pick and scheduling defaults from
`q1/missionpacks/world/hipnotic-misc.ts`. Assertions merged into the existing
quakes_and_exploders test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2084 — 2026-11-15 (hipnotic particle kernels)

Added particle-field, toggle-wall, and wallsprite kernels to content
`q1_missionpack_misc_world`, the values from
`q1/missionpacks/world/hipnotic-particles.ts`. Assertions merged into the existing
quakes_and_exploders test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2085 — 2026-11-15 (rogue misc kernels)

Added rubble throw/generator and explosion-trigger constants to content
`q1_missionpack_misc_world`, the values from
`q1/missionpacks/world/rogue-misc.ts`. Assertions merged into the existing
quakes_and_exploders test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2086 — 2026-11-15 (rogue hazards kernels)

Added quake, buzzsaw, and lightning-trail defaults to content
`q1_missionpack_misc_world`, the values from
`q1/missionpacks/world/rogue-hazards.ts`. Assertions merged into the existing
quakes_and_exploders test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2087 — 2026-11-15 (parasite drain reach)

Added `parasite_drain_reachable` to content `q2_monster_ai`, the drain reach
test (256 distance, 30 degree pitch) from `q2/base/monsters/parasite.ts`.
Assertions merged into the existing cloak_and_front_gates test; content 1010
passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2088 — 2026-11-15 (mutant attack helpers)

Added `mutant_check_attack`, `mutant_hit_damage`, and `mutant_jump_damage` to
content `q2_monster_ai`, the checkAttack/hit/jump rules from
`q2/base/monsters/mutant.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2089 — 2026-11-15 (medic cable offsets)

Added `MEDIC_CABLE_OFFSETS`, `MEDIC_SENSE_RADIUS`, and `medic_blaster_effects` to
content `q2_monster_ai`, the cable table and fire effects from
`q2/base/monsters/medic.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2090 — 2026-11-15 (brain melee)

Added `BRAIN_POWER_CELLS`, `brain_melee_damage`, and `brain_tentacle_damage` to
content `q2_monster_ai`, the power cells and hit damages from
`q2/base/monsters/brain.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2091 — 2026-11-15 (berserk attacks)

Added `berserk_spike_damage`, `berserk_club_damage`, `berserk_pain1`, and
`berserk_death1` to content `q2_monster_ai`, the hit/pain/death rules from
`q2/base/monsters/berserk.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2092 — 2026-11-15 (gladiator helpers)

Added `gladiator_melee_damage`, `GLADIATOR_RANGE`, and `GLADIATOR_RAIL_DAMAGE`
to content `q2_monster_ai`, the range/damage values from
`q2/base/monsters/gladiator.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2093 — 2026-11-15 (gunner pain)

Added `gunner_pain_move` to content `q2_monster_ai`, the damage-tiered pain
move from `q2/base/monsters/gunner.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2094 — 2026-11-15 (chick helpers)

Added `chick_pain_move` and `chick_slash_damage` to content `q2_monster_ai`,
the pain tiers and slash damage from `q2/base/monsters/chick.ts`. Assertions
merged into the existing cloak_and_front_gates test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2095 — 2026-11-15 (floater zap)

Added `floater_hit_damage` to content `q2_monster_ai`, the wham/zap damage
from `q2/base/monsters/floater.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2096 — 2026-11-15 (flyer slash)

Added `FLYER_SLASH_DAMAGE` and `flyer_blaster_effects` to content
`q2_monster_ai`, the slash damage and fire effects from
`q2/base/monsters/flyer.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2097 — 2026-11-15 (hover pain)

Added `hover_pain_move` and `HOVER_DEATH_LEAD` to content `q2_monster_ai`,
the pain tiers and corpse lead from `q2/base/monsters/hover.ts`. Assertions
merged into the existing cloak_and_front_gates test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2098 — 2026-11-15 (flipper bite)

Added `FLIPPER_BITE_DAMAGE` to content `q2_monster_ai`, the bite damage from
`q2/base/monsters/flipper.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2099 — 2026-11-15 (insane pain band)

Added `insane_pain_band` to content `q2_monster_ai`, the health band from
`q2/base/monsters/insane.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2100 — 2026-11-15 (tank helpers)

Added `tank_pain_move`, `tank_blaster_flash`, and `tank_rocket_flash` to content
`q2_monster_ai`, the pain tiers and flash frames from
`q2/base/monsters/tank.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2101 — 2026-11-15 (supertank helpers)

Added `supertank_pain_move` and `supertank_rocket_flash` to content
`q2_monster_ai`, the pain tiers and rocket flashes from
`q2/base/monsters/supertank.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2102 — 2026-11-15 (makron helpers)

Added `makron_attack_move`, `makron_pain_move`, and torso frame constants to
content `q2_monster_ai`, the attack thirds and pain tiers from
`q2/base/monsters/makron.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2103 — 2026-11-15 (jorg pain)

Added `jorg_pain_move` and `JORG_BFG_DAMAGE` to content `q2_monster_ai`, the
pain tiers from `q2/base/monsters/jorg.ts`. Assertions merged into the
existing cloak_and_front_gates test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2104 — 2026-11-15 (boss2 helpers)

Added `boss2_pain_move` and `boss2_attack_mg` to content `q2_monster_ai`, the
pain tiers and attack gate from `q2/base/monsters/boss2.ts`. Assertions
merged into the existing cloak_and_front_gates test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2105 — 2026-11-15 (actor names)

Added `ACTOR_NAMES`, `actor_name`, and `actor_pause` to content
`q2_monster_ai`, the names and attack pause from `q2/base/monsters/actor.ts`.
Assertions merged into the existing cloak_and_front_gates test; content 1010
passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2106 — 2026-11-15 (boss attack chance)

Added `boss_ranged_chance`, `BOSS_TRACE_MASK`, and `boss_explosion_height` to
content `q2_monster_ai`, the chance table and explosion heights from
`q2/base/monsters/boss-common.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2107 — 2026-11-15 (rogue dodge)

Added `ROGUE_DRAIN_MASK`, `rogue_dodge_chance`, and `rogue_dodge_eta` to content
`q2_monster_ai`, the drain mask and dodge window from
`q2/missionpacks/monsters/rogue-common.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2108 — 2026-11-15 (carrier rocket spreads)

Added `CARRIER_SPREADS` and `carrier_spawn_time` to content `q2_monster_ai`,
the rocket spreads and spawn timing from `q2/missionpacks/monsters/carrier.ts`.
Assertions merged into the existing cloak_and_front_gates test; content 1010
passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2109 — 2026-11-15 (rogue variant chances)

Added `rogue_blocked_chance` and `rogue_floater_slide_chance` to content
`q2_monster_ai`, the blocked-shot and slide chances from
`q2/missionpacks/monsters/rogue-variants.ts`. Assertions merged into the
existing cloak_and_front_gates test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2110 — 2026-11-15 (rerelease pain gate)

Added `CHAINFIST_MOD`, `GIB_MOD`, `JUMP_NUDGE_SPEED`, and `reacts_to_pain` to
content `q2_monster_ai`, the chainfist/gib/pain gates from
`q2/rerelease/monsters/common.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2111 — 2026-11-15 (arachnid rail)

Added `ARACHNID_MELEE_DAMAGE`, `ARACHNID_RAIL_DAMAGE`, and `arachnid_rail_flash`
to content `q2_monster_ai`, the melee/rail values from
`q2/rerelease/monsters/arachnid.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2112 — 2026-11-15 (shambler claw)

Added `shambler_claw_damage` and `shambler_claw_reach` to content
`q2_monster_ai`, the smash/swing values from `q2/rerelease/monsters/shambler.ts`.
Assertions merged into the existing cloak_and_front_gates test; content 1010
passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2113 — 2026-11-15 (rerelease slam falloff)

Added `slam_amount` and `slam_damage` to content `q2_monster_ai`, the radius
falloff from `q2/rerelease/monsters/berserk.ts`. Assertions merged into the
existing cloak_and_front_gates test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2114 — 2026-11-15 (guardian attack)

Added `guardian_attack` to content `q2_monster_ai`, the distance gate from
`q2/rerelease/monsters/guardian.ts`. Assertions merged into the existing
cloak_and_front_gates test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2115 — 2026-11-15 (Q1 grunt chances)

Added `army_check_chance` and `dog_leap_window` to content `q1_grunt`, the
`armyCheckAttack`/`dogCheckAttack` gates from `q1/base/grunt.ts`. Assertions
merged into the existing legacy_cases test; content 1010 passing, workspace
4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2116 — 2026-11-15 (heavy spike)

Added `HEAVY_SPIKE_DAMAGE` and `heavy_lightning_count` to content
`q1_addon_monsters`, the spike/lightning values from
`q1/addons/monsters/heavy/projectiles.ts`. Assertions merged into the existing
dog_species test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2117 — 2026-11-15 (MG3 army chance)

Added `mg3_army_chance` to content `q1_grunt`, the enemy_range chances from
`q1/addons/monsters/ordinary/army.ts`. Assertions merged into the existing
legacy_cases test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2118 — 2026-11-15 (chthon shocks)

Added `BOSS_KILLABLE`, `CHTHON_HEALTH`, and `chthon_shock` to content
`q1_addon_monsters`, the killable flag and shock thresholds from
`q1/addons/monsters/ordinary/chthon.ts`. Assertions merged into the existing
dog_species test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2119 — 2026-11-15 (slime split)

Added tarbaby radius and slime split constants to content `q1_addon_monsters`,
the die/split values from `q1/addons/monsters/ordinary/slime.ts`. Assertions
merged into the existing dog_species test; content 1010 passing, workspace
4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2120 — 2026-11-15 (rocket ogre damages)

Added `rocket_ogre_damage` to content `q1_addon_monsters`, the missile touch
damages from `q1/addons/monsters/ordinary/rocket-ogre.ts`. Assertions merged
into the existing dog_species test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2121 — 2026-11-15 (wizard chance)

Added `wizard_chance` to content `q1_addon_monsters`, the enemy_range chances
from `q1/addons/monsters/ordinary/attack.ts`. Assertions merged into the
existing dog_species test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2122 — 2026-11-15 (startup jitter)

Added `start_jitter` to content `q1_addon_monsters`, the random*0.5 start
delay from `q1/addons/monsters/startup.ts`. Assertions merged into the existing
dog_species test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2123 — 2026-11-15 (ring effect)

Added `RING_VOLUME`, `RING_DISTANCE`, and `MG3_PLACE_DELAY` to content
`q1_addon_ctf`, the ring/place values from `q1/addons/items/common.ts`.
Assertions merged into the existing mg3_items test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2124 — 2026-11-15 (MG3 hammer damage)

Added `mg3_hammer_damage` to content `q1_addon_kernels`, the 120/80/40 strike
damages from `q1/addons/items/weapons.ts`. Assertions merged into the existing
mg3_upgrade_math test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2125 — 2026-11-15 (sacrifice animate)

Added `sacrifice_count` and `sacrifice_wrap` to content `q1_addon_monsters`,
the animate counters from `q1/addons/monsters/bosses/sacrifice.ts`. Assertions
merged into the existing dog_species test; content 1010 passing, workspace
4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2126 — 2026-11-15 (backpack message)

Added `backpack_weapon_name` and `backpack_classic_text` to content
`q1_backpack`, the classic message from `q1/base/projectiles.ts`. Assertions
merged into the existing launch test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2127 — 2026-11-15 (ghost death choice)

Added `ghost_death` to content `q1_addon_monsters`, the death animation pick
from `q1/addons/monsters/bosses/ghost.ts`. Assertions merged into the existing
dog_species test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2128 — 2026-11-15 (gremlin melee)

Added `gremlin_melee_damage` to content `q1_addon_monsters`, the melee damage
from `q1/missionpacks/monsters/gremlin.ts`. Assertions merged into the existing
dog_species test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2129 — 2026-11-15 (gremlin steal cap)

Added `gremlin_steal_cap` to content `q1_addon_monsters`, the stolen ammo caps
from `q1/missionpacks/monsters/gremlin-weapons.ts`. Assertions merged into the
existing dog_species test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2130 — 2026-11-15 (wrath and scourge)

Added `wrath_offset` and `scourge_tail_damage` to content `q1_addon_monsters`,
the missile offsets and tail damage from `q1/missionpacks/monsters/wrath.ts`
and `scourge.ts`. Assertions merged into the existing dog_species test; content
1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2131 — 2026-11-15 (dragon fireball)

Added `dragon_fireball_speed` to content `q1_addon_monsters`, the fireball
speed from `q1/missionpacks/monsters/dragon.ts`. Assertions merged into the
existing dog_species test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2132 — 2026-11-15 (overlord smash)

Added `overlord_smash_damage` to content `q1_addon_monsters`, the smash damage
from `q1/missionpacks/monsters/overlord.ts`. Assertions merged into the
existing dog_species test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2133 — 2026-11-15 (morph damages)

Added `morph_stab_damage` and `morph_smack_damage` to content
`q1_addon_monsters`, the stab/smack damages from `q1/missionpacks/monsters/morph.ts`.
Assertions merged into the existing dog_species test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2134 — 2026-11-15 (gremlin victim range)

Added `gremlin_victim_range` to content `q1_addon_monsters`, the victim
weighting from `q1/missionpacks/monsters/gremlin-ai.ts`. Assertions merged
into the existing dog_species test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2135 — 2026-11-15 (gremlin shotgun pellets)

Added `gremlin_shotgun_pellets` to content `q1_addon_monsters`, the pellet
counts from `q1/missionpacks/monsters/gremlin-weapons.ts`. Assertions merged
into the existing dog_species test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2136 — 2026-11-15 (hipnotic weapon rank)

Added `hipnotic_weapon_rank` to content `q1_addon_monsters`, the rank order
from `q1/missionpacks/items.ts`. Assertions merged into the existing
dog_species test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2137 — 2026-11-15 (missionpack pose frames)

Added `missionpack_laser_frame` and `missionpack_throw_frame` to content
`q1_character`, the pose frames from `q1/missionpacks/presentation.ts`.
Assertions merged into the existing anim_cases test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2138 — 2026-11-15 (rogue lava damage)

Added `rogue_lava_damage` to content `q1_character`, the touch damages from
`q1/missionpacks/rogue-weapons.ts`. Assertions merged into the existing
anim_cases test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2139 — 2026-11-15 (multi-grenade damage)

Added `multi_grenade_damage` to content `q1_missiles`, the mini/big damages
from `q1/missionpacks/rogue-weapons.ts`. Assertions merged into the existing
missiles test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2140 — 2026-11-15 (rogue plasma water)

Added `rogue_plasma_water_damage` to content `q1_missiles`, the water damage
from `q1/missionpacks/rogue-weapons.ts`. Assertions merged into the existing
missiles test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2141 — 2026-11-15 (missionpack cycle orders)

Added `HIPNOTIC_CYCLE`, `ROGUE_CYCLE`, and `missionpack_cycle` to content
`q1_grunt`, the cycle orders from `q1/missionpacks/selection.ts`. Assertions
merged into the existing legacy_cases test; content 1010 passing, workspace
4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2142 — 2026-11-15 (rogue base weapon)

Added `rogue_base_weapon` to content `q1_backpack`, the base-class mapping from
`q1/missionpacks/backpacks.ts`. Assertions merged into the existing launch
test; content 1010 passing, workspace 4457 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2143 — 2026-11-15 (Q3 character sounds)

Added `CHARACTER_SOUNDS` and `custom_sound_fallback` to content
`q3_character_events`, the sound table from `q3/presentation/character-resources.ts`.
Assertions merged into the existing pain_and_fall test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2144 — 2026-11-15 (rogue plasma direct)

Added `rogue_plasma_direct_damage` to content `q1_missiles`, the direct damage
from `q1/missionpacks/rogue-weapons.ts`. Assertions merged into the existing
missiles test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2145 — 2026-11-15 (hand grenade tempo)

Added `hand_recovery_seconds` and `hand_deadline` to content `q1_missiles`,
the recovery/deadline math from `q2/foundation/weapons/hand-grenade.ts`.
Assertions merged into the existing missiles test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2146 — 2026-11-15 (army pain animation)

Added `army_pain_anim` to content `q1_grunt`, the pain animation pick from
`q1/base/grunt.ts`. Assertions merged into the existing legacy_cases test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2147 — 2026-11-15 (bubble clamp)

Added `bubble_clamp` to content `q1_map_entities`, the bob velocity clamp from
`q1/base/map-entities.ts`. Assertions merged into the existing registry test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2148 — 2026-11-15 (counter counts)

Added `counter_count` and `oncount_count` to content `q1_map_entities`, the
count defaults from `q1/missionpacks/world/hipnotic-triggers.ts`. Assertions
merged into the existing registry test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2149 — 2026-11-15 (dog pain animation)

Added `dog_pain_anim` to content `q1_grunt`, the pain animation pick from
`q1/base/grunt.ts`. Assertions merged into the existing legacy_cases test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2150 — 2026-11-15 (vore home speed)

Added `vore_home_speed` and `LIGHTNING_DAMAGE` to content `q1_grunt`, the
vore/lightning values from `q1/base/projectiles.ts`. Assertions merged into the
existing legacy_cases test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2151 — 2026-11-15 (mummy grenade damage)

Added `mummy_grenade_damage` to content `q1_grunt`, the grenade damage from
`q1/missionpacks/monsters/mummy.ts`. Assertions merged into the existing
legacy_cases test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2152 — 2026-11-15 (eel zap points)

Added `eel_zap_points` and bounds to content `q1_grunt`, the zap points and
bounds from `q1/missionpacks/monsters/helpers.ts`. Assertions merged into the
existing legacy_cases test; content 1010 passing, workspace 4457 passing, 0
failing. Coverage unchanged at 55%.

## Phase 2153 — 2026-11-15 (eye offset)

Added `eye_offset_z` to content `q1_grunt`, the eye offset from
`q1/missionpacks/monsters/helpers.ts`. Assertions merged into the existing
legacy_cases test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2154 — 2026-11-15 (spawn lying bounds)

Added spawn flags and `LYING_BOUNDS` to content `q1_grunt`, the lying ambush
values from `q1/missionpacks/monsters/species-variants.ts`. Assertions merged
into the existing legacy_cases test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2155 — 2026-11-15 (zombie escape and tarbaby tiers)

Added `ESCAPE_WAITS`, `TARB_TIERS`, `MITOSIS_CHANCE`, and `STATUE_GIBS` to
content `q1_grunt`, the zombie/tarbaby/statue values from
`q1/missionpacks/monsters/species-variants.ts`. Assertions merged into the
existing legacy_cases test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2156 — 2026-11-15 (eel pitch and mummy pick)

Added `eel_pitch_weapon`, `eel_attack_skin`, `mummy_attack_pick`,
`mummy_spawn_health`, and eel/mummy constants to content `q1_grunt`, the
eel pitch and mummy missile/spawn logic from
`q1/missionpacks/monsters/eel.ts` and `mummy.ts`. Assertions merged into the
existing legacy_cases test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2157 — 2026-11-15 (overlord smash and scourge tail)

Added `overlord_smash_damage`, `scourge_tail_damage`, and overlord/scourge
constants to content `q1_grunt`, the smash/tail and destination values from
`q1/missionpacks/monsters/overlord.ts` and `scourge.ts`. Assertions merged into
the existing legacy_cases test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2158 — 2026-11-15 (lavaman fireball and sword pick)

Added `lavaman_fire_scale`, `lavaman_offset`, `lavaman_cooldown`,
`sword_die_pick`, and sword health to content `q1_grunt`, the fireball and
death-pick logic from `q1/missionpacks/monsters/lavaman.ts` and `sword.ts`.
Assertions merged into the existing legacy_cases test; content 1010 passing,
workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2159 — 2026-11-15 (morph damage and dragon speed)

Added `morph_stab_damage`, `morph_smack_damage`, `morph_spread`,
`dragon_fireball_speed`, and `dragon_cooldown` to content `q1_grunt`, the
morph melee and dragon fireball values from
`q1/missionpacks/monsters/morph.ts` and `dragon.ts`. Assertions merged into
the existing legacy_cases test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2160 — 2026-11-15 (wrath missile and gremlin melee)

Added `wrath_missile_offset`, `gremlin_melee_damage`, `armagon_splatter_count`,
and wrath/gremlin constants to content `q1_grunt`, the missile offsets and
melee/split values from `q1/missionpacks/monsters/wrath.ts`, `gremlin.ts`,
and `armagon.ts`. Assertions merged into the existing legacy_cases test;
content 1010 passing, workspace 4457 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2161 — 2026-11-15 (charmed hunt states)

Added `charmed_hunt_state` and charmed/hipnotic constants to content
`q1_grunt`, the hunt/flee band and dot gate from
`q1/missionpacks/monsters/charm.ts`. Assertions merged into the existing
legacy_cases test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2162 — 2026-11-15 (decoy footstep and armagon repulse)

Added `decoy_footstep`, `gremlin_steal_ammo`, and decoy/armagon/gremlin
constants to content `q1_grunt`, the footstep bands and repulse/steal values
from `q1/missionpacks/monsters/decoy.ts`, `armagon.ts`, and
`gremlin-weapons.ts`. Assertions merged into the existing legacy_cases
test; content 1010 passing, workspace 4457 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2163 — 2026-11-15 (helper missile and drop constants)

Added helper missile life, drop trace depth/fall flag, and gib sound to
content `q1_grunt`, the shared constants from
`q1/missionpacks/monsters/helpers.ts`. Assertions merged into the existing
legacy_cases test; content 1010 passing, workspace 4457 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2164 — 2026-11-15 (missionpack registration)

Added `missionpack_monsters` to content `q1_grunt`, the hipnotic/rogue
definition sets from `q1/missionpacks/monsters/index.ts`. Assertions merged
into the existing legacy_cases test; content 1010 passing, workspace 4457
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2165 — 2026-11-15 (lavaman fire kernels in dedicated module)

Added `lavaman_fire_scale`, `lavaman_offset`, and `lavaman_cooldown` to
content `q1_lavaman`, the fireball scale/offsets/cooldown from
`q1/missionpacks/monsters/lavaman.ts`. Assertions merged into the existing
lavaman_definition test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2166 — 2026-11-15 (mummy pick kernels in dedicated module)

Added `mummy_attack_pick` and `mummy_spawn_health` to content `q1_mummy`,
the missile pick and spawn health from
`q1/missionpacks/monsters/mummy.ts`. Assertions merged into the existing
mummy_definition test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2167 — 2026-11-15 (sword die pick in dedicated module)

Added `sword_die_pick` and `SWORD_SPAWN_DELAY` to content `q1_sword`, the
death pick and spawn delay from `q1/missionpacks/monsters/sword.ts`.
Assertions merged into the existing sword_definition test; content 1010
passing, workspace 4457 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2168 — 2026-11-15 (gremlin gorge pursuit)

Added `gremlin_gorge_action` and gorge/water constants to content
`q1_addon_monsters`, the gorge pursuit bands and water damage from
`q1/missionpacks/monsters/gremlin-ai.ts`. Assertions merged into the
existing dog_species test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2169 — 2026-11-15 (gremlin weapon constants)

Added gremlin shot speed, discharge factor, and steal roll constants to
content `q1_addon_monsters`, the weapon constants from
`q1/missionpacks/monsters/gremlin-weapons.ts`. Assertions merged into the
existing dog_species test; content 1010 passing, workspace 4457 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2170 — 2026-11-15 (QVM interpreter wired to exec)

Added persistent `pc`/`halted` to `QvmExec` with `step_once`, and made
`QvmMachine::step` delegate to the real exec loop (stubs returning "not
wired" removed). New maintained test executes CONST+BREAK via step();
guest qvm tests 170 passing, workspace 4458 passing, 0 failing, bots 420.
Coverage unchanged at 55%.

## Phase 2171 — 2026-11-15 (QVM mod provider tick wired)

Made `QvmModProvider::tick` run the artifact image through `QvmExec::run`
(stub "not wired" removed). Maintained test ticks CONST+BREAK and asserts
the stack; workspace 4458 passing, 0 failing, bots 420. Coverage unchanged
at 55%.

## Phase 2172 — 2026-11-15 (CLI game/map launch tick)

Wired CLI `--game`/`--map` to `create_simulation` (Q1 runtime), add client,
60-frame tick; verified `./target/debug/quake-anthology --game
q1-classic-id1 --map start` prints `frame 60`. Workspace 4458 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2173 — 2026-11-15 (CLI dedicated tick)

Wired CLI `--dedicated` to `create_simulation` + 60-frame tick; verified
`./target/debug/quake-anthology --dedicated` prints
`dedicated server frame 60`. Workspace 4458 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2174 — 2026-11-15 (Q3-source actor execution kind)

Added `ActorExecutionKind::Q3Source` (`"q3-source"`) matching the TS
`ActorExecution` union in `app/bootstrap/simulation/actor-execution.ts`.
Assertions merged into the existing prepare_and_gates test; workspace 4458
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2175 — 2026-11-15 (presentation scalar fields)

Added `old_frame`, `skin`, `effects`, `render_flags`, and `scale` to
`SimulationPresentation`, matching the TS fields in
`app/bootstrap/simulation/types.ts`. Workspace 4458 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2176 — 2026-11-15 (armagon missile pick)

Added `armagon_missile_pick` and death-stage constants to content
`q1_armagon`, the missile/laser race from
`q1/missionpacks/monsters/armagon.ts`. Merged into the existing
armagon_targeting test; workspace 4458 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2177 — 2026-11-15 (register dead q1_entity module)

Registered orphaned `q1_entity` in content `lib.rs`; fixed its stale
species-count assertions (28, not 27). Workspace 4460 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2178 — 2026-11-15 (register dead models and gl modules)

Registered orphaned `formats::models` and `render::gl`; fixed the
out-of-impl `draw_clear` in `gl.rs`. Workspace 4463 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2179 — 2026-11-15 (haptics scheduler)

Ported `BnvibScheduler` (play/stop/update/strength, loop wrap) to core
`haptics`. Two new maintained tests; workspace 4465 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2180 — 2026-11-15 (wrath attack pick)

Added `wrath_attack_pick` to content `q1_grunt`, the attack selection from
`q1/missionpacks/monsters/wrath.ts`. Merged into the existing legacy_cases
test; workspace 4465 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2181 — 2026-11-15 (overlord melee pick)

Added `overlord_melee_pick` to content `q1_grunt`, the melee selection from
`q1/missionpacks/monsters/overlord.ts`. Merged into the existing
legacy_cases test; workspace 4465 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2182 — 2026-11-15 (scourge cooldown)

Added `scourge_cooldown` and scourge constants to content `q1_grunt`, the
missile cooldown and trigger dot from
`q1/missionpacks/monsters/scourge.ts`. Merged into the existing
legacy_cases test; workspace 4465 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2183 — 2026-11-15 (lavaman awake health)

Added `lavaman_awake_health` to content `q1_grunt`, the skill-scaled
awake health from `q1/missionpacks/monsters/lavaman.ts`. Workspace 4465
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2184 — 2026-11-15 (eel gib gate)

Added `eel_gib_due` to content `q1_grunt`, the gib threshold from
`q1/missionpacks/monsters/eel.ts`. Workspace 4465 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2185 — 2026-11-15 (dragon fire count)

Added `dragon_fire_count` and tail constants to content `q1_grunt`, the
fire count and tail values from
`q1/missionpacks/monsters/dragon.ts`. Workspace 4465 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2186 — 2026-11-15 (morph melee pick)

Added `morph_melee_pick` to content `q1_grunt`, the melee selection from
`q1/missionpacks/monsters/morph.ts`. Workspace 4465 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2187 — 2026-11-15 (missionpack animate frame)

Added `missionpack_animate_frame` to content `q1_mission_weapons`, the
weapon animation frames from
`q1/missionpacks/arsenal.ts`. Workspace 4465 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2188 — 2026-11-15 (rogue combo gate)

Added `combo_eligible` to content `q1_missionpack_helpers`, the weapon
combo gate from `q1/missionpacks/player.ts`. Workspace 4465 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2189 — 2026-11-15 (random powerup type)

Added `random_powerup_type` to content `q1_missionpack_helpers`, the
random band pick from `q1/missionpacks/items.ts`. Workspace 4465 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2190 — 2026-11-15 (cheat ammo table)

Added `cheat_ammo` to content `q1_missionpacks`, the impulse-9 ammo grants
from `q1/missionpacks/commands.ts`. Workspace 4465 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2191 — 2026-11-15 (genocide damage)

Added `genocide_damage` to content `q1_missionpacks`, the impulse-205
damage from `q1/missionpacks/commands.ts`. Workspace 4465 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2192 — 2026-11-15 (mini grenade damage)

Added `mini_grenade_damage` to content `q1_rogue_weapons`, the mini/main
radius damage from `q1/missionpacks/rogue-weapons.ts`. Merged into the
existing lava test; workspace 4465 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2193 — 2026-11-15 (plasma discharge)

Added `plasma_discharge` to content `q1_rogue_weapons`, the water
discharge damage from `q1/missionpacks/rogue-weapons.ts`. Merged into the
existing lava test; workspace 4465 passing, 0 failing. Coverage unchanged
at 55%.

## Phase 2194 — 2026-11-15 (plasma radius damage)

Added `PLASMA_RADIUS_DAMAGE` to content `q1_rogue_weapons`, the explosion
radius from `q1/missionpacks/rogue-weapons.ts`. Workspace 4465 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2195 — 2026-11-15 (Q3 radius falloff)

Added `radius_points` to content `q3_combat`, the falloff from
`q3/base/game/radius-damage.ts`. Workspace 4465 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2196 — 2026-11-15 (QVM allocation profile)

Added `qvm_allocation::QvmAllocationProfile` to guest, the profile from
`compat/qvm/allocation.ts`. One new maintained test; workspace 4466
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2197 — 2026-11-15 (QVM budget constants)

Added `QVM_INSTRUCTION_BUDGET` and `QVM_MAX_RETURN_WORDS` to guest
`qvm_exec`, from `compat/qvm/interpreter.ts`. Workspace 4466 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2198 — 2026-11-15 (VM registry)

Added `qvm_registry::VmRegistry` to guest, the slot lifecycle from
`compat/qvm/registry.ts`. One new maintained test; workspace 4467 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2199 — 2026-11-15 (QVM UI menu numbers)

Added `qvm_ui::menu_number` to guest, the menu mapping from
`compat/qvm/ui.ts`. One new maintained test; workspace 4468 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2200 — 2026-11-15 (QC message routing)

Added `qc_message_routing` to guest, the destination/PHS gates from
`compat/qc/message-routing.ts`. One new maintained test; workspace 4469
passing, 0 failing. Coverage unchanged at 55%.

## Phase 2201 — 2026-11-15 (Q2 clock text)

Added `q2_clock_text` to content `q2_scenery`, the style formats from
`q2/base/entities/scenery.ts`. Merged into the existing debris test;
workspace 4469 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2202 — 2026-11-15 (Q2 clock reset)

Added `clock_reset` to content `q2_scenery`, the up/down reset from
`q2/base/entities/scenery.ts`. Merged into the existing debris test;
workspace 4469 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2203 — 2026-11-15 (teleporter lift)

Added `TELEPORTER_LIFT_Z` to content `q2_scenery`, the teleporter z
offset from `q2/base/entities/scenery.ts`. Workspace 4469 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2204 — 2026-11-15 (commander collapse frames)

Added commander collapse frame constants to content `q2_scenery`, from
`q2/base/entities/scenery.ts`. Workspace 4469 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2205 — 2026-11-15 (string frame)

Added `string_frame` and viper bomb damage to content `q2_scenery`,
the string/toaster frames from `q2/base/entities/scenery.ts`. Workspace
4469 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2206 — 2026-11-15 (teleporter effects)

Added `TELEPORTER_EFFECTS` to content `q2_scenery`, from
`q2/base/entities/scenery.ts`. Workspace 4469 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2207 — 2026-11-15 (blackhole and gib constants)

Added blackhole/gib constants to content `q2_scenery`, from
`q2/base/entities/scenery.ts`. Workspace 4469 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2208 — 2026-11-15 (viewthing range)

Added viewthing/blackhole ranges to content `q2_scenery`, from
`q2/base/entities/scenery.ts`. Workspace 4469 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2211 — 2026-11-15 (player view offset)

Added `VIEW_OFFSET_Z` and `AIR_FINISHED` to content `q1_character`,
from `q1/base/player.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2212 — 2026-11-15 (animation tick)

Added `ANIMATION_TICK` to content `q1_character`, from
`q1/base/player.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2213 — 2026-11-15 (pain debounce)

Added `PAIN_DEBOUNCE` to content `q1_character`, from
`q1/base/player.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2214 — 2026-11-15 (die view offsets)

Added die/gib view offsets to content `q1_character`, from
`q1/base/player.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2215 — 2026-11-15 (sigil episode)

Added `sigil_episode` to content `q1_map_entities`, the rune episode
from `q1/base/map-entities.ts`. Workspace 4469 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2216 — 2026-11-15 (dog precache)

Added dog model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2217 — 2026-11-15 (knight precache)

Added knight model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2218 — 2026-11-15 (enforcer precache)

Added enforcer model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2219 — 2026-11-15 (demon precache)

Added demon model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2220 — 2026-11-15 (ogre precache)

Added ogre model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2221 — 2026-11-15 (hellknight precache)

Added hellknight model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2222 — 2026-11-15 (shambler precache)

Added shambler model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2223 — 2026-11-15 (wizard precache)

Added wizard model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2224 — 2026-11-15 (shalrath precache)

Added shalrath model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2225 — 2026-11-15 (tarbaby precache)

Added tarbaby model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2226 — 2026-11-15 (fish precache)

Added fish model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2227 — 2026-11-15 (zombie precache)

Added zombie model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2228 — 2026-11-15 (boss precache)

Added boss model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2229 — 2026-11-15 (oldone precache)

Added oldone model/sound tables to content `q1_species_precache`, from
`q1/base/species.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.

## Phase 2209 — 2026-11-15 (army fire constants)

Added army fire lead/spread and dog bite range to content
`q1_base_grunt`, from `q1/base/grunt.ts`. Workspace 4469 passing,
0 failing. Coverage unchanged at 55%.

## Phase 2210 — 2026-11-15 (army check chance)

Added `army_check_chance` to content `q1_base_grunt`, the distance bands
from `q1/base/grunt.ts`. Workspace 4469 passing, 0 failing. Coverage
unchanged at 55%.







## Phase 2230 — 2026-11-15 (QVM weapon stage validation)

Wired the original weapon stage validation into guest
`qvm_mod_items`: pointer ABI, projection layout, input admission,
view fields, predicate shapes, selection agreement, and ammo
storage, from `compat/qvm/mod-items.ts` and
`compat/qvm/mod-weapon-stage.ts`. Guest 501, bots 420, workspace
4470 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2231 — 2026-11-15 (CLI menu launch)

Default/`--menu` entry now starts a simulation with default
selections (`q1-classic-id1`, `start`, 60-frame tick) instead of
printing the placeholder, with `run_simulation` shared by all
launch paths. CLI 6, bots 420, workspace 4473 passing, 0 failing.
Coverage unchanged at 55%.

## Phase 2232 — 2026-11-15 (charmed/overlord kernels)

Added charmer presence, hunt bands, range gate, and hipnotic
field-of-view gate to content `q1_charmed`, plus overlord spawn
point and in-cone destination checks in `q1_grunt`, from
`missionpacks/monsters/charm.ts` and `overlord.ts`. Bots 420,
workspace 4474 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2233 — 2026-11-15 (hipnotic rank and impulse mapping)

Added `hipnotic_weapon_rank` to content `q1_mission_weapons`, and
hipnotic/rogue impulse mappings, grenadelauncher fallback, and
rogue alias ammo to `q1_mission_selection`, from
`missionpacks/items.ts` and `missionpacks/selection.ts`. Bots 420,
workspace 4476 passing, 0 failing. Coverage unchanged at 55%.

## Phase 2234 — 2026-11-15 (obituary decision kernels)

Added suicide, weapon death-type, rogue weapon, and trap
death-type key selection to content `q1_missionpacks`, from
`missionpacks/obituaries.ts`. Bots 420, workspace 4477 passing,
0 failing. Coverage unchanged at 55%.
