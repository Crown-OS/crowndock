//! What an icon's menu offers.

use std::path::PathBuf;

use crate::{
    desktop_entry::DesktopAction,
    dock::apps::{AppKey, DockApp},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuCommand {
    /// Starts the app of a `.desktop` file.
    Launch(PathBuf),
    /// Runs one of the actions of a `.desktop` file.
    RunAction(PathBuf, DesktopAction),
    Pin(PathBuf),
    Unpin(PathBuf),
}

impl MenuCommand {
    /// Pins or unpins among `items`; any other command leaves them as they are.
    pub fn edit(&self, items: &mut Vec<PathBuf>) {
        match self {
            Self::Pin(desktop_file) if !items.contains(desktop_file) => {
                items.push(desktop_file.clone());
            }
            Self::Unpin(desktop_file) => items.retain(|item| item != desktop_file),
            Self::Pin(_) | Self::Launch(_) | Self::RunAction(..) => {}
        }
    }
}

/// A row: its label, and what picking it does. A row that does nothing is dimmed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub label: String,
    pub command: Option<MenuCommand>,
}

/// Rows with a line between them and the next section's.
pub type MenuSection = Vec<MenuEntry>;

/// The menu of `app`: opening it while it has no window, its `actions`, and its place in the dock.
pub fn sections(app: &DockApp, actions: Vec<DesktopAction>) -> Vec<MenuSection> {
    let mut sections = Vec::with_capacity(3);
    if let Some(desktop_file) = &app.entry {
        if app.windows == 0 && !actions.iter().any(|action| action.opens_app) {
            sections.push(vec![entry(
                "Open",
                MenuCommand::Launch(desktop_file.clone()),
            )]);
        }
        if !actions.is_empty() {
            sections.push(
                actions
                    .into_iter()
                    .map(|action| MenuEntry {
                        label: action.name.clone(),
                        command: Some(MenuCommand::RunAction(desktop_file.clone(), action)),
                    })
                    .collect(),
            );
        }
    }
    sections.push(vec![match (&app.key, &app.entry) {
        (AppKey::Pinned(item), _) => entry("Remove from Dock", MenuCommand::Unpin(item.clone())),
        (AppKey::Running(_), desktop_file) => MenuEntry {
            label: "Keep in Dock".to_owned(),
            command: desktop_file.clone().map(MenuCommand::Pin),
        },
    }]);
    sections
}

fn entry(label: &str, command: MenuCommand) -> MenuEntry {
    MenuEntry {
        label: label.to_owned(),
        command: Some(command),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::icons::IconSource;

    fn sound() -> DesktopAction {
        DesktopAction {
            name: "Sound".to_owned(),
            opens_app: false,
            command: vec!["crownsettings".to_owned(), "sound".to_owned()],
        }
    }

    fn labels(sections: &[MenuSection]) -> Vec<Vec<&str>> {
        sections
            .iter()
            .map(|section| section.iter().map(|entry| entry.label.as_str()).collect())
            .collect()
    }

    fn running(entry: Option<&str>) -> DockApp {
        DockApp {
            key: AppKey::Running("app".to_owned()),
            entry: entry.map(PathBuf::from),
            icon: IconSource::Themed("app".to_owned()),
            windows: 1,
            ..DockApp::pinned("app.desktop".into())
        }
    }

    #[test]
    fn a_pinned_app_without_windows_opens_runs_its_actions_and_leaves() {
        let app = DockApp::pinned("settings.desktop".into());
        let sections = sections(&app, vec![sound()]);
        assert_eq!(
            labels(&sections),
            [vec!["Open"], vec!["Sound"], vec!["Remove from Dock"]]
        );
        assert_eq!(
            sections[1][0].command,
            Some(MenuCommand::RunAction("settings.desktop".into(), sound()))
        );
    }

    #[test]
    fn a_running_app_that_is_not_pinned_can_be_kept() {
        let sections = sections(&running(Some("app.desktop")), Vec::new());
        assert_eq!(labels(&sections), [["Keep in Dock"]]);
        assert_eq!(
            sections[0][0].command,
            Some(MenuCommand::Pin("app.desktop".into()))
        );
    }

    #[test]
    fn an_app_without_a_desktop_file_has_nothing_to_keep() {
        let sections = sections(&running(None), Vec::new());
        assert_eq!(sections[0][0].command, None);
    }

    #[test]
    fn keeping_and_removing_edit_only_that_item() {
        let mut items = vec![PathBuf::from("a"), PathBuf::from("b")];
        MenuCommand::Pin("c".into()).edit(&mut items);
        MenuCommand::Pin("a".into()).edit(&mut items);
        assert_eq!(items, ["a", "b", "c"].map(PathBuf::from));
        MenuCommand::Unpin("b".into()).edit(&mut items);
        MenuCommand::Launch("a".into()).edit(&mut items);
        assert_eq!(items, ["a", "c"].map(PathBuf::from));
    }
}
