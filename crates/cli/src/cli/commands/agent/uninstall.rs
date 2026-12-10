//! `pack agent uninstall <agent>` — remove Pack's hooks from a coding agent.

use std::fmt::{self, Display};
use std::path::PathBuf;

use clap::Args;

use super::{settings, Agent, AgentError, Scope};
use crate::cli::ctx::Ctx;
use crate::cli::op::Op;

#[derive(Args)]
pub struct Uninstall {
    /// The coding agent to remove the hooks from
    #[arg(value_enum)]
    pub agent: Agent,

    /// Which settings file to change
    #[arg(long, value_enum, default_value = "user")]
    pub scope: Scope,

    /// Change this settings file instead of the one `--scope` picks
    #[arg(long, conflicts_with = "scope")]
    pub settings: Option<PathBuf>,
}

pub struct Uninstalled {
    agent: Agent,
    path: PathBuf,
    removed: bool,
}

impl Display for Uninstalled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.removed {
            write!(
                f,
                "Removed the Pack prompt hook for {} from {}",
                self.agent.name(),
                self.path.display()
            )
        } else {
            write!(
                f,
                "No Pack prompt hook for {} in {}; nothing changed",
                self.agent.name(),
                self.path.display()
            )
        }
    }
}

impl Op for Uninstall {
    type Output = Uninstalled;
    type Error = AgentError;

    fn run(&self, _ctx: &Ctx) -> Result<Uninstalled, AgentError> {
        let path = match &self.settings {
            Some(path) => path.clone(),
            None => self.agent.settings_path(self.scope)?,
        };
        let mut current = settings::read(&path)?;
        let removed = settings::remove_prompt_hook(&mut current);
        if removed {
            settings::write(&path, &current)?;
        }
        Ok(Uninstalled {
            agent: self.agent,
            path,
            removed,
        })
    }
}
