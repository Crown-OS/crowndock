//! The extra commands an application offers in its `[Desktop Action …]` groups, such as a page
//! of Settings or a new browser window.

use std::path::Path;

use anyhow::{Context, Result};

use super::{SECTION, command_line};
use crate::util::web_browser_item::resolve_pinned_item;

const ACTION_SECTION: &str = "Desktop Action";

/// One action, with the command that its label promised when it was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopAction {
    pub name: String,
    pub command: Vec<String>,
    pub opens_app: bool,
}

/// The actions of the application `desktop_file` describes, in the order its `Actions=` key
/// lists them. An action without a name or a command to run is left out.
pub fn read_actions(desktop_file: &Path) -> Result<Vec<DesktopAction>> {
    let desktop_file = resolve_pinned_item(desktop_file);
    let entry = freedesktop_entry_parser::parse_entry(&desktop_file)
        .with_context(|| format!("read {}", desktop_file.display()))?;
    let launch = entry.section(SECTION).attr("Exec").and_then(command_line);
    let listed = entry.section(SECTION).attr("Actions").unwrap_or_default();
    let mut identifiers: Vec<&str> = Vec::new();
    for identifier in listed.split(';').map(str::trim) {
        if !identifier.is_empty() && !identifiers.contains(&identifier) {
            identifiers.push(identifier);
        }
    }
    Ok(identifiers
        .into_iter()
        .filter_map(|identifier| {
            let section = entry.section(format!("{ACTION_SECTION} {identifier}"));
            let name = section.attr("Name").map(str::trim)?;
            let command = command_line(section.attr("Exec")?)?;
            let runs = !name.is_empty() && !command[0].is_empty();
            runs.then(|| DesktopAction {
                name: name.to_owned(),
                opens_app: launch.as_ref() == Some(&command),
                command,
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_entry::testing::{InstalledEntries, SETTINGS};

    fn actions(name: &str, text: &str) -> Vec<(String, Vec<String>)> {
        let installed = InstalledEntries::new(name, &[("app.desktop", text)]);
        match read_actions(&installed.path("app.desktop")) {
            Ok(actions) => actions
                .into_iter()
                .map(|action| (action.name, action.command))
                .collect(),
            Err(error) => panic!("{error:#}"),
        }
    }

    #[test]
    fn settings_offers_its_pages_in_the_listed_order() {
        let command = |slug: &str| vec!["crownsettings".to_owned(), slug.to_owned()];
        assert_eq!(
            actions("settings-actions", SETTINGS),
            [
                ("Sound".to_owned(), command("sound")),
                ("Display".to_owned(), command("display")),
                ("Network".to_owned(), command("network")),
            ]
        );
    }

    #[test]
    fn an_action_that_names_or_runs_nothing_is_left_out() {
        let text = "[Desktop Entry]\nName=App\nExec=app\n\
            Actions=Missing;Nameless;Idle;Codes;Empty;Works;Works;\n\
            [Desktop Action Nameless]\nExec=app --nameless\n\
            [Desktop Action Idle]\nName=Idle\n\
            [Desktop Action Codes]\nName=Codes\nExec=%U\n\
            [Desktop Action Empty]\nName=Empty\nExec=\"\"\n\
            [Desktop Action Unlisted]\nName=Unlisted\nExec=app --unlisted\n\
            [Desktop Action Works]\nName=Works\nExec=app --works %U\n";
        assert_eq!(
            actions("broken-actions", text),
            [(
                "Works".to_owned(),
                vec!["app".to_owned(), "--works".to_owned()]
            )]
        );
    }

    #[test]
    fn shell_syntax_in_a_command_stays_plain_arguments() {
        let text = "[Desktop Entry]\nName=App\nExec=app\nActions=Odd;\n\
            [Desktop Action Odd]\nName=Odd\nExec=app $(reboot) ; reboot | tee \"a b\"\n";
        let expected = ["app", "$(reboot)", ";", "reboot", "|", "tee", "a b"];
        assert_eq!(
            actions("shell-actions", text),
            [("Odd".to_owned(), expected.map(str::to_owned).to_vec())]
        );
    }

    #[test]
    fn an_entry_without_actions_offers_none() {
        assert_eq!(
            actions("no-actions", "[Desktop Entry]\nName=App\nExec=app\n"),
            []
        );
    }
}
