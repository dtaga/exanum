use crate::*;
use bevy::prelude::*;
use lightyear::netcode::NetcodeClient;
use lightyear::netcode::client_plugin::NetcodeConfig;
use lightyear::prelude::client::input::InputSystems;
use lightyear::prelude::client::*;
use lightyear::prelude::input::native::{ActionState, InputMarker};
use lightyear::prelude::*;
use qf_sim::{Level, PlayerCmd, StepOutput, step_player};
use std::net::{Ipv4Addr, SocketAddr};

/// The level both sides simulate, with the pieces the server says are broken.
#[derive(Resource, Deref)]
pub struct Arena(pub Level);

/// Input for the next step. The game writes this; it is sent and predicted from here.
#[derive(Resource, Default)]
pub struct LocalCmd(pub PlayerCmd);

/// The local player's position at the start of the latest step, for smooth drawing
/// between steps.
#[derive(Component, Default)]
pub struct PreviousPos(pub Vec3);

/// Connection and prediction. Drawing is up to the game client.
pub struct ClientNetPlugin;

impl Plugin for ClientNetPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(ClientPlugins { tick_duration: TICK });
        app.add_plugins(ProtocolPlugin);
        app.insert_resource(PredictionManager::default());
        app.insert_resource(
            InputTimelineConfig::default().with_input_delay(InputDelayConfig::no_input_delay()),
        );
        app.insert_resource(Arena(Level::cathedral()));
        app.init_resource::<LocalCmd>();
        app.add_systems(FixedPreUpdate, write_input.in_set(InputSystems::WriteClientInputs));
        app.add_systems(FixedUpdate, predict);
        app.add_observer(claim_player);
        app.add_observer(say_hello);
    }
}

/// Our own name, sent to the server on connecting.
#[derive(Component, Clone)]
pub struct LocalName(pub String);

/// Seconds without a sign of life after which a connection counts as lost.
pub const SILENCE_SECS: i32 = 5;

/// Starts connecting to a server and returns the connection entity.
/// Use [`leave`] to end the connection.
pub fn connect(
    world: &mut World,
    server: SocketAddr,
    client_id: u64,
    name: String,
    conditions: Option<LinkConditionerConfig>,
) -> Result<Entity> {
    connect_with_patience(world, server, client_id, name, conditions, SILENCE_SECS)
}

/// The same, with another limit than [`SILENCE_SECS`].
pub fn connect_with_patience(
    world: &mut World,
    server: SocketAddr,
    client_id: u64,
    name: String,
    conditions: Option<LinkConditionerConfig>,
    silence_secs: i32,
) -> Result<Entity> {
    let auth = Authentication::Manual {
        server_addr: server,
        client_id,
        private_key: OPEN_KEY,
        protocol_id: PROTOCOL_ID,
    };
    let config =
        NetcodeConfig { client_timeout_secs: silence_secs, token_expire_secs: -1, ..default() };
    let entity = world
        .spawn((
            Client,
            ReplicationReceiver,
            Link::default().with_conditioner(conditions.map(RecvLinkConditioner::new)),
            LocalAddr(SocketAddr::new(Ipv4Addr::UNSPECIFIED.into(), 0)),
            PeerAddr(server),
            NetcodeClient::new(auth, config)?,
            UdpIo::default(),
            LocalName(name),
        ))
        .id();
    world.trigger(Connect { entity });
    Ok(entity)
}

/// Leaves the server and removes everything it sent.
pub fn leave(world: &mut World) {
    let clients: Vec<Entity> = world.query_filtered::<Entity, With<Client>>().iter(world).collect();
    for entity in clients {
        world.trigger(Disconnect { entity });
        world.flush();
        world.despawn(entity);
    }
    let received: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<NetPlayer>, With<PlayerInfo>, With<MatchInfo>)>>()
        .iter(world)
        .collect();
    for entity in received {
        world.despawn(entity);
    }
    world.resource_mut::<Arena>().0.broken = 0;
}

fn say_hello(
    on: On<Add<Connected>>,
    mut clients: Query<(&LocalName, &mut MessageSender<Hello>), With<Client>>,
) {
    if let Ok((name, mut sender)) = clients.get_mut(on.entity) {
        sender.send::<Events>(Hello { name: name.0.clone() });
    }
}

fn claim_player(on: On<Add<Controlled>>, mut commands: Commands) {
    commands.entity(on.entity).insert((InputMarker::<Input>::default(), PreviousPos::default()));
}

fn write_input(
    cmd: Res<LocalCmd>,
    mut players: Query<&mut ActionState<Input>, With<InputMarker<Input>>>,
) {
    for mut state in &mut players {
        state.0 = cmd.0.into();
    }
}

fn predict(
    _synced: SyncedLocalTimeline,
    mut arena: ResMut<Arena>,
    info: Query<&MatchInfo>,
    mut players: Query<
        (&mut NetPlayer, &ActionState<Input>, Option<&mut PreviousPos>),
        With<Predicted>,
    >,
) {
    // Done here so that steps replayed after a correction use the same walls.
    let broken = info.iter().next().map_or(0, |m| m.broken);
    if arena.broken != broken {
        arena.0.broken = broken;
    }
    if info.iter().any(|m| !m.playing) {
        return;
    }
    for (mut player, input, previous) in &mut players {
        if let Some(mut previous) = previous {
            previous.0 = player.0.pos;
        }
        // Hits on other players are left to the server, so there are no targets here.
        let _: StepOutput = step_player(&mut player.0, &(&input.0).into(), &arena, &[]);
    }
}
