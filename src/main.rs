pub mod backends;
pub mod complete;
pub mod config;
pub mod projects;

use clap::{CommandFactory, Parser, Subcommand};
use clap_complete::engine::ArgValueCandidates;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

#[derive(Parser)]
#[command(args_conflicts_with_subcommands = true)]
struct Args {
    #[command(subcommand)]
    command: Option<Command>,

    /// Project name. Bare `repo`, or `org/repo` format accepted. Current directory if omitted
    #[arg(add = ArgValueCandidates::new(complete::project_candidates))]
    project: Option<String>,

    /// Spin up a disposable jj workspace for this context
    #[arg(add = ArgValueCandidates::new(complete::context_candidates))]
    context_id: Option<String>,

    /// Initial prompt to hand the harness. Ignored if the session already exists
    #[arg(long)]
    prompt: Option<String>,

    /// Enable experimental agent teams (Claude only). Ignored if the session already exists
    #[arg(long)]
    team: bool,

    /// Override the binary used to launch the selected harness. Harness selection still checks the default binary
    #[arg(long)]
    binary: Option<String>,

    #[command(flatten)]
    verbose: clap_verbosity_flag::Verbosity<clap_verbosity_flag::InfoLevel>,
}

#[derive(Subcommand)]
enum Command {
    /// Kill detached aw sessions that have been idle for a while
    Gc,
}

/// Log an error and bail out
fn fail(message: impl std::fmt::Display) -> ! {
    log::error!("{}", message);
    std::process::exit(1);
}

/// Run a command, returning whether it exited successfully
fn run(command: &mut Process) -> bool {
    command.status().map(|status| status.success()).unwrap_or(false)
}

/// Walk up from `dir` looking for a jj repo root
fn find_jj_root(dir: &Path) -> Option<PathBuf> {
    dir.ancestors()
        .find(|dir| dir.join(".jj").is_dir())
        .map(Path::to_path_buf)
}

/// Look up the domain of the MDM server this device is enrolled with (macOS only)
fn mdm_domain() -> Option<String> {
    let output = Process::new("profiles").args(["status", "-type", "enrollment"]).output().ok()?;
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| line.trim().strip_prefix("MDM server:"))
        .and_then(|url| url.trim().split("://").nth(1)?.split(['/', ':']).next().map(str::to_string))
}

fn main() {
    // Answer shell completion requests (`COMPLETE=zsh aw`) before anything else
    clap_complete::CompleteEnv::with_factory(Args::command).complete();
    let args = Args::parse();

    // Set up logging
    fern::Dispatch::new()
        .format(|out, message, record| out.finish(format_args!("{}: {}", record.level(), message)))
        .level(args.verbose.log_level_filter())
        .chain(std::io::stderr())
        .apply()
        .unwrap();

    // Load the config, and figure out where to keep disposable workspaces
    let project_dirs = directories::ProjectDirs::from("", "", "aw").expect("could not determine home directory");
    let config = config::Config::load(&project_dirs.config_dir().join("config.toml"));
    let cache_dir = project_dirs.cache_dir();
    log::debug!("Loaded config: {:?}", config);

    // Everything below needs tmux
    if !run(Process::new("tmux").arg("-V").stdout(std::process::Stdio::null())) {
        fail("tmux is not installed");
    }

    // Prune idle, detached sessions
    if matches!(args.command, Some(Command::Gc)) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let output = Process::new("tmux")
            .args(["list-sessions", "-F", "#{session_name}\t#{session_attached}\t#{session_activity}"])
            .output()
            .unwrap();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let [session, attached, activity] = line.split('\t').collect::<Vec<_>>()[..] else { continue };
            if !session.starts_with("aw-") || attached != "0" {
                continue;
            }

            let idle = now.saturating_sub(activity.parse().unwrap_or(now));
            if idle > config.max_session_idle_time {
                log::info!("Pruning {} (idle {}h)", session, idle / 3600);
                run(Process::new("tmux").args(["kill-session", "-t", session]));
            }
        }
        return;
    }

    // With no args, infer the project from the current directory if we're
    // inside one of the extra repos, or a repo under one of the project dirs
    let input = args.project.clone().unwrap_or_else(|| {
        find_jj_root(&std::env::current_dir().unwrap())
            .and_then(|root| match config.extra_repos.contains(&root) {
                true => Some(root.file_name().unwrap().to_string_lossy().to_string()),
                false => config
                    .project_dirs
                    .iter()
                    .find_map(|dir| root.strip_prefix(dir).ok())
                    .map(|rel| rel.to_string_lossy().to_string()),
            })
            .unwrap_or_else(|| fail("No project name given, and the current directory is not inside a known project"))
    });

    // Resolve the project name into a directory
    let (rel, project_dir) = projects::resolve(&config, &input).unwrap_or_else(|error| fail(error));
    if !project_dir.join(".jj").is_dir() {
        fail(format!("Not a jj repo: {}", project_dir.display()));
    }

    // A context id gets its own disposable jj workspace, so multiple contexts
    // for the same project can run side by side without stepping on each other
    let mut session = projects::session_name(&rel, None);
    let mut work_dir = project_dir.clone();
    if let Some(context_id) = &args.context_id {
        let context_id = context_id.replace(['/', '.'], "-");
        session = projects::session_name(&rel, Some(&context_id));
        work_dir = cache_dir.join(rel.replace('/', "-")).join(&context_id);

        if !work_dir.is_dir() {
            std::fs::create_dir_all(work_dir.parent().unwrap()).unwrap();
            let steps: [&[&str]; 4] = [
                &["--quiet", "-R", project_dir.to_str().unwrap(), "workspace", "update-stale"],
                &["-R", project_dir.to_str().unwrap(), "workspace", "add", work_dir.to_str().unwrap(), "--name", &context_id],
                &["-R", work_dir.to_str().unwrap(), "git", "fetch"],
                &["-R", work_dir.to_str().unwrap(), "rebase", "-d", "trunk()"],
            ];
            for step in steps {
                if !run(Process::new("jj").args(step)) {
                    fail(format!("jj {} failed", step.join(" ")));
                }
            }
        }
    }

    // Turn on agent teams automatically on devices managed by a configured MDM domain
    let team = args.team
        || (!config.team_mdm_domains.is_empty()
            && mdm_domain().is_some_and(|domain| {
                log::debug!("Device is enrolled with MDM domain: {}", domain);
                config.team_mdm_domains.contains(&domain)
            }));

    // Use the first configured harness that is actually installed
    let (harness, backend) = config
        .harnesses
        .iter()
        .map(|harness| (harness, harness.backend(&config, team, args.binary.as_deref())))
        .find(|(_, backend)| backend.is_installed())
        .unwrap_or_else(|| fail(format!("None of the configured harnesses are installed: {:?}", config.harnesses)));
    log::debug!("Using harness: {:?}", harness);
    if args.team && !matches!(harness, backends::Harness::Claude) {
        log::warn!("{:?} does not support agent teams, ignoring --team", harness);
    }
    backend.prepare(&work_dir);

    // Spawn the session if it doesn't already exist
    if !run(Process::new("tmux").args(["has-session", "-t", &session]).stderr(std::process::Stdio::null())) {
        // Pass through cmux env vars so that the harness inside of tmux can communicate with cmux
        let mut session_env: Vec<String> = std::env::vars()
            .filter(|(key, _)| key.starts_with("CMUX_"))
            .map(|(key, value)| format!("{}={}", key, value))
            .collect();

        // Let the harness add its own variables
        backend.extend_env(&mut session_env);

        // Launch the tmux session
        let mut new_session = Process::new("tmux");
        new_session.args(["new-session", "-d", "-s", &session, "-c"]).arg(&work_dir);
        for var in &session_env {
            new_session.args(["-e", var]);
        }
        if !run(new_session.arg(backend.command(&session, args.prompt.as_deref()))) {
            fail(format!("Failed to create tmux session {}", session));
        }

        // Focus the pane running the agent
        run(Process::new("tmux").args(["select-pane", "-t", &format!("{}:", session)]));
    } else {
        if args.prompt.is_some() {
            log::warn!("Session {} already exists, ignoring --prompt", session);
        }
        if args.team {
            log::warn!("Session {} already exists, ignoring --team", session);
        }
    }

    // Various QoL settings for tmux
    let options: [&[&str]; 4] = [
        &["status", "off"],
        &["-w", "window-size", "smallest"],
        &["set-titles", "on"],
        &["set-titles-string", "#{?#{==:#{pane_title},#{host}},#{session_name},#{pane_title}}"],
    ];
    for option in options {
        run(Process::new("tmux").args(["set-option", "-t", &session]).args(option));
    }

    // Attach (or switch, if already inside tmux)
    let error = match std::env::var_os("TMUX") {
        Some(_) => Process::new("tmux").args(["switch-client", "-t", &session]).exec(),
        None => Process::new("tmux").args(["attach-session", "-t", &session]).exec(),
    };
    fail(format!("Failed to attach to tmux: {}", error));
}
