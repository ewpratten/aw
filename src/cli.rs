//! The command line arguments of `aw`

use crate::complete;
use clap::{Parser, Subcommand};
use clap_complete::engine::ArgValueCandidates;

#[derive(Debug, Parser)]
#[command(args_conflicts_with_subcommands = true)]
pub(crate) struct Args {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,

    /// Project name. Bare `repo`, or `org/repo` format accepted. Current directory if omitted
    #[arg(add = ArgValueCandidates::new(complete::project_candidates))]
    pub(crate) project: Option<String>,

    /// Spin up a disposable jj workspace for this context
    #[arg(add = ArgValueCandidates::new(complete::context_candidates))]
    pub(crate) context_id: Option<String>,

    /// Initial prompt to hand the harness. Ignored if the session already exists
    #[arg(long)]
    pub(crate) prompt: Option<String>,

    /// Enable experimental agent teams (Claude only). Ignored if the session already exists
    #[arg(long)]
    pub(crate) team: bool,

    /// Override the binary used to launch the selected harness. Harness selection still checks the default binary
    #[arg(long)]
    pub(crate) binary: Option<String>,

    #[command(flatten)]
    pub(crate) verbose: clap_verbosity_flag::Verbosity<clap_verbosity_flag::InfoLevel>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Kill detached aw sessions that have been idle for a while
    Gc,
}
