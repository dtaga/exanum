//! The game client.
//!
//! `qf-client` opens the menu. `--solo` and `--join <address>` skip it.
//! `--shot <folder>` plays by itself for a moment and saves screenshots.

mod effects;
mod hud;
mod menu;
mod play;
mod players;
mod shot;
mod world;

use bevy::prelude::*;
use bevy::window::PresentMode;
use qf_net::ClientNetPlugin;

#[derive(States, Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Screen {
    #[default]
    Menu,
    Game,
}

fn main() {
    let window = Window {
        title: "Gothic Arena (working title)".into(),
        resolution: (1600, 900).into(),
        present_mode: PresentMode::AutoNoVsync,
        ..default()
    };
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin { primary_window: Some(window), ..default() }))
        .add_plugins(ClientNetPlugin)
        .init_state::<Screen>()
        .add_plugins((
            world::plugin,
            play::plugin,
            players::plugin,
            effects::plugin,
            hud::plugin,
            menu::plugin,
            shot::plugin,
        ))
        .run();
}
