use crate::ticks;
use glam::{Vec3, vec3};
use serde::{Deserialize, Serialize};

/// What kind of creature somebody is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Body {
    #[default]
    Human,
    /// Runs at its prey and claws it.
    Ghoul,
    /// Keeps its distance and fires bursts of nails.
    Gunner,
    /// Slow and armored. Walls do not stop it.
    Brute,
}

/// A blow with claws or fists.
#[derive(Clone, Copy, Debug)]
pub struct Melee {
    pub damage: f32,
    /// Reach beyond the edge of the body.
    pub reach: f32,
    /// Steps from one blow to the next.
    pub interval: u8,
    /// Steps between raising the arm and landing the blow, in which it can be dodged.
    pub windup: u8,
    /// Speed given to whoever is hit.
    pub push: f32,
    /// Damage to breakable pieces of the level.
    pub wreck: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct BodyStats {
    pub name: &'static str,
    /// Half the size of the collision box.
    pub half: Vec3,
    /// Eye position above the centre of the box.
    pub eye: f32,
    pub speed: f32,
    pub health: i16,
    pub armor: i16,
    /// Scales the damage of the weapon it carries.
    pub weapon_damage: f32,
    pub melee: Option<Melee>,
}

const STATS: [BodyStats; 4] = [
    BodyStats {
        name: "Human",
        half: vec3(0.4, 0.9, 0.4),
        eye: 0.7,
        speed: 10.0,
        health: 100,
        armor: 0,
        weapon_damage: 1.0,
        melee: None,
    },
    BodyStats {
        name: "Cyber-ghoul",
        half: vec3(0.4, 0.9, 0.4),
        eye: 0.6,
        speed: 10.5,
        health: 35,
        armor: 0,
        weapon_damage: 1.0,
        melee: Some(Melee {
            damage: 12.0,
            reach: 1.2,
            interval: ticks(1.0) as u8,
            windup: ticks(0.25) as u8,
            push: 3.0,
            wreck: 0.0,
        }),
    },
    BodyStats {
        name: "Cultist gunner",
        half: vec3(0.4, 0.9, 0.4),
        eye: 0.7,
        speed: 7.0,
        health: 60,
        armor: 0,
        weapon_damage: 0.45,
        melee: None,
    },
    BodyStats {
        name: "Brute",
        half: vec3(0.7, 1.3, 0.7),
        eye: 0.9,
        speed: 5.5,
        health: 300,
        armor: 200,
        weapon_damage: 1.0,
        melee: Some(Melee {
            damage: 45.0,
            reach: 1.8,
            interval: ticks(1.6) as u8,
            windup: ticks(0.5) as u8,
            push: 13.0,
            wreck: 100.0,
        }),
    },
];

impl Body {
    pub fn stats(self) -> &'static BodyStats {
        &STATS[self as usize]
    }

    pub fn is_monster(self) -> bool {
        self != Self::Human
    }
}
