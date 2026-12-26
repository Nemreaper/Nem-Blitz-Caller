//! Content file: Warsong Gulch (flag capture, first to 3, 12m cap).

use super::common::*;
use super::{Map, MapPlan, Side, c};
use crate::comp::Team;

const EMPTY_OPEN: &str = "Call FC now. FC, 1 heal, and 1 peel go for flag. Rest fight mid and kill EFC, at most 1 drops back once they grab ours.";

pub fn plan(_side: Side, team: &Team) -> MapPlan {
    let (open, assignments) = flag_plan_messages(Map::Wsg, team, EMPTY_OPEN, None);
    MapPlan {
        pregate: vec![
            open,
            c(
                "Rule",
                "First to 3 caps (12m max), can only cap when our flag is home. With both flags up, carriers stack debuff every 15s and slow at 5 stacks.",
            ),
            c("Carrier", flag_carrier_rule(team)),
            c(
                "Tiebreak",
                "Tied on time means the last team to cap wins. 0-0 is a loss for both.",
            ),
        ],
        assignments,
        mid: vec![
            c(
                "Stacks",
                "At 5+ stacks their FC melts, everyone on EFC. Kill the carrier, don't chase the flag, and our FC keep moving.",
            ),
            c(
                "Routes",
                "Call EFC route in chat: tunnel, ramp, roof, GY, or mid. Keep our FC runs short and escorted.",
            ),
        ],
        quick: vec![
            c("EFC tunnel", "EFC in tunnel"),
            c("EFC ramp", "EFC on ramp"),
            c("EFC roof", "EFC on roof"),
            c("EFC 5 stacks", "EFC at 5 stacks - all in"),
            c("Peel our FC", "Our FC low - peel now"),
            c("Cap flag now", "Our flag is home - cap now"),
            c("Pre-stand cap", "Pre-stand our cap, FC coming"),
            c("Mobile EFC", "Mobile EFC - group up, no solo chase"),
            c("Tied - we win", "Tied, last cap wins - protect FC"),
            c("Tied - need cap", "Tied, they capped last - go now"),
            c("2m ahead - peel", "Under 2 min and ahead - all peel FC"),
        ],
    }
}
