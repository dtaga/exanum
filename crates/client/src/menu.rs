//! The main menu, and starting and ending games.

use crate::Screen;
use bevy::ecs::system::SystemParam;
use bevy::picking::hover::Hovered;
use bevy::prelude::*;
use bevy::text::{EditableText, TextCursorStyle};
use bevy::ui_widgets::{Activate, Button, TextInput, observe};
use lightyear::prelude::client::{Connected, Disconnected};
use qf_net::{DEFAULT_PORT, MAX_PLAYERS, SILENCE_SECS, connect_with_patience, leave};
use qf_server::{ServerConfig, ServerThread};
use qf_sim::{HORDE_PLAYERS, Mode};
use std::hash::{BuildHasher, RandomState};
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};

pub const AMBER: Color = Color::srgb(1.0, 0.62, 0.2);
pub const PALE: Color = Color::srgb(0.88, 0.9, 0.92);
pub const DIM: Color = Color::srgb(0.55, 0.6, 0.64);
const PLAYERS: usize = 6;
/// Against the horde a bot helps until a second person joins.
const TEAM: usize = 2;

pub fn plugin(app: &mut App) {
    app.init_resource::<Session>()
        .init_resource::<Message>()
        .add_systems(Startup, start_from_arguments)
        .add_systems(OnEnter(Screen::Menu), show_menu)
        .add_systems(
            Update,
            (
                (light_up_buttons, show_message).run_if(in_state(Screen::Menu)),
                watch_connection.run_if(in_state(Screen::Game)),
            ),
        );
}

/// The game in progress.
#[derive(Resource, Default)]
pub struct Session {
    connection: Option<Entity>,
    was_connected: bool,
    /// Present when this computer runs the match.
    server: Option<ServerThread>,
    /// Address to tell friends, when hosting.
    pub invite: Option<String>,
}

/// Why the last game ended, shown in the menu.
#[derive(Resource, Default)]
struct Message(String);

#[derive(Clone, Debug)]
pub enum Start {
    Solo(Mode),
    Host(Mode),
    Join(String),
}

impl Command for Start {
    type Out = ();

    fn apply(self, world: &mut World) {
        info!("starting: {self:?}");
        let name = field::<NameField>(world).unwrap_or_else(|| "Player".into());
        match begin(self, name, world) {
            Ok(session) => {
                world.insert_resource(session);
                world.insert_resource(Message::default());
                world.resource_mut::<NextState<Screen>>().set(Screen::Game);
            }
            Err(text) => world.insert_resource(Message(text)),
        }
    }
}

fn begin(start: Start, name: String, world: &mut World) -> Result<Session, String> {
    // A slow computer can stand still for a while when a match begins. That should not
    // throw it out of a match which it runs itself.
    let silence = if matches!(start, Start::Join(_)) { SILENCE_SECS } else { 30 };
    let mut session = Session::default();
    let addr = match start {
        Start::Solo(mode) => {
            let config = ServerConfig::solo(PLAYERS).map_err(|e| e.to_string())?;
            let mut config = with_mode(config, mode);
            if crate::clip::wanted().is_some() {
                config.fill_to = 1;
                config.director = Some(crate::clip::direct);
            }
            host(config, &mut session)?
        }
        Start::Host(mode) => {
            let config = ServerConfig::public(DEFAULT_PORT, PLAYERS);
            let addr = host(with_mode(config, mode), &mut session)?;
            session.invite = local_address().map(|ip| format!("{ip}:{DEFAULT_PORT}"));
            addr
        }
        Start::Join(text) => resolve(&text)?,
    };
    let id = RandomState::new().hash_one(std::time::SystemTime::now()) >> 1;
    let connection =
        connect_with_patience(world, addr, id, name, None, silence).map_err(|e| e.to_string())?;
    session.connection = Some(connection);
    Ok(session)
}

fn with_mode(config: ServerConfig, mode: Mode) -> ServerConfig {
    match mode {
        Mode::Deathmatch => config,
        Mode::Horde => ServerConfig { fill_to: TEAM, ..config }.horde(),
    }
}

fn host(config: ServerConfig, session: &mut Session) -> Result<SocketAddr, String> {
    let port = config.addr.port();
    let server = ServerThread::start(config)
        .map_err(|e| format!("Could not start a game on port {port}: {e}"))?;
    let addr = server.addr;
    session.server = Some(server);
    Ok(addr)
}

/// Accepts a name or address, with or without a port.
fn resolve(text: &str) -> Result<SocketAddr, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Type the address of the game to join.".into());
    }
    let found = text.to_socket_addrs().or_else(|_| (text, DEFAULT_PORT).to_socket_addrs());
    found
        .ok()
        // The connection listens on IPv4.
        .and_then(|mut all| all.find(SocketAddr::is_ipv4))
        .ok_or_else(|| format!("\"{text}\" is not an address I can reach."))
}

/// This computer's address on the local network. Nothing is sent: choosing a
/// destination is enough for the system to pick the outgoing address.
fn local_address() -> Option<std::net::IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|a| a.ip())
}

/// Ends the game and returns to the menu, saying why if there is a reason.
pub struct Leave(pub Option<String>);

impl Command for Leave {
    type Out = ();

    fn apply(self, world: &mut World) {
        leave(world);
        world.insert_resource(Session::default());
        world.insert_resource(Message(self.0.unwrap_or_default()));
        world.resource_mut::<NextState<Screen>>().set(Screen::Menu);
    }
}

#[derive(SystemParam)]
struct Connection<'w, 's> {
    connected: Query<'w, 's, (), With<Connected>>,
    disconnected: Query<'w, 's, Ref<'static, Disconnected>>,
}

fn watch_connection(mut session: ResMut<Session>, connection: Connection, mut commands: Commands) {
    let Some(entity) = session.connection else { return };
    if connection.connected.contains(entity) {
        session.was_connected = true;
    } else if let Ok(end) = connection.disconnected.get(entity)
        && !matches!(end.reason, lightyear::connection::client::DisconnectedReason::Unknown)
    {
        info!("disconnected: {}", end.reason);
        let text = if session.was_connected {
            "The connection to the game was lost."
        } else {
            "Could not join. The game may be full, closed, or a different version."
        };
        commands.queue(Leave(Some(text.into())));
    }
}

fn start_from_arguments(mut commands: Commands) {
    let args: Vec<String> = std::env::args().skip(1).collect();
    for (i, arg) in args.iter().enumerate() {
        match arg.as_str() {
            "--solo" => commands.queue(Start::Solo(Mode::Deathmatch)),
            "--horde" => commands.queue(Start::Solo(Mode::Horde)),
            "--join" => {
                commands.queue(Start::Join(args.get(i + 1).cloned().unwrap_or_default()));
            }
            _ => {}
        }
    }
}

#[derive(Component)]
struct MessageText;
#[derive(Component)]
pub struct SoloButton;
#[derive(Component)]
struct NameField;
#[derive(Component)]
struct AddressField;

fn field<F: Component>(world: &mut World) -> Option<String> {
    let mut fields = world.query_filtered::<&EditableText, With<F>>();
    let text = fields.iter(world).next()?.value().to_string();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

pub fn text(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (Text::new(content), TextFont::from_font_size(size), TextColor(color))
}

fn button(label: &str) -> impl Bundle {
    (
        Button,
        Hovered::default(),
        Node {
            width: px(340),
            height: px(52),
            border: UiRect::left(px(3)),
            padding: UiRect::left(px(20)),
            align_items: AlignItems::Center,
            ..default()
        },
        BorderColor::all(AMBER.with_alpha(0.35)),
        BackgroundColor(Color::BLACK.with_alpha(0.45)),
        children![text(label, 24.0, PALE)],
    )
}

fn input(value: &str) -> impl Bundle {
    (
        TextInput,
        EditableText::new(value),
        TextCursorStyle::default(),
        TextFont::from_font_size(20.0),
        TextColor(PALE),
        TextLayout::no_wrap(),
        Node { width: px(340), padding: px(10).all(), border: px(1).all(), ..default() },
        BorderColor::all(DIM.with_alpha(0.5)),
        BackgroundColor(Color::BLACK.with_alpha(0.6)),
    )
}

fn show_menu(mut commands: Commands) {
    let column = Node {
        width: percent(100),
        height: percent(100),
        padding: px(90).left(),
        flex_direction: FlexDirection::Column,
        justify_content: JustifyContent::Center,
        row_gap: px(10),
        ..default()
    };
    commands.spawn((DespawnOnExit(Screen::Menu), column)).with_children(|menu| {
        menu.spawn((text("EXANUM", 72.0, PALE), Node { margin: px(24).bottom(), ..default() }));
        menu.spawn(text("Your name", 15.0, DIM));
        menu.spawn((NameField, input("Player")));
        menu.spawn((
            text("Deathmatch: everyone for themselves", 15.0, DIM),
            Node { margin: px(8).top(), ..default() },
        ));
        menu.spawn((
            SoloButton,
            button("Play with bots"),
            observe(|_: On<Activate>, mut c: Commands| c.queue(Start::Solo(Mode::Deathmatch))),
        ));
        menu.spawn((
            button(&format!("Host for up to {MAX_PLAYERS}")),
            observe(|_: On<Activate>, mut c: Commands| c.queue(Start::Host(Mode::Deathmatch))),
        ));
        menu.spawn((
            text("Horde: together against ten waves", 15.0, DIM),
            Node { margin: px(8).top(), ..default() },
        ));
        menu.spawn((
            button("Play with a bot"),
            observe(|_: On<Activate>, mut c: Commands| c.queue(Start::Solo(Mode::Horde))),
        ));
        menu.spawn((
            button(&format!("Host for up to {HORDE_PLAYERS}")),
            observe(|_: On<Activate>, mut c: Commands| c.queue(Start::Host(Mode::Horde))),
        ));
        menu.spawn((text("Address to join", 15.0, DIM), Node { margin: px(8).top(), ..default() }));
        menu.spawn((AddressField, input("127.0.0.1")));
        menu.spawn((
            button("Join"),
            observe(|_: On<Activate>, mut c: Commands| {
                c.queue(|world: &mut World| {
                    let address = field::<AddressField>(world).unwrap_or_default();
                    Start::Join(address).apply(world);
                });
            }),
        ));
        menu.spawn((
            button("Quit"),
            observe(|_: On<Activate>, mut exit: MessageWriter<AppExit>| {
                exit.write(AppExit::Success);
            }),
        ));
        menu.spawn((MessageText, text("", 18.0, AMBER)));
    });
}

fn light_up_buttons(
    mut buttons: Query<(&Hovered, &mut BorderColor), (With<Button>, Changed<Hovered>)>,
) {
    for (hovered, mut border) in &mut buttons {
        *border = BorderColor::all(AMBER.with_alpha(if hovered.get() { 1.0 } else { 0.35 }));
    }
}

fn show_message(message: Res<Message>, mut texts: Query<&mut Text, With<MessageText>>) {
    for mut text in &mut texts {
        if text.0 != message.0 {
            text.0.clone_from(&message.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::resolve;

    #[test]
    fn addresses_with_and_without_a_port() {
        assert_eq!(resolve(" 10.0.0.5 ").unwrap().to_string(), "10.0.0.5:27960");
        assert_eq!(resolve("10.0.0.5:99").unwrap().to_string(), "10.0.0.5:99");
        assert!(resolve("localhost").is_ok());
        assert!(resolve("").is_err());
        assert!(resolve("not an address").is_err());
    }
}
