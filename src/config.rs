use crate::backends::Harness;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Settings read from `~/.config/aw/config.toml`, with defaults for anything left out
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Config {

    /// Maximum length for sessions to live under `aw gc`
    #[serde(default = "default_max_session_idle_time")]
    pub max_session_idle_time: u64,

    /// Project directories to search when looking for repositories
    #[serde(default = "default_project_dirs")]
    pub project_dirs: Vec<PathBuf>,

    /// A static list of additional hard-coded repository paths
    pub extra_repos: Vec<PathBuf>,

    /// Agent harnesses to try, in order of preference. The first installed one is used
    #[serde(default = "default_harnesses")]
    pub harnesses: Vec<Harness>,

    /// Don't expose sessions over Remote Control in harnesses that support it
    pub disable_remote_control: bool,

    /// Enable agent teams by default when the device is enrolled with an MDM server on one of these domains
    pub team_mdm_domains: Vec<String>,

}

impl Default for Config {
    fn default() -> Self {
        Self {
            max_session_idle_time: default_max_session_idle_time(),
            project_dirs: default_project_dirs(),
            extra_repos: Vec::new(),
            harnesses: default_harnesses(),
            disable_remote_control: false,
            team_mdm_domains: Vec::new(),
        }
    }
}

fn default_max_session_idle_time() -> u64 {
    72*3600
}

fn default_project_dirs() -> Vec<PathBuf> {
    vec![PathBuf::from("~/projects")]
}

fn default_harnesses() -> Vec<Harness> {
    vec![Harness::Claude, Harness::Opencode, Harness::Pi]
}

impl Config {
    /// The config file always lives at `~/.config/aw/config.toml`, regardless of platform
    pub fn default_path() -> PathBuf {
        directories::BaseDirs::new().expect("Could not determine home directory").home_dir().join(".config/aw/config.toml")
    }

    /// Load the config from disk, falling back to defaults if it doesn't exist
    pub fn load(path: &Path) -> Self {
        // Read the config file, if there is one
        let mut config: Config = match std::fs::read_to_string(path) {
            Ok(raw) => toml::from_str(&raw).expect("Invalid config file"),
            Err(_) => Config::default(),
        };

        // Expand `~` and `$VARS` in all paths
        for path in config.project_dirs.iter_mut().chain(config.extra_repos.iter_mut()) {
            *path = PathBuf::from(shellexpand::full(&path.to_string_lossy()).unwrap().as_ref());
        }
        config
    }
}
