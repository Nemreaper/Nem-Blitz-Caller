//! Content file: Twin Peaks (flag capture, first to 3, 12m cap).

use super::common::*;
use super::{Map, MapPlan, Side, c};
use crate::comp::Team;

const EMPTY_OPEN: &str = "Call FC now. FC, 1 heal, and 1 peel cross for flag. Rest fight mid and hunt EFC, at most 1 drops back once they grab ours.";

pub fn plan(_side: Side, team: &Team) -> MapPlan {
    let (open, assignments) = flag_plan_messages(
        Map::Tp,
        team,
        EMPTY_OPEN,
        Some("Horde bridge and Alliance cliffs"),
    );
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
                "Edges",
                "Horde bridge drops you in water and Alliance cliffs drop you off the edge. Stay off edges when their knocks are up.",
            ),
            c(
                "Routes",
                "Call EFC route in chat: water, river, road, bridge, or GY. Keep our FC runs short and escorted.",
            ),
        ],
        quick: vec![
            c("EFC water", "EFC in the water"),
            c("EFC road", "EFC on the road"),
            c("EFC river", "EFC crossing the river"),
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
