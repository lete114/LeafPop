//! Local leaf scan around the logs a player broke.

use std::collections::HashSet;

use mod_api::*;

use crate::config::{MAX_PENDING_LEAVES, SCAN_RADIUS};
use crate::scheduler::DecayMode;
use crate::support;

/// Upper bound on block positions inspected by one scan. A long chain can
/// otherwise multiply the per-log cube many times.
const MAX_SCAN_POSITIONS: usize = 262_144;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Candidate {
    pub pos: [i32; 3],
    pub mode: DecayMode,
}

/// Collects non-persistent leaves that vanilla already marks as decayable
/// (`distance = 7`), plus leaves without a `distance` property for the
/// compatibility path. The caller filters both against the support analysis.
pub(crate) fn scan_candidates(
    host: &mut dyn ServerHost,
    level: LevelRef,
    logs: &[[i32; 3]],
) -> Vec<Candidate> {
    let mut seen = HashSet::new();
    let mut leaves = Vec::new();
    let mut inspected = 0usize;
    for &log in logs {
        for dx in -SCAN_RADIUS..=SCAN_RADIUS {
            for dy in -SCAN_RADIUS..=SCAN_RADIUS {
                for dz in -SCAN_RADIUS..=SCAN_RADIUS {
                    let pos = [log[0] + dx, log[1] + dy, log[2] + dz];
                    if !seen.insert(pos) {
                        continue;
                    }
                    inspected += 1;
                    if inspected > MAX_SCAN_POSITIONS {
                        return leaves;
                    }
                    if !level.is_loaded(host, pos) {
                        continue;
                    }
                    let Some(state) = level.block_state(host, pos) else {
                        continue;
                    };
                    if !support::is_leaf(host, state) {
                        continue;
                    }
                    let persistent = level.block_property(host, pos, "persistent");
                    if !support::is_persistent_false(persistent.as_deref()) {
                        continue;
                    }
                    let distance = level.block_property(host, pos, "distance");
                    let mode = if support::is_decayable_distance(distance.as_deref()) {
                        DecayMode::RandomTick
                    } else if distance.is_none() {
                        // Modded leaf without vanilla's distance. The support
                        // analysis or the deletion-time BFS decides.
                        DecayMode::DestroyBlock
                    } else {
                        continue;
                    };
                    leaves.push(Candidate { pos, mode });
                    if leaves.len() >= MAX_PENDING_LEAVES {
                        return leaves;
                    }
                }
            }
        }
    }
    leaves
}
