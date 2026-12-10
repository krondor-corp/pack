//! Reading, changing and writing a coding agent's JSON settings file.
//!
//! The file belongs to the agent and usually holds other tools' hooks too, so
//! every change here is a merge: Pack's own hook entries are recognized by
//! their command and everything else is left as it was.

use std::fs;
use std::path::Path;

use serde_json::{json, Map, Value};

use super::AgentError;

/// The event Claude Code fires when the user submits a prompt.
const PROMPT_EVENT: &str = "UserPromptSubmit";
/// How Pack's prompt hook is told apart from anyone else's.
const PROMPT_MARKER: &str = " hook prompt";
/// Seconds the agent waits for the hook. The search itself gives up sooner.
const PROMPT_HOOK_TIMEOUT_SECS: u64 = 10;

/// The settings at `path`; an absent or empty file is empty settings.
pub fn read(path: &Path) -> Result<Value, AgentError> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(AgentError::Io {
                path: path.to_path_buf(),
                source,
            })
        }
    };
    if text.trim().is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(&text).map_err(|source| AgentError::Parse {
        path: path.to_path_buf(),
        source,
    })
}

/// Write `settings` to `path` in one step, so an interrupted write cannot
/// leave the agent with half a settings file.
pub fn write(path: &Path, settings: &Value) -> Result<(), AgentError> {
    let io = |source| AgentError::Io {
        path: path.to_path_buf(),
        source,
    };
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent).map_err(io)?;
    }
    let mut body = serde_json::to_string_pretty(settings).map_err(AgentError::Serialize)?;
    body.push('\n');
    let mut staged = path.as_os_str().to_owned();
    staged.push(".pack-tmp");
    fs::write(&staged, body).map_err(io)?;
    fs::rename(&staged, path).map_err(io)
}

/// Is this hook handler Pack's prompt hook?
fn is_prompt_hook(handler: &Value) -> bool {
    handler
        .get("command")
        .and_then(Value::as_str)
        .is_some_and(|c| c.contains("pack") && c.contains(PROMPT_MARKER))
}

/// Take Pack's prompt hook out of `settings`, leaving every other hook, and
/// dropping containers that end up empty. Returns whether one was there.
pub fn remove_prompt_hook(settings: &mut Value) -> bool {
    let Some(hooks) = settings.get_mut("hooks").and_then(Value::as_object_mut) else {
        return false;
    };
    let Some(groups) = hooks.get_mut(PROMPT_EVENT).and_then(Value::as_array_mut) else {
        return false;
    };

    let mut removed = false;
    for group in groups.iter_mut() {
        if let Some(handlers) = group.get_mut("hooks").and_then(Value::as_array_mut) {
            let before = handlers.len();
            handlers.retain(|handler| !is_prompt_hook(handler));
            removed |= handlers.len() != before;
        }
    }
    if !removed {
        return false;
    }
    // Only groups this emptied go; one that was already odd is not ours.
    groups.retain(|group| {
        group
            .get("hooks")
            .and_then(Value::as_array)
            .is_none_or(|handlers| !handlers.is_empty())
    });
    if groups.is_empty() {
        hooks.remove(PROMPT_EVENT);
    }
    if hooks.is_empty() {
        if let Some(root) = settings.as_object_mut() {
            root.remove("hooks");
        }
    }
    true
}

/// Put Pack's prompt hook, running `command`, into `settings`, replacing an
/// earlier install. Refuses settings whose shape it does not understand
/// rather than overwrite them.
pub fn install_prompt_hook(settings: &mut Value, command: &str) -> Result<(), &'static str> {
    if !settings.is_object() {
        return Err("the settings are not a JSON object");
    }
    if let Some(hooks) = settings.get("hooks") {
        if !hooks.is_object() {
            return Err("`hooks` is not an object");
        }
        if hooks.get(PROMPT_EVENT).is_some_and(|g| !g.is_array()) {
            return Err("`hooks.UserPromptSubmit` is not an array");
        }
    }
    remove_prompt_hook(settings);

    let entry = json!({
        "hooks": [{
            "type": "command",
            "command": command,
            "timeout": PROMPT_HOOK_TIMEOUT_SECS,
        }]
    });
    let root = settings
        .as_object_mut()
        .ok_or("the settings are not a JSON object")?;
    let hooks = root
        .entry("hooks")
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .ok_or("`hooks` is not an object")?;
    hooks
        .entry(PROMPT_EVENT)
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .ok_or("`hooks.UserPromptSubmit` is not an array")?
        .push(entry);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const COMMAND: &str = "/usr/local/bin/pack hook prompt";

    fn prompt_commands(settings: &Value) -> Vec<&str> {
        settings["hooks"][PROMPT_EVENT]
            .as_array()
            .map(|groups| {
                groups
                    .iter()
                    .flat_map(|g| g["hooks"].as_array().into_iter().flatten())
                    .filter_map(|h| h["command"].as_str())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn install_into_empty_settings() {
        let mut settings = json!({});
        install_prompt_hook(&mut settings, COMMAND).unwrap();
        assert_eq!(prompt_commands(&settings), vec![COMMAND]);
        assert_eq!(
            settings["hooks"][PROMPT_EVENT][0]["hooks"][0]["type"],
            "command"
        );
    }

    #[test]
    fn install_keeps_everything_else_in_place_and_in_order() {
        let mut settings = json!({
            "model": "opus",
            "hooks": {
                "UserPromptSubmit": [
                    { "hooks": [{ "type": "command", "command": "nit hook working", "timeout": 5 }] }
                ],
                "Stop": [
                    { "hooks": [{ "type": "command", "command": "nit hook idle" }] }
                ]
            },
            "theme": "dark"
        });
        let before = settings.clone();
        install_prompt_hook(&mut settings, COMMAND).unwrap();

        assert_eq!(
            prompt_commands(&settings),
            vec!["nit hook working", COMMAND]
        );
        assert_eq!(settings["hooks"]["Stop"], before["hooks"]["Stop"]);
        let keys: Vec<&String> = settings.as_object().unwrap().keys().collect();
        assert_eq!(keys, vec!["model", "hooks", "theme"]);

        // And taking it out again restores the file exactly.
        assert!(remove_prompt_hook(&mut settings));
        assert_eq!(settings, before);
    }

    #[test]
    fn installing_twice_leaves_one_hook_with_the_new_command() {
        let mut settings = json!({});
        install_prompt_hook(&mut settings, COMMAND).unwrap();
        install_prompt_hook(&mut settings, "/opt/pack hook prompt --limit 3").unwrap();
        assert_eq!(
            prompt_commands(&settings),
            vec!["/opt/pack hook prompt --limit 3"]
        );
    }

    #[test]
    fn uninstall_from_settings_without_it_changes_nothing() {
        let mut settings = json!({ "hooks": { "Stop": [] }, "model": "opus" });
        let before = settings.clone();
        assert!(!remove_prompt_hook(&mut settings));
        assert_eq!(settings, before);
    }

    #[test]
    fn uninstall_drops_the_containers_it_emptied() {
        let mut settings = json!({ "model": "opus" });
        install_prompt_hook(&mut settings, COMMAND).unwrap();
        assert!(remove_prompt_hook(&mut settings));
        assert_eq!(settings, json!({ "model": "opus" }));
    }

    #[test]
    fn settings_of_an_unknown_shape_are_refused_untouched() {
        for mut settings in [
            json!([]),
            json!({ "hooks": "nope" }),
            json!({ "hooks": { "UserPromptSubmit": {} } }),
        ] {
            let before = settings.clone();
            assert!(install_prompt_hook(&mut settings, COMMAND).is_err());
            assert_eq!(settings, before);
        }
    }
}
