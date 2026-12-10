//! `pack agent install <agent>` — make a coding agent search Pack on every
//! user message.

use std::fmt::{self, Display};
use std::path::PathBuf;

use clap::Args;

use super::{settings, Agent, AgentError, Scope};
use crate::cli::ctx::Ctx;
use crate::cli::op::Op;

#[derive(Args)]
pub struct Install {
    /// The coding agent to install into
    #[arg(value_enum)]
    pub agent: Agent,

    /// Which settings file to change
    #[arg(long, value_enum, default_value = "user")]
    pub scope: Scope,

    /// Change this settings file instead of the one `--scope` picks
    #[arg(long, conflicts_with = "scope")]
    pub settings: Option<PathBuf>,

    /// How many passages the hook hands the model at most
    #[arg(long)]
    pub limit: Option<u32>,

    /// Only retrieve from documents carrying one of these tags
    #[arg(long)]
    pub tags: Vec<String>,

    /// The `pack` the hook runs, when it is not this executable
    #[arg(long)]
    pub pack: Option<String>,
}

pub struct Installed {
    agent: Agent,
    path: PathBuf,
    command: String,
    logged_in: bool,
}

impl Display for Installed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "Installed the Pack prompt hook for {} in {}",
            self.agent.name(),
            self.path.display()
        )?;
        writeln!(f, "  runs: {}", self.command)?;
        write!(
            f,
            "Each message you send is searched in Pack and matching passages are \
             added to the model's context. Remove it with `pack agent uninstall`."
        )?;
        if !self.logged_in {
            write!(
                f,
                "\nNo API key is saved, so the hook will find nothing until you run \
                 `pack auth login`."
            )?;
        }
        Ok(())
    }
}

/// Quote `word` for the POSIX shell the agent runs hooks in, when it needs it.
fn shell_word(word: &str) -> String {
    let plain = |c: char| c.is_ascii_alphanumeric() || "/._-:=+@%".contains(c);
    if !word.is_empty() && word.chars().all(plain) {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', r"'\''"))
}

impl Install {
    /// The command line the agent will run for the prompt hook.
    fn command(&self) -> Result<String, AgentError> {
        let pack = match &self.pack {
            Some(pack) => pack.clone(),
            None => std::env::current_exe()
                .map_err(AgentError::NoExecutable)?
                .to_string_lossy()
                .into_owned(),
        };
        let mut command = format!("{} hook prompt", shell_word(&pack));
        if let Some(limit) = self.limit {
            command.push_str(&format!(" --limit {limit}"));
        }
        for tag in &self.tags {
            command.push_str(&format!(" --tags {}", shell_word(tag)));
        }
        Ok(command)
    }
}

impl Op for Install {
    type Output = Installed;
    type Error = AgentError;

    fn run(&self, ctx: &Ctx) -> Result<Installed, AgentError> {
        let path = match &self.settings {
            Some(path) => path.clone(),
            None => self.agent.settings_path(self.scope)?,
        };
        let command = self.command()?;

        let mut current = settings::read(&path)?;
        settings::install_prompt_hook(&mut current, &command).map_err(|problem| {
            AgentError::Shape {
                path: path.clone(),
                problem,
            }
        })?;
        settings::write(&path, &current)?;

        Ok(Installed {
            agent: self.agent,
            path,
            command,
            logged_in: ctx.api_key.is_some(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_words_are_quoted_only_when_needed() {
        assert_eq!(shell_word("/usr/local/bin/pack"), "/usr/local/bin/pack");
        assert_eq!(shell_word("team:eng"), "team:eng");
        assert_eq!(shell_word("/Users/a b/pack"), "'/Users/a b/pack'");
        assert_eq!(shell_word("it's"), r"'it'\''s'");
    }
}
