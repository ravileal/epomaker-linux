//! The vendor's LED effect tables, typed.
//!
//! The mode byte of `SET_LEDPARAM` accepts a *table*, not a free `u8`, and the
//! table is per family. Both come from the vendor's own device classes:
//!
//! * gen2 — `app_v4/.../dist/js/1ce4de03.js`, `LightList` with ids `0..=25`;
//! * yc500 — `app_v4/.../dist/js/a44a7b2b.js`, `LightList` with ids `0..=24`
//!   plus `66` for `LightUserColor`.
//!
//! Id `13` is the custom/user-picture effect in both families; `LightUserColor`
//! jumps to `66` on yc500 because ids `25..=65` are not mode slots there. That
//! jump is the only wire id this table adds to [`crate::led::mode_name`], which
//! is a flat `0..=25` map with older host-facing names.
//!
//! The side-light (`SET_SLEDPARAM 0x08`) table is smaller and *also* differs by
//! family — gen2 (`1ce4de03.js`, `setSideLightSetting`) uses ids
//! `{0,1,2,3,4,5,6,14,15}`, yc500 (`a44a7b2b.js`, `SIDELIGHTLIST`) uses
//! `{0,1,2,3,4,5,20,21,22}`. `Music Follow 2` is `6` on gen2 and `22` on yc500.
//!
//! Labels in the vendor i18n that look like extra effects but are not ids of
//! this table — `Pattern 1..5` (option values of effect `13`), `Waterfall`,
//! `Snake Game`, `Fireworks`, `Lightning`, `Spiral`, `Shine` — are refused
//! rather than assigned a made-up byte. `Fireworks` is the old label of id
//! `24`, whose vendor key is `LightFireWorks` and whose current host label is
//! `Endless`; `Snake Game` is a different family's label for `Stream`.

use serde::{Deserialize, Serialize};

use crate::error::Error;
use crate::opcodes::Family;

/// One main-backlight effect, as the mode byte names it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Effect {
    Off,
    AlwaysOn,
    Breathing,
    SpectrumCycle,
    Wave,
    Ripple,
    Starlight,
    Stream,
    Shadow,
    MountainWave,
    SineWave,
    ColorSpring,
    FlowerWave,
    Custom,
    KillTwoBirds,
    CircleWave,
    ColorfulCross,
    SnowFall,
    Meteor,
    TracelessSnowstep,
    MusicFollow3,
    LightShadow,
    MusicFollow2,
    Train,
    Endless,
    UserColor,
}

impl Effect {
    /// Every effect the mode byte accepts, in table order.
    pub const ALL: &'static [Effect; 26] = &[
        Effect::Off,
        Effect::AlwaysOn,
        Effect::Breathing,
        Effect::SpectrumCycle,
        Effect::Wave,
        Effect::Ripple,
        Effect::Starlight,
        Effect::Stream,
        Effect::Shadow,
        Effect::MountainWave,
        Effect::SineWave,
        Effect::ColorSpring,
        Effect::FlowerWave,
        Effect::Custom,
        Effect::KillTwoBirds,
        Effect::CircleWave,
        Effect::ColorfulCross,
        Effect::SnowFall,
        Effect::Meteor,
        Effect::TracelessSnowstep,
        Effect::MusicFollow3,
        Effect::LightShadow,
        Effect::MusicFollow2,
        Effect::Train,
        Effect::Endless,
        Effect::UserColor,
    ];

    /// The vendor's key name (`LightOff`, `LightFireWorks`, …).
    pub fn key(self) -> &'static str {
        match self {
            Effect::Off => "LightOff",
            Effect::AlwaysOn => "LightAlwaysOn",
            Effect::Breathing => "LightBreath",
            Effect::SpectrumCycle => "LightNeon",
            Effect::Wave => "LightWave",
            Effect::Ripple => "LightRipple",
            Effect::Starlight => "LightRaindrop",
            Effect::Stream => "LightSnake",
            Effect::Shadow => "LightPressAction",
            Effect::MountainWave => "LightConverage",
            Effect::SineWave => "LightSineWave",
            Effect::ColorSpring => "LightKaleidoscope",
            Effect::FlowerWave => "LightLineWave",
            Effect::Custom => "LightUserPicture",
            Effect::KillTwoBirds => "LightLaser",
            Effect::CircleWave => "LightCircleWave",
            Effect::ColorfulCross => "LightDazzing",
            Effect::SnowFall => "LightRainDown",
            Effect::Meteor => "LightMeteor",
            Effect::TracelessSnowstep => "LightPressActionOff",
            Effect::MusicFollow3 => "LightMusicFollow3",
            Effect::LightShadow => "LightScreenColor",
            Effect::MusicFollow2 => "LightMusicFollow2",
            Effect::Train => "LightTrain",
            Effect::Endless => "LightFireWorks",
            Effect::UserColor => "LightUserColor",
        }
    }

    /// English label the vendor driver shows.
    pub fn en(self) -> &'static str {
        match self {
            Effect::Off => "Off",
            Effect::AlwaysOn => "Always On",
            Effect::Breathing => "Dynamic Breathing",
            Effect::SpectrumCycle => "Spectrum Cycle",
            Effect::Wave => "Wave",
            Effect::Ripple => "Ripple",
            Effect::Starlight => "Starlight",
            Effect::Stream => "Stream",
            Effect::Shadow => "Shadow",
            Effect::MountainWave => "Mountain Wave",
            Effect::SineWave => "Sine Wave",
            Effect::ColorSpring => "Color Spring",
            Effect::FlowerWave => "Flower Wave",
            Effect::Custom => "Custom",
            Effect::KillTwoBirds => "Kill Two Birds",
            Effect::CircleWave => "Circle Wave",
            Effect::ColorfulCross => "Colorful Cross",
            Effect::SnowFall => "Snow Fall",
            Effect::Meteor => "Meteor",
            Effect::TracelessSnowstep => "Traceless Snowstep",
            Effect::MusicFollow3 => "Music Follow 3",
            Effect::LightShadow => "Light Shadow",
            Effect::MusicFollow2 => "Music Follow",
            Effect::Train => "Train",
            Effect::Endless => "Endless",
            Effect::UserColor => "Light Effect Edit",
        }
    }

    /// Chinese label the vendor driver shows.
    pub fn zh(self) -> &'static str {
        match self {
            Effect::Off => "关闭",
            Effect::AlwaysOn => "恒光",
            Effect::Breathing => "呼吸",
            Effect::SpectrumCycle => "光谱",
            Effect::Wave => "流光",
            Effect::Ripple => "水波",
            Effect::Starlight => "星点",
            Effect::Stream => "流动",
            Effect::Shadow => "影随",
            Effect::MountainWave => "层峦",
            Effect::SineWave => "正弦",
            Effect::ColorSpring => "彩泉",
            Effect::FlowerWave => "霓虹",
            Effect::Custom => "自定义",
            Effect::KillTwoBirds => "激光",
            Effect::CircleWave => "回环",
            Effect::ColorfulCross => "色网",
            Effect::SnowFall => "飞雪",
            Effect::Meteor => "流星",
            Effect::TracelessSnowstep => "静雪",
            Effect::MusicFollow3 => "音律 3",
            Effect::LightShadow => "光影",
            Effect::MusicFollow2 => "音律",
            Effect::Train => "列车",
            Effect::Endless => "层出不穷",
            Effect::UserColor => "灯效编辑",
        }
    }

    /// The id shared by the `0..=24` block (`UserColor` answers `25` here).
    pub fn base_id(self) -> u8 {
        match self {
            Effect::Off => 0,
            Effect::AlwaysOn => 1,
            Effect::Breathing => 2,
            Effect::SpectrumCycle => 3,
            Effect::Wave => 4,
            Effect::Ripple => 5,
            Effect::Starlight => 6,
            Effect::Stream => 7,
            Effect::Shadow => 8,
            Effect::MountainWave => 9,
            Effect::SineWave => 10,
            Effect::ColorSpring => 11,
            Effect::FlowerWave => 12,
            Effect::Custom => 13,
            Effect::KillTwoBirds => 14,
            Effect::CircleWave => 15,
            Effect::ColorfulCross => 16,
            Effect::SnowFall => 17,
            Effect::Meteor => 18,
            Effect::TracelessSnowstep => 19,
            Effect::MusicFollow3 => 20,
            Effect::LightShadow => 21,
            Effect::MusicFollow2 => 22,
            Effect::Train => 23,
            Effect::Endless => 24,
            Effect::UserColor => 25,
        }
    }

    /// The wire id in one family: `UserColor` is `66` on yc500.
    pub fn id(self, family: Family) -> u8 {
        match (self, family) {
            (Effect::UserColor, Family::Yc500) => USER_COLOR_YC500,
            _ => self.base_id(),
        }
    }

    /// Decode a mode byte, refusing an id the family's table does not carry.
    pub fn from_id(family: Family, id: u8) -> Result<Self, Error> {
        if let Some(effect) = Effect::ALL.iter().copied().find(|e| e.id(family) == id) {
            return Ok(effect);
        }
        Err(Error::EffectOutOfRange {
            id,
            family: family.name(),
            allowed: mode_range(family),
        })
    }

    /// Look an effect up by vendor key, English label or Chinese label.
    pub fn from_label(text: &str) -> Option<Self> {
        let needle = normalize(text);
        Effect::ALL.iter().copied().find(|effect| {
            normalize(effect.key()) == needle
                || normalize(effect.en()) == needle
                || normalize(effect.zh()) == needle
        })
    }

    /// Whether `id` is a mode byte this family accepts.
    pub fn accepts(family: Family, id: u8) -> bool {
        Effect::ALL.iter().any(|effect| effect.id(family) == id)
    }

    /// `(wire id, effect)` pairs in table order for one family.
    pub fn table(family: Family) -> Vec<(u8, Effect)> {
        Effect::ALL.iter().map(|effect| (effect.id(family), *effect)).collect()
    }
}

/// `LightUserColor` on yc500; gen2 keeps the contiguous `25`.
pub const USER_COLOR_YC500: u8 = 66;

/// The accepted mode bytes, said the way the error message needs them.
pub fn mode_range(family: Family) -> &'static str {
    match family {
        Family::Gen2 => "0..=25",
        Family::Yc500 => "0..=24 plus 66",
    }
}

/// One edge-light effect (`SET_SLEDPARAM`). The two families share five ids and
/// diverge on the rest; `id` returns the family's byte or a typed refusal.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SledEffect {
    Off,
    AlwaysOn,
    Breathing,
    Neon,
    Wave,
    Snake,
    MusicFollow2,
    Raindrop,
    Flowers,
    MusicFollow3,
    ScreenColor,
}

impl SledEffect {
    /// Every side-light effect any family carries, in vendor order.
    pub const ALL: &'static [SledEffect; 11] = &[
        SledEffect::Off,
        SledEffect::AlwaysOn,
        SledEffect::Breathing,
        SledEffect::Neon,
        SledEffect::Wave,
        SledEffect::Snake,
        SledEffect::MusicFollow2,
        SledEffect::Raindrop,
        SledEffect::Flowers,
        SledEffect::MusicFollow3,
        SledEffect::ScreenColor,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SledEffect::Off => "LightOff",
            SledEffect::AlwaysOn => "LightAlwaysOn",
            SledEffect::Breathing => "LightBreath",
            SledEffect::Neon => "LightNeon",
            SledEffect::Wave => "LightWave",
            SledEffect::Snake => "LightSnake",
            SledEffect::MusicFollow2 => "LightMusicFollow2",
            SledEffect::Raindrop => "LightRaindrop",
            SledEffect::Flowers => "LightFlowers",
            SledEffect::MusicFollow3 => "LightMusicFollow3",
            SledEffect::ScreenColor => "LightScreenColor",
        }
    }

    pub fn en(self) -> &'static str {
        match self {
            SledEffect::Off => "Off",
            SledEffect::AlwaysOn => "Always On",
            SledEffect::Breathing => "Dynamic Breathing",
            SledEffect::Neon => "Spectrum Cycle",
            SledEffect::Wave => "Wave",
            SledEffect::Snake => "Stream",
            SledEffect::MusicFollow2 => "Music Follow",
            SledEffect::Raindrop => "Starlight",
            SledEffect::Flowers => "Spread",
            SledEffect::MusicFollow3 => "Music Follow 3",
            SledEffect::ScreenColor => "Light Shadow",
        }
    }

    pub fn zh(self) -> &'static str {
        match self {
            SledEffect::Off => "关闭",
            SledEffect::AlwaysOn => "恒光",
            SledEffect::Breathing => "呼吸",
            SledEffect::Neon => "光谱",
            SledEffect::Wave => "流光",
            SledEffect::Snake => "流动",
            SledEffect::MusicFollow2 => "音律",
            SledEffect::Raindrop => "星点",
            SledEffect::Flowers => "扩散",
            SledEffect::MusicFollow3 => "音律 3",
            SledEffect::ScreenColor => "光影",
        }
    }

    /// The wire id, or [`Error::EffectUnavailable`] when this family's side
    /// light has no such effect.
    pub fn id(self, family: Family) -> Result<u8, Error> {
        match (self, family) {
            (SledEffect::Off, _) => Ok(0),
            (SledEffect::AlwaysOn, _) => Ok(1),
            (SledEffect::Breathing, _) => Ok(2),
            (SledEffect::Neon, _) => Ok(3),
            (SledEffect::Wave, _) => Ok(4),
            (SledEffect::Snake, _) => Ok(5),
            (SledEffect::MusicFollow2, Family::Gen2) => Ok(6),
            (SledEffect::MusicFollow2, Family::Yc500) => Ok(22),
            (SledEffect::Raindrop, Family::Gen2) => Ok(14),
            (SledEffect::Flowers, Family::Gen2) => Ok(15),
            (SledEffect::MusicFollow3, Family::Yc500) => Ok(20),
            (SledEffect::ScreenColor, Family::Yc500) => Ok(21),
            (effect, family) => Err(Error::EffectUnavailable {
                effect: effect.key(),
                family: family.name(),
            }),
        }
    }

    /// Decode a side-light effect byte, refusing an id the family never sends.
    pub fn from_id(family: Family, id: u8) -> Result<Self, Error> {
        if let Some(effect) = SledEffect::ALL
            .iter()
            .copied()
            .find(|effect| effect.id(family).ok() == Some(id))
        {
            return Ok(effect);
        }
        Err(Error::EffectOutOfRange {
            id,
            family: family.name(),
            allowed: sled_range(family),
        })
    }

    /// Look a side-light effect up by vendor key, English or Chinese label.
    pub fn from_label(text: &str) -> Option<Self> {
        let needle = normalize(text);
        SledEffect::ALL.iter().copied().find(|effect| {
            normalize(effect.key()) == needle
                || normalize(effect.en()) == needle
                || normalize(effect.zh()) == needle
        })
    }

    /// `(wire id, effect)` pairs the family's side-light table carries.
    pub fn table(family: Family) -> Vec<(u8, SledEffect)> {
        SledEffect::ALL
            .iter()
            .filter_map(|effect| effect.id(family).ok().map(|id| (id, *effect)))
            .collect()
    }
}

/// The accepted side-light bytes, said the way the error message needs them.
pub fn sled_range(family: Family) -> &'static str {
    match family {
        Family::Gen2 => "{0,1,2,3,4,5,6,14,15}",
        Family::Yc500 => "{0,1,2,3,4,5,20,21,22}",
    }
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_effect_round_trips_in_both_families() {
        for effect in Effect::ALL {
            for family in [Family::Gen2, Family::Yc500] {
                let id = effect.id(family);
                assert_eq!(Effect::from_id(family, id).expect("id volta"), *effect);
            }
        }
        assert_eq!(Effect::UserColor.id(Family::Gen2), 25);
        assert_eq!(Effect::UserColor.id(Family::Yc500), 66);
        assert_eq!(Effect::ALL.len(), 26);
    }

    #[test]
    fn ids_outside_the_family_are_refused() {
        // 66 is only yc500; 25 is only gen2.
        assert!(matches!(
            Effect::from_id(Family::Gen2, 66),
            Err(Error::EffectOutOfRange { id: 66, .. })
        ));
        assert!(matches!(
            Effect::from_id(Family::Yc500, 25),
            Err(Error::EffectOutOfRange { id: 25, .. })
        ));
        assert!(matches!(
            Effect::from_id(Family::Gen2, 26),
            Err(Error::EffectOutOfRange { id: 26, .. })
        ));
        assert!(!Effect::accepts(Family::Yc500, 65));
    }

    #[test]
    fn labels_are_unique_and_reachable() {
        for effect in Effect::ALL {
            assert!(!effect.en().is_empty() && !effect.zh().is_empty());
            assert_eq!(Effect::from_label(effect.key()), Some(*effect));
            assert_eq!(Effect::from_label(effect.en()), Some(*effect));
            assert_eq!(Effect::from_label(effect.zh()), Some(*effect));
        }
        assert_eq!(Effect::from_label("Fireworks"), None);
        assert_eq!(Effect::from_label("Waterfall"), None);
    }

    #[test]
    fn sled_tables_differ_by_family() {
        let gen2: Vec<u8> = SledEffect::table(Family::Gen2).iter().map(|(id, _)| *id).collect();
        let yc500: Vec<u8> = SledEffect::table(Family::Yc500).iter().map(|(id, _)| *id).collect();
        assert_eq!(gen2, vec![0, 1, 2, 3, 4, 5, 6, 14, 15]);
        assert_eq!(yc500, vec![0, 1, 2, 3, 4, 5, 22, 20, 21]);
        assert_eq!(SledEffect::MusicFollow2.id(Family::Gen2).unwrap(), 6);
        assert_eq!(SledEffect::MusicFollow2.id(Family::Yc500).unwrap(), 22);
        assert!(matches!(
            SledEffect::Raindrop.id(Family::Yc500),
            Err(Error::EffectUnavailable { .. })
        ));
        assert!(matches!(
            SledEffect::ScreenColor.id(Family::Gen2),
            Err(Error::EffectUnavailable { .. })
        ));
    }
}
