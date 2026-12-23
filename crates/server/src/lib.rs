//! The authoritative server. It runs the match and tells clients the result.

use bevy::app::ScheduleRunnerPlugin;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use lightyear::connection::client_of::ClientOf;
use lightyear::interpolation::plugin::InterpolationDelay;
use lightyear::netcode::NetcodeServer;
use lightyear::prelude::input::native::ActionState;
use lightyear::prelude::server::*;
use lightyear::prelude::*;
use qf_net::*;
use qf_sim::{
    BotBrain, GameEvent, HORDE_PLAYERS, Level, MAX_REWIND, Match, Mode, Phase, PickupKind,
    PlayerId, TICK_HZ,
};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

const BOT_NAMES: [&str; MAX_PLAYERS] =
    ["Vesper", "Malachi", "Ash", "Seraph", "Grist", "Noctis", "Hollow", "Cinder"];
const MAX_NAME: usize = 16;

#[derive(Resource, Clone, Debug)]
pub struct ServerConfig {
    pub addr: SocketAddr,
    /// Bots join until this many players are in the match.
    pub fill_to: usize,
    pub mode: Mode,
    /// Arranges the match before every step, to film it.
    pub director: Option<fn(&mut Match)>,
}

impl ServerConfig {
    /// Reachable by other computers.
    pub fn public(port: u16, fill_to: usize) -> Self {
        Self {
            addr: (Ipv4Addr::UNSPECIFIED, port).into(),
            fill_to: fill_to.min(MAX_PLAYERS),
            mode: Mode::Deathmatch,
            director: None,
        }
    }

    /// The same server with a run against the horde instead of a deathmatch.
    pub fn horde(self) -> Self {
        Self { fill_to: self.fill_to.min(HORDE_PLAYERS), mode: Mode::Horde, ..self }
    }

    fn max_players(&self) -> usize {
        match self.mode {
            Mode::Deathmatch => MAX_PLAYERS,
            Mode::Horde => HORDE_PLAYERS,
        }
    }

    /// Only for this computer, on any free port.
    pub fn solo(fill_to: usize) -> std::io::Result<Self> {
        let addr = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?;
        let fill_to = fill_to.min(MAX_PLAYERS);
        Ok(Self { addr, fill_to, mode: Mode::Deathmatch, director: None })
    }
}

/// The running match and the minds of its bots.
#[derive(Resource)]
pub struct Game {
    pub rules: Match,
    bots: HashMap<PlayerId, BotBrain>,
    next_bot: u64,
}

/// Which player of the match an entity shows.
#[derive(Component)]
struct PlayerOf(PlayerId);

/// The connection that controls a player.
#[derive(Component)]
struct OwnedBy(Entity);

/// The player controlled by a connection.
#[derive(Component)]
struct Plays(PlayerId);

/// Builds the server without starting its loop.
pub fn build_server(config: ServerConfig) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins.set(ScheduleRunnerPlugin::run_loop(Duration::from_millis(3))),
        TransformPlugin,
        StatesPlugin,
    ));
    app.add_plugins(ServerPlugins { tick_duration: TICK });
    app.add_plugins(ProtocolPlugin);
    app.insert_resource(ReplicationMetadata::new(SEND_INTERVAL));
    app.insert_resource(Game {
        rules: Match::with_mode(Level::cathedral(), config.mode),
        bots: HashMap::new(),
        next_bot: 1,
    });
    app.insert_resource(config);
    app.add_systems(Startup, start);
    app.add_systems(Update, receive_names);
    app.add_systems(FixedUpdate, (fill_with_bots, run_match, show_monsters).chain());
    app.add_observer(prepare_link);
    app.add_observer(join);
    app.add_observer(leave);
    app
}

/// A server running on its own thread. It stops when this is dropped.
pub struct ServerThread {
    pub addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl ServerThread {
    /// Fails if the port is already taken.
    pub fn start(config: ServerConfig) -> std::io::Result<Self> {
        drop(UdpSocket::bind(config.addr)?);
        let addr = SocketAddr::new(Ipv4Addr::LOCALHOST.into(), config.addr.port());
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let thread = std::thread::Builder::new().name("server".into()).spawn(move || {
            let mut app = build_server(config);
            app.add_systems(Last, move |mut exit: MessageWriter<AppExit>| {
                if flag.load(Ordering::Relaxed) {
                    exit.write(AppExit::Success);
                }
            });
            app.run();
        })?;
        Ok(Self { addr, stop, thread: Some(thread) })
    }

    pub fn is_running(&self) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
    }
}

impl Drop for ServerThread {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn start(mut commands: Commands, config: Res<ServerConfig>) {
    let entity = commands
        .spawn((
            Name::from("Server"),
            NetcodeServer::new(NetcodeConfig {
                max_clients: config.max_players(),
                protocol_id: PROTOCOL_ID,
                private_key: OPEN_KEY,
                // Players may reach us through an address we do not know we have.
                server_addr_check: false,
                ..default()
            }),
            LocalAddr(config.addr),
            ServerUdpIo,
        ))
        .id();
    commands.trigger(Start { entity });
    commands.spawn((
        MatchInfo { playing: true, ..default() },
        Replicate::to_clients(NetworkTarget::All),
    ));
}

fn prepare_link(on: On<Add<LinkOf>>, mut commands: Commands) {
    commands.entity(on.entity).insert(ReplicationSender);
}

fn join(
    on: On<Add<Connected>>,
    clients: Query<&RemoteId, With<ClientOf>>,
    mut game: ResMut<Game>,
    mut commands: Commands,
) {
    let Ok(remote) = clients.get(on.entity) else { return };
    let peer = remote.0;
    // The top bit keeps people and bots apart.
    let id = peer.to_bits() | 1 << 63;
    game.rules.add_player(id, "Player".into(), false);
    let player = game.rules.player(id).expect("just added");
    info!("{peer} joined");
    commands.entity(on.entity).insert(Plays(id));
    commands.spawn((
        PlayerOf(id),
        OwnedBy(on.entity),
        NetPlayer(player.state.clone()),
        info_of(player),
        ActionState::<Input>::default(),
        ControlledBy { owner: on.entity, lifetime: default() },
        Replicate::to_clients(NetworkTarget::All),
        PredictionTarget::to_clients(NetworkTarget::Single(peer)),
        InterpolationTarget::to_clients(NetworkTarget::AllExceptSingle(peer)),
    ));
}

fn leave(
    on: On<Add<Disconnected>>,
    clients: Query<&Plays>,
    players: Query<(Entity, &PlayerOf)>,
    mut game: ResMut<Game>,
    mut commands: Commands,
) {
    let Ok(plays) = clients.get(on.entity) else { return };
    info!("player {:x} left", plays.0);
    game.rules.remove_player(plays.0);
    for (entity, player) in &players {
        if player.0 == plays.0 {
            commands.entity(entity).try_despawn();
        }
    }
}

fn receive_names(
    mut clients: Query<(&Plays, &mut MessageReceiver<Hello>)>,
    mut game: ResMut<Game>,
) {
    for (plays, mut receiver) in &mut clients {
        for hello in receiver.receive() {
            let name: String =
                hello.name.trim().chars().filter(|c| !c.is_control()).take(MAX_NAME).collect();
            if let Some(player) = game.rules.player_mut(plays.0)
                && !name.is_empty()
            {
                player.name = name;
            }
        }
    }
}

/// Adds or removes bots so that the match has the wanted number of players.
fn fill_with_bots(
    mut game: ResMut<Game>,
    config: Res<ServerConfig>,
    players: Query<(Entity, &PlayerOf)>,
    mut commands: Commands,
) {
    let game = &mut *game;
    while game.rules.people().count() < config.fill_to {
        let id = game.next_bot;
        game.next_bot += 1;
        let taken = |name: &&&str| game.rules.players().iter().any(|p| p.name == ***name);
        let name = BOT_NAMES.iter().find(|n| !taken(n)).unwrap_or(&"Bot");
        game.rules.add_player(id, name.to_string(), true);
        game.bots.insert(id, BotBrain::new(id));
        let player = game.rules.player(id).expect("just added");
        commands.spawn((
            PlayerOf(id),
            NetPlayer(player.state.clone()),
            info_of(player),
            Replicate::to_clients(NetworkTarget::All),
            InterpolationTarget::to_clients(NetworkTarget::All),
        ));
    }
    while game.rules.people().count() > config.fill_to {
        // The bot with the lowest score makes room.
        let Some(id) =
            game.rules.people().filter(|p| p.is_bot).min_by_key(|p| p.kills).map(|p| p.id)
        else {
            break;
        };
        game.rules.remove_player(id);
        game.bots.remove(&id);
        for (entity, player) in &players {
            if player.0 == id {
                commands.entity(entity).try_despawn();
            }
        }
    }
}

fn info_of(p: &qf_sim::Player) -> PlayerInfo {
    PlayerInfo {
        id: p.id,
        name: p.name.clone(),
        is_bot: p.is_bot,
        kills: p.kills,
        deaths: p.deaths,
    }
}

type PlayerItem<'a> = (
    &'a PlayerOf,
    &'a mut NetPlayer,
    Option<&'a mut PlayerInfo>,
    Option<(&'a ActionState<Input>, &'a OwnedBy)>,
);

#[allow(clippy::too_many_arguments)]
fn run_match(
    mut game: ResMut<Game>,
    config: Res<ServerConfig>,
    timeline: Res<LocalTimeline>,
    delays: Query<&InterpolationDelay>,
    mut players: Query<PlayerItem>,
    mut match_info: Query<&mut MatchInfo>,
    mut senders: Query<(&Plays, &mut MessageSender<Notice>)>,
) {
    let game = &mut *game;
    for (player, _, _, control) in &players {
        if let Some((input, owner)) = control {
            let rewind = delays.get(owner.0).map_or(0.0, |delay| {
                let now = timeline.tick();
                let (seen, overstep) = delay.tick_and_overstep(now);
                ((now - seen) as f32 - overstep).clamp(0.0, MAX_REWIND)
            });
            game.rules.set_cmd(player.0, (&input.0).into(), rewind);
        }
    }
    for (id, brain) in &mut game.bots {
        let cmd = brain.think(*id, &game.rules);
        game.rules.set_cmd(*id, cmd, 0.0);
    }

    if let Some(direct) = config.director {
        direct(&mut game.rules);
    }
    let events = game.rules.step();

    for (player, mut state, info, _) in &mut players {
        let Some(p) = game.rules.player(player.0) else { continue };
        state.set_if_neq(NetPlayer(p.state.clone()));
        if let Some(mut info) = info {
            info.set_if_neq(info_of(p));
        }
    }
    let horde = game.rules.horde().map(|h| HordeInfo {
        wave: h.wave() as u8,
        monsters: game.rules.monsters_left() as u16,
        won: h.won(),
    });
    let (playing, ticks_left) = match game.rules.phase() {
        Phase::Playing { ticks_left } => {
            (true, game.rules.horde().map_or(ticks_left, |h| h.rest()))
        }
        Phase::Ended { ticks_left } => (false, ticks_left),
    };
    let pickups = (0..game.rules.level.pickups.len())
        .filter(|i| game.rules.pickup_ready(*i))
        .fold(0, |bits, i| bits | 1 << i);
    let (broken, cracked) = (game.rules.level.broken, game.rules.cracked());
    let seconds_left = ticks_left.div_ceil(TICK_HZ) as u16;
    for mut info in &mut match_info {
        info.set_if_neq(MatchInfo { playing, seconds_left, pickups, broken, cracked, horde });
    }
    for event in &events {
        for (plays, mut sender) in &mut senders {
            if let Some(notice) = notice_for(plays.0, event, &game.rules) {
                sender.send::<Events>(notice);
            }
        }
    }
}

/// Gives every monster an entity, and removes those of monsters that are gone.
fn show_monsters(game: Res<Game>, shown: Query<(Entity, &PlayerOf)>, mut commands: Commands) {
    let known: HashMap<PlayerId, Entity> = shown.iter().map(|(e, p)| (p.0, e)).collect();
    for monster in game.rules.players().iter().filter(|p| p.is_monster()) {
        if !known.contains_key(&monster.id) {
            commands.spawn((
                PlayerOf(monster.id),
                NetPlayer(monster.state.clone()),
                Replicate::to_clients(NetworkTarget::All),
                InterpolationTarget::to_clients(NetworkTarget::All),
            ));
        }
    }
    for (id, entity) in known {
        if game.rules.player(id).is_none() {
            commands.entity(entity).try_despawn();
        }
    }
}

/// What one player should hear about an event, if anything.
fn notice_for(me: PlayerId, event: &GameEvent, rules: &Match) -> Option<Notice> {
    let name = |id| rules.player(id).map(|p| p.name.clone()).unwrap_or_default();
    match *event {
        GameEvent::Damage { attacker, victim, amount } if victim == me => {
            let from =
                attacker.filter(|a| *a != me).and_then(|a| rules.player(a)).map(|p| p.state.pos);
            Some(Notice::Hurt { amount: amount as u16, from })
        }
        GameEvent::Damage { attacker: Some(a), amount, .. } if a == me => {
            Some(Notice::Hit { amount: amount as u16 })
        }
        // Monsters fall all the time; only their kills are news.
        GameEvent::Kill { victim, .. } if rules.player(victim).is_some_and(|p| p.is_monster()) => {
            None
        }
        GameEvent::Kill { killer, victim, weapon } => Some(Notice::Kill {
            killer: killer.filter(|k| *k != victim).map(name),
            victim: name(victim),
            weapon,
        }),
        GameEvent::Explosion { pos } => Some(Notice::Explosion { pos }),
        GameEvent::Pickup { player, kind } if player == me => {
            let text = match kind {
                PickupKind::Health => "+25 health",
                PickupKind::Armor => "+50 armor",
                PickupKind::Shells => "+10 shells",
                PickupKind::Nails => "+60 nails",
                PickupKind::Rockets => "+6 rockets",
            };
            Some(Notice::Pickup { text: text.into() })
        }
        _ => None,
    }
}
