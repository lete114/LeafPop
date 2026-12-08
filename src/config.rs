//! Settings and the limits the rest of the mod works within.

use mod_api::*;

/// The mod id: settings live under this name.
pub(crate) const ID: &str = "lete114_leaf_pop";

/// Default ticks between the last log break in an area and the scan.
pub(crate) const DEFAULT_DELAY_TICKS: u64 = 10;
/// Scan radius around each log position. Vanilla's distance is capped at 7.
pub(crate) const SCAN_RADIUS: i32 = 7;
/// Distance that joins two log breaks into one session.
pub(crate) const GROUP_RADIUS: i32 = 8;
/// Shortest delay between the scan and a leaf's decay attempt.
pub(crate) const MIN_DECAY_DELAY: u64 = 0;
/// Longest delay between the scan and a leaf's decay attempt.
pub(crate) const MAX_DECAY_DELAY: u64 = 20;
/// Default number of due leaves handled in one server tick.
pub(crate) const DEFAULT_LEAVES_PER_TICK: usize = 12;

/// Upper bound on stored log positions in one session.
pub(crate) const MAX_LOGS_PER_SESSION: usize = 256;
/// Upper bound on live sessions in total. Each one scans its own area once the
/// delay passes, so an unbounded count would let scattered breaks pile up work.
/// Big enough that a busy server never reaches it in normal play, small enough
/// that a burst of scattered breaks still cannot pile up unbounded work.
pub(crate) const MAX_SESSIONS: usize = 512;
/// Upper bound on live sessions opened by one player.
pub(crate) const MAX_SESSIONS_PER_PLAYER: usize = 4;
/// Upper bound on leaves queued by one scan.
pub(crate) const MAX_PENDING_LEAVES: usize = 4096;
/// Upper bound exposed for the per-tick processing setting.
pub(crate) const MAX_LEAVES_PER_TICK: usize = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Options {
    pub enabled: bool,
    pub delay_ticks: u64,
    pub leaves_per_tick: usize,
}

pub(crate) fn options(host: &dyn Host) -> Options {
    let raw = |key: &str| host.setting(ID, key);
    let number = |key: &str| {
        raw(key)
            .and_then(|text| text.trim().parse::<f64>().ok())
            .filter(|value| value.is_finite())
    };
    Options {
        enabled: raw("enabled").map_or(true, |text| text.trim() != "false"),
        delay_ticks: number("delay_ticks").map_or(DEFAULT_DELAY_TICKS, |value| {
            value.round().clamp(1.0, 100.0) as u64
        }),
        leaves_per_tick: number("leaves_per_tick").map_or(DEFAULT_LEAVES_PER_TICK, |value| {
            (value.round().clamp(1.0, MAX_LEAVES_PER_TICK as f64)) as usize
        }),
    }
}

fn setting_specs() -> [SettingSpec; 3] {
    [
        SettingSpec::toggle("enabled", "lete114_leaf_pop.setting.enabled", true)
            .tooltip("lete114_leaf_pop.setting.enabled.tooltip"),
        SettingSpec::range(
            "delay_ticks",
            "lete114_leaf_pop.setting.delay_ticks",
            1.0,
            100.0,
            1.0,
            DEFAULT_DELAY_TICKS as f64,
        )
        .tooltip("lete114_leaf_pop.setting.delay_ticks.tooltip"),
        SettingSpec::range(
            "leaves_per_tick",
            "lete114_leaf_pop.setting.leaves_per_tick",
            1.0,
            MAX_LEAVES_PER_TICK as f64,
            1.0,
            DEFAULT_LEAVES_PER_TICK as f64,
        )
        .tooltip("lete114_leaf_pop.setting.leaves_per_tick.tooltip"),
    ]
}

pub(crate) fn register_settings(registrar: &mut dyn Registrar) {
    for setting in setting_specs() {
        // A refused setting is reported at startup; nothing else to do here.
        let _ = registrar.register_setting(setting);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_expose_only_the_player_facing_three() {
        let specs = setting_specs();
        let keys: Vec<_> = specs.iter().map(|setting| setting.key.as_str()).collect();
        assert_eq!(
            keys.as_slice(),
            ["enabled", "delay_ticks", "leaves_per_tick"]
        );
        assert_eq!(specs[0].kind, SettingKind::Toggle { default: true });
        assert!(matches!(
            specs[1].kind,
            SettingKind::Range { default, .. } if default == DEFAULT_DELAY_TICKS as f64
        ));
        assert!(matches!(
            specs[2].kind,
            SettingKind::Range { default, .. } if default == DEFAULT_LEAVES_PER_TICK as f64
        ));
    }

    #[test]
    fn fixed_tuning_keeps_the_previous_defaults() {
        assert_eq!(SCAN_RADIUS, 7);
        assert_eq!(GROUP_RADIUS, 8);
        assert_eq!(MIN_DECAY_DELAY, 0);
        assert_eq!(MAX_DECAY_DELAY, 20);
        assert_eq!(DEFAULT_DELAY_TICKS, 10);
        assert_eq!(DEFAULT_LEAVES_PER_TICK, 12);
        assert_eq!(MAX_LOGS_PER_SESSION, 256);
        assert_eq!(MAX_SESSIONS, 512);
        assert_eq!(MAX_SESSIONS_PER_PLAYER, 4);
    }

    #[test]
    fn session_bounds_are_internally_consistent() {
        // The per-player bound is never the stricter one on its own, and the
        // global bound leaves room for more than one player.
        assert!(MAX_SESSIONS_PER_PLAYER >= 1);
        assert!(MAX_SESSIONS >= MAX_SESSIONS_PER_PLAYER);
        assert!(MAX_SESSIONS > 1);
    }
}
