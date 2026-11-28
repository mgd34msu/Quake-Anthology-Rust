// SPDX-License-Identifier: GPL-2.0-or-later
//! Client SOCKS settings.
//! Port of `src/app/bootstrap/network/socks-settings.ts`
//! (`ClientSocksSettings`).

use quake_contracts::common::{CommandContext, CommandDialect};
use quake_core::cvars::{CvarFlag, CvarRegistry};

/// SOCKS cvar defaults (archive/latch flags).
pub const SOCKS_CVAR_DEFAULTS: [(&str, &str); 5] = [
    ("net_socksEnabled", "0"),
    ("net_socksServer", ""),
    ("net_socksPort", "1080"),
    ("net_socksUsername", ""),
    ("net_socksPassword", ""),
];

/// Whether SOCKS is enabled.
pub fn socks_enabled(integer_value: i64) -> bool {
    integer_value != 0
}

/// SOCKS connection arguments.
#[derive(Clone, Debug, PartialEq)]
pub struct SocksConnection {
    pub server: String,
    pub port: i64,
    pub username: String,
    pub password: String,
}

/// Assemble the connection from setting values.
///
/// The port is masked to 16 bits; disabled settings return `None`.
pub fn socks_connection(
    enabled: Option<i64>,
    server: &str,
    port: Option<i64>,
    username: &str,
    password: &str,
) -> Option<SocksConnection> {
    if !socks_enabled(enabled.unwrap_or(0)) {
        return None;
    }
    Some(SocksConnection {
        server: server.to_string(),
        port: port.unwrap_or(1080) & 65535,
        username: username.to_string(),
        password: password.to_string(),
    })
}

/// `ClientSocksSettings` (`app/bootstrap/network/socks-settings.ts`): the
/// Q3 archive/latch registry for the remote SOCKS family.
pub struct ClientSocksSettings {
    pub cvars: CvarRegistry,
}

impl ClientSocksSettings {
    /// TS constructor: a Q3-dialect registry with the SOCKS cvars registered
    /// with archive/latch flags.
    pub fn new(context: CommandContext) -> Self {
        let mut cvars = CvarRegistry::new(CommandDialect::Q3, context);
        let flags = (CvarFlag::Archive as u32) | (CvarFlag::Latch as u32);
        for (name, value) in SOCKS_CVAR_DEFAULTS {
            cvars.register(name, value, flags);
        }
        Self { cvars }
    }

    /// `route` owner leg: this registry when it owns `name`, else the base owner.
    pub fn route_owner<'a>(&'a self, name: &str, base_owner: &'a CvarRegistry) -> &'a CvarRegistry {
        if self.cvars.find(name).is_some() {
            &self.cvars
        } else {
            base_owner
        }
    }

    /// `route` visible leg: the base registries with this one appended.
    pub fn route_visible<'a>(&'a self, base: &[&'a CvarRegistry]) -> Vec<&'a CvarRegistry> {
        let mut visible = base.to_vec();
        visible.push(&self.cvars);
        visible
    }

    /// `connect` on the settings registry (`cvars = this.cvars` in TS).
    pub fn connect(
        &mut self,
        transport: &mut dyn FnMut(SocksConnection) -> Result<(), String>,
    ) -> Result<(), String> {
        connect_socks(&mut self.cvars, transport)
    }
}

/// `ClientSocksSettings.connect` (`socks-settings.ts`): apply latched values,
/// then hand the assembled connection to the transport when SOCKS is enabled.
/// The transport closure models the `Pick<UdpTransport, "connectSocks">` seam.
pub fn connect_socks(
    cvars: &mut CvarRegistry,
    transport: &mut dyn FnMut(SocksConnection) -> Result<(), String>,
) -> Result<(), String> {
    cvars.apply_latched(None);
    let Some(connection) = socks_connection(
        cvars
            .get("net_socksEnabled")
            .map(|read| i64::from(read.integer_value)),
        &cvars.variable_string("net_socksServer"),
        cvars
            .get("net_socksPort")
            .map(|read| i64::from(read.integer_value)),
        &cvars.variable_string("net_socksUsername"),
        &cvars.variable_string("net_socksPassword"),
    ) else {
        return Ok(());
    };
    transport(connection)
}
