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

// Oracle: /tmp/mreg.ts + registrations.ts publish semantics — unadmitted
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
