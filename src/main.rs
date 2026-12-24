mod receiver;
mod server;
mod store;

use std::error::Error;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

/// Receive app push notifications and read them through MCP.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Store notifications that Tailscale Serve forwards to this machine.
    ///
    /// PUSH_NOTIFICATION_TAILSCALE_LOGIN must name the allowed Tailscale account.
    Receiver(ReceiverArgs),
    /// Serve the stored notifications to an MCP client over stdio.
    ///
    /// PUSH_NOTIFICATION_DATABASE overrides the default database,
    /// ~/.local/state/push-notification-mcp/notifications.sqlite3.
    Server,
}

#[derive(Args)]
struct ReceiverArgs {
    /// SQLite file to store notifications in. Created when missing.
    #[arg(long)]
    database: PathBuf,
    /// Loopback port to listen on.
    #[arg(long, default_value_t = 18783)]
    port: u16,
}

fn main() -> ExitCode {
    match run(Cli::parse().command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run(command: Command) -> Result<(), Box<dyn Error>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    match command {
        Command::Receiver(args) => runtime.block_on(receiver::run(args.database, args.port)),
        Command::Server => runtime.block_on(server::run()),
    }
}
