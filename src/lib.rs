//! LeafPop: async decay for leaves vanilla already considers unsupported.
//!
//! Vanilla leaves carry a `distance` from the nearest leaf-supporting block and
//! a `persistent` flag. A non-persistent leaf at `distance = 7` has no support
//! within vanilla's range and will decay on a random tick, but a natural canopy
//! can take a long time to disappear. This mod watches player log breaks, waits
//! for vanilla's distance propagation to settle, then queues only leaves that
//! still have no support.
//!
//! The per-leaf support decision is deliberately conservative:
//! - `distance < 7` means some log still supports the leaf, so it is kept.
//!   This is what protects a neighbouring tree whose canopy touches the broken
//!   tree: connected crowns are not treated as one tree.
//! - `persistent = true` means player-placed leaves, so they are kept.
//! - Vanilla `distance` is the authority for ordinary leaves. A bounded local
//!   BFS is only an extra protection pass and the support check for modded
//!   leaves that expose `persistent` but not `distance`.
//!
//! Decay is asynchronous: every queued leaf gets a random due tick, and only a
//! small number of due leaves are handled per server tick.

mod config;
mod scanner;
mod scheduler;
mod support;

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use mod_api::*;

use config::{MAX_LOGS_PER_SESSION, MAX_SESSIONS, MAX_SESSIONS_PER_PLAYER};
use scanner::scan_candidates;
use scheduler::{DecayMode, DecayQueue, ScheduledLeaf, random_delay};
use support::SupportVerdict;

enum Phase {
    /// Waiting for the area's last log break plus the configured delay.
    Waiting,
    /// Leaves found by the delayed scan, processed as their due ticks arrive.
    Decaying { queue: DecayQueue },
}

struct Session {
    player: u128,
    level: LevelRef,
    logs: Vec<[i32; 3]>,
    last_break: u64,
    phase: Phase,
}

#[derive(Default)]
struct FastLeafDecay {
    /// Authoritative server ticks seen at `ServerTickStart`; no dependency on world time.
    tick: AtomicU64,
    sessions: Mutex<Vec<Session>>,
}

#[mod_api::sunrise_mod]
impl Hooks for FastLeafDecay {
    fn register(&self, registrar: &mut dyn Registrar, _context: &RegistrationContext) {
        config::register_settings(registrar);
    }

    // Last, so protection mods can cancel the player's break before we record it.
    #[listener(priority = -1000)]
    fn break_block(&self, host: &mut dyn ServerHost, event: &mut BreakBlockEvent<'_>) -> Flow {
        let options = config::options(host);
        if !options.enabled {
            return Flow::Continue;
        }
        if host.block_in_tag(event.state.block(), support::SUPPORT_TAG) != Some(true) {
            return Flow::Continue;
        }
        let Some(player) = host.players().acting_player() else {
            return Flow::Continue;
        };
        let Some(level) = player.level(host) else {
            return Flow::Continue;
        };
        if !level.is_loaded(host, event.pos) {
            return Flow::Continue;
        }

        let now = self.tick.load(Ordering::Relaxed);
        let player_id = player.uuid();
        let pos = event.pos;
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());

        if let Some(session) = sessions.iter_mut().find(|session| {
            session.player == player_id
                && session.level == level
                && session.logs.iter().any(|log| within_group(*log, pos))
        }) {
            if !session.logs.contains(&pos) && session.logs.len() < MAX_LOGS_PER_SESSION {
                session.logs.push(pos);
            }
            session.last_break = now;
            // A new break may change nearby leaf distances; scan again after the delay.
            session.phase = Phase::Waiting;
        } else {
            push_session(
                &mut sessions,
                Session {
                    player: player_id,
                    level,
                    logs: vec![pos],
                    last_break: now,
                    phase: Phase::Waiting,
                },
            );
        }
        Flow::Continue
    }

    fn server_tick(&self, host: &mut dyn ServerHost, event: &mut ServerTickEvent<'_>) {
        match event.phase {
            ServerTickPhase::ServerTickStart {
                world_running: true,
            } => {
                self.tick.fetch_add(1, Ordering::Relaxed);
            }
            ServerTickPhase::ServerTickEnd {
                world_running: true,
            } => {
                self.advance(host);
            }
            _ => {}
        }
    }
}

impl FastLeafDecay {
    fn advance(&self, host: &mut dyn ServerHost) {
        let options = config::options(host);
        let mut sessions = self.sessions.lock().unwrap_or_else(|e| e.into_inner());
        if !options.enabled {
            sessions.clear();
            return;
        }

        let now = self.tick.load(Ordering::Relaxed);
        let mut index = 0;
        while index < sessions.len() {
            let remove = {
                let session = &mut sessions[index];
                if !random_ticks_enabled(host, session.level) {
                    true
                } else {
                    // Take the phase so `scan_session` can borrow the whole
                    // session without fighting the phase match borrow.
                    let phase = std::mem::replace(&mut session.phase, Phase::Waiting);
                    match phase {
                        Phase::Waiting => {
                            if now.saturating_sub(session.last_break) < options.delay_ticks {
                                false
                            } else {
                                scan_session(host, session, now)
                            }
                        }
                        Phase::Decaying { mut queue } => {
                            let mut attempts = 0;
                            while attempts < options.leaves_per_tick {
                                let Some(leaf) = queue.pop_due(now) else {
                                    break;
                                };
                                attempts += 1;
                                if !session.level.is_loaded(host, leaf.pos) {
                                    // Do not load a chunk for a leaf. A later break
                                    // or natural vanilla decay can handle it.
                                    continue;
                                }
                                decay_leaf(host, session.level, leaf);
                            }
                            if queue.is_empty() {
                                true
                            } else {
                                session.phase = Phase::Decaying { queue };
                                false
                            }
                        }
                    }
                }
            };
            if remove {
                sessions.swap_remove(index);
            } else {
                index += 1;
            }
        }
    }
}

/// Adds a session, dropping the oldest ones when a player or the server is at
/// the fixed bounds. Normal play stays far below them; scattered breaks from a
/// creative player otherwise leave one scan per area pending.
fn push_session(sessions: &mut Vec<Session>, session: Session) {
    let player = session.player;
    while sessions
        .iter()
        .filter(|other| other.player == player)
        .count()
        >= MAX_SESSIONS_PER_PLAYER
    {
        let Some(oldest) = oldest_index(sessions, player) else {
            break;
        };
        sessions.swap_remove(oldest);
    }
    trim_to(sessions, MAX_SESSIONS);
    sessions.push(session);
}

/// Drops the sessions that have gone longest without a break until fewer than
/// `limit` remain, leaving room for the caller's next push.
fn trim_to(sessions: &mut Vec<Session>, limit: usize) {
    // A zero limit would loop forever without a session to drop.
    if limit == 0 {
        sessions.clear();
        return;
    }
    while sessions.len() >= limit {
        match oldest_of(sessions.iter().map(|session| session.last_break)) {
            Some(oldest) => {
                sessions.swap_remove(oldest);
            }
            None => break,
        }
    }
}

/// Index into `sessions` of the oldest session of player `player`. The index is
/// into the whole list, not into the filtered subset: `push_session` removes it
/// from the whole list, so filtering must not renumber it.
fn oldest_index(sessions: &[Session], player: u128) -> Option<usize> {
    oldest_for_player(
        sessions
            .iter()
            .enumerate()
            .map(|(index, session)| (index, session.player, session.last_break)),
        |other| other == player,
    )
}

/// Oldest session of one player, as an index into the full list.
///
/// `matches` decides the player; `rows` carries every session's position in the
/// full list. Filtering happens here and the surviving positions are returned
/// unchanged, so callers can remove them from the whole list. Kept free of
/// `Session` so the cross-player case is unit-testable.
fn oldest_for_player<I>(rows: I, matches: impl Fn(u128) -> bool) -> Option<usize>
where
    I: Iterator<Item = (usize, u128, u64)>,
{
    rows.filter(|(_, player, _)| matches(*player))
        .min_by_key(|(index, _, last_break)| (*last_break, *index))
        .map(|(index, _, _)| index)
}

/// Index of the smallest value, the earliest break, in an iterator of break
/// ticks. Kept free of `Session` so the eviction order is unit-testable.
fn oldest_of(breaks: impl Iterator<Item = u64>) -> Option<usize> {
    breaks
        .enumerate()
        .min_by_key(|(index, last_break)| (*last_break, *index))
        .map(|(index, _)| index)
}

/// Scans and queues the current session. Returns true when nothing is queued.
fn scan_session(host: &mut dyn ServerHost, session: &mut Session, now: u64) -> bool {
    let candidates = scan_candidates(host, session.level, &session.logs);
    if candidates.is_empty() {
        return true;
    }

    // Vanilla distance already answers "is any log still supporting this
    // leaf?". The local BFS is an extra guard against a stale distance and the
    // primary check for leaves without a distance property.
    let analysis = support::analyze(host, session.level, &session.logs, config::SCAN_RADIUS);
    let mut queue = DecayQueue::new();
    let mut queued = 0;
    for candidate in candidates {
        let supported = analysis.contains(candidate.pos);
        match candidate.mode {
            DecayMode::RandomTick => {
                // A leaf the BFS marked as supported is kept even if its
                // distance has not settled yet.
                if supported {
                    continue;
                }
            }
            DecayMode::DestroyBlock => {
                if !analysis.is_complete() || supported {
                    continue;
                }
            }
        }
        let delay = random_delay(
            now,
            candidate.pos,
            config::MIN_DECAY_DELAY,
            config::MAX_DECAY_DELAY,
        );
        if queue.enqueue(ScheduledLeaf {
            pos: candidate.pos,
            due: now.saturating_add(delay),
            mode: candidate.mode,
        }) {
            queued += 1;
        }
    }
    if queued == 0 {
        return true;
    }
    queue.finish();
    session.phase = Phase::Decaying { queue };
    false
}

fn decay_leaf(host: &mut dyn ServerHost, level: LevelRef, leaf: ScheduledLeaf) {
    if !level.is_loaded(host, leaf.pos) {
        return;
    }
    let Some(state) = level.block_state(host, leaf.pos) else {
        return;
    };
    if !support::is_leaf(host, state) {
        return;
    }
    let persistent = level.block_property(host, leaf.pos, "persistent");
    if !support::is_persistent_false(persistent.as_deref()) {
        return;
    }
    let distance = level.block_property(host, leaf.pos, "distance");

    match leaf.mode {
        DecayMode::RandomTick => {
            if !support::is_decayable_distance(distance.as_deref()) {
                return;
            }
            // Run vanilla's random tick first so loot, waterlogging and the
            // leaves_decay hook get their normal chance. Vanilla only has a
            // 1/20 chance to decay a leaf at distance 7 per random tick, so a
            // single call can leave a failed leaf behind.
            level.block_random_tick(host, leaf.pos);
            force_vanilla_decay_if_present(host, level, leaf.pos);
        }
        DecayMode::DestroyBlock => {
            if let Some(distance) = distance.as_deref() {
                // The modded leaf gained a vanilla distance while queued. Follow
                // vanilla's answer instead of forcing a direct removal.
                if support::is_decayable_distance(Some(distance)) {
                    level.block_random_tick(host, leaf.pos);
                    force_vanilla_decay_if_present(host, level, leaf.pos);
                }
                return;
            }
            match support::has_support(host, level, leaf.pos, support::MAX_DELETE_SUPPORT_NODES) {
                SupportVerdict::Unsupported => {
                    // This path exists only for leaves without vanilla
                    // distance. Level.destroyBlock keeps the normal loot path.
                    let _ = level.destroy_block(host, leaf.pos, true, None, false);
                }
                SupportVerdict::Supported | SupportVerdict::Unknown => {}
            }
        }
    }
}

/// A vanilla random tick may fail its 1/20 chance. If the leaf is still a
/// decayable vanilla leaf afterwards, remove it directly so the queued work is
/// not lost and the canopy does not keep a random remnant.
fn force_vanilla_decay_if_present(host: &mut dyn ServerHost, level: LevelRef, pos: [i32; 3]) {
    let Some(state) = level.block_state(host, pos) else {
        return;
    };
    if !support::is_leaf(host, state) {
        return;
    }
    let persistent = level.block_property(host, pos, "persistent");
    if !support::is_persistent_false(persistent.as_deref()) {
        return;
    }
    let distance = level.block_property(host, pos, "distance");
    if !support::is_decayable_distance(distance.as_deref()) {
        return;
    }
    let _ = level.destroy_block(host, pos, true, None, false);
}

fn within_group(a: [i32; 3], b: [i32; 3]) -> bool {
    let radius = config::GROUP_RADIUS;
    (a[0] - b[0]).abs() <= radius && (a[1] - b[1]).abs() <= radius && (a[2] - b[2]).abs() <= radius
}

fn random_ticks_enabled(host: &dyn Host, level: LevelRef) -> bool {
    let read = |rule: &str| match level.game_rule(host, rule) {
        Ok(Some(GameRuleValue::Int(speed))) => Some(speed > 0),
        // A rule of another type is not a reason to refuse ordinary behavior.
        Ok(Some(_)) => Some(true),
        Ok(None) | Err(_) => None,
    };
    // 26.3 exposes game rules by their snake_case id. Keep the old spelling as
    // a fallback so the check does not quietly disable itself on another build.
    read("random_tick_speed")
        .or_else(|| read("randomTickSpeed"))
        .unwrap_or(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eviction_picks_the_earliest_break() {
        assert_eq!(oldest_of([5u64, 1, 9, 3].into_iter()), Some(1));
        assert_eq!(oldest_of([7u64, 7].into_iter()), Some(0));
        assert_eq!(oldest_of(std::iter::empty()), None);
    }

    #[test]
    fn eviction_never_reaches_a_session_of_another_player() {
        // The shape reported in issue #1: player A holds index 0, player B holds
        // 1..=4. B's oldest is the first of B's filtered list, so a filtered
        // index would drop A's session at index 0 instead of B's at index 1.
        const A: u128 = 1;
        const B: u128 = 2;
        let rows = [
            (0usize, A, 10u64),
            (1, B, 20),
            (2, B, 21),
            (3, B, 22),
            (4, B, 23),
        ];

        assert_eq!(
            oldest_for_player(rows.into_iter(), |player| player == B),
            Some(1)
        );
        assert_eq!(
            oldest_for_player(rows.into_iter(), |player| player == A),
            Some(0)
        );
        assert_eq!(oldest_for_player(rows.into_iter(), |_| false), None);
    }

    #[test]
    fn eviction_keeps_full_list_positions_after_removal() {
        // swap_remove on the full list moves the last element into the hole, so
        // positions are recomputed each round, never reused from an earlier one.
        const A: u128 = 1;
        const B: u128 = 2;
        let mut rows: Vec<(usize, u128, u64)> =
            vec![(0, A, 10), (1, B, 20), (2, B, 21), (3, B, 22), (4, B, 23)];
        loop {
            let owned = rows.len();
            if rows.iter().filter(|(_, player, _)| *player == B).count() < MAX_SESSIONS_PER_PLAYER {
                break;
            }
            let rows_now: Vec<(usize, u128, u64)> = rows
                .iter()
                .enumerate()
                .map(|(index, &(_, player, last_break))| (index, player, last_break))
                .collect();
            let oldest =
                oldest_for_player(rows_now.into_iter(), |player| player == B).expect("non-empty");
            rows.swap_remove(oldest);
            assert_eq!(rows.len(), owned - 1);
        }
        assert!(
            rows.iter().any(|(_, player, _)| *player == A),
            "player A's session must survive"
        );
        assert_eq!(
            rows.iter().filter(|(_, player, _)| *player == B).count(),
            MAX_SESSIONS_PER_PLAYER - 1
        );
    }

    #[test]
    fn trim_leaves_room_for_the_next_push() {
        // Mirrors `trim_to` without a `LevelRef`: keep trimming while at or over
        // the limit, so the caller's push lands below it.
        let mut breaks: Vec<u64> = (0..MAX_SESSIONS as u64 + 5).collect();
        while breaks.len() >= MAX_SESSIONS {
            let oldest = oldest_of(breaks.iter().copied()).expect("non-empty");
            breaks.swap_remove(oldest);
        }
        assert_eq!(breaks.len(), MAX_SESSIONS - 1);
        assert!(!breaks.contains(&0));
        assert!(breaks.contains(&(MAX_SESSIONS as u64 + 4)));
    }

    #[test]
    fn group_uses_the_fixed_cube_radius() {
        assert!(within_group([0, 0, 0], [8, -8, 8]));
        assert!(!within_group([0, 0, 0], [9, 0, 0]));
        assert!(!within_group([0, 0, 0], [0, 0, -9]));
    }

    #[test]
    fn only_distance_seven_with_persistent_false_is_decayable() {
        assert!(support::is_decayable_distance(Some("7")));
        assert!(!support::is_decayable_distance(Some("6")));
        assert!(!support::is_decayable_distance(None));
        assert!(support::is_persistent_false(Some("false")));
        assert!(!support::is_persistent_false(Some("true")));
        assert!(!support::is_persistent_false(None));
        assert!(
            support::is_decayable_distance(Some("7"))
                && support::is_persistent_false(Some("false"))
        );
    }

    #[test]
    fn scan_cap_is_large_enough_for_a_tree_but_bounded() {
        assert!(crate::config::MAX_PENDING_LEAVES <= 4096);
        assert!(crate::config::MAX_LOGS_PER_SESSION <= 256);
        assert!(crate::config::MAX_LEAVES_PER_TICK >= 1);
    }

    #[test]
    fn mod_identity_uses_leaf_pop() {
        assert_eq!(crate::config::ID, "lete114_leaf_pop");
    }
}
