// SPDX-License-Identifier: GPL-2.0-or-later
//! Quake Anthology executable (Rust port).
//! Port of `src/main.ts` command surface (subset).

mod redact;

const VERSION: &str = env!("CARGO_PKG_VERSION");

fn print_version() {
    println!("Quake Anthology {}", VERSION);
}

fn print_help() {
    println!(
        "Quake Anthology {} (Rust port)\n\nUSAGE: quake-anthology [OPTIONS]\n\nOPTIONS:\n  --version              Print version\n  --help                 Print help\n  --list-content         Discover installed content\n  --content-root PATH    Game data root (folder containing id1/baseq2/baseq3)\n  --steam                Search only Steam libraries\n  --menu                 Open the menu (default when no selection)\n  --game ID              Select product (e.g. q1-classic-id1)\n  --map NAME             Select map\n  --map-game FAMILY      Select map family\n  --movement PROVIDER    Select movement provider\n  --character PROVIDER   Select character provider\n  --mode MODE            Select mode\n  --renderer BACKEND     gl (default) or cpu\n  --gamma VALUE          0.5..3 brightness\n  --dedicated            Headless server\n  --listen PORT          Listen for native protocol\n  --listen-q2 PORT       Listen for Q2 protocol\n  --listen-unified PORT  Listen for qts:// transport\n\nSEE ALSO: docs/playing.md, docs/server-guide.md in the TypeScript tree.\n",
        VERSION
    );
}

#[derive(Debug, Default)]
struct Options {
    content_root: Option<String>,
    list_content: bool,
    steam: bool,
    dedicated: bool,
    game: Option<String>,
    game_map: Option<String>,
}

fn parse_args(args: &[String]) -> Result<Option<Options>, String> {
    let mut options = Options::default();
    let mut iter = args.iter().peekable();
    let mut first = true;
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--version" => {
                print_version();
                return Ok(None);
            }
            "--help" | "-h" => {
                print_help();
                return Ok(None);
            }
            "--list-content" => options.list_content = true,
            "--steam" => options.steam = true,
            "--menu" => {}
            "--dedicated" => options.dedicated = true,
            "--content-root" => {
                let value = iter.next().ok_or("--content-root requires a value")?;
                options.content_root = Some(value.clone());
            }
            "--game" => {
                let value = iter.next().ok_or("--game requires a value")?;
                options.game = Some(value.clone());
            }
            "--map" => {
                let value = iter.next().ok_or("--map requires a value")?;
                options.game_map = Some(value.clone());
            }
            "--map-game" | "--movement" | "--character" | "--mode"
            | "--renderer" | "--gamma" | "--listen" | "--listen-q2" | "--listen-unified" => {
                if iter.next().is_none() {
                    return Err(format!("{} requires a value", arg));
                }
            }
            _ if arg.starts_with("--content-root=") => {
                options.content_root = Some(arg["--content-root=".len()..].to_string());
            }
            _ if first && !arg.starts_with('-') => {
                return Err(format!("unknown argument: {}", arg));
            }
            _ => {
                // Unknown flags ignored for forward compatibility,
                // except a bare first positional which is a usage error.
                if first && !arg.starts_with('-') {
                    return Err(format!("unknown argument: {}", arg));
                }
            }
        }
        first = false;
    }
    Ok(Some(options))
}

/// Create a simulation, add a local client, and tick 60 frames.
fn run_simulation(game: &str, map: &str, dedicated: bool) -> Result<u64, String> {
    use quake_app::simulation_runtime::{
        create_simulation, SimulationOptions, SourceRuntime, SourceRuntimeKind,
    };
    let runtime = SourceRuntime {
        kind: SourceRuntimeKind::Q1,
        product: game.to_string(),
        edition: "classic".to_string(),
    };
    let options = SimulationOptions {
        recipe: game.to_string(),
        map: map.to_string(),
        mode: "coop".to_string(),
        skill: 1,
        seed: 1,
        max_clients: 1,
        dedicated,
    };
    create_simulation(options, runtime).and_then(|mut sim| {
        sim.add_client("player".to_string())?;
        sim.tick(60)
    })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let options = match parse_args(&args) {
        Ok(Some(opts)) => opts,
        Ok(None) => return,
        Err(message) => {
            eprintln!("{}", message);
            std::process::exit(1);
        }
    };

    if options.list_content {
        let root = options
            .content_root
            .clone()
            .unwrap_or_else(|| ".".to_string());
        let path = std::path::Path::new(&root);
        for (family, found) in quake_content::resolve_game_roots(path) {
            let status = if found.is_some() {
                "installed"
            } else {
                "missing"
            };
            println!("{}\t{}\t{}", family.as_str(), status, family.as_str());
        }
        return;
    }

    if let Some(game) = options.game.clone() {
        if let Some(map) = options.game_map.clone() {
            use quake_app::simulation_runtime::{
                create_simulation, SimulationOptions, SourceRuntime, SourceRuntimeKind,
            };
            let runtime = SourceRuntime {
                kind: SourceRuntimeKind::Q1,
                product: game.clone(),
                edition: "classic".to_string(),
            };
            let options = SimulationOptions {
                recipe: game.clone(),
                map: map.clone(),
                mode: "coop".to_string(),
                skill: 1,
                seed: 1,
                max_clients: 1,
                dedicated: options.dedicated,
            };
            match create_simulation(options, runtime).and_then(|mut sim| {
                sim.add_client("player".to_string())?;
                sim.tick(60)
            }) {
                Ok(frame) => println!(
                    "Quake Anthology {} ({game} map {map} frame {frame})",
                    VERSION
                ),
                Err(err) => {
                    eprintln!("{err}");
                    std::process::exit(1);
                }
            }
            return;
        }
    }

    // Default entry (menu launch): start a simulation with default
    // selections, matching the `--game`/`--map` path below.
    if options.game.is_none() && !options.dedicated {
        let game = "q1-classic-id1".to_string();
        let map = options
            .game_map
            .clone()
            .unwrap_or_else(|| "start".to_string());
        match run_simulation(&game, &map, false) {
            Ok(frame) => println!(
                "Quake Anthology {} (menu {game} map {map} frame {frame})",
                VERSION
            ),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
        return;
    }

    use quake_app::simulation_runtime::{
        create_simulation, SimulationOptions, SourceRuntime, SourceRuntimeKind,
    };
    if options.dedicated {
        let game = options.game.clone().unwrap_or_else(|| "q1-classic-id1".to_string());
        let runtime = SourceRuntime {
            kind: SourceRuntimeKind::Q1,
            product: game.clone(),
            edition: "classic".to_string(),
        };
        let options = SimulationOptions {
            recipe: game.clone(),
            map: options.game_map.clone().unwrap_or_else(|| "start".to_string()),
            mode: "deathmatch".to_string(),
            skill: 1,
            seed: 1,
            max_clients: 1,
            dedicated: true,
        };
        match create_simulation(options, runtime).and_then(|mut sim| {
            sim.add_client("player".to_string())?;
            sim.tick(60)
        }) {
            Ok(frame) => println!("Quake Anthology {} (dedicated server frame {frame})", VERSION),
            Err(err) => {
                eprintln!("{err}");
                std::process::exit(1);
            }
        }
        return;
    }
    // `--game` without `--map` or stray paths reach here: default launch.
    let game = options.game.clone().unwrap_or_else(|| "q1-classic-id1".to_string());
    let map = options
        .game_map
        .clone()
        .unwrap_or_else(|| "start".to_string());
    match run_simulation(&game, &map, options.dedicated) {
        Ok(frame) => println!(
            "Quake Anthology {} (menu {game} map {map} frame {frame})",
            VERSION
        ),
        Err(err) => {
            eprintln!("{err}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    #[test]
    fn default_entry_is_menu() {
        let options = parse_args(&args(&[])).unwrap().unwrap();
        assert!(options.game.is_none());
        assert!(!options.dedicated);
        assert!(!options.list_content);
    }

    #[test]
    fn game_and_map_parse() {
        let options = parse_args(&args(&["--game", "q1-classic-id1", "--map", "start"]))
            .unwrap()
            .unwrap();
        assert_eq!(options.game.as_deref(), Some("q1-classic-id1"));
        assert_eq!(options.game_map.as_deref(), Some("start"));
    }

    #[test]
    fn dedicated_parses() {
        let options = parse_args(&args(&["--dedicated"])).unwrap().unwrap();
        assert!(options.dedicated);
    }
}
