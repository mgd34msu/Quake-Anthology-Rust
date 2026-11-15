// SPDX-License-Identifier: GPL-2.0-or-later

use super::*;

fn test_registry() -> SceneShaderRegistry {
    use crate::resources::{MediaClock, RendererResourceOwner};
    use crate::textures::SceneAssetReader;
    use std::collections::HashMap;
    struct EmptyReader {
        files: HashMap<String, Vec<u8>>,
    }
    impl SceneAssetReader for EmptyReader {
        fn read(&self, _path: &str) -> Result<Option<crate::textures::SceneAsset>, String> {
            Ok(None)
        }
        fn read_original(
            &self,
            _path: &str,
        ) -> Result<Option<crate::textures::SceneAsset>, String> {
            Ok(None)
        }
    }
    let registry = crate::resources::SceneImageRegistry::new(
        Rc::new(RendererResourceOwner {
            session: quake_contracts::create_identity_owner("shader-registry-test")
                .session()
                .clone(),
            generation: 0,
        }),
        MediaClock {
            sample: Rc::new(|| 1000.0),
        },
    );
    let loader = SceneTextureLoader::new(
        registry,
        Rc::new(std::cell::RefCell::new(EmptyReader {
            files: HashMap::new(),
        })),
        None,
        None,
        None,
        false,
    );
    SceneShaderRegistry::new(Rc::new(loader))
}

#[test]
fn key_normalization() {
    let registry = test_registry();
    assert_eq!(registry.key("Progs/MdL.MDL"), "progs/mdl");
    assert_eq!(registry.key("FOO.BAR"), "foo");
    assert_eq!(registry.key("noext"), "noext");
}

#[test]
fn register_unknown_compiles_implicit() {
    let mut registry = test_registry();
    let first = registry
        .register(
            "unknown-shader",
            &SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )
        .expect("implicit default");
    assert_eq!(first.registration.id, 1);
    // Repeat calls hit the compiled cache with no recompilation.
    let second = registry
        .register(
            "UNKNOWN-shader",
            &SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )
        .expect("cached");
    assert_eq!(first.registration.id, second.registration.id);
    assert_eq!(first.finished_sort, second.finished_sort);
    assert!(first.finished_sort.is_finite());
    // Distinct names get distinct ids.
    let other = registry
        .register(
            "another-unknown",
            &SceneShaderBinding::Unlit {
                lightmap_index: -1,
                mipmap: true,
            },
        )
        .expect("another");
    assert_ne!(first.registration.id, other.registration.id);
}
