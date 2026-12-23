//! Real clients and a real server talking UDP on this computer.

use bevy::app::PluginsState;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use lightyear::interpolation::plugin::InterpolationDelay;
use lightyear::prelude::client::Disconnected;
use lightyear::prelude::*;
use qf_net::*;
use qf_server::*;
use qf_sim::{HALF, PlayerCmd, PlayerState};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

struct Net {
    server: App,
    clients: Vec<App>,
    addr: std::net::SocketAddr,
}

fn ready(app: &mut App) {
    while app.plugins_state() == PluginsState::Adding {
        std::thread::yield_now();
    }
    app.finish();
    app.cleanup();
}

impl Net {
    fn new(fill_to: usize) -> Self {
        Self::with(ServerConfig::solo(fill_to).unwrap())
    }

    fn with(config: ServerConfig) -> Self {
        let addr = config.addr;
        let mut server = build_server(config);
        ready(&mut server);
        Self { server, clients: Vec::new(), addr }
    }

    fn add_client(&mut self, conditions: Option<LinkConditionerConfig>) {
        let id = self.clients.len() as u64 + 1;
        self.clients.push(client(self.addr, id, conditions));
    }

    fn pump(&mut self, seconds: f32) {
        let end = Instant::now() + Duration::from_secs_f32(seconds);
        while Instant::now() < end {
            self.server.update();
            self.clients.iter_mut().for_each(App::update);
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Runs until `done`, or panics after 15 seconds.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let end = Instant::now() + Duration::from_secs(15);
        while !done(self) {
            assert!(Instant::now() < end, "timed out waiting until {what}");
            self.pump(0.02);
        }
    }

    fn human_on_server(&self, client: u64) -> Option<&PlayerState> {
        let name = format!("Client {client}");
        self.server
            .world()
            .resource::<Game>()
            .rules
            .players()
            .iter()
            .find(|p| p.name == name)
            .map(|p| &p.state)
    }
}

fn client(addr: std::net::SocketAddr, id: u64, conditions: Option<LinkConditionerConfig>) -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, StatesPlugin, ClientNetPlugin));
    ready(&mut app);
    connect(app.world_mut(), addr, id, format!("Client {id}"), conditions).unwrap();
    app
}

fn own_state(app: &mut App) -> Option<PlayerState> {
    let mut q = app.world_mut().query_filtered::<&NetPlayer, (With<Predicted>, With<Controlled>)>();
    q.iter(app.world()).next().map(|p| p.0.clone())
}

fn scores(app: &mut App) -> BTreeMap<String, (i32, u32)> {
    let mut q = app.world_mut().query::<&PlayerInfo>();
    q.iter(app.world()).map(|i| (i.name.clone(), (i.kills, i.deaths))).collect()
}

fn hold(app: &mut App, cmd: PlayerCmd) {
    app.world_mut().resource_mut::<LocalCmd>().0 = cmd;
}

#[test]
fn joining_and_moving() {
    let mut net = Net::new(1);
    net.add_client(None);
    net.until("the client has a player", |n| {
        own_state(&mut n.clients[0]).is_some() && n.human_on_server(1).is_some()
    });
    net.pump(1.0);
    let start = net.human_on_server(1).unwrap().pos;
    let yaw = net.human_on_server(1).unwrap().yaw;
    hold(&mut net.clients[0], PlayerCmd { forward: 1.0, yaw, ..default() });
    net.pump(0.7);
    let moved = net.human_on_server(1).unwrap().pos.distance(start);
    assert!(moved > 2.0, "moved only {moved} m on the server");
}

#[test]
fn prediction_agrees_with_the_server_under_lag_and_loss() {
    let mut net = Net::new(1);
    net.add_client(Some(
        LinkConditionerConfig::default()
            .with_incoming_latency(Duration::from_millis(100))
            .with_incoming_jitter(Duration::from_millis(5))
            .with_fixed_loss(0.02),
    ));
    net.until("the client has a player", |n| {
        own_state(&mut n.clients[0]).is_some() && n.human_on_server(1).is_some()
    });
    net.pump(2.0);

    // The predicted player must respond long before the server's answer can arrive.
    let before = own_state(&mut net.clients[0]).unwrap();
    hold(&mut net.clients[0], PlayerCmd { forward: 1.0, yaw: before.yaw, ..default() });
    net.pump(0.08);
    let after = own_state(&mut net.clients[0]).unwrap();
    assert!(after.pos.distance(before.pos) > 0.02, "no immediate response");

    for i in 0..12 {
        let yaw = before.yaw + i as f32 * 0.5;
        let buttons = if i % 3 == 0 { qf_sim::JUMP } else { 0 };
        hold(
            &mut net.clients[0],
            PlayerCmd { forward: 1.0, right: 0.5, yaw, buttons, ..default() },
        );
        net.pump(0.25);
    }
    hold(&mut net.clients[0], PlayerCmd::default());
    net.pump(2.0);
    let mine = own_state(&mut net.clients[0]).unwrap();
    let server = net.human_on_server(1).unwrap();
    let apart = mine.pos.distance(server.pos);
    assert!(apart < 0.1, "client at {}, server at {}", mine.pos, server.pos);
}

fn broken(app: &App) -> u32 {
    app.world().resource::<Arena>().broken
}

#[test]
fn a_broken_wall_is_open_for_everyone_and_returns() {
    let mut net = Net::new(2);
    let lag = LinkConditionerConfig::default().with_incoming_latency(Duration::from_millis(80));
    net.add_client(Some(lag));
    net.until("the client has a player", |n| {
        own_state(&mut n.clients[0]).is_some() && n.human_on_server(1).is_some()
    });
    net.pump(1.0);

    // Stand in the street, facing the thin wall into the aisle.
    let game = |n: &mut Net, f: &mut dyn FnMut(&mut qf_sim::Match)| {
        f(&mut n.server.world_mut().resource_mut::<Game>().rules);
    };
    let level = qf_sim::Level::cathedral();
    let piece = level
        .pieces
        .iter()
        .position(|p| p.kind == qf_sim::PieceKind::Wall && p.min.x == 9.0)
        .unwrap();
    let start = Vec3::new(12.0, HALF.y + 0.001, 9.3);
    let place = |rules: &mut qf_sim::Match| {
        let id = rules.players().iter().find(|p| p.name == "Client 1").unwrap().id;
        let state = &mut rules.player_mut(id).unwrap().state;
        (state.pos, state.vel, state.health) = (start, Vec3::ZERO, 100);
    };
    let west = PlayerCmd { forward: 1.0, yaw: std::f32::consts::FRAC_PI_2, ..default() };
    game(&mut net, &mut |rules| place(rules));
    hold(&mut net.clients[0], west);
    net.pump(1.0);
    assert!(net.human_on_server(1).unwrap().pos.x > 10.0, "walked through a whole wall");

    game(&mut net, &mut |rules| {
        place(rules);
        rules.damage_piece(piece, 1000.0);
    });
    net.pump(1.0);
    assert_eq!(broken(&net.clients[0]), 1 << piece);
    hold(&mut net.clients[0], PlayerCmd { yaw: west.yaw, ..default() });
    net.pump(1.0);
    let server = net.human_on_server(1).unwrap().clone();
    let mine = own_state(&mut net.clients[0]).unwrap();
    if server.spawn_count == mine.spawn_count && server.alive() {
        assert!(server.pos.x < 9.0, "still blocked at {}", server.pos);
        assert!(mine.pos.distance(server.pos) < 0.1, "{} and {}", mine.pos, server.pos);
    }

    // Someone who joins later sees the same hole.
    net.add_client(None);
    net.until("the second client knows", |n| broken(&n.clients[1]) == 1 << piece);

    // Leaving clears it, and joining again brings it back.
    let addr = net.addr;
    leave(net.clients[1].world_mut());
    assert_eq!(broken(&net.clients[1]), 0);
    net.pump(0.2);
    connect(net.clients[1].world_mut(), addr, 70, "Client 2".into(), None).unwrap();
    net.until("the second client knows again", |n| broken(&n.clients[1]) == 1 << piece);
}

#[test]
fn the_server_learns_how_far_behind_a_client_sees() {
    let mut net = Net::new(2);
    net.add_client(None);
    net.until("the client has a player", |n| own_state(&mut n.clients[0]).is_some());
    net.pump(2.0);
    let world = net.server.world_mut();
    let now = world.resource::<LocalTimeline>().tick();
    let mut q = world.query::<&InterpolationDelay>();
    let delay = q.iter(world).next().expect("no delay reported");
    let behind = now - delay.tick_and_overstep(now).0;
    assert!((1..=30).contains(&behind), "{behind} steps behind");
}

#[test]
fn a_leaving_player_is_replaced_by_a_bot() {
    let mut net = Net::new(3);
    let humans = |n: &Net| {
        let game = n.server.world().resource::<Game>();
        let players = game.rules.players();
        (players.len(), players.iter().filter(|p| !p.is_bot).count())
    };
    net.add_client(None);
    net.until("one human and two bots play", |n| humans(n) == (3, 1));
    net.clients.clear();
    net.until("three bots play", |n| humans(n) == (3, 0));
}

#[test]
fn the_same_client_can_leave_and_join_again() {
    let mut net = Net::new(2);
    net.add_client(None);
    for round in 0..2 {
        net.until("the client has a player", |n| own_state(&mut n.clients[0]).is_some());
        net.pump(0.5);
        let addr = net.addr;
        leave(net.clients[0].world_mut());
        net.pump(0.2);
        assert!(scores(&mut net.clients[0]).is_empty(), "players left behind, round {round}");
        connect(net.clients[0].world_mut(), addr, 50 + round, "Client 1".into(), None).unwrap();
    }
    net.until("the client is back", |n| own_state(&mut n.clients[0]).is_some());
}

#[test]
fn clients_agree_on_the_score() {
    let mut net = Net::new(8);
    net.add_client(None);
    net.add_client(None);
    net.until("both know all eight players", |n| {
        n.clients.iter_mut().all(|c| scores(c).len() == 8)
    });
    // Bots fight until there is something to agree on.
    net.until("somebody died", |n| scores(&mut n.clients[0]).values().any(|s| s.1 > 0));
    net.until("both show what the server has", |n| {
        let truth: BTreeMap<_, _> = n
            .server
            .world()
            .resource::<Game>()
            .rules
            .players()
            .iter()
            .map(|p| (p.name.clone(), (p.kills, p.deaths)))
            .collect();
        n.clients.iter_mut().all(|c| scores(c) == truth)
    });
}

#[test]
fn no_server_is_reported_as_a_disconnect() {
    let mut app = client("127.0.0.1:9".parse().unwrap(), 1, None);
    let end = Instant::now() + Duration::from_secs(12);
    loop {
        app.update();
        std::thread::sleep(Duration::from_millis(5));
        let mut q = app.world_mut().query::<&Disconnected>();
        if q.iter(app.world()).next().is_some() && Instant::now() + Duration::from_secs(11) > end {
            return;
        }
        assert!(Instant::now() < end, "still trying to connect");
    }
}

#[test]
fn hosting_uses_a_thread_that_stops_when_dropped() {
    let config = ServerConfig::solo(4).unwrap();
    let server = ServerThread::start(config.clone()).unwrap();
    // Starting up takes longer when the computer is busy with other tests.
    let start = Instant::now();
    while std::net::UdpSocket::bind(config.addr).is_ok() {
        assert!(start.elapsed() < Duration::from_secs(10), "the server never took its port");
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("listening after {:?}", start.elapsed());
    assert!(server.is_running());
    assert!(ServerThread::start(config.clone()).is_err(), "the port should be taken");
    drop(server);
    ServerThread::start(config).expect("the port should be free again");
}

/// Ten minutes of game time with eight players, one of them connected over the
/// network. Both sides run on a simulated clock, so it takes far less real time.
#[test]
fn a_ten_minute_match_stays_in_agreement() {
    use bevy::time::TimeUpdateStrategy;
    let mut net = Net::new(8);
    net.add_client(None);
    net.until("all eight are known", |n| scores(&mut n.clients[0]).len() == 8);
    net.server.insert_resource(TimeUpdateStrategy::ManualDuration(TICK));
    net.clients[0].insert_resource(TimeUpdateStrategy::ManualDuration(TICK));
    let mut deaths = 0;
    for tick in 0..qf_sim::ticks(600.0) {
        if tick % 32 == 0 {
            let yaw = tick as f32 * 0.01;
            let cmd = PlayerCmd { forward: 1.0, yaw, buttons: qf_sim::FIRE, ..default() };
            hold(&mut net.clients[0], cmd);
        }
        net.server.update();
        net.clients[0].update();
        let players = net.server.world().resource::<Game>().rules.players();
        assert_eq!(players.len(), 8);
        deaths = deaths.max(players.iter().map(|p| p.deaths).sum());
    }
    assert!(deaths > 10, "only {deaths} deaths in one match");
    assert!(own_state(&mut net.clients[0]).is_some(), "lost the connection");
    net.server.insert_resource(TimeUpdateStrategy::Automatic);
    net.clients[0].insert_resource(TimeUpdateStrategy::Automatic);
    net.until("the client shows what the server has", |n| {
        let truth: BTreeMap<_, _> = n
            .server
            .world()
            .resource::<Game>()
            .rules
            .players()
            .iter()
            .map(|p| (p.name.clone(), (p.kills, p.deaths)))
            .collect();
        scores(&mut n.clients[0]) == truth
            && broken(&n.clients[0]) == n.server.world().resource::<Game>().rules.level.broken
    });
}

fn monsters(app: &mut App) -> usize {
    let mut q = app.world_mut().query::<&NetPlayer>();
    q.iter(app.world()).filter(|p| p.0.body.is_monster() && p.0.alive()).count()
}

fn horde(app: &mut App) -> Option<HordeInfo> {
    let mut q = app.world_mut().query::<&MatchInfo>();
    q.iter(app.world()).next()?.horde
}

#[test]
fn clients_see_the_horde_come_and_go() {
    let mut net = Net::with(ServerConfig::solo(2).unwrap().horde());
    let lag = LinkConditionerConfig::default().with_incoming_latency(Duration::from_millis(80));
    net.add_client(Some(lag));
    net.until("the client has a player", |n| own_state(&mut n.clients[0]).is_some());
    assert_eq!(horde(&mut net.clients[0]).unwrap().wave, 0);
    net.add_client(None);
    net.until("monsters arrive on both screens", |n| n.clients.iter_mut().all(|c| monsters(c) > 0));
    // Two people take part, so the bot has left; monsters are not on the scoreboard.
    let names: Vec<_> = scores(&mut net.clients[0]).into_keys().collect();
    assert_eq!(names, ["Client 1", "Client 2"]);

    net.until("the wave is beaten", |n| {
        let rules = &mut n.server.world_mut().resource_mut::<Game>().rules;
        let ids: Vec<_> = rules.players().iter().filter(|p| p.is_monster()).map(|p| p.id).collect();
        for id in ids {
            rules.damage(None, id, 9999.0, None);
        }
        n.clients.iter_mut().all(|c| {
            let info = horde(c).unwrap();
            info.wave == 1 && info.monsters == 0 && monsters(c) == 0
        })
    });
    // The dead stay for a moment, then only people are left.
    net.until("dead monsters are removed", |n| {
        n.clients.iter_mut().all(|c| {
            let mut q = c.world_mut().query::<&NetPlayer>();
            q.iter(c.world()).count() == 2
        })
    });
    leave(net.clients[0].world_mut());
    assert_eq!(horde(&mut net.clients[0]), None);
}

#[test]
fn a_fifth_player_cannot_join_the_horde() {
    let mut net = Net::with(ServerConfig::solo(2).unwrap().horde());
    for _ in 0..4 {
        net.add_client(None);
    }
    net.until("four are in", |n| n.clients.iter_mut().all(|c| own_state(c).is_some()));
    net.add_client(None);
    net.pump(2.0);
    assert!(own_state(&mut net.clients[4]).is_none());
    let people = net.server.world().resource::<Game>().rules.people().count();
    assert_eq!(people, 4);
}
