//! Every rule of the game, as plain deterministic Rust.
//!
//! The server runs [`Match`]; clients run [`step_player`] on their own player to
//! predict it. Units are metres and seconds, Y is up, and yaw 0 looks along -Z.

mod body;
mod bot;
mod game;
mod horde;
mod level;
mod player;
mod rng;
mod weapons;

pub use body::*;
pub use bot::{BotBrain, Nav};
pub use game::*;
pub use horde::{HORDE_PLAYERS, Horde, WAVES, wave_of};
pub use level::*;
pub use player::*;
pub use rng::Rng;
pub use weapons::*;

/// Simulation steps per second.
pub const TICK_HZ: u32 = 64;
/// Length of one simulation step in seconds.
pub const DT: f32 = 1.0 / TICK_HZ as f32;

/// Converts a duration to whole simulation steps.
pub const fn ticks(seconds: f32) -> u32 {
    (seconds * TICK_HZ as f32) as u32
}
