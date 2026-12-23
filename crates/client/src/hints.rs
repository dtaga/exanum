//! Help for people new to the horde: what to do, and where the enemies are.

use crate::Screen;
use crate::menu::{AMBER, PALE, text};
use crate::play::{Look, Mine};
use bevy::prelude::*;
use qf_net::{Arena, MatchInfo, NetPlayer};
use qf_sim::{Body, Weapon};
use std::f32::consts::FRAC_PI_4;

/// Seconds a new enemy is explained.
const INTRODUCTION: f32 = 7.0;
/// Most pointers around the crosshair.
const POINTERS: usize = 8;

pub fn plugin(app: &mut App) {
    app.add_systems(OnEnter(Screen::Game), build)
        .add_systems(Update, (give_hint, point_at_enemies).run_if(in_state(Screen::Game)));
}

#[derive(Component)]
pub struct Hint;

/// Points at an enemy that is out of view: up is ahead, down is behind.
#[derive(Component)]
struct Pointer(usize);

/// Which enemies have been explained, and the one being explained now.
#[derive(Resource, Default)]
struct Met {
    bodies: Vec<Body>,
    now: Option<(Body, f32)>,
}

fn build(mut commands: Commands) {
    commands.insert_resource(Met::default());
    let full = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::FlexEnd,
        padding: px(165).bottom(),
        ..default()
    };
    commands.spawn((DespawnOnExit(Screen::Game), full)).with_children(|screen| {
        screen.spawn((
            Hint,
            text("", 23.0, PALE),
            TextLayout::justify(Justify::Center),
            Node { padding: UiRect::axes(px(22), px(12)), ..default() },
            BackgroundColor(Color::BLACK.with_alpha(0.6)),
            Visibility::Hidden,
        ));
        for i in 0..POINTERS {
            screen.spawn((
                Pointer(i),
                Node {
                    position_type: PositionType::Absolute,
                    left: percent(50),
                    top: percent(50),
                    width: px(26),
                    height: px(26),
                    margin: UiRect { left: px(-13), top: px(-13), ..default() },
                    // Two sides of a square make an arrowhead.
                    border: UiRect { left: px(6), top: px(6), ..default() },
                    ..default()
                },
                BorderColor::all(AMBER),
                UiTransform::default(),
                Visibility::Hidden,
            ));
        }
    });
}

fn introduction(body: Body) -> &'static str {
    match body {
        Body::Human => "",
        Body::Ghoul => {
            "Cyber-ghoul: claws at you up close\nKeep moving back and shoot. You are faster"
        }
        Body::Gunner => "Cultist gunner: fires bursts of nails\nTake cover, or rush in close",
        Body::Brute => {
            "Brute: slow, tough, and smashes through walls\nKeep your distance and step back when it raises its arms"
        }
    }
}

fn give_hint(
    time: Res<Time>,
    look: Res<Look>,
    mut met: ResMut<Met>,
    info: Query<&MatchInfo>,
    me: Query<&NetPlayer, Mine>,
    others: Query<&NetPlayer>,
    mut hint: Query<(&mut Text, &mut Visibility), With<Hint>>,
) {
    let (Ok(me), Ok((mut hint, mut visibility))) = (me.single(), hint.single_mut()) else { return };
    let horde = info.iter().next().filter(|i| i.playing).and_then(|i| i.horde);
    let value = match horde {
        Some(horde) if me.0.alive() && look.mouse_held => {
            if met.now.is_none() && horde.monsters > 0 {
                let new = |b: &Body| b.is_monster() && !met.bodies.contains(b);
                let body = others.iter().filter(|p| p.0.alive()).map(|p| p.0.body).find(new);
                if let Some(body) = body {
                    met.bodies.push(body);
                    met.now = Some((body, INTRODUCTION));
                }
            }
            if let Some((_, left)) = &mut met.now {
                *left -= time.delta_secs();
            }
            met.now = met.now.filter(|(_, left)| *left > 0.0);
            let p = &me.0;
            let loaded = Weapon::ALL.into_iter().find(|w| p.ammo[*w as usize] > 0);
            if horde.wave == 0 {
                "Survive ten waves together\n\
                 W A S D  move     Space  jump     Left mouse  fire     1 2 3  weapons\n\
                 Arrows around the crosshair point at enemies you cannot see"
                    .into()
            } else if p.ammo[p.weapon as usize] == 0 {
                match loaded {
                    Some(w) => {
                        format!("Out of ammo: press {} for the {}", w as u8 + 1, w.stats().name)
                    }
                    None => "Out of ammo: pick up glowing boxes, or wait for a shell".into(),
                }
            } else if p.health <= 35 {
                "Badly hurt: get away and find a green flask".into()
            } else {
                met.now.map_or(String::new(), |(body, _)| introduction(body).into())
            }
        }
        _ => String::new(),
    };
    let shown = if value.is_empty() { Visibility::Hidden } else { Visibility::Visible };
    visibility.set_if_neq(shown);
    if hint.0 != value {
        hint.0 = value;
    }
}

/// The angle of something to the right of where one looks; zero is straight ahead.
fn bearing(yaw: f32, to: Vec3) -> f32 {
    let (sin, cos) = yaw.sin_cos();
    let ahead = -to.x * sin - to.z * cos;
    let right = to.x * cos - to.z * sin;
    right.atan2(ahead)
}

fn point_at_enemies(
    window: Single<&Window>,
    look: Res<Look>,
    arena: Res<Arena>,
    me: Query<&NetPlayer, Mine>,
    others: Query<&NetPlayer>,
    mut pointers: Query<(&Pointer, &mut UiTransform, &mut BorderColor, &mut Visibility)>,
) {
    let mut hidden: Vec<(f32, f32)> = Vec::new();
    if let Ok(me) = me.single()
        && me.0.alive()
    {
        for other in others.iter().filter(|o| o.0.body.is_monster() && o.0.alive()) {
            let to = other.0.pos - me.0.pos;
            let angle = bearing(look.yaw, to);
            let seen = angle.abs() < FRAC_PI_4 && arena.line_of_sight(me.0.eye(), other.0.eye());
            if !seen {
                hidden.push((to.length(), angle));
            }
        }
    }
    hidden.sort_by(|a, b| a.0.total_cmp(&b.0));
    // One arrow is enough for several in the same direction: the nearest.
    let mut apart: Vec<(f32, f32)> = Vec::new();
    for (distance, angle) in hidden {
        if apart.iter().all(|(_, a)| (a - angle).cos() < 0.95) {
            apart.push((distance, angle));
        }
    }
    let radius = window.height() * 0.2;
    for (pointer, mut transform, mut color, mut visibility) in &mut pointers {
        let Some((distance, angle)) = apart.get(pointer.0).copied() else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        visibility.set_if_neq(Visibility::Visible);
        let (sin, cos) = angle.sin_cos();
        transform.translation = Val2::px(sin * radius, -cos * radius);
        // The corner of the square points up and left by itself.
        transform.rotation = Rot2::radians(angle + FRAC_PI_4);
        // Red and large when close enough to be dangerous.
        let near = distance < 9.0;
        transform.scale = Vec2::splat(if near { 1.3 } else { 0.8 });
        *color = BorderColor::all(if near {
            Color::srgb(1.0, 0.16, 0.1)
        } else {
            AMBER.with_alpha((1.1 - distance / 70.0).clamp(0.5, 1.0))
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_2;

    #[test]
    fn bearings_follow_the_view() {
        let near = |a: f32, b: f32| assert!((a - b).abs() < 1e-5, "{a} is not {b}");
        near(bearing(0.0, Vec3::NEG_Z), 0.0);
        near(bearing(0.0, Vec3::X), FRAC_PI_2);
        near(bearing(0.0, Vec3::NEG_X), -FRAC_PI_2);
        // Turned left by a quarter, what was on the left is ahead.
        near(bearing(FRAC_PI_2, Vec3::NEG_X), 0.0);
    }
}
