//! The game client.
//!
//! `qf-client` opens the menu. `--solo`, `--horde` and
//! `--join <address>` skip it.
//! `--shot <folder>` plays by itself for a moment and saves screenshots;
//! `--clip <folder>` films a few staged scenes.

// No console window behind the game on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod art;
mod audio;
mod breakage;
mod city;
mod clip;
mod effects;
mod hints;
mod hud;
mod menu;
mod monsters;
mod outline;
mod pace;
mod play;
mod players;
mod shot;
mod weather;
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
        title: "Exanum".into(),
        resolution: (1600, 900).into(),
        present_mode: PresentMode::AutoNoVsync,
        ..default()
    };
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(WindowPlugin { primary_window: Some(window), ..default() })
                .set(AssetPlugin { file_path: art::folder(), ..default() }),
        )
        .add_plugins((ClientNetPlugin, pace::plugin, outline::plugin))
        .init_state::<Screen>()
        .add_plugins((
            art::plugin,
            world::plugin,
            city::plugin,
            breakage::plugin,
            weather::plugin,
            audio::plugin,
            play::plugin,
            hints::plugin,
            players::plugin,
            monsters::plugin,
            effects::plugin,
            hud::plugin,
            menu::plugin,
            shot::plugin,
            clip::plugin,
        ))
        .run();
}
