use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use crate::config::{PeerConfig, PeerPlatform};
use crate::domain::env_probe::ensure_state_dir;
use crate::error::MdsiError;

/// Resolved operating system of a remote peer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RemoteOs {
    Linux,
    Macos,
}

/// Per-peer persistent SSH `ControlMaster` socket wrapper.
#[derive(Debug, Clone)]
pub struct SshMux {
    socket_path: PathBuf,
    target: String,
    ssh_port: u16,
    connect_timeout_secs: u64,
}

impl SshMux {
    /// Builds an `SshMux` handle for a specific peer.
    pub fn for_peer(peer: &PeerConfig, connect_timeout_secs: u64) -> Result<Self, MdsiError> {
        let dir = ensure_state_dir()?;
        Ok(Self {
            socket_path: dir.join(format!("ssh-{}.sock", peer.name)),
            target: peer.ssh_target(),
            ssh_port: peer.ssh_port,
            connect_timeout_secs,
        })
    }

    /// Returns `true` if the `ControlMaster` socket responds to `-O check`.
    pub fn check_master(&self) -> bool {
        if !self.socket_path.exists() {
            return false;
        }
        let status = Command::new("ssh")
            .args(["-p", &self.ssh_port.to_string(), "-S"])
            .arg(&self.socket_path)
            .args(["-O", "check", &self.target])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        matches!(status, Ok(s) if s.success())
    }

    /// Opens the multiplexed SSH `ControlMaster` socket if not already alive.
    pub fn ensure_master(&self) -> Result<(), MdsiError> {
        if self.check_master() {
            return Ok(());
        }
        if self.socket_path.exists() {
            let _ = fs::remove_file(&self.socket_path);
        }
        let timeout_opt = format!("ConnectTimeout={}", self.connect_timeout_secs);
        let port_str = self.ssh_port.to_string();
        let status = Command::new("ssh")
            .args([
                "-M",
                "-N",
                "-f",
                "-p",
                &port_str,
                "-o",
                "ControlPersist=yes",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
                "-o",
                &timeout_opt,
                "-o",
                "BatchMode=yes",
                "-S",
            ])
            .arg(&self.socket_path)
            .arg(&self.target)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()?;
        if !status.success() {
            return Err(MdsiError::Command(format!(
                "ssh ControlMaster failed for {} (port {})",
                self.target, self.ssh_port
            )));
        }
        Ok(())
    }

    /// Gracefully exits the `ControlMaster` and deletes the socket file.
    pub fn close_master(&self) {
        if self.socket_path.exists() {
            let _ = Command::new("ssh")
                .args(["-p", &self.ssh_port.to_string(), "-S"])
                .arg(&self.socket_path)
                .args(["-O", "exit", &self.target])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
            let _ = fs::remove_file(&self.socket_path);
        }
    }

    /// Executes a remote command over the multiplexed socket and returns stdout.
    pub fn exec(&self, remote_sh: &str) -> Result<Vec<u8>, MdsiError> {
        let timeout_opt = format!("ConnectTimeout={}", self.connect_timeout_secs);
        let port_str = self.ssh_port.to_string();
        let output = Command::new("ssh")
            .args([
                "-p",
                &port_str,
                "-o",
                &timeout_opt,
                "-o",
                "BatchMode=yes",
                "-S",
            ])
            .arg(&self.socket_path)
            .arg(&self.target)
            .arg(remote_sh)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()?;
        if !output.status.success() {
            return Err(MdsiError::Command(format!(
                "remote command failed on {} (status={})",
                self.target, output.status
            )));
        }
        Ok(output.stdout)
    }

    /// Pipes raw stdin bytes to a remote command with no `ARG_MAX` limit.
    pub fn pipe_in(&self, remote_sh: &str, input: &[u8]) -> Result<(), MdsiError> {
        let timeout_opt = format!("ConnectTimeout={}", self.connect_timeout_secs);
        let port_str = self.ssh_port.to_string();
        let mut child = Command::new("ssh")
            .args([
                "-p",
                &port_str,
                "-o",
                &timeout_opt,
                "-o",
                "BatchMode=yes",
                "-S",
            ])
            .arg(&self.socket_path)
            .arg(&self.target)
            .arg(remote_sh)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        if let Some(mut stdin) = child.stdin.take() {
            stdin.write_all(input)?;
        }
        let status = child.wait()?;
        if !status.success() {
            return Err(MdsiError::Command(format!(
                "remote pipe failed on {} (status={status})",
                self.target
            )));
        }
        Ok(())
    }

    /// Detects whether the remote peer runs Linux or macOS.
    pub fn detect_remote_os(&self, hint: PeerPlatform) -> Result<RemoteOs, MdsiError> {
        match hint {
            PeerPlatform::Linux => Ok(RemoteOs::Linux),
            PeerPlatform::Macos => Ok(RemoteOs::Macos),
            PeerPlatform::Auto => {
                let raw = self.exec("uname -s")?;
                let name = String::from_utf8_lossy(&raw).trim().to_ascii_lowercase();
                if name.contains("darwin") {
                    Ok(RemoteOs::Macos)
                } else {
                    Ok(RemoteOs::Linux)
                }
            }
        }
    }
}
