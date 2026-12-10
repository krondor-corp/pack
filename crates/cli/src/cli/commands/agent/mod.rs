//! `pack agent …` — connect a coding agent to Pack by installing hooks in
//! its settings file.
//!
//! One hook today: on every user message the agent runs `pack hook prompt`,
//! which searches Pack and hands matching passages to the model.

pub mod install;
pub mod settings;
pub mod uninstall;

use std::path::PathBuf;

use clap::ValueEnum;

use crate::cli::op::command_enum;

command_enum! {
    #[derive(clap::Subcommand)]
    pub enum AgentCommand {
        /// Install Pack's hooks into a coding agent
        Install(install::Install),
        /// Remove Pack's hooks from a coding agent
        Uninstall(uninstall::Uninstall),
    }
}

/// A coding agent Pack knows how to hook into.
#[derive(Clone, Copy, ValueEnum)]
pub enum Agent {
    /// Claude Code
    Claude,
}

/// Which of the agent's settings files to change.
#[derive(Clone, Copy, ValueEnum)]
pub enum Scope {
    /// Every project on this machine (`~/.claude/settings.json`, or under
    /// `CLAUDE_CONFIG_DIR` when it is set)
    User,
    /// This project only, not shared (`.claude/settings.local.json`)
    Local,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("could not locate a home directory")]
    NoHome,
    #[error("could not locate this executable: {0}")]
    NoExecutable(std::io::Error),
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not valid JSON ({source}); fix it or pass --settings")]
    Parse {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("{path}: {problem}; fix it or pass --settings")]
    Shape {
        path: PathBuf,
        problem: &'static str,
    },
    #[error("serializing settings: {0}")]
    Serialize(serde_json::Error),
}

impl Agent {
    /// The settings file for `scope`.
    fn settings_path(self, scope: Scope) -> Result<PathBuf, AgentError> {
        match (self, scope) {
            (Agent::Claude, Scope::Local) => Ok(PathBuf::from(".claude/settings.local.json")),
            (Agent::Claude, Scope::User) => {
                if let Some(dir) = std::env::var_os("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty()) {
                    return Ok(PathBuf::from(dir).join("settings.json"));
                }
                let dirs = directories::BaseDirs::new().ok_or(AgentError::NoHome)?;
                Ok(dirs.home_dir().join(".claude").join("settings.json"))
            }
        }
    }

    fn name(self) -> &'static str {
        match self {
            Agent::Claude => "Claude Code",
        }
    }
}
