//! Everything drawn over the game.

use crate::Screen;
use crate::audio::Play;
use crate::effects::Explode;
use crate::menu::{AMBER, DIM, PALE, Session, text};
use crate::play::{Look, Mine};
use bevy::prelude::*;
use lightyear::prelude::MessageReceiver;
use qf_net::{MatchInfo, NetPlayer, Notice, PlayerInfo};
use qf_sim::{KILL_LIMIT, WAVES};

pub fn plugin(app: &mut App) {
    app.init_resource::<Feedback>().add_systems(OnEnter(Screen::Game), build).add_systems(
        Update,
        (read_notices, show_status, show_feedback, show_scores)
            .chain()
            .run_if(in_state(Screen::Game)),
    );
}

/// Recent events, each with the seconds it has left on screen.
#[derive(Resource, Default)]
struct Feedback {
    hit: f32,
    hurt: f32,
    pickup: (String, f32),
    kills: Vec<(String, f32)>,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Line {
    Health,
    Armor,
    Ammo,
    Clock,
    Speed,
    Pickup,
    Kills,
    Center,
    Scores,
}

#[derive(Component)]
struct HurtOverlay;
#[derive(Component)]
struct HitMarker;
#[derive(Component)]
struct ScorePanel;

fn build(mut commands: Commands, mut feedback: ResMut<Feedback>) {
    *feedback = Feedback::default();
    let full = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        height: percent(100),
        align_items: AlignItems::Center,
        justify_content: JustifyContent::Center,
        ..default()
    };
    let corner = |left: Option<f32>, right: Option<f32>, top: Option<f32>, bottom: Option<f32>| {
        let at = |v: Option<f32>| v.map_or(auto(), px);
        Node {
            position_type: PositionType::Absolute,
            left: at(left),
            right: at(right),
            top: at(top),
            bottom: at(bottom),
            ..default()
        }
    };
    commands.spawn((DespawnOnExit(Screen::Game), full.clone())).with_children(|hud| {
        hud.spawn((HurtOverlay, full.clone(), BackgroundColor(Color::NONE)));
        hud.spawn(full.clone()).with_child((
            HitMarker,
            Node { width: px(5), height: px(5), border_radius: BorderRadius::MAX, ..default() },
            BackgroundColor(PALE),
        ));
        hud.spawn((Line::Health, text("", 44.0, PALE), corner(Some(40.0), None, None, Some(30.0))));
        hud.spawn((Line::Armor, text("", 22.0, DIM), corner(Some(42.0), None, None, Some(84.0))));
        hud.spawn((Line::Ammo, text("", 30.0, PALE), corner(None, Some(40.0), None, Some(34.0))));
        hud.spawn((Line::Speed, text("", 16.0, DIM), corner(None, Some(40.0), None, Some(78.0))));
        hud.spawn((Line::Clock, text("", 22.0, PALE), corner(Some(40.0), None, Some(24.0), None)));
        hud.spawn((
            Line::Kills,
            text("", 17.0, PALE),
            TextLayout::justify(Justify::Right),
            corner(None, Some(40.0), Some(24.0), None),
        ));
        let mut low = full.clone();
        low.align_items = AlignItems::FlexEnd;
        low.padding = px(120).bottom();
        hud.spawn(low).with_child((Line::Pickup, text("", 20.0, AMBER)));
        let mut high = full.clone();
        high.align_items = AlignItems::FlexStart;
        // Well above the crosshair.
        high.padding = vh(24).top();
        hud.spawn(high).with_child((
            Line::Center,
            text("", 30.0, PALE),
            TextLayout::justify(Justify::Center),
        ));
        hud.spawn((ScorePanel, full, Visibility::Hidden)).with_child((
            Line::Scores,
            // Columns line up because every character of the default font is equally wide.
            text("", 20.0, PALE),
            Node { padding: px(30).all(), ..default() },
            BackgroundColor(Color::BLACK.with_alpha(0.8)),
        ));
    });
}

fn read_notices(
    time: Res<Time>,
    mut receivers: Query<&mut MessageReceiver<Notice>>,
    mut feedback: ResMut<Feedback>,
    mut commands: Commands,
) {
    let dt = time.delta_secs();
    feedback.hit -= dt;
    feedback.hurt = (feedback.hurt - dt * 1.6).max(0.0);
    feedback.pickup.1 -= dt;
    feedback.kills.iter_mut().for_each(|k| k.1 -= dt);
    feedback.kills.retain(|k| k.1 > 0.0);
    for mut receiver in &mut receivers {
        for notice in receiver.receive() {
            match notice {
                Notice::Hit { .. } => {
                    feedback.hit = 0.16;
                    commands.trigger(Play::here("hit", 0.35));
                }
                Notice::Hurt { amount, .. } => {
                    feedback.hurt = (feedback.hurt + amount as f32 / 90.0).min(0.6);
                    commands.trigger(Play::here("hurt", 0.5));
                }
                Notice::Kill { killer, victim, weapon } => {
                    let line = match (killer, weapon) {
                        (Some(killer), Some(w)) => {
                            format!("{killer}  [{}]  {victim}", w.stats().name)
                        }
                        (Some(killer), None) => format!("{killer}  >  {victim}"),
                        (None, _) => format!("{victim} died by their own hand"),
                    };
                    feedback.kills.push((line, 5.0));
                    if feedback.kills.len() > 5 {
                        feedback.kills.remove(0);
                    }
                }
                Notice::Pickup { text } => {
                    feedback.pickup = (text, 1.6);
                    commands.trigger(Play::here("pickup", 0.45));
                }
                Notice::Explosion { pos } => commands.trigger(Explode { pos, big: true }),
            }
        }
    }
}

fn write(lines: &mut Query<(&Line, &mut Text)>, line: Line, value: String) {
    for (which, mut text) in lines {
        if *which == line && text.0 != value {
            text.0.clone_from(&value);
        }
    }
}

fn show_status(
    me: Query<&NetPlayer, Mine>,
    info: Query<&MatchInfo>,
    look: Res<Look>,
    players: Query<&PlayerInfo>,
    mut lines: Query<(&Line, &mut Text)>,
) {
    let Ok(me) = me.single() else {
        write(&mut lines, Line::Center, "Joining...".into());
        return;
    };
    let p = &me.0;
    let info = info.iter().next().cloned().unwrap_or_default();
    write(&mut lines, Line::Health, p.health.to_string());
    let armor = if p.armor > 0 { format!("armor {}", p.armor) } else { String::new() };
    write(&mut lines, Line::Armor, armor);
    let ammo = p.ammo[p.weapon as usize];
    write(&mut lines, Line::Ammo, format!("{}  {ammo}", p.weapon.stats().name));
    write(&mut lines, Line::Speed, format!("{:.1} m/s", p.speed()));
    let time = format!("{}:{:02}", info.seconds_left / 60, info.seconds_left % 60);
    let clock = match info.horde {
        None => time,
        Some(h) if !info.playing => format!("Wave {} of {WAVES}", h.wave),
        Some(h) if h.monsters == 0 => format!("Wave {} in {}", h.wave + 1, info.seconds_left),
        Some(h) => {
            let enemies = if h.monsters == 1 { "enemy" } else { "enemies" };
            format!("Wave {} of {WAVES}\n{} {enemies} left", h.wave, h.monsters)
        }
    };
    write(&mut lines, Line::Clock, clock);
    let resting = info.horde.filter(|h| h.monsters == 0 && info.playing);
    let center = if let Some(h) = info.horde.filter(|_| !info.playing) {
        let result = if h.won {
            "The district is saved".into()
        } else {
            format!("The district has fallen in wave {}", h.wave)
        };
        format!("{result}\nNext try in {}", info.seconds_left)
    } else if !info.playing {
        let best = players.iter().max_by_key(|p| p.kills).map_or("Nobody", |p| &p.name);
        format!("{best} wins\nNext match in {}", info.seconds_left)
    } else if !look.mouse_held {
        "Click to continue\nEsc again to leave".into()
    } else if !p.alive() {
        match info.horde {
            Some(_) => "You died\nYou return when the wave is beaten".into(),
            None => "You died".into(),
        }
    } else if let Some(h) = resting.filter(|h| h.wave == 0 || info.seconds_left > 8) {
        match h.wave {
            0 => "The horde is coming".into(),
            wave => format!("Wave {wave} beaten"),
        }
    } else {
        String::new()
    };
    write(&mut lines, Line::Center, center);
}

fn show_feedback(
    feedback: Res<Feedback>,
    mut lines: Query<(&Line, &mut Text)>,
    mut overlay: Query<&mut BackgroundColor, (With<HurtOverlay>, Without<HitMarker>)>,
    mut marker: Query<(&mut Node, &mut BackgroundColor), With<HitMarker>>,
) {
    let pickup = if feedback.pickup.1 > 0.0 { feedback.pickup.0.clone() } else { String::new() };
    write(&mut lines, Line::Pickup, pickup);
    let kills: Vec<&str> = feedback.kills.iter().map(|k| k.0.as_str()).collect();
    write(&mut lines, Line::Kills, kills.join("\n"));
    for mut color in &mut overlay {
        color.0 = Color::srgba(0.55, 0.0, 0.0, feedback.hurt * 0.6);
    }
    for (mut node, mut color) in &mut marker {
        let (size, shade) = if feedback.hit > 0.0 { (13, AMBER) } else { (5, PALE) };
        (node.width, node.height) = (px(size), px(size));
        color.0 = shade;
    }
}

fn show_scores(
    keys: Res<ButtonInput<KeyCode>>,
    session: Res<Session>,
    info: Query<&MatchInfo>,
    players: Query<(&PlayerInfo, Has<lightyear::prelude::Controlled>)>,
    mut panel: Query<&mut Visibility, With<ScorePanel>>,
    mut lines: Query<(&Line, &mut Text)>,
) {
    let shown = keys.pressed(KeyCode::Tab) || info.iter().any(|i| !i.playing);
    for mut visibility in &mut panel {
        visibility.set_if_neq(if shown { Visibility::Visible } else { Visibility::Hidden });
    }
    if !shown {
        return;
    }
    let mut rows: Vec<_> = players.iter().collect();
    rows.sort_by_key(|(p, _)| (-p.kills, p.deaths, p.id));
    let goal = match info.iter().next().and_then(|i| i.horde) {
        Some(h) => format!("Wave {} of {WAVES}", h.wave),
        None => format!("First to {KILL_LIMIT}"),
    };
    let mut table = format!("{goal}\n\n  {:<18}{:>6}{:>8}\n", "", "kills", "deaths");
    for (p, mine) in rows {
        let mark = if mine { '>' } else { ' ' };
        let name = if p.is_bot { format!("{} (bot)", p.name) } else { p.name.clone() };
        table += &format!("{mark} {name:<18}{:>6}{:>8}\n", p.kills, p.deaths);
    }
    if let Some(address) = &session.invite {
        table += &format!("\nFriends can join at {address}");
    }
    write(&mut lines, Line::Scores, table);
}
