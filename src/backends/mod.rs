mod claude;
mod opencode;
mod pi;

use crate::config::Config;
use serde::Deserialize;
use std::path::Path;
use std::process::{Command, Stdio};

/// An agent harness that can be launched inside of an aw session
pub trait Backend {
    /// Check whether this harness is available on the system
    fn is_installed(&self) -> bool;

    /// Do any setup needed before the harness is launched in `work_dir`
    fn prepare(&self, _work_dir: &Path) {}

    /// Add any harness-specific variables to the tmux session environment
    fn extend_env(&self, _session_env: &mut Vec<String>) {}

    /// Shell command used to launch the harness inside of the named session,
    /// optionally starting a fresh conversation with an initial prompt
    fn command(&self, session: &str, prompt: Option<&str>) -> String;
}

/// Harnesses that can be listed in the config
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Harness {
    Claude,
    Opencode,
    Pi,
}

impl Harness {
    /// Get the backend implementation for this harness
    pub fn backend(
        &self,
        config: &Config,
        agent_teams: bool,
        binary: Option<&str>,
    ) -> Box<dyn Backend> {
        let binary = |default: &str| binary.unwrap_or(default).to_string();
        match self {
            Harness::Claude => Box::new(claude::Claude {
                binary: binary("claude"),
                remote_control: !config.disable_remote_control,
                agent_teams,
            }),
            Harness::Opencode => Box::new(opencode::OpenCode {
                binary: binary("opencode"),
            }),
            Harness::Pi => Box::new(pi::Pi {
                binary: binary("pi"),
            }),
        }
    }
}

/// Check if a binary can be run with `--version`, discarding its output
fn responds_to_version(binary: &str) -> bool {
    Command::new(binary)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

/// Wrap a string in single quotes so it survives being passed through a shell
fn shell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\\''"))
}
