// SPDX-License-Identifier: GPL-2.0-or-later
//! Powerup timers.
//! Port of `src/app/bootstrap/simulation/powerup-timers.ts`:
//! Q1/Q2/Q3 active powerup timers.

/// Active powerup timer.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerupTimer {
    pub item: String,
    pub label: String,
    pub remaining_seconds: f64,
}

/// Q2 base powerup expiries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2BasePowerups {
    pub quad_until: f64,
    pub invulnerability_until: f64,
    pub enviro_until: f64,
    pub breather_until: f64,
    pub haste_until: f64,
    pub regen_until: f64,
    pub flight_until: f64,
    pub invis_until: f64,
}

/// Q2 expansion powerup expiries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Q2ExpansionPowerups {
    pub quad_fire_until: f64,
    pub double_until: f64,
    pub ir_until: f64,
}

/// `q2PowerupTimers` in `src/app/bootstrap/simulation/powerup-timers.ts`.
pub fn q2_powerup_timers(
    base: &Q2BasePowerups,
    expansion: Option<&Q2ExpansionPowerups>,
    now: f64,
) -> Vec<PowerupTimer> {
    let mut timers = vec![
        ("q2:item_quad", "Quad Damage", base.quad_until - now),
        (
            "q2:item_quadfire",
            "DualFire Damage",
            expansion.map_or(-now, |expansion| expansion.quad_fire_until - now),
        ),
        (
            "q2:item_double",
            "Double Damage",
            expansion.map_or(-now, |expansion| expansion.double_until - now),
        ),
        (
            "q2:item_invulnerability",
            "Invulnerability",
            base.invulnerability_until - now,
        ),
        (
            "q2:item_enviro",
            "Environment Suit",
            base.enviro_until - now,
        ),
        ("q2:item_breather", "Rebreather", base.breather_until - now),
        (
            "q2:item_ir_goggles",
            "IR Goggles",
            expansion.map_or(-now, |expansion| expansion.ir_until - now),
        ),
        ("q3:item_haste", "Haste", base.haste_until - now),
        ("q3:item_regen", "Regeneration", base.regen_until - now),
        ("q3:item_flight", "Flight", base.flight_until - now),
        ("q3:item_invis", "Invisibility", base.invis_until - now),
    ];
    timers.retain(|(_, _, remaining)| *remaining > 0.0);
    timers
        .into_iter()
        .map(|(item, label, remaining_seconds)| PowerupTimer {
            item: item.to_string(),
            label: label.to_string(),
            remaining_seconds,
        })
        .collect()
}

/// `q1Timers` in `src/app/bootstrap/simulation/powerup-timers.ts`.
pub const Q1_TIMERS: &[(&str, &str, &str)] = &[
    ("quad", "q1:item_artifact_super_damage", "Quad Damage"),
    (
        "invulnerability",
        "q1:item_artifact_invulnerability",
        "Invulnerability",
    ),
    (
        "invisibility",
        "q1:item_artifact_invisibility",
        "Invisibility",
    ),
    ("suit", "q1:item_artifact_envirosuit", "Environment Suit"),
    ("mg3:lavasuit", "q1:item_artifact_lavasuit", "Lava Suit"),
    ("hipnotic:wetsuit", "q1:item_artifact_wetsuit", "Wetsuit"),
    (
        "hipnotic:empathy",
        "q1:item_artifact_empathy_shields",
        "Empathy Shields",
    ),
    ("rogue:shield", "q1:item_powerup_shield", "Power Shield"),
    ("rogue:antigrav", "q1:item_powerup_belt", "Anti-gravity Belt"),
    ("q3:haste", "q3:item_haste", "Haste"),
    ("q3:regen", "q3:item_regen", "Regeneration"),
    ("q3:flight", "q3:item_flight", "Flight"),
];

/// `q1PowerupTimers` in `src/app/bootstrap/simulation/powerup-timers.ts`.
pub fn q1_powerup_timers(powerups: &[(&str, f64)], now_seconds: f64) -> Vec<PowerupTimer> {
    powerups
        .iter()
        .filter_map(|(kind, expires)| {
            let (_, item, label) = Q1_TIMERS.iter().find(|(entry, _, _)| entry == kind)?;
            let remaining_seconds = expires - now_seconds;
            if remaining_seconds <= 0.0 {
                return None;
            }
            Some(PowerupTimer {
                item: (*item).to_string(),
                label: (*label).to_string(),
                remaining_seconds,
            })
        })
        .collect()
}

/// `q3PublicPowerupTimers` in
/// `src/app/bootstrap/simulation/powerup-timers.ts`.
pub const Q3_TIMERS: &[(i32, &str, &str)] = &[
    (1, "q3:item_quad", "Quad Damage"),
    (2, "q3:item_enviro", "Battle Suit"),
    (3, "q3:item_haste", "Haste"),
    (4, "q3:item_invis", "Invisibility"),
    (5, "q3:item_regen", "Regeneration"),
    (6, "q3:item_flight", "Flight"),
];

pub fn q3_public_powerup_timers(
    expires: &impl Fn(i32) -> f64,
    now_milliseconds: f64,
) -> Vec<PowerupTimer> {
    Q3_TIMERS
        .iter()
        .map(|(powerup, item, label)| PowerupTimer {
            item: (*item).to_string(),
            label: (*label).to_string(),
            remaining_seconds: (expires(*powerup) - now_milliseconds) / 1000.0,
        })
        .filter(|timer| timer.remaining_seconds > 0.0)
        .collect()
}

/// `q3PowerupTimers` in
/// `src/app/bootstrap/simulation/powerup-timers.ts`. When the client is
/// following another client, the followed client's powerups and
/// invulnerability timer are shown instead.
pub fn q3_powerup_timers<'a>(
    client: &'a quake_content::game_state::GameClient,
    now_milliseconds: f64,
    client_at: &dyn Fn(i32) -> &'a quake_content::game_state::GameClient,
) -> Vec<PowerupTimer> {
    let viewed = if (client.ps.pm_flags & quake_movement::q3_timers::MF_FOLLOW) != 0 {
        client_at(client.ps.client_num)
    } else {
        client
    };
    let mut timers = q3_public_powerup_timers(
        &|powerup| viewed.ps.powerups.get(powerup as usize) as f64,
        now_milliseconds,
    );
    let invulnerability = PowerupTimer {
        item: "q3:holdable_invulnerability".to_string(),
        label: "Invulnerability".to_string(),
        remaining_seconds: (viewed.invulnerability_time as f64 - now_milliseconds) / 1000.0,
    };
    if invulnerability.remaining_seconds > 0.0 {
        timers.push(invulnerability);
    }
    timers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn powerup_timers() {
        let base = Q2BasePowerups {
            quad_until: 100.0,
            invulnerability_until: 50.0,
            ..Default::default()
        };
        let timers = q2_powerup_timers(&base, None, 60.0);
        assert_eq!(timers.len(), 1);
        assert_eq!(timers[0].item, "q2:item_quad");
        assert_eq!(timers[0].remaining_seconds, 40.0);
        let expansion = Q2ExpansionPowerups {
            double_until: 90.0,
            ..Default::default()
        };
        let timers = q2_powerup_timers(&base, Some(&expansion), 60.0);
        assert_eq!(timers.len(), 2);
        let q1 = q1_powerup_timers(&[("quad", 100.0), ("suit", 50.0)], 60.0);
        assert_eq!(q1.len(), 1);
        assert_eq!(q1[0].item, "q1:item_artifact_super_damage");
        assert_eq!(q1[0].remaining_seconds, 40.0);
        let q3 = q3_public_powerup_timers(&|powerup| {
            if powerup == 1 { 61_000.0 } else { 0.0 }
        }, 60_000.0);
        assert_eq!(q3.len(), 1);
        assert_eq!(q3[0].item, "q3:item_quad");
        assert_eq!(q3[0].remaining_seconds, 1.0);

        let mut client = quake_content::game_state::GameClient::new("baseq3");
        client.ps.powerups.set(1, 61_000);
        client.invulnerability_time = 62_500;
        let timers = q3_powerup_timers(&client, 60_000.0, &|_| &client);
        assert_eq!(timers.len(), 2);
        assert_eq!(timers[0].item, "q3:item_quad");
        assert_eq!(timers[0].remaining_seconds, 1.0);
        assert_eq!(timers[1].item, "q3:holdable_invulnerability");
        assert_eq!(timers[1].remaining_seconds, 2.5);

        let mut followed = quake_content::game_state::GameClient::new("baseq3");
        followed.ps.powerups.set(3, 60_750);
        followed.invulnerability_time = 59_000;
        let mut observer = quake_content::game_state::GameClient::new("baseq3");
        observer.ps.pm_flags |= quake_movement::q3_timers::MF_FOLLOW;
        observer.ps.client_num = 7;
        observer.ps.powerups.set(1, 99_000);
        let followed_timers = q3_powerup_timers(&observer, 60_000.0, &|client_number| {
            assert_eq!(client_number, 7);
            &followed
        });
        assert_eq!(followed_timers.len(), 1);
        assert_eq!(followed_timers[0].item, "q3:item_haste");
        assert_eq!(followed_timers[0].remaining_seconds, 0.75);
    }
}
