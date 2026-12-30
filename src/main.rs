#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used)]

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use mdsi::cli::control::{cmd_autostart, cmd_off, cmd_on, cmd_status, cmd_toggle, StatusOptions};
use mdsi::cli::daemon::run_daemon;
use mdsi::cli::doctor::{cmd_doctor, DoctorOptions};
use mdsi::cli::init::{cmd_init, InitOptions};
use mdsi::cli::install::{cmd_install, cmd_uninstall, InstallOptions};
use mdsi::cli::peers::{cmd_peer_list, cmd_peer_remove, cmd_peer_set_enabled, cmd_sync_lan_mouse};
use mdsi::cli::ui::cmd_ui;
use mdsi::config::{load_config, require_enabled_peers, MdsiConfig, PeerConfig};
use mdsi::domain::protocol::MimeKind;
use mdsi::error::MdsiError;
use mdsi::shell::clipboard::{handle_watch_clip_event, pull_peer_to_local, push_local_to_peer};
use mdsi::shell::pairing::{pair_and_sync_mesh, PairOptions};
use mdsi::ui::{UiLaunchMode, UiOptions};

#[derive(Parser)]
#[command(
    name = "mdsi",
    version,
    about = "Multi Desktop, Single Input — zero-idle-RAM software KVM & clipboard bridge"
)]
struct Cli {
    /// Optional path to `mdsi` TOML config file.
    #[arg(long, global = true)]
    config: Option<PathBuf>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Start the KVM daemon, SSH ControlMaster sockets, and clipboard watchers.
    On,
    /// Stop all KVM processes completely (0 MiB idle RAM).
    Off,
    /// Toggle MDSI between ON and OFF.
    Toggle,
    /// Show current status and local RSS footprint.
    Status {
        #[arg(long)]
        json: bool,
        #[arg(long)]
        probe_remote: bool,
    },
    /// Manually push local clipboard to a peer.
    Push {
        #[arg(long)]
        peer: Option<String>,
    },
    /// Manually pull a peer's clipboard to this machine.
    Pull {
        #[arg(long)]
        peer: Option<String>,
    },
    /// Manage boot autostart (`on`, `off`, or `status`).
    Autostart { action: String },
    /// Create or update a peer in `mdsi` config.toml.
    Init {
        #[arg(long)]
        host: String,
        #[arg(long, default_value = "secondary")]
        name: String,
        #[arg(long, default_value = "right")]
        position: String,
        #[arg(long, default_value_t = 22)]
        ssh_port: u16,
        #[arg(long, default_value_t = 4242)]
        lan_mouse_port: u16,
        #[arg(long, default_value = "auto")]
        platform: String,
        #[arg(long)]
        force: bool,
        #[arg(long)]
        print_lan_mouse: bool,
        /// Install the disabled-by-default lan-mouse service unit/LaunchAgent on the peer.
        #[arg(long)]
        bootstrap_remote: bool,
    },
    /// Run preflight diagnostics with plain-English fixes.
    Doctor {
        #[arg(long)]
        offline: bool,
        #[arg(long)]
        json: bool,
    },
    /// Install `mdsi.service` and print desktop hotkey snippets.
    Install {
        #[arg(long)]
        autostart: bool,
        #[arg(long)]
        print_hotkeys: bool,
        /// Add an optional "MDSI Setup" launcher to your OS application menu.
        #[arg(long)]
        desktop_entry: bool,
    },
    /// Remove `mdsi.service`.
    Uninstall,
    /// Open the ephemeral visual setup UI (127.0.0.1 only, 0 MiB RAM when closed).
    Ui {
        #[arg(long)]
        port: Option<u16>,
        #[arg(long)]
        no_open: bool,
        /// Open in a regular browser tab instead of a standalone chromeless app window.
        #[arg(long)]
        browser: bool,
    },
    /// Compute DTLS fingerprints and mutually pair/sync all peers over SSH.
    Pair {
        #[arg(long)]
        bootstrap: bool,
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        json: bool,
    },
    /// Manage configured remote desktops (`list`, `enable`, `disable`, `remove`).
    Peer {
        #[command(subcommand)]
        action: PeerCommands,
    },
    /// Sync enabled `[[peers]]` into `lan-mouse` `config.toml` (preserving fingerprints).
    SyncLanMouse,
    /// Run the foreground daemon supervisor (used by systemd).
    Daemon,
    /// Internal callback invoked by `wl-paste --watch`.
    ClipEvent {
        #[arg(long)]
        mime: String,
    },
}

#[derive(Subcommand)]
enum PeerCommands {
    /// List all configured desktops (unlimited).
    List {
        #[arg(long)]
        json: bool,
    },
    /// Enable a peer by name.
    Enable { name: String },
    /// Disable a peer by name.
    Disable { name: String },
    /// Remove a peer by name.
    Remove { name: String },
}

fn find_peer<'a>(cfg: &'a MdsiConfig, name: Option<&str>) -> Result<&'a PeerConfig, MdsiError> {
    let enabled = require_enabled_peers(cfg)?;
    match name {
        Some(target) => enabled
            .into_iter()
            .find(|p| p.name == target)
            .ok_or_else(|| MdsiError::Config(format!("enabled peer '{target}' not found"))),
        None => Ok(enabled[0]),
    }
}

fn run_pair_cmd(cfg: &MdsiConfig, opts: PairOptions, json: bool) -> Result<bool, MdsiError> {
    let report = pair_and_sync_mesh(cfg, opts)?;
    if json {
        let text = serde_json::to_string_pretty(&report)
            .map_err(|e| MdsiError::Protocol(e.to_string()))?;
        println!("{text}");
    } else {
        println!(
            "Host FP: {}",
            report.host_fingerprint.as_deref().unwrap_or("(missing)")
        );
        for p in &report.peers {
            println!(
                "Peer {:<14}: os={} synced={} fp={}",
                p.name,
                p.os,
                p.synced_remote_config,
                p.fingerprint.as_deref().unwrap_or("(none)")
            );
        }
    }
    Ok(true)
}

fn dispatch_with_config(cfg: &MdsiConfig, command: Commands) -> Result<bool, MdsiError> {
    match command {
        Commands::On => cmd_on(cfg).map(|()| true),
        Commands::Off => cmd_off(cfg).map(|()| true),
        Commands::Toggle => cmd_toggle(cfg).map(|()| true),
        Commands::Status { json, probe_remote } => {
            cmd_status(cfg, StatusOptions { json, probe_remote }).map(|()| true)
        }
        Commands::Push { peer } => {
            let p = find_peer(cfg, peer.as_deref())?;
            let pushed = push_local_to_peer(cfg, p)?;
            println!("{}", if pushed { "pushed" } else { "unchanged" });
            Ok(true)
        }
        Commands::Pull { peer } => {
            let p = find_peer(cfg, peer.as_deref())?;
            let pulled = pull_peer_to_local(cfg, p)?;
            println!("{}", if pulled { "pulled" } else { "unchanged" });
            Ok(true)
        }
        Commands::Autostart { action } => cmd_autostart(&action).map(|()| true),
        Commands::Doctor { offline, json } => cmd_doctor(cfg, DoctorOptions { offline, json }),
        Commands::Install {
            autostart,
            print_hotkeys,
            desktop_entry,
        } => cmd_install(InstallOptions {
            autostart,
            print_hotkeys,
            desktop_entry,
        })
        .map(|()| true),
        Commands::Uninstall => cmd_uninstall().map(|()| true),
        Commands::Pair {
            bootstrap,
            dry_run,
            json,
        } => run_pair_cmd(
            cfg,
            PairOptions {
                bootstrap_remote: bootstrap,
                write_remote: !dry_run,
            },
            json,
        ),
        Commands::Ui { .. } => Ok(true),
        Commands::SyncLanMouse => cmd_sync_lan_mouse(cfg).map(|()| true),
        Commands::Peer { action } => match action {
            PeerCommands::List { json } => cmd_peer_list(cfg, json).map(|()| true),
            PeerCommands::Enable { name } => cmd_peer_set_enabled(None, &name, true).map(|()| true),
            PeerCommands::Disable { name } => {
                cmd_peer_set_enabled(None, &name, false).map(|()| true)
            }
            PeerCommands::Remove { name } => cmd_peer_remove(None, &name).map(|()| true),
        },
        Commands::Daemon => run_daemon(cfg).map(|()| true),
        Commands::ClipEvent { mime } => {
            let kind = MimeKind::parse(&mime)
                .ok_or_else(|| MdsiError::Config(format!("unsupported mime '{mime}'")))?;
            let _ = handle_watch_clip_event(cfg, kind)?;
            Ok(true)
        }
        Commands::Init { .. } => Ok(true),
    }
}

fn dispatch(cli: Cli) -> Result<bool, MdsiError> {
    if let Commands::Init {
        host,
        name,
        position,
        ssh_port,
        lan_mouse_port,
        platform,
        force,
        print_lan_mouse,
        bootstrap_remote,
    } = cli.command
    {
        cmd_init(
            cli.config.as_deref(),
            InitOptions {
                host,
                name,
                position,
                ssh_port,
                lan_mouse_port,
                platform,
                force,
                print_lan_mouse,
                bootstrap_remote,
            },
        )?;
        return Ok(true);
    }

    let cfg = load_config(cli.config.as_deref())?;
    if let Commands::Ui {
        port,
        no_open,
        browser,
    } = cli.command
    {
        let launch_mode = if no_open {
            UiLaunchMode::NoOpen
        } else if browser {
            UiLaunchMode::BrowserTab
        } else {
            UiLaunchMode::AppWindow
        };
        cmd_ui(cli.config.as_deref(), &cfg, UiOptions { port, launch_mode })?;
        return Ok(true);
    }
    dispatch_with_config(&cfg, cli.command)
}

fn main() -> ExitCode {
    match dispatch(Cli::parse()) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
