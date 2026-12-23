//! Keeps the game from getting ahead of the graphics card.
//!
//! Frames are handed over without waiting for them to be drawn. Most systems hold the
//! game back through the window, but not all: with a very slow graphics card the
//! waiting frames then pile up, the picture lags ever further behind the controls, and
//! in the end the memory is full.

use bevy::prelude::*;
use bevy::render::render_resource::PollType;
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::{Render, RenderApp, RenderSystems};
use std::collections::VecDeque;
use std::time::Duration;

/// Frames that may wait to be drawn.
const AHEAD: usize = 3;

pub fn plugin(app: &mut App) {
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(Render, hold_back.in_set(RenderSystems::Cleanup));
    }
}

fn hold_back(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut frames: Local<VecDeque<PollType>>,
) {
    // An empty piece of work marks the end of this frame.
    frames.push_back(PollType::Wait {
        submission_index: Some(queue.submit([])),
        timeout: Some(Duration::from_secs(10)),
    });
    if frames.len() > AHEAD
        && let Some(oldest) = frames.pop_front()
        && let Err(e) = device.poll(oldest)
    {
        warn!("the graphics card is not keeping up: {e}");
    }
}
