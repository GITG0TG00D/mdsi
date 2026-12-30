#[cfg(unix)]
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
    Windows,
}

/// Per-peer SSH wrapper (uses `ControlMaster` on Unix, direct SSH on Windows).
#[derive(Debug, Clone)]
pub struct SshMux {
    #[cfg_attr(not(unix), allow(dead_code))]
    socket_path: PathBuf,
    target: String,
    ssh_port: u16,
    connect_timeout_secs: u64,
    identity_file: Option<String>,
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
            identity_file: peer.ssh_identity_file.clone(),
        })
    }

    fn apply_base_args(&self, cmd: &mut Command) {
        let timeout_opt = format!("ConnectTimeout={}", self.connect_timeout_secs);
        cmd.args(["-p", &self.ssh_port.to_string()]);
        cmd.args(["-o", &timeout_opt, "-o", "BatchMode=yes"]);
        if let Some(id) = &self.identity_file {
            cmd.args(["-i", id]);
        }
        #[cfg(unix)]
        {
            cmd.arg("-S").arg(&self.socket_path);
        }
    }

    /// Returns `true` if the Unix `ControlMaster` socket responds to `-O check`.
    pub fn check_master(&self) -> bool {
        #[cfg(not(unix))]
        {
            false
        }
        #[cfg(unix)]
        {
            if !self.socket_path.exists() {
                return false;
            }
            let mut cmd = Command::new("ssh");
            cmd.args(["-p", &self.ssh_port.to_string(), "-S"])
                .arg(&self.socket_path)
                .args(["-O", "check", &self.target])
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            matches!(cmd.status(), Ok(s) if s.success())
        }
    }

    /// Opens the multiplexed SSH `ControlMaster` socket on Unix (no-op connectivity check on Windows).
    pub fn ensure_master(&self) -> Result<(), MdsiError> {
        #[cfg(not(unix))]
        {
            let _ = self.exec("exit 0")?;
            Ok(())
        }
        #[cfg(unix)]
        {
            if self.check_master() {
                return Ok(());
            }
            if self.socket_path.exists() {
                let _ = fs::remove_file(&self.socket_path);
            }
            let mut cmd = Command::new("ssh");
            cmd.args([
                "-M",
                "-N",
                "-f",
                "-o",
                "ControlPersist=yes",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
            ]);
            self.apply_base_args(&mut cmd);
            let status = cmd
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
    }

    /// Gracefully exits the Unix `ControlMaster` and deletes the socket file.
    pub fn close_master(&self) {
        #[cfg(unix)]
        {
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
    }

    /// Executes a remote command and returns stdout bytes.
    pub fn exec(&self, remote_sh: &str) -> Result<Vec<u8>, MdsiError> {
        let mut cmd = Command::new("ssh");
        self.apply_base_args(&mut cmd);
        let output = cmd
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
        let mut cmd = Command::new("ssh");
        self.apply_base_args(&mut cmd);
        let mut child = cmd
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

    /// Detects whether the remote peer runs Linux, macOS, or Windows.
    pub fn detect_remote_os(&self, hint: PeerPlatform) -> Result<RemoteOs, MdsiError> {
        match hint {
            PeerPlatform::Linux => Ok(RemoteOs::Linux),
            PeerPlatform::Macos => Ok(RemoteOs::Macos),
            PeerPlatform::Windows => Ok(RemoteOs::Windows),
            PeerPlatform::Auto => {
                let raw = self.exec("uname -s 2>/dev/null || cmd.exe /c ver")?;
                let name = String::from_utf8_lossy(&raw).trim().to_ascii_lowercase();
                if name.contains("darwin") {
                    Ok(RemoteOs::Macos)
                } else if name.contains("windows")
                    || (name.contains("microsoft") && !name.contains("linux"))
                {
                    Ok(RemoteOs::Windows)
                } else {
                    Ok(RemoteOs::Linux)
                }
            }
        }
    }
}
