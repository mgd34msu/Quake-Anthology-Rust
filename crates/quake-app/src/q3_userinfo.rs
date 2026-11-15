// SPDX-License-Identifier: GPL-2.0-or-later
//! Q3 client userinfo and cvar initialization.
//! Port of `src/app/bootstrap/q3-client/userinfo.ts`
//! (`q3ClientModel`, `applyQ3ProxyModel`, `initializeQ3ClientCvars`,
//! `applyServerSystemInfo`).

use quake_core::cvars::{CvarFlag, CvarRegistry};

fn flags(items: &[CvarFlag]) -> u32 {
    items.iter().map(|item| item.as_u32()).sum()
}

/// `q3ClientModel`: foreign bodies render through unified presentation.
pub fn q3_client_model(character: &str, model: &str) -> String {
    if character == "q3" {
        model.to_string()
    } else {
        "sarge".to_string()
    }
}

/// `applyQ3ProxyModel`: keep retained foreign model names out of Q3
/// CS_PLAYERS.
pub fn apply_q3_proxy_model(cvars: &mut CvarRegistry, character: &str) {
    if character == "q3" {
        return;
    }
    for name in ["model", "headmodel", "team_model", "team_headmodel"] {
        if cvars.get(name).is_some() {
            cvars.set(name, "sarge/default");
        }
    }
}

/// `initializeQ3ClientCvars`
pub fn initialize_q3_client_cvars(cvars: &mut CvarRegistry, name: &str, model: &str) {
    let temporary = flags(&[CvarFlag::Temporary]);
    let archive_user_info = flags(&[CvarFlag::Archive, CvarFlag::UserInfo]);
    let archive = flags(&[CvarFlag::Archive]);
    let user_info = flags(&[CvarFlag::UserInfo]);
    cvars.register("cl_timeNudge", "0", temporary);
    cvars.register("rate", "25000", archive_user_info);
    cvars.register("cl_maxpackets", "30", archive);
    cvars.register("cl_packetdup", "1", archive);
    cvars.register("snaps", "20", archive_user_info);
    cvars.register("name", name, archive_user_info);
    let default_model = format!("{model}/default");
    for model_name in ["model", "headmodel", "team_model", "team_headmodel"] {
        cvars.register(model_name, &default_model, archive_user_info);
    }
    for (option, value) in [
        ("color1", "4"),
        ("color2", "5"),
        ("sex", "male"),
        ("cl_anonymous", "0"),
        ("cg_predictItems", "1"),
    ] {
        cvars.register(option, value, archive_user_info);
    }
    cvars.register("teamtask", "0", user_info);
    cvars.register("password", "", user_info);
    cvars.register("handicap", "100", archive_user_info);
    cvars.register("cl_maxPing", "800", archive);
    cvars.register("cl_serverStatusResendTime", "750", flags(&[CvarFlag::None]));
    cvars.register("sv_master1", "master.quake3arena.com", flags(&[CvarFlag::None]));
}

/// `applyServerSystemInfo`: CL_SystemInfoChanged semantics.
pub fn apply_server_system_info(cvars: &mut CvarRegistry, info: &str, skip: &dyn Fn(&str) -> bool) {
    let fields: Vec<&str> = info.split('\\').collect();
    let start = usize::from(!fields.is_empty() && fields[0].is_empty());
    for index in (start..fields.len()).step_by(2) {
        let name = fields.get(index);
        let value = fields.get(index + 1);
        let (name, value) = match (name, value) {
            (Some(name), Some(value)) if !name.is_empty() => (*name, *value),
            _ => continue,
        };
        if name.to_ascii_lowercase() == "cl_allowdownload" || skip(name) {
            continue;
        }
        let archived = cvars.get(name).map(|read| read.flags & CvarFlag::Archive.as_u32() != 0).unwrap_or(false);
        if archived {
            continue;
        }
        cvars.set(name, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use quake_contracts::common::{CommandContext, CommandDialect, CommandOrigin};
    use quake_contracts::identity::create_identity_owner;

    fn registry() -> CvarRegistry {
        let owner = create_identity_owner("test");
        CvarRegistry::new(
            CommandDialect::Q3,
            CommandContext {
                session: owner.session().clone(),
                origin: CommandOrigin::LocalConsole,
                producer: None,
            },
        )
    }

    #[test]
    fn proxy_model_replaces_foreign_bodies() {
        assert_eq!(q3_client_model("q3", "orion"), "orion");
        assert_eq!(q3_client_model("q2", "orion"), "sarge");
        let mut cvars = registry();
        initialize_q3_client_cvars(&mut cvars, "Ranger", "orion");
        assert_eq!(cvars.get("model").unwrap().value, "orion/default");
        apply_q3_proxy_model(&mut cvars, "q3");
        assert_eq!(cvars.get("model").unwrap().value, "orion/default");
        apply_q3_proxy_model(&mut cvars, "q2");
        assert_eq!(cvars.get("model").unwrap().value, "sarge/default");
    }

    #[test]
    fn initialization_registers_core_set() {
        let mut cvars = registry();
        initialize_q3_client_cvars(&mut cvars, "Ranger", "orion");
        assert_eq!(cvars.get("rate").unwrap().value, "25000");
        assert_eq!(cvars.get("name").unwrap().value, "Ranger");
        assert_eq!(cvars.get("handicap").unwrap().value, "100");
        assert!(cvars.get("cl_timeNudge").is_some());
    }

    #[test]
    fn system_info_skips_archived_and_downloads() {
        let mut cvars = registry();
        initialize_q3_client_cvars(&mut cvars, "Ranger", "orion");
        apply_server_system_info(&mut cvars, "\\cl_maxPing\\400\\cl_allowdownload\\0\\name\\Other", &|_| false);
        assert!(cvars.get("cl_allowdownload").is_none());
        // `name` is archived, so the server value is ignored.
        assert_eq!(cvars.get("name").unwrap().value, "Ranger");
        // `cl_maxPing` is archive-only (not userinfo), so it is skipped too.
        assert_eq!(cvars.get("cl_maxPing").unwrap().value, "800");
    }
}
