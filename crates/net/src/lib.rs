//! What travels between client and server, and the client side of prediction.

mod client;
mod protocol;

pub use client::*;
pub use protocol::*;

use std::time::Duration;

/// Bumped whenever the protocol or the rules change, so mismatched versions cannot join.
pub const PROTOCOL_ID: u64 = 0x5146_0002;
/// Joining is open to anyone who knows the address, so this key is not a secret.
/// It only satisfies the connection handshake.
pub const OPEN_KEY: [u8; 32] = [0; 32];
pub const DEFAULT_PORT: u16 = 27960;
pub const MAX_PLAYERS: usize = 8;
pub const TICK: Duration = Duration::from_nanos(1_000_000_000 / qf_sim::TICK_HZ as u64);
/// How often the server sends the state of the game.
pub const SEND_INTERVAL: Duration = Duration::from_millis(31);
