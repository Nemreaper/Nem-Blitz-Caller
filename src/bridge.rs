//! Parser for `NBC1|...` comp export strings from the NemBlitzBridge WoW addon.
//!
//! Format: `NBC1|<MAP>|<SIDE>|<SLOTS>|<ENEMY_STEALTH>|<ENEMY_KNOCKS>[|<ENEMY_SPECS>]`
//! Example: `NBC1|EOTS|A|105:Malfurion,256:Anduin,64:Jaina,64:Khadgar|2|3|1468,261,103`

use crate::comp::{MAX_TEAM, Team};
use crate::specs::spec_id_by_wow_id;
use crate::strategy::{Map, Side};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeImport {
    pub map: Map,
    pub side: Side,
    pub team: Team,
    pub skipped: usize,
}

fn parse_map(code: &str) -> Option<Map> {
    match code.trim().to_ascii_uppercase().as_str() {
        "AB" => Some(Map::Ab),
        "BFG" => Some(Map::Bfg),
        "DHR" => Some(Map::Dhr),
        "DWG" => Some(Map::Dwg),
        "EOTS" => Some(Map::Eots),
        "SSM" => Some(Map::Ssm),
        "TOK" => Some(Map::Tok),
        "TP" => Some(Map::Tp),
        "WSG" => Some(Map::Wsg),
        _ => None,
    }
}

fn parse_side(code: &str) -> Option<Side> {
    match code.trim().to_ascii_uppercase().as_str() {
        "A" | "ALLIANCE" => Some(Side::Alliance),
        "H" | "HORDE" => Some(Side::Horde),
        _ => None,
    }
}

fn clean_player_name(raw: &str) -> Option<String> {
    let cleaned: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(16)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

const MAX_NBC_BYTES: usize = 4096;

pub fn parse(raw: &str) -> Option<BridgeImport> {
    let trimmed = raw.trim();
    if trimmed.len() > MAX_NBC_BYTES {
        return None;
    }
    let rest = trimmed.strip_prefix("NBC1|")?;
    let mut parts = rest.split('|');
    let map = parse_map(parts.next()?)?;
    let side = parse_side(parts.next()?)?;
    let slots = parts.next().unwrap_or("");
    let enemy_stealth: u8 = parts
        .next()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
        .min(8);
    let enemy_knocks: u8 = parts
        .next()
        .and_then(|s| s.trim().parse().ok())
        .unwrap_or(0)
        .min(8);
    let enemy_specs_raw = parts.next().unwrap_or("");

    let mut team = Team::new();
    let mut skipped = 0usize;
    for entry in slots.split(',').filter(|s| !s.trim().is_empty()) {
        let (spec_str, name_opt) = match entry.split_once(':') {
            Some((id_s, nm)) => (id_s.trim(), clean_player_name(nm)),
            None => (entry.trim(), None),
        };
        if let Ok(wow_id) = spec_str.parse::<u16>()
            && let Some(id) = spec_id_by_wow_id(wow_id)
        {
            if !team.add_named(id, name_opt) {
                skipped += 1;
            }
        } else {
            skipped += 1;
        }
    }
    if team.is_empty() {
        return None;
    }
    let mut enemy_specs = Vec::new();
    for entry in enemy_specs_raw.split(',').filter(|s| !s.trim().is_empty()) {
        if enemy_specs.len() >= MAX_TEAM {
            break;
        }
        if let Ok(wow_id) = entry.trim().parse::<u16>()
            && let Some(id) = spec_id_by_wow_id(wow_id)
        {
            enemy_specs.push(id);
        }
    }
    team.enemy_stealth = enemy_stealth;
    team.enemy_knocks = enemy_knocks;
    team.enemy_specs = enemy_specs;
    Some(BridgeImport {
        map,
        side,
        team,
        skipped,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::comp::{group, one};

    #[test]
    fn parses_valid_nbc1_with_duplicate_names_and_enemy_intel() {
        let raw = "NBC1|EOTS|H|105:Malfurion,64:Jaina,64:Khadgar,1480:Illidan|2|3";
        let imp = parse(raw).expect("valid NBC1");
        assert_eq!(imp.map, Map::Eots);
        assert_eq!(imp.side, Side::Horde);
        assert_eq!(imp.team.len(), 4);
        assert_eq!(imp.skipped, 0);
        assert_eq!(imp.team.enemy_stealth, 2);
        assert_eq!(imp.team.enemy_knocks, 3);
        // Single Resto Druid stays short; duplicate Frost Mages show just player names.
        assert_eq!(one(&imp.team, 0), "Resto Druid");
        assert_eq!(one(&imp.team, 1), "Jaina");
        assert_eq!(one(&imp.team, 2), "Khadgar");
        assert_eq!(group(&imp.team, &[0, 1]), "Resto Druid and Jaina");
        assert_eq!(group(&imp.team, &[1, 2]), "both Frost Mages");
    }

    #[test]
    fn ignores_non_nbc_clipboard_text() {
        assert_eq!(parse("hello world"), None);
        assert_eq!(parse("/bg OPENER: 1 holds ST"), None);
        assert_eq!(parse("NBC1|BADMAP|A|261|0|0"), None);
    }

    #[test]
    fn rejects_empty_or_all_unknown_slot_imports_and_counts_skipped() {
        // Zero slots or only unknown spec IDs must return None so existing rosters are preserved.
        assert_eq!(parse("NBC1|AB|A||0|0"), None);
        assert_eq!(parse("NBC1|AB|A|9999:X|0|0"), None);
        assert_eq!(parse("NBC1|AB|A|notanid:X|0|0"), None);

        // Partial unknown spec IDs resolve valid slots and report skipped count.
        let imp = parse("NBC1|AB|A|9999:X,64:Jaina|0|0").expect("partial valid NBC1");
        assert_eq!(imp.map, Map::Ab);
        assert_eq!(imp.side, Side::Alliance);
        assert_eq!(imp.team.len(), 1);
        assert_eq!(imp.skipped, 1);
    }

    #[test]
    fn parses_seventh_field_enemy_specs_and_preserves_six_field_compat() {
        // Legacy 6-field string equals 7-field with empty enemy specs.
        let legacy = parse("NBC1|WSG|A|105:Malfurion,64:Jaina|2|1").expect("6-field NBC1");
        let empty_7th = parse("NBC1|WSG|A|105:Malfurion,64:Jaina|2|1|").expect("empty 7th field");
        assert_eq!(legacy, empty_7th);
        assert!(legacy.team.enemy_specs.is_empty());
        assert_eq!(legacy.team.enemy_stealth, 2);
        assert_eq!(legacy.team.enemy_knocks, 1);

        // 7-field string resolves valid numeric IDs, skips unknown/garbage, and caps at 8.
        let raw =
            "NBC1|TP|H|105:Malfurion,64:Jaina|1|2|9999,bad,1468,270,104,73,268,581,261,103,71,64";
        let mut imp = parse(raw).expect("7-field NBC1");
        assert_eq!(imp.team.enemy_stealth, 1);
        assert_eq!(imp.team.enemy_knocks, 2);
        assert_eq!(
            imp.skipped, 0,
            "garbage enemy IDs do not count as skipped ally slots"
        );
        assert_eq!(imp.team.enemy_specs.len(), MAX_TEAM);
        let expected: Vec<u8> = [1468, 270, 104, 73, 268, 581, 261, 103]
            .into_iter()
            .map(|id| spec_id_by_wow_id(id).unwrap())
            .collect();
        assert_eq!(imp.team.enemy_specs, expected);

        // clear() empties enemy_specs alongside roster and counts.
        imp.team.clear();
        assert!(imp.team.enemy_specs.is_empty());
        assert_eq!(imp.team.enemy_stealth, 0);
        assert_eq!(imp.team.enemy_knocks, 0);
    }

    #[test]
    fn rejects_oversized_nbc1_payload() {
        let mut huge = String::from("NBC1|EOTS|A|64:Jaina");
        for _ in 0..10_000 {
            huge.push_str(",9999:GarbageName");
        }
        huge.push_str("|0|0");
        assert!(huge.len() > 100_000);
        assert_eq!(
            parse(&huge),
            None,
            "oversized NBC1 payload must be rejected"
        );
    }

    #[test]
    fn handles_malformed_truncated_binary_and_wrong_version_nbc1() {
        assert_eq!(parse(""), None);
        assert_eq!(parse("   \r\n\t "), None);
        assert_eq!(parse("NBC2|EOTS|A|64:Jaina|0|0"), None);
        assert_eq!(parse("NBC1|EOTS"), None);
        assert_eq!(parse("NBC1|EOTS|A"), None);
        assert_eq!(parse("NBC1|EOTS|X|64:Jaina|0|0"), None);
        assert_eq!(parse("NBC1|\0EOTS|A|64:Jaina|0|0"), None);

        // Truncated 4-field NBC1 still parses known allies with 0 stealth/knocks.
        let trunc = parse("NBC1|EOTS|A|64:Jaina").expect("4-field truncated NBC1");
        assert_eq!(trunc.team.len(), 1);
        assert_eq!(trunc.team.enemy_stealth, 0);
        assert_eq!(trunc.team.enemy_knocks, 0);

        // Out-of-range stealth/knocks clamp at 8; non-numeric default to 0; extra trailing fields ignored.
        let clamped =
            parse("NBC1|AB|H|64:Jaina\0\x07|99|abc|103|extra|garbage").expect("extra fields");
        assert_eq!(clamped.team.len(), 1);
        assert_eq!(clamped.team.name(0), Some("Jaina"));
        assert_eq!(clamped.team.enemy_stealth, 8);
        assert_eq!(clamped.team.enemy_knocks, 0);
        assert_eq!(clamped.team.enemy_specs.len(), 1);
    }

    #[test]
    fn caps_valid_ally_slots_at_eight_and_accounts_for_overflow() {
        let ten_valid = "NBC1|AB|A|105:A,256:B,64:C,261:D,103:E,259:F,262:G,71:H,72:I,73:J|0|0";
        let imp = parse(ten_valid).expect("10-slot NBC1");
        assert_eq!(imp.team.len(), MAX_TEAM);
        assert_eq!(
            imp.skipped, 2,
            "overflow valid slots beyond 8 should be counted as skipped"
        );
    }

    #[test]
    fn clean_player_name_strips_non_ascii_and_caps_at_16() {
        assert_eq!(
            clean_player_name("Jainá-Area52"),
            Some("JainArea52".to_string())
        );
        assert_eq!(clean_player_name("日本語🔥🔥🔥"), None);
        assert_eq!(
            clean_player_name("Abcdefghijklmnopqrstuvwxyz1234"),
            Some("Abcdefghijklmnop".to_string())
        );
    }
}
