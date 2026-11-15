// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

fn material(id: u32, sort: f64) -> RegisteredSceneMaterial {
    RegisteredSceneMaterial {
        registration: ShaderRegistration {
            id,
            provider: Rc::new(ProviderIdentity { owner: 1 }),
        },
        finished_sort: sort,
    }
}

// Oracle: /tmp/mreg.ts — the provider key strings for the three binding
// kinds (`x\0unlit\0-1`, `x\0source\0{request}`, `x\0world\0{ord}\0{lm}\0{base}`)
// and find-on-empty semantics.
#[test]
fn provider_keys_oracle() {
    SceneMaterialRegistrations::new();
    let mut registrations = SceneMaterialRegistrations::new();
    let provider = registrations.provider("content-1");
    let unlit = crate::shader_registry::ShaderLogicalKey::Unlit {
        name: "x".to_string(),
        lightmap_index: -1,
    };
    assert_eq!(provider.key(&unlit), "x\0unlit\0-1");
    assert!(provider.find(&unlit).is_none());
    let source = crate::shader_registry::ShaderLogicalKey::Source {
        name: "x".to_string(),
        request: 7,
    };
    assert_eq!(provider.key(&source), "x\0source\07");
    let world = crate::shader_registry::ShaderLogicalKey::World {
        name: "x".to_string(),
        world_ordinal: 2,
        lightmap_index: 3,
        base_texture_name: None,
    };
    assert_eq!(provider.key(&world), "x\0world\02\03\0");
    // Owner keying by content: another provider with same content returns the same instance.
    let again = registrations.provider("content-1");
    assert_eq!(again.identity.owner, provider.identity.owner);
}

// Oracle: material-registrations.ts `world(map)` — each world gets a
// stable ordinal; repeat lookups return the same ordinal.
#[test]
fn world_ordinals_are_stable() {
    let mut registrations = SceneMaterialRegistrations::new();
    assert_eq!(registrations.world_ordinal(10), 0);
    assert_eq!(registrations.world_ordinal(10), 0);
    assert_eq!(registrations.world_ordinal(11), 1);
    assert_eq!(registrations.world_ordinal(11), 1);
}

// Oracle: material-registrations.ts `retained` / `requireMaterial` /
// `cancel` — unpublished cancellations and foreign materials error.
#[test]
fn retained_require_cancel() {
    let mut registrations = SceneMaterialRegistrations::new();
    let reg_a = ShaderRegistration {
        id: 1,
        provider: Rc::new(ProviderIdentity { owner: 1 }),
    };
    let material_a = material(1, 3.0);
    registrations.admit(&reg_a);
    assert!(registrations.retained(&reg_a).is_err(), "unpublished retained errors");
    registrations.publish(&reg_a, &material_a).expect("publish");
    assert_eq!(registrations.retained(&reg_a).expect("retained").registration.id, 1);
    // Registration through the scene's provider passes; a foreign
    // provider owner errors.
    let provider = registrations.provider("content-1");
    let owned = ShaderRegistration { id: 1, provider: provider.identity.clone() };
    let owned_material = RegisteredSceneMaterial { registration: owned, finished_sort: 3.0 };
    assert!(registrations.require_material(&owned_material).is_ok());
    let foreign = RegisteredSceneMaterial {
        registration: ShaderRegistration { id: 1, provider: Rc::new(ProviderIdentity { owner: 99 }) },
        finished_sort: 3.0,
    };
    assert!(registrations.require_material(&foreign).is_err(), "foreign errors");
    // Only unpublished admissions cancel.
    assert!(registrations.cancel(&reg_a).is_err(), "published cancel errors");
    let reg_b = ShaderRegistration {
        id: 2,
        provider: Rc::new(ProviderIdentity { owner: 1 }),
    };
    registrations.admit(&reg_b);
    registrations.cancel(&reg_b).expect("cancel unpublished");
    assert!(registrations.retained(&reg_b).is_err());
}

// Oracle: material-registrations.ts `ShaderReplacementStage` —
// reserve dedups, validate fails on unfinished, commit requires all
// published, discard clears and locks the stage.
#[test]
fn replacement_stage_lifecycle() {
    let mut registrations = SceneMaterialRegistrations::new();
    let provider = registrations.provider("content-1");
    let key = crate::shader_registry::ShaderLogicalKey::Unlit {
        name: "x".to_string(),
        lightmap_index: -1,
    };
    let mut stage = ShaderReplacementStage::new();
    let registration = stage.reserve(&provider, key.clone()).expect("reserve");
    let again = stage.reserve(&provider, key.clone()).expect("re-reserve");
    assert_eq!(again.id, registration.id, "reserve dedups by cache key");
    assert!(stage.validate(&provider).is_err(), "unfinished validates no");
    let compiled = material(registration.id, 5.0);
    stage.publish(&registration, &compiled).expect("publish staged");
    assert!(stage.cancel(&provider, &key, &registration).is_err(), "published cancel errors");
    let committed = stage.commit(&provider).expect("commit");
    assert_eq!(committed.len(), 1);
    assert_eq!(stage.state(), ReplacementStageState::Committed);
    assert!(stage.reserve(&provider, key.clone()).is_err(), "committed stage locks");
}

struct FakePreparer {
    accepted: bool,
    is_current: bool,
}

impl RemapPreparer for FakePreparer {
    fn prepare_remap_materials(
        &mut self,
        _replacement: &str,
        bindings: &[crate::shader_registry::SceneShaderBinding],
    ) -> PreparedRemap {
        let materials = bindings
            .iter()
            .enumerate()
            .map(|(index, _)| RegisteredSceneMaterial {
                registration: ShaderRegistration {
                    id: 100 + index as u32,
                    provider: Rc::new(ProviderIdentity { owner: 1 }),
                },
                finished_sort: 7.0,
            })
            .collect();
        PreparedRemap {
            materials,
            accepted: self.accepted,
            is_current: self.is_current,
            committed: false,
            discarded: false,
        }
    }
}

// Oracle: material-registrations.ts `remap` — same name clears,
// unaccepted leaves unchanged, accepted commits with time offset;
// stale current short-circuits.
#[test]
fn remap_commit_and_stale() {
    let mut registrations = SceneMaterialRegistrations::new();
    let mut accepting = FakePreparer { accepted: true, is_current: true };
    let result = registrations
        .remap("textures/a", "textures/b", 0.5, 1, &mut accepting, &|| true)
        .expect("remap");
    assert_eq!(result, ShaderRemapResult::Committed);
    assert!(registrations.remap_definition("textures/a").is_some());
    assert_eq!(registrations.material_revision(), 1);
    let mut rejecting = FakePreparer { accepted: false, is_current: true };
    let result = registrations
        .remap("textures/c", "textures/d", 0.0, 1, &mut rejecting, &|| true)
        .expect("remap unaccepted");
    assert_eq!(result, ShaderRemapResult::Unchanged);
    assert!(registrations.remap_definition("textures/c").is_none());
    let mut stale = FakePreparer { accepted: true, is_current: false };
    let result = registrations
        .remap("textures/e", "textures/f", 0.0, 1, &mut stale, &|| true)
        .expect("remap stale");
    assert_eq!(result, ShaderRemapResult::Stale);
    let result = registrations
        .remap("textures/g", "textures/g", 0.0, 1, &mut accepting, &|| true)
        .expect("remap same name");
    assert_eq!(result, ShaderRemapResult::Committed);
}

// Oracle: material-registrations.ts `bindWorld` / `releaseWorld`
// revision tracking.
#[test]
fn world_bind_release_revisions() {
    let mut registrations = SceneMaterialRegistrations::new();
    assert_eq!(registrations.binding_revision(), 0);
    registrations.bind_world(1);
    assert_eq!(registrations.binding_revision(), 1);
    assert!(registrations.release_world(1));
    assert_eq!(registrations.binding_revision(), 2);
    assert!(!registrations.release_world(1));
    assert_eq!(registrations.binding_revision(), 2);
}

// Oracle: material-registrations.ts /tmp/mreg.ts publish semantics — unadmitted
// publishers error, admission then publish works, snapshot sorts by
// finished.sort.
#[test]
fn admission_and_publish() {
    let mut registrations = SceneMaterialRegistrations::new();
    let reg_a = ShaderRegistration {
        id: 1,
        provider: Rc::new(ProviderIdentity { owner: 1 }),
    };
    let reg_b = ShaderRegistration {
        id: 2,
        provider: Rc::new(ProviderIdentity { owner: 1 }),
    };
    let material_a = material(1, 3.0);
    let material_b = material(2, 1.0);
    let err = registrations
        .publish(&reg_a, &material_a)
        .err()
        .expect("unadmitted errors");
    assert!(err.contains("not admitted"));
    registrations.admit(&reg_a);
    registrations.admit(&reg_b);
    registrations
        .publish(&reg_a, &material_a)
        .expect("publish a");
    registrations
        .publish(&reg_b, &material_b)
        .expect("publish b");
    let snapshot = registrations.snapshot();
    assert_eq!(
        snapshot
            .iter()
            .map(|m| m.registration.id)
            .collect::<Vec<_>>(),
        vec![2, 1],
        "sorted by finished.sort"
    );
    // Re-publish returns the same handle identity.
    let again = registrations
        .publish(&reg_a, &material_a)
        .expect("republish");
    assert_eq!(again.registration.id, 1);
}
