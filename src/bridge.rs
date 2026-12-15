//! Parser for `NBC1|...` comp export strings from the NemBlitzBridge WoW addon.
//!
//! Format: `NBC1|<MAP>|<SIDE>|<SLOTS>|<ENEMY_STEALTH>|<ENEMY_KNOCKS>`
//! Example: `NBC1|EOTS|A|105:Malfurion,256:Anduin,64:Jaina,64:Khadgar|2|3`

use crate::comp::Team;
use crate::specs::spec_id_by_wow_id;
use crate::strategy::{Map, Side};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BridgeImport {
    pub map: Map,
    pub side: Side,
    pub team: Team,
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

pub fn parse(raw: &str) -> Option<BridgeImport> {
    let trimmed = raw.trim();
    let rest = trimmed.strip_prefix("NBC1|")?;
    let mut parts = rest.split('|');
    let map = parse_map(parts.next()?)?;
    let side = parse_side(parts.next()?)?;
    let slots = parts.next().unwrap_or("");
    let enemy_stealth: u8 = parts.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0).min(8);
    let enemy_knocks: u8 = parts.next().and_then(|s| s.trim().parse().ok()).unwrap_or(0).min(8);

    let mut team = Team::new();
    for entry in slots.split(',').filter(|s| !s.trim().is_empty()) {
        let (spec_str, name_opt) = match entry.split_once(':') {
            Some((id_s, nm)) => (id_s.trim(), clean_player_name(nm)),
            None => (entry.trim(), None),
        };
        if let Ok(wow_id) = spec_str.parse::<u16>()
            && let Some(id) = spec_id_by_wow_id(wow_id)
        {
            team.add_named(id, name_opt);
        }
    }
    team.enemy_stealth = enemy_stealth;
    team.enemy_knocks = enemy_knocks;
    Some(BridgeImport { map, side, team })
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
}
