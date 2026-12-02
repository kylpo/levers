//! levers — manage levers.toml configuration files.

// Parts of the schema and value types only get callers as later phases port
// their commands. Remove once every command is ported (PLAN-rust-rewrite.md).
#![allow(dead_code)]

mod cmd;
mod discovery;
mod doc;
mod output;
mod resolve;
mod schema;
mod tui;
mod value;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand, ValueEnum};

use crate::schema::Role;

#[derive(Parser)]
#[command(
    name = "levers",
    version,
    about = "Manage levers.toml — per-project policy configuration."
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum RoleArg {
    Single,
    Root,
    Package,
}

impl From<RoleArg> for Role {
    fn from(r: RoleArg) -> Role {
        match r {
            RoleArg::Single => Role::Single,
            RoleArg::Root => Role::Root,
            RoleArg::Package => Role::Package,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
pub enum EnumFormat {
    Text,
    Toml,
    Json,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum ViewFormat {
    Toml,
    Json,
}

#[derive(Subcommand)]
enum Command {
    /// Validate levers files against the schema.
    ///
    /// With no arguments, walks the tree from cwd, finds every levers file, and
    /// infers the role per file (root file → root if nested packages exist, else
    /// inferred from declared scopes; nested files → package). With a file path
    /// or --role, validates one file with that role (default `single`).
    Validate {
        /// A levers file, a directory, or omit to walk the tree from cwd.
        path: Option<PathBuf>,
        /// Override the inferred role.
        #[arg(long, value_enum)]
        role: Option<RoleArg>,
    },
    /// List allowed enum values for lever keys, grouped by category.
    ListEnums {
        /// Show enum values for a single lever key.
        #[arg(long)]
        key: Option<String>,
        /// Filter to keys relevant to this role.
        #[arg(long, value_enum)]
        role: Option<RoleArg>,
        /// Output format.
        #[arg(long = "format", value_enum, default_value = "text")]
        format: EnumFormat,
    },
    /// Read effective lever values at a path (root + nearest-ancestor package, merged).
    ///
    /// With a <KEY>, prints just the raw value. Without, prints the full merged
    /// view (TOML with a provenance header by default, or JSON via --format json).
    Get {
        /// Lever key to read. Omit to print all effective keys.
        key: Option<String>,
        /// Path inside the repo (file or directory). Defaults to cwd.
        #[arg(long)]
        at: Option<PathBuf>,
        /// Comma-separated list of keys to narrow the output to.
        #[arg(long)]
        keys: Option<String>,
        /// Output format (used when emitting multiple keys).
        #[arg(long = "format", value_enum, default_value = "toml")]
        format: ViewFormat,
        /// Override the repo root (defaults to walking up to .git).
        #[arg(long)]
        repo_root: Option<PathBuf>,
        /// Bypass the active-mode overlay; show declared values only.
        #[arg(long)]
        no_mode: bool,
    },
    /// Set lever values, preserving existing comments and layout.
    ///
    /// `levers set <KEY> <VALUE>` writes one key; `levers set` with no arguments
    /// opens the interactive editor over the whole file.
    Set {
        /// Lever key to write. Omit (with value) to open the interactive editor.
        key: Option<String>,
        /// New value (must be in the key's enum).
        value: Option<String>,
        /// A levers file, or a directory holding .config/levers.toml or .levers.toml. Defaults to cwd.
        #[arg(long)]
        at: Option<PathBuf>,
    },
    /// Show or change the active mode overlay.
    Mode(ModeArgs),
    /// Create a new levers file from a template.
    Init {
        /// Project shape.
        #[arg(long, value_enum, default_value = "single")]
        role: RoleArg,
        /// Directory to write .levers.toml into, or a file path such as
        /// `.config/levers.toml` to write there. Defaults to cwd.
        #[arg(long)]
        at: Option<PathBuf>,
        /// Overwrite an existing levers file.
        #[arg(long)]
        force: bool,
        /// Skip the interactive editor and write the template as-is.
        #[arg(long)]
        no_interactive: bool,
    },
    /// Fold the effective view across multiple paths using strictness ordering.
    MergeStrictest {
        /// Paths spanning multiple packages.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Comma-separated list of keys to narrow the output to.
        #[arg(long)]
        keys: Option<String>,
        /// Output format.
        #[arg(long = "format", value_enum, default_value = "toml")]
        format: ViewFormat,
        /// Override the repo root (defaults to walking up to .git).
        #[arg(long)]
        repo_root: Option<PathBuf>,
    },
    /// Enumerate distinct packages a set of paths spans.
    DetectPackages {
        /// One or more paths inside the repo.
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Override the repo root (defaults to walking up to .git).
        #[arg(long)]
        repo_root: Option<PathBuf>,
    },
    /// Detect drift between declared lever values and observable repo signals.
    Audit {
        /// Repo root. Defaults to cwd.
        path: Option<PathBuf>,
        /// Audit only the root levers file.
        #[arg(long = "root")]
        root_only: bool,
        /// Audit only this package directory.
        #[arg(long)]
        package: Option<PathBuf>,
        /// Exit non-zero if any drift warnings are emitted (intended for CI).
        #[arg(long)]
        strict: bool,
    },
}

#[derive(Args)]
#[command(args_conflicts_with_subcommands = false)]
struct ModeArgs {
    /// Override the repo root (defaults to walking up to .git).
    #[arg(long, global = true)]
    repo_root: Option<PathBuf>,
    #[command(subcommand)]
    command: Option<ModeCommand>,
}

#[derive(Subcommand)]
enum ModeCommand {
    /// Activate a mode.
    Set {
        /// Mode name (must exist under [modes]).
        name: String,
    },
    /// Clear the active mode.
    Clear,
    /// List the modes defined in the root levers file.
    List,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Command::ListEnums { key, role, format } => {
            cmd::list_enums::run(key.as_deref(), role.map(Role::from), format)
        }
        Command::Validate { path, role } => {
            cmd::validate::run(path.as_deref(), role.map(Role::from))
        }
        Command::Get {
            key,
            at,
            keys,
            format,
            repo_root,
            no_mode,
        } => cmd::get::get(cmd::get::GetArgs {
            key: key.as_deref(),
            at: at.as_deref(),
            keys: keys.as_deref(),
            format,
            repo_root: repo_root.as_deref(),
            no_mode,
        }),
        Command::Set { key, value, at } => {
            cmd::set::run(key.as_deref(), value.as_deref(), at.as_deref())
        }
        Command::Mode(m) => match m.command {
            None => cmd::mode::show(m.repo_root.as_deref()),
            Some(ModeCommand::List) => cmd::mode::list(m.repo_root.as_deref()),
            Some(ModeCommand::Set { name }) => cmd::mode::set(&name, m.repo_root.as_deref()),
            Some(ModeCommand::Clear) => cmd::mode::clear(m.repo_root.as_deref()),
        },
        Command::Init {
            role,
            at,
            force,
            no_interactive,
        } => cmd::init::run(Role::from(role), at.as_deref(), force, no_interactive),
        Command::MergeStrictest {
            paths,
            keys,
            format,
            repo_root,
        } => cmd::get::merge_strictest(&paths, keys.as_deref(), format, repo_root.as_deref()),
        Command::DetectPackages { paths, repo_root } => {
            cmd::detect::run(&paths, repo_root.as_deref())
        }
        Command::Audit { .. } => cmd::not_yet("audit"),
    }
}
