//! Which agent and model a code task from Home can have.

use companion_protocol::agents::{HarnessOption, ModelOption, PermissionMode, PermissionModeSupport};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub agent: String,
    pub agent_name: String,
    /// Empty when the agent names no models.
    pub id: String,
    pub name: String,
    /// The agent can work without asking.
    pub full_access: bool,
}

impl Model {
    fn new(agent: &HarnessOption, model: Option<&ModelOption>) -> Self {
        let full = |mode: &PermissionModeSupport| mode.mode == PermissionMode::Yolo && mode.available;
        let name = model.map(|model| short(&model.name)).filter(|name| name != "Default");
        Self {
            agent: agent.id.clone(),
            agent_name: agent.name.clone(),
            id: model.map(|model| model.id.clone()).unwrap_or_default(),
            // "Default" alone does not say of what.
            name: name.unwrap_or_else(|| format!("{} default", agent.name)),
            full_access: agent.permission_modes.iter().any(full),
        }
    }
}

/// Claude Code names its models "Default (recommended) (claude-sonnet-4-5)".
fn short(name: &str) -> String {
    let name = name.split(" (claude-").next().unwrap_or(name);
    name.trim_end_matches(" (recommended)").trim().to_owned()
}

/// Those of the agents that are installed.
pub fn all(agents: &[HarnessOption]) -> Vec<Model> {
    let installed = agents.iter().filter(|agent| agent.available);
    installed
        .flat_map(|agent| {
            let models = agent.models.iter().map(|model| Model::new(agent, Some(model)));
            let alone = agent.models.is_empty().then(|| Model::new(agent, None));
            models.chain(alone)
        })
        .collect()
}

/// The one to start with: of an agent with an account that is signed in, if there is one.
pub fn first(agents: &[HarnessOption], signed_in: &[String]) -> Option<Model> {
    let installed = || agents.iter().filter(|agent| agent.available);
    let agent = installed().find(|agent| signed_in.contains(&agent.id)).or_else(|| installed().next())?;
    let model = agent.models.iter().find(|model| model.default).or_else(|| agent.models.first());
    Some(Model::new(agent, model))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn agents() -> Vec<HarnessOption> {
        let model = |id, name, default| json!({ "id": id, "name": name, "default": default });
        let full = json!([{ "mode": "manual", "available": true }, { "mode": "yolo", "available": true }]);
        serde_json::from_value(json!([
            { "id": "gone", "name": "Gone", "available": false, "models": [model("g", "G", true)] },
            { "id": "claude", "name": "Claude Code", "available": true, "permissionModes": full, "models": [
                model("sonnet", "Sonnet 4.5", false),
                model("default", "Default (recommended) (claude-opus-4-5)", true),
            ] },
            { "id": "codex", "name": "Codex", "available": true, "models": [] },
        ]))
        .unwrap()
    }

    #[test]
    fn only_what_is_installed_can_be_chosen() {
        let names: Vec<_> = all(&agents()).into_iter().map(|model| (model.name, model.id)).collect();
        let pair = |name: &str, id: &str| (name.to_owned(), id.to_owned());
        let expected =
            [pair("Sonnet 4.5", "sonnet"), pair("Claude Code default", "default"), pair("Codex default", "")];
        assert_eq!(names, expected);
    }

    #[test]
    fn it_starts_with_the_default_of_an_account_that_is_signed_in() {
        let first = |signed_in: &[&str]| {
            let signed_in: Vec<_> = signed_in.iter().map(|id| (*id).to_owned()).collect();
            first(&agents(), &signed_in).unwrap()
        };
        let claude = first(&[]);
        assert_eq!(
            (claude.id.as_str(), claude.name.as_str(), claude.full_access),
            ("default", "Claude Code default", true)
        );
        assert_eq!((first(&["codex"]).agent.as_str(), first(&["codex"]).full_access), ("codex", false));
        assert_eq!(first(&["openrouter"]).agent, "claude");
        assert_eq!(super::first(&agents()[..1], &[]), None);
    }
}
