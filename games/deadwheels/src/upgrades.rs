//! Garage upgrades: four tracks, five levels each, bought with scrap.

use crate::car::CarStats;
use serde::{Deserialize, Serialize};

pub const MAX_LEVEL: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Track {
    Engine,
    Armor,
    Spikes,
    Tank,
}

impl Track {
    fn base_cost(self) -> u32 {
        match self {
            Track::Engine => 35,
            Track::Armor => 30,
            Track::Spikes => 45,
            Track::Tank => 25,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct Upgrades {
    pub engine: u8,
    pub armor: u8,
    pub spikes: u8,
    pub tank: u8,
}

impl Upgrades {
    pub fn level(self, track: Track) -> u8 {
        match track {
            Track::Engine => self.engine,
            Track::Armor => self.armor,
            Track::Spikes => self.spikes,
            Track::Tank => self.tank,
        }
    }

    /// Scrap cost of the next level on this track (None when maxed).
    pub fn cost(self, track: Track) -> Option<u32> {
        let lvl = self.level(track);
        if lvl >= MAX_LEVEL {
            None
        } else {
            Some(track.base_cost() * (lvl as u32 + 1))
        }
    }

    /// Buy one level if affordable. Returns true on purchase.
    pub fn buy(&mut self, track: Track, scrap: &mut u32) -> bool {
        let Some(cost) = self.cost(track) else {
            return false;
        };
        if *scrap < cost {
            return false;
        }
        *scrap -= cost;
        match track {
            Track::Engine => self.engine += 1,
            Track::Armor => self.armor += 1,
            Track::Spikes => self.spikes += 1,
            Track::Tank => self.tank += 1,
        }
        true
    }

    pub fn stats(self) -> CarStats {
        CarStats {
            top_speed: 21.0 + self.engine as f32 * 2.6,
            accel: 9.0 + self.engine as f32 * 1.9,
            turn_rate: 92.0 + self.engine as f32 * 4.0,
            max_hp: 100.0 + self.armor as f32 * 30.0,
            fuel_max: 100.0 + self.tank as f32 * 25.0,
            fuel_use_mult: (1.0 - self.tank as f32 * 0.08).max(0.55),
            kill_radius: 1.9 + self.spikes as f32 * 0.35,
            kill_speed: (5.0 - self.spikes as f32 * 0.6).max(1.8),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buy_deducts_scrap_and_levels_up() {
        let mut up = Upgrades::default();
        let mut scrap = 100;
        assert!(up.buy(Track::Engine, &mut scrap));
        assert_eq!(up.engine, 1);
        assert_eq!(scrap, 65); // base cost 35
        assert_eq!(up.cost(Track::Engine), Some(70));
    }

    #[test]
    fn buy_fails_when_poor_or_maxed() {
        let mut up = Upgrades::default();
        let mut scrap = 10;
        assert!(!up.buy(Track::Spikes, &mut scrap));
        assert_eq!(up.spikes, 0);
        up.engine = MAX_LEVEL;
        let mut rich = 10_000;
        assert!(!up.buy(Track::Engine, &mut rich));
        assert_eq!(up.cost(Track::Engine), None);
    }

    #[test]
    fn stats_scale_with_levels() {
        let base = Upgrades::default().stats();
        let maxed = Upgrades {
            engine: 5,
            armor: 5,
            spikes: 5,
            tank: 5,
        }
        .stats();
        assert!(maxed.top_speed > base.top_speed);
        assert!(maxed.max_hp > base.max_hp);
        assert!(maxed.kill_radius > base.kill_radius);
        assert!(maxed.kill_speed < base.kill_speed);
        assert!(maxed.fuel_max > base.fuel_max);
    }
}
