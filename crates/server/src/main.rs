//! Dedicated server: `qf-server [port] [players including bots]`

use bevy::log::LogPlugin;
use qf_net::{DEFAULT_PORT, MAX_PLAYERS};
use qf_server::{ServerConfig, build_server};

fn main() {
    let mut args = std::env::args().skip(1);
    let port = match args.next().map(|a| a.parse()) {
        None => DEFAULT_PORT,
        Some(Ok(port)) => port,
        Some(Err(_)) => usage(),
    };
    let fill_to = match args.next().map(|a| a.parse()) {
        None => 4,
        Some(Ok(n)) if n <= MAX_PLAYERS => n,
        Some(_) => usage(),
    };
    if let Err(e) = std::net::UdpSocket::bind(("0.0.0.0", port)) {
        eprintln!("Cannot use port {port}: {e}");
        std::process::exit(1);
    }
    println!("Serving on UDP port {port}, bots fill the match to {fill_to} players");
    build_server(ServerConfig::public(port, fill_to)).add_plugins(LogPlugin::default()).run();
}

fn usage() -> ! {
    eprintln!("Usage: qf-server [port] [players including bots, up to {MAX_PLAYERS}]");
    std::process::exit(2);
}
