//! What the `.desktop` files of the row's apps say about them: their names and the actions their
//! menus offer. The files are read off the UI thread when an app joins the row, so a right click
//! waits for no disk, and again after each time a menu opens, so an update shows in the next one.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

use crownui::prelude::{Cx, Runtime};

use super::{apps::DockApp, state::Dock};
use crate::desktop_entry::{self, DesktopAction};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppDetails {
    /// What the user calls the app, when its file names it.
    pub name: Option<String>,
    pub actions: Vec<DesktopAction>,
}

impl AppDetails {
    /// Reads the file: only for a thread that may wait for the disk.
    pub fn read(desktop_file: &Path) -> Self {
        Self {
            name: desktop_entry::display_name(desktop_file),
            actions: desktop_entry::read_actions(desktop_file).unwrap_or_else(|error| {
                log::warn!("a menu shows no actions: {error:#}");
                Vec::new()
            }),
        }
    }
}

/// What the user calls `app`: the name in its `.desktop` file, or its app id while that is not
/// read or gives none.
pub fn name(runtime: &mut Runtime, dock: Dock, app: &DockApp) -> String {
    let named = app.entry.as_ref().and_then(|desktop_file| {
        dock.details.with(runtime, |details| {
            details
                .get(desktop_file)
                .and_then(|details| details.name.clone())
        })
    });
    named
        .or_else(|| app.app_ids.first().cloned())
        .unwrap_or_default()
}

/// Forgets the apps that left the row and reads about those that joined it.
pub fn sync(cx: &mut Cx, dock: Dock) {
    let wanted: Vec<PathBuf> = dock.apps.with(cx, |apps| {
        apps.iter().filter_map(|app| app.entry.clone()).collect()
    });
    let stale = |known: &PathBuf| !wanted.contains(known);
    if dock.details.with(cx, |details| details.keys().any(stale)) {
        dock.details
            .update(cx, |details| details.retain(|known, _| !stale(known)));
    }
    let joined: Vec<PathBuf> = dock.details_asked.update(cx, |asked| {
        asked.retain(|known, _| !stale(known));
        wanted
            .iter()
            .filter(|desktop_file| !asked.contains_key(*desktop_file))
            .cloned()
            .collect()
    });
    if !joined.is_empty() {
        read(cx, dock, joined);
    }
}

/// Reads about `desktop_files` on a blocking thread and keeps what is new.
pub fn read(cx: &mut Cx, dock: Dock, desktop_files: Vec<PathBuf>) {
    let ticket = Arc::new(());
    dock.details_asked.update(cx, |asked| {
        for file in &desktop_files {
            asked.insert(file.clone(), ticket.clone());
        }
    });
    let reading = async move {
        tokio::task::spawn_blocking(move || {
            desktop_files
                .into_iter()
                .map(|desktop_file| {
                    let details = AppDetails::read(&desktop_file);
                    (desktop_file, details)
                })
                .collect::<HashMap<_, _>>()
        })
        .await
        .unwrap_or_default()
    };
    cx.spawn(reading, move |cx, read| keep(cx, dock, &ticket, read));
}

fn keep(cx: &mut Cx, dock: Dock, ticket: &Arc<()>, mut read: HashMap<PathBuf, AppDetails>) {
    dock.details_asked.with(cx, |asked| {
        read.retain(|known, _| {
            asked
                .get(known)
                .is_some_and(|latest| Arc::ptr_eq(latest, ticket))
        })
    });
    let differs = dock.details.with(cx, |details| {
        read.iter()
            .any(|(desktop_file, fresh)| details.get(desktop_file) != Some(fresh))
    });
    if differs {
        dock.details.update(cx, |details| details.extend(read));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop_entry::testing::{InstalledEntries, SETTINGS};

    #[test]
    fn a_file_gives_the_name_and_the_actions_of_its_app() {
        let entries = InstalledEntries::new("details", &[("settings.desktop", SETTINGS)]);
        let details = AppDetails::read(&entries.path("settings.desktop"));
        let actions: Vec<&str> = details
            .actions
            .iter()
            .map(|action| action.name.as_str())
            .collect();
        assert_eq!(details.name.as_deref(), Some("CrownOS Settings"));
        assert_eq!(actions, ["Sound", "Display", "Network"]);
    }

    #[test]
    fn an_unreadable_file_says_nothing() {
        let details = AppDetails::read(Path::new("/nonexistent/app.desktop"));
        assert_eq!(details, AppDetails::default());
    }
}
