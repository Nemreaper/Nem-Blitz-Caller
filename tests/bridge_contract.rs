//! Lua-to-Rust contract tests for `addon/NemBlitzBridge/NemBlitzBridge.lua`.
//!
//! Verifies:
//! 1. 100% set equality between Lua's `STEALTH_SPECS`/`KNOCK_SPECS` tables and Rust's
//!    `specs::SPECS` (`strategy::common::is_stealth` / `strategy::common::is_knocker`).
//! 2. 100% map-code parity between Lua's `MAP_BY_ID`/`MAP_PATTERNS` and Rust's `Map::ALL`.
//! 3. Live Lua 5.1 (`lupa.lua51`) execution of `tests/bridge_addon_test.lua` (9/9) and
//!    every `NBC1|...` payload emitted by `NemBlitzBridge.lua` round-tripping cleanly through
//!    `bridge::parse()` + `strategy::generate()` with `<= 3` pre-gate messages and
//!    `<= 255`-byte chat lines.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Deserialize;

use nem_blitz_caller::bridge;
use nem_blitz_caller::chat::{CHAT_LIMIT, Prefix, split};
use nem_blitz_caller::specs::{SPECS, spec_id_by_wow_id};
use nem_blitz_caller::strategy;
use nem_blitz_caller::strategy::common::{is_knocker, is_stealth};
use nem_blitz_caller::strategy::{Map, Side};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_bridge_lua() -> String {
    let path = repo_root()
        .join("addon")
        .join("NemBlitzBridge")
        .join("NemBlitzBridge.lua");
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("failed to read {}: {e}", path.display()))
}

/// Extracts the `{ ... }` body of a `local <NAME> = { ... }` Lua table definition,
/// stripping `-- ...` line comments so commented values cannot affect parsing.
fn extract_lua_table_body(source: &str, table_name: &str) -> String {
    let needle = format!("local {table_name}");
    let start_decl = source
        .find(&needle)
        .unwrap_or_else(|| panic!("could not find `{needle}` in NemBlitzBridge.lua"));
    let after_decl = &source[start_decl + needle.len()..];
    let open_rel = after_decl
        .find('{')
        .unwrap_or_else(|| panic!("could not find opening `{{` for `{table_name}`"));
    let rest = &after_decl[open_rel + 1..];

    let mut depth = 1usize;
    let mut body = String::new();
    for line in rest.lines() {
        let code = line.split("--").next().unwrap_or("");
        for ch in code.chars() {
            match ch {
                '{' => {
                    depth += 1;
                    body.push(ch);
                }
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return body;
                    }
                    body.push(ch);
                }
                _ => body.push(ch),
            }
        }
        body.push('\n');
    }
    panic!("unterminated Lua table `{table_name}`");
}

/// Parses `[<id>] = true` entries from a Lua set table body.
fn parse_lua_id_set(body: &str, table_name: &str) -> BTreeSet<u16> {
    let mut ids = BTreeSet::new();
    let mut rest = body;
    while let Some(open) = rest.find('[') {
        rest = &rest[open + 1..];
        let close = rest
            .find(']')
            .unwrap_or_else(|| panic!("missing `]` in `{table_name}`"));
        let key_str = rest[..close].trim();
        let after_bracket = rest[close + 1..].trim_start();
        let after_eq = after_bracket
            .strip_prefix('=')
            .unwrap_or_else(|| panic!("expected `=` after `[{key_str}]` in `{table_name}`"))
            .trim_start();
        let val_token: String = after_eq
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        assert_eq!(
            val_token, "true",
            "expected `[{key_str}] = true` in `{table_name}`, got `{val_token}`"
        );
        let id: u16 = key_str.parse().unwrap_or_else(|e| {
            panic!("invalid numeric spec id `{key_str}` in `{table_name}`: {e}")
        });
        assert!(ids.insert(id), "duplicate spec id {id} in `{table_name}`");
        rest = &rest[close + 1..];
    }
    assert!(!ids.is_empty(), "`{table_name}` parsed zero spec IDs");
    ids
}

/// Extracts quoted uppercase map codes (e.g. `"AB"`, `"EOTS"`) from a Lua table body.
fn parse_lua_map_codes(body: &str) -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    let mut chars = body.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            let mut s = String::new();
            for c in chars.by_ref() {
                if c == '"' {
                    break;
                }
                s.push(c);
            }
            if !s.is_empty() && s.chars().all(|c| c.is_ascii_uppercase()) {
                codes.insert(s);
            }
        }
    }
    codes
}

#[test]
fn lua_stealth_and_knock_tables_match_rust_specs() {
    let lua_src = read_bridge_lua();

    let lua_stealth = parse_lua_id_set(
        &extract_lua_table_body(&lua_src, "STEALTH_SPECS"),
        "STEALTH_SPECS",
    );
    let lua_knock = parse_lua_id_set(
        &extract_lua_table_body(&lua_src, "KNOCK_SPECS"),
        "KNOCK_SPECS",
    );

    for &id in lua_stealth.iter().chain(lua_knock.iter()) {
        assert!(
            spec_id_by_wow_id(id).is_some(),
            "Lua spec ID {id} does not exist in Rust src/specs.rs"
        );
    }

    let rust_stealth: BTreeSet<u16> = SPECS
        .iter()
        .filter(|s| is_stealth(s))
        .map(|s| s.wow_spec_id)
        .collect();
    let rust_knock: BTreeSet<u16> = SPECS
        .iter()
        .filter(|s| is_knocker(s))
        .map(|s| s.wow_spec_id)
        .collect();

    assert_eq!(
        lua_stealth, rust_stealth,
        "STEALTH_SPECS in NemBlitzBridge.lua diverged from Rust is_stealth(SPECS)"
    );
    assert_eq!(
        lua_knock, rust_knock,
        "KNOCK_SPECS in NemBlitzBridge.lua diverged from Rust is_knocker(SPECS)"
    );
}

/// Parses `[<instance_id>] = "<MAP_CODE>"` entries from Lua's `MAP_BY_ID` table body.
fn parse_lua_map_instance_ids(body: &str) -> BTreeMap<String, BTreeSet<u32>> {
    let mut by_code: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    let mut seen_ids = BTreeSet::new();
    let mut rest = body;
    while let Some(open) = rest.find('[') {
        rest = &rest[open + 1..];
        let close = rest.find(']').expect("missing `]` in `MAP_BY_ID` entry");
        let id_str = rest[..close].trim();
        let instance_id: u32 = id_str.parse().unwrap_or_else(|e| {
            panic!("invalid numeric instanceID `{id_str}` in `MAP_BY_ID`: {e}")
        });
        assert!(
            seen_ids.insert(instance_id),
            "duplicate instanceID {instance_id} in `MAP_BY_ID`"
        );
        let after_eq = rest[close + 1..]
            .trim_start()
            .strip_prefix('=')
            .unwrap_or_else(|| panic!("expected `=` after `[{id_str}]` in `MAP_BY_ID`"))
            .trim_start();
        let after_quote = after_eq
            .strip_prefix('"')
            .unwrap_or_else(|| panic!("expected opening quote for `[{id_str}]` in `MAP_BY_ID`"));
        let end_quote = after_quote
            .find('"')
            .unwrap_or_else(|| panic!("expected closing quote for `[{id_str}]` in `MAP_BY_ID`"));
        let code = after_quote[..end_quote].to_string();
        assert!(!code.is_empty(), "empty map code for `[{id_str}]`");
        by_code.entry(code).or_default().insert(instance_id);
        rest = &after_quote[end_quote + 1..];
    }
    assert!(!seen_ids.is_empty(), "`MAP_BY_ID` parsed zero instanceIDs");
    by_code
}

#[test]
fn lua_map_instance_ids_match_rust_maps() {
    let lua_src = read_bridge_lua();
    let lua_map_ids = parse_lua_map_instance_ids(&extract_lua_table_body(&lua_src, "MAP_BY_ID"));

    let mut rust_map_ids: BTreeMap<String, BTreeSet<u32>> = BTreeMap::new();
    for map in Map::ALL {
        let ids: BTreeSet<u32> = map.instance_ids().iter().copied().collect();
        assert!(
            !ids.is_empty(),
            "Map::{map:?} must have at least one instanceID"
        );
        assert_eq!(
            ids.len(),
            map.instance_ids().len(),
            "Map::{map:?} has duplicate instanceIDs"
        );
        assert!(
            rust_map_ids.insert(map.code().to_string(), ids).is_none(),
            "duplicate Map::code() for {map:?}"
        );
    }

    assert_eq!(
        lua_map_ids, rust_map_ids,
        "MAP_BY_ID in NemBlitzBridge.lua diverged from Rust Map::instance_ids()"
    );
}

#[test]
fn lua_map_tables_match_rust_bridge_maps() {
    let lua_src = read_bridge_lua();
    let rust_maps: BTreeSet<String> = Map::ALL.iter().map(|m| m.code().to_string()).collect();

    let lua_by_id = parse_lua_map_codes(&extract_lua_table_body(&lua_src, "MAP_BY_ID"));
    let lua_patterns = parse_lua_map_codes(&extract_lua_table_body(&lua_src, "MAP_PATTERNS"));

    assert_eq!(
        lua_by_id, rust_maps,
        "MAP_BY_ID map codes diverged from Rust Map::ALL"
    );
    assert_eq!(
        lua_patterns, rust_maps,
        "MAP_PATTERNS map codes diverged from Rust Map::ALL"
    );
}

#[derive(Debug, Deserialize)]
struct LuaRunnerReport {
    lua_version: String,
    addon_tests_passed: bool,
    payloads: Vec<EmittedPayloadCase>,
}

#[derive(Debug, Deserialize)]
struct EmittedPayloadCase {
    name: String,
    payload: String,
    expected_map: String,
    expected_side: String,
    expected_allies: usize,
    expected_enemy_stealth: u8,
    expected_enemy_knocks: u8,
    expected_enemy_specs: Vec<u16>,
}

fn try_run_lua51_runner(root: &Path) -> Option<Result<String, String>> {
    let script = root.join("tests").join("run_bridge_addon_tests.py");

    // 1. Try direct Python with lupa.lua51 already installed.
    for py in ["python", "python3"] {
        let probe = Command::new(py).args(["-c", "import lupa.lua51"]).output();
        if let Ok(out) = probe
            && out.status.success()
        {
            let run = Command::new(py)
                .current_dir(root)
                .arg(&script)
                .arg("--emit-json")
                .output()
                .map_err(|e| format!("failed to run `{py}`: {e}"));
            return Some(run.and_then(|o| {
                if o.status.success() {
                    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
                } else {
                    Err(format!(
                        "{py} runner failed (exit {:?}):\nstdout: {}\nstderr: {}",
                        o.status.code(),
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr),
                    ))
                }
            }));
        }
    }

    // 2. Try `uv run --offline --no-project --with lupa==2.9` (fallback `lupa`), strictly offline.
    for spec in ["lupa==2.9", "lupa"] {
        let uv_probe = Command::new("uv")
            .args([
                "run",
                "--offline",
                "--no-project",
                "--with",
                spec,
                "python",
                "-c",
                "import lupa.lua51",
            ])
            .output();
        if let Ok(out) = uv_probe
            && out.status.success()
        {
            let run = Command::new("uv")
                .current_dir(root)
                .args(["run", "--offline", "--no-project", "--with", spec, "python"])
                .arg(&script)
                .arg("--emit-json")
                .output()
                .map_err(|e| format!("failed to run `uv`: {e}"));
            return Some(run.and_then(|o| {
                if o.status.success() {
                    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
                } else {
                    Err(format!(
                        "uv offline runner failed (exit {:?}):\nstdout: {}\nstderr: {}",
                        o.status.code(),
                        String::from_utf8_lossy(&o.stdout),
                        String::from_utf8_lossy(&o.stderr),
                    ))
                }
            }));
        }
    }

    None
}

#[test]
fn lua51_addon_tests_and_emitted_nbc1_payloads_pass_rust_contract() {
    let root = repo_root();
    let require_lua = matches!(
        std::env::var("NBC_REQUIRE_LUA51").as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE")
    );

    let json_out = match try_run_lua51_runner(&root) {
        Some(Ok(stdout)) => stdout,
        Some(Err(err)) => panic!("Lua 5.1 bridge addon runner failed:\n{err}"),
        None => {
            if require_lua {
                panic!(
                    "NBC_REQUIRE_LUA51=1 is set, but neither `python` with `lupa.lua51` nor offline `uv --with lupa` was available"
                );
            }
            eprintln!(
                "SKIP: lupa.lua51 is not available offline; run `uv run --no-project --with lupa python tests/run_bridge_addon_tests.py` to verify Lua 5.1 payloads."
            );
            return;
        }
    };

    let report: LuaRunnerReport = serde_json::from_str(&json_out).unwrap_or_else(|e| {
        panic!("failed to parse JSON from Lua 5.1 runner: {e}\nraw:\n{json_out}")
    });

    assert_eq!(report.lua_version, "Lua 5.1", "Lua runtime must be Lua 5.1");
    assert!(
        report.addon_tests_passed,
        "bridge_addon_test.lua must pass all 9 tests"
    );
    assert!(
        !report.payloads.is_empty(),
        "runner must emit at least one NBC1 payload"
    );

    let mut seen_maps = BTreeSet::new();

    for case in &report.payloads {
        let imp = bridge::parse(&case.payload).unwrap_or_else(|| {
            panic!(
                "bridge::parse rejected Lua-emitted payload for `{}`: {}",
                case.name, case.payload
            )
        });

        assert_eq!(
            imp.skipped, 0,
            "case `{}` had skipped ally slots: {}",
            case.name, case.payload
        );
        assert_eq!(
            imp.map.code(),
            case.expected_map,
            "case `{}` map mismatch",
            case.name
        );
        let expected_side = match case.expected_side.as_str() {
            "A" => Side::Alliance,
            "H" => Side::Horde,
            other => panic!("unexpected side `{other}` in case `{}`", case.name),
        };
        assert_eq!(
            imp.side, expected_side,
            "case `{}` side mismatch",
            case.name
        );
        assert_eq!(
            imp.team.len(),
            case.expected_allies,
            "case `{}` ally count mismatch",
            case.name
        );
        assert_eq!(
            imp.team.enemy_stealth, case.expected_enemy_stealth,
            "case `{}` enemy_stealth mismatch",
            case.name
        );
        assert_eq!(
            imp.team.enemy_knocks, case.expected_enemy_knocks,
            "case `{}` enemy_knocks mismatch",
            case.name
        );
        let expected_enemy_indices: Vec<u8> = case
            .expected_enemy_specs
            .iter()
            .map(|&wow_id| {
                spec_id_by_wow_id(wow_id).unwrap_or_else(|| {
                    panic!("unknown enemy wow_spec_id {wow_id} in case `{}`", case.name)
                })
            })
            .collect();
        assert_eq!(
            imp.team.enemy_specs, expected_enemy_indices,
            "case `{}` enemy_specs mismatch",
            case.name
        );

        seen_maps.insert(imp.map.code().to_string());

        let sections = strategy::generate(imp.map, imp.side, &imp.team);
        assert_eq!(
            sections.len(),
            4,
            "case `{}` expected 4 strategy sections",
            case.name
        );

        let pregate_lines: usize = sections[0]
            .callouts
            .iter()
            .chain(sections[1].callouts.iter())
            .map(|co| split(&co.text, Prefix::Bg).len())
            .sum();
        assert!(
            (1..=3).contains(&pregate_lines),
            "case `{}` produced {pregate_lines} pre-gate /bg lines (must be 1..=3): {}",
            case.name,
            case.payload
        );

        for sec in &sections {
            for co in &sec.callouts {
                for prefix in Prefix::ALL {
                    let lines = split(&co.text, prefix);
                    assert!(
                        !lines.is_empty(),
                        "case `{}` produced empty split for {:?}",
                        case.name,
                        co.text
                    );
                    for line in lines {
                        assert!(
                            line.len() <= CHAT_LIMIT,
                            "case `{}` line exceeds {CHAT_LIMIT} bytes ({} bytes): {line}",
                            case.name,
                            line.len()
                        );
                        assert!(
                            line.is_ascii(),
                            "case `{}` non-ASCII line: {line}",
                            case.name
                        );
                        assert!(
                            !line.contains('|'),
                            "case `{}` pipe in line: {line}",
                            case.name
                        );
                    }
                }
            }
        }
    }

    let all_maps: BTreeSet<String> = Map::ALL.iter().map(|m| m.code().to_string()).collect();
    assert_eq!(
        seen_maps, all_maps,
        "Lua-emitted NBC1 payloads must cover all 9 Blitz maps"
    );
}
