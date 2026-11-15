// SPDX-License-Identifier: GPL-2.0-or-later
//! Movement provider factories and family selection.
//! NEEDS-LIB-REGISTRATION: crates/quake-world/src/lib.rs += pub mod movement_providers;
//!
//! Port of `src/movement/*/index.ts` provider selection
//! (`createQ1MovementProvider`, `createQwMovementProvider`,
//! `createQ2ClassicMovementProvider`,
//! `createQ2RereleaseMovementProvider`,
//! `createQ3MovementProvider`) and the `MovementProvider`
//! kind dispatch in `src/contracts/movement.ts`.
//!
//! The physics lives in `crates/quake-movement` (netquake,
//! quakeworld, q2 classic/rerelease, q3 provider). This module
//! cannot depend on that crate; instead it provides the
//! world-side selection wiring: one [`MovementFamily`] per
//! provider kind, delegating provider wrappers that forward a
//! single `move_*` call to an injected physics closure, and a
//! [`MovementProviderRegistry`] that validates the provider
//! kind and selects per family. Callers inject the real
//! movement-crate drivers as the closures; unknown kinds and
//! duplicates are errors, never canned success.

use std::collections::HashMap;

use quake_contracts::identity::ProviderId;
use quake_contracts::movement::{
    MovementInput, MovementProvider, MovementServices, Q1MovementInput, Q1MovementResult,
    Q2MovementInput, Q2MovementResult, Q2RereleaseMovementInput, Q2RereleaseMovementResult,
    Q3MovementInput, Q3MovementResult, QwMovementInput, QwMovementResult,
};

/// One movement provider family (TS `MovementProvider["kind"]`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MovementFamily {
    Q1Netquake,
    Q1Quakeworld,
    Q2Classic,
    Q2Rerelease,
    Q3,
}

impl MovementFamily {
    /// The TS provider kind string.
    pub fn kind(self) -> &'static str {
        match self {
            MovementFamily::Q1Netquake => "q1-netquake",
            MovementFamily::Q1Quakeworld => "q1-quakeworld",
            MovementFamily::Q2Classic => "q2-classic",
            MovementFamily::Q2Rerelease => "q2-rerelease",
            MovementFamily::Q3 => "q3",
        }
    }

    /// All families in TS union order.
    pub fn all() -> [MovementFamily; 5] {
        [
            MovementFamily::Q1Netquake,
            MovementFamily::Q1Quakeworld,
            MovementFamily::Q2Classic,
            MovementFamily::Q2Rerelease,
            MovementFamily::Q3,
        ]
    }

    /// Map a provider kind string back to its family.
    pub fn from_kind(kind: &str) -> Option<MovementFamily> {
        match kind {
            "q1-netquake" => Some(MovementFamily::Q1Netquake),
            "q1-quakeworld" => Some(MovementFamily::Q1Quakeworld),
            "q2-classic" => Some(MovementFamily::Q2Classic),
            "q2-rerelease" => Some(MovementFamily::Q2Rerelease),
            "q3" => Some(MovementFamily::Q3),
            _ => None,
        }
    }
}

/// A provider constructor for one family (TS `create*Provider`).
pub type MovementProviderFactory = Box<dyn Fn(ProviderId) -> Box<dyn MovementProvider>>;

/// Whether a provider kind belongs to a family.
pub fn validate_provider_kind(provider_kind: &str, family: MovementFamily) -> bool {
    provider_kind == family.kind()
}

/// The family of a dispatch input.
pub fn provider_family_for_input(input: &MovementInput) -> MovementFamily {
    match input {
        MovementInput::Q1Netquake(_) => MovementFamily::Q1Netquake,
        MovementInput::Q1Quakeworld(_) => MovementFamily::Q1Quakeworld,
        MovementInput::Q2Classic(_) => MovementFamily::Q2Classic,
        MovementInput::Q2Rerelease(_) => MovementFamily::Q2Rerelease,
        MovementInput::Q3(_) => MovementFamily::Q3,
    }
}

/// Registry of live movement providers keyed by family.
pub struct MovementProviderRegistry {
    providers: HashMap<MovementFamily, Box<dyn MovementProvider>>,
}

impl MovementProviderRegistry {
    pub fn new() -> Self {
        MovementProviderRegistry {
            providers: HashMap::new(),
        }
    }

    /// Register one provider; its `kind()` must name a known
    /// family and must not duplicate a registered family.
    pub fn register(&mut self, provider: Box<dyn MovementProvider>) -> Result<(), String> {
        let family = MovementFamily::from_kind(provider.kind()).ok_or_else(|| {
            format!("unknown movement provider kind: {}", provider.kind())
        })?;
        if self.providers.contains_key(&family) {
            return Err(format!(
                "duplicate movement provider family: {}",
                family.kind()
            ));
        }
        self.providers.insert(family, provider);
        Ok(())
    }

    /// Create one provider through its family factory and
    /// register it (kind validation included).
    pub fn create(
        &mut self,
        family: MovementFamily,
        id: ProviderId,
        factory: MovementProviderFactory,
    ) -> Result<(), String> {
        let provider = factory(id);
        if provider.kind() != family.kind() {
            return Err(format!(
                "movement factory kind mismatch: expected {}, got {}",
                family.kind(),
                provider.kind()
            ));
        }
        self.register(provider)
    }

    /// Select the provider for a family, or report the absence.
    pub fn select(&self, family: MovementFamily) -> Result<&dyn MovementProvider, String> {
        self.providers.get(&family).map(|provider| **provider as &dyn _).ok_or_else(|| {
            format!("no movement provider registered for family: {}", family.kind())
        })
    }

    /// Borrow the provider for a family, if registered.
    pub fn get(&self, family: MovementFamily) -> Option<&dyn MovementProvider> {
        self.providers.get(&family).map(|provider| **provider as &dyn _)
    }

    /// Registered families.
    pub fn families_registered(&self) -> Vec<MovementFamily> {
        MovementFamily::all()
            .into_iter()
            .filter(|family| self.providers.contains_key(family))
            .collect()
    }

    /// Register several providers, validating each in order.
    pub fn register_all(
        &mut self,
        providers: Vec<Box<dyn MovementProvider>>,
    ) -> Result<(), String> {
        for provider in providers {
            self.register(provider)?;
        }
        Ok(())
    }
}

/// Q1 NetQuake delegate: forwards `move_q1` to the injected
/// physics (TS `createQ1MovementProvider`).
pub struct DelegateQ1NetquakeProvider {
    pub id: ProviderId,
    pub move_fn: Box<dyn Fn(&Q1MovementInput, &dyn MovementServices) -> Q1MovementResult>,
}

impl MovementProvider for DelegateQ1NetquakeProvider {
    fn kind(&self) -> &'static str {
        "q1-netquake"
    }
    fn id(&self) -> &ProviderId {
        &self.id
    }
    fn move_q1(
        &self,
        input: &Q1MovementInput,
        services: &dyn MovementServices,
    ) -> Q1MovementResult {
        (self.move_fn)(input, services)
    }
}

/// QuakeWorld delegate (TS `createQwMovementProvider`).
pub struct DelegateQ1QuakeworldProvider {
    pub id: ProviderId,
    pub move_fn: Box<dyn Fn(&QwMovementInput, &dyn MovementServices) -> QwMovementResult>,
}

impl MovementProvider for DelegateQ1QuakeworldProvider {
    fn kind(&self) -> &'static str {
        "q1-quakeworld"
    }
    fn id(&self) -> &ProviderId {
        &self.id
    }
    fn move_qw(
        &self,
        input: &QwMovementInput,
        services: &dyn MovementServices,
    ) -> QwMovementResult {
        (self.move_fn)(input, services)
    }
}

/// Q2 classic delegate (TS `createQ2ClassicMovementProvider`).
pub struct DelegateQ2ClassicProvider {
    pub id: ProviderId,
    pub move_fn: Box<dyn Fn(&Q2MovementInput, &dyn MovementServices) -> Q2MovementResult>,
}

impl MovementProvider for DelegateQ2ClassicProvider {
    fn kind(&self) -> &'static str {
        "q2-classic"
    }
    fn id(&self) -> &ProviderId {
        &self.id
    }
    fn move_q2(
        &self,
        input: &Q2MovementInput,
        services: &dyn MovementServices,
    ) -> Q2MovementResult {
        (self.move_fn)(input, services)
    }
}

/// Q2 rerelease delegate (TS `createQ2RereleaseMovementProvider`).
pub struct DelegateQ2RereleaseProvider {
    pub id: ProviderId,
    pub move_fn:
        Box<dyn Fn(&Q2RereleaseMovementInput, &dyn MovementServices) -> Q2RereleaseMovementResult>,
}

impl MovementProvider for DelegateQ2RereleaseProvider {
    fn kind(&self) -> &'static str {
        "q2-rerelease"
    }
    fn id(&self) -> &ProviderId {
        &self.id
    }
    fn move_q2_rerelease(
        &self,
        input: &Q2RereleaseMovementInput,
        services: &dyn MovementServices,
    ) -> Q2RereleaseMovementResult {
        (self.move_fn)(input, services)
    }
}

/// Q3 delegate (TS `createQ3MovementProvider`).
pub struct DelegateQ3Provider {
    pub id: ProviderId,
    pub move_fn: Box<dyn Fn(&Q3MovementInput, &dyn MovementServices) -> Q3MovementResult>,
}

impl MovementProvider for DelegateQ3Provider {
    fn kind(&self) -> &'static str {
        "q3"
    }
    fn id(&self) -> &ProviderId {
        &self.id
    }
    fn move_q3(
        &self,
        input: &Q3MovementInput,
        services: &dyn MovementServices,
    ) -> Q3MovementResult {
        (self.move_fn)(input, services)
    }
}

/// `createQ1MovementProvider` world-side wrapper.
pub fn create_q1_netquake_provider(
    id: ProviderId,
    move_fn: Box<dyn Fn(&Q1MovementInput, &dyn MovementServices) -> Q1MovementResult>,
) -> Box<dyn MovementProvider> {
    Box::new(DelegateQ1NetquakeProvider { id, move_fn })
}

/// `createQwMovementProvider` world-side wrapper.
pub fn create_q1_quakeworld_provider(
    id: ProviderId,
    move_fn: Box<dyn Fn(&QwMovementInput, &dyn MovementServices) -> QwMovementResult>,
) -> Box<dyn MovementProvider> {
    Box::new(DelegateQ1QuakeworldProvider { id, move_fn })
}

/// `createQ2ClassicMovementProvider` world-side wrapper.
pub fn create_q2_classic_provider(
    id: ProviderId,
    move_fn: Box<dyn Fn(&Q2MovementInput, &dyn MovementServices) -> Q2MovementResult>,
) -> Box<dyn MovementProvider> {
    Box::new(DelegateQ2ClassicProvider { id, move_fn })
}

/// `createQ2RereleaseMovementProvider` world-side wrapper.
pub fn create_q2_rerelease_provider(
    id: ProviderId,
    move_fn: Box<dyn Fn(&Q2RereleaseMovementInput, &dyn MovementServices) -> Q2RereleaseMovementResult>,
) -> Box<dyn MovementProvider> {
    Box::new(DelegateQ2RereleaseProvider { id, move_fn })
}

/// `createQ3MovementProvider` world-side wrapper.
pub fn create_q3_provider(
    id: ProviderId,
    move_fn: Box<dyn Fn(&Q3MovementInput, &dyn MovementServices) -> Q3MovementResult>,
) -> Box<dyn MovementProvider> {
    Box::new(DelegateQ3Provider { id, move_fn })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_kinds_match_oracle() {
        let oracle = [
            "q1-netquake",
            "q1-quakeworld",
            "q2-classic",
            "q2-rerelease",
            "q3",
        ];
        for (family, kind) in MovementFamily::all().into_iter().zip(oracle) {
            assert_eq!(family.kind(), kind);
            assert_eq!(MovementFamily::from_kind(kind), Some(family));
            assert!(validate_provider_kind(kind, family));
        }
        assert_eq!(MovementFamily::from_kind("q9"), None);
        assert!(!validate_provider_kind("q3", MovementFamily::Q1Netquake));
    }

    #[test]
    fn registry_selects_per_family() {
        let mut registry = MovementProviderRegistry::new();
        registry.register(create_q1_netquake_provider(
            "p-q1".to_string(),
            Box::new(|_, _| panic!("q1 move must not run")),
        )).unwrap();
        registry.register(create_q1_quakeworld_provider(
            "p-qw".to_string(),
            Box::new(|_, _| panic!("qw move must not run")),
        )).unwrap();
        registry.register(create_q2_classic_provider(
            "p-q2".to_string(),
            Box::new(|_, _| panic!("q2 move must not run")),
        )).unwrap();
        registry.register(create_q2_rerelease_provider(
            "p-q2rr".to_string(),
            Box::new(|_, _| panic!("q2rr move must not run")),
        )).unwrap();
        registry.register(create_q3_provider(
            "p-q3".to_string(),
            Box::new(|_, _| panic!("q3 move must not run")),
        )).unwrap();
        let expected = [
            ("q1-netquake", "p-q1"),
            ("q1-quakeworld", "p-qw"),
            ("q2-classic", "p-q2"),
            ("q2-rerelease", "p-q2rr"),
            ("q3", "p-q3"),
        ];
        for (family, (kind, id)) in MovementFamily::all().into_iter().zip(expected) {
            let provider = registry.select(family).unwrap();
            assert_eq!(provider.kind(), kind);
            assert_eq!(provider.id().as_str(), id);
            assert!(registry.get(family).is_some());
        }
        assert_eq!(registry.families_registered().len(), 5);
    }

    #[test]
    fn factory_rejects_mismatched_kind() {
        let mut registry = MovementProviderRegistry::new();
        let bad: MovementProviderFactory = Box::new(|id| {
            create_q3_provider(id, Box::new(|_, _| panic!("must not run")))
        });
        let error = registry.create(MovementFamily::Q1Netquake, "bad".to_string(), bad).err().unwrap();
        assert!(error.contains("kind mismatch"), "{error}");
        // Absent family reports the missing selection.
        let error = registry.select(MovementFamily::Q3).err().unwrap();
        assert!(error.contains("no movement provider"), "{error}");
    }

    #[test]
    fn duplicate_and_unknown_rejected() {
        let mut registry = MovementProviderRegistry::new();
        registry.register(create_q3_provider(
            "p1".to_string(),
            Box::new(|_, _| panic!("must not run")),
        )).unwrap();
        let duplicate = create_q3_provider(
            "p2".to_string(),
            Box::new(|_, _| panic!("must not run")),
        );
        let error = registry.register(duplicate).err().unwrap();
        assert!(error.contains("duplicate"), "{error}");
        // An unknown kind never enters the registry.
        struct Bad;
        impl MovementProvider for Bad {
            fn kind(&self) -> &'static str {
                "q9-unknown"
            }
            fn id(&self) -> &ProviderId {
                static ID: std::sync::OnceLock<ProviderId> = std::sync::OnceLock::new();
                ID.get_or_init(|| "bad".to_string())
            }
        }
        let error = registry.register(Box::new(Bad)).err().unwrap();
        assert!(error.contains("unknown"), "{error}");
    }

    #[test]
    fn delegate_kinds_match_factories() {
        let q1 = create_q1_netquake_provider(
            "a".to_string(),
            Box::new(|_, _| panic!("must not run")),
        );
        assert_eq!(q1.kind(), "q1-netquake");
        assert_eq!(q1.id().as_str(), "a");
        let q3 = create_q3_provider(
            "b".to_string(),
            Box::new(|_, _| panic!("must not run")),
        );
        assert_eq!(q3.kind(), "q3");
        assert_eq!(q3.id().as_str(), "b");
    }
}
