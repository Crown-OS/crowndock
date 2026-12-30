mod action;
mod search;
#[cfg(test)]
pub mod testing;

use std::path::Path;

use anyhow::{Context, Result};

pub use action::{DesktopAction, read_actions};
pub use search::find;

use crate::util::non_default_gpu::GpuPreference;
use crate::util::web_browser_item::resolve_pinned_item;

/// The extension of `.desktop` files.
pub const EXTENSION: &str = "desktop";
const SECTION: &str = "Desktop Entry";
/// `Exec=` field codes that stand alone and expand to files, URLs or launcher data the dock
/// never passes.
const FIELD_CODES: [&str; 7] = ["%f", "%F", "%u", "%U", "%i", "%c", "%k"];

/// The parts of a `.desktop` file the dock uses.
pub struct DesktopEntry {
    pub name: Option<String>,
    pub icon: Option<String>,
    pub gpu: GpuPreference,
    exec: Option<String>,
    startup_wm_class: Option<String>,
}

impl DesktopEntry {
    pub fn read(path: &Path) -> Result<Self> {
        let path = resolve_pinned_item(path);
        let entry = freedesktop_entry_parser::parse_entry(&path)
            .with_context(|| format!("read {}", path.display()))?;
        let section = entry.section(SECTION);
        Ok(Self {
            name: localized_name(&section),
            icon: section.attr("Icon").map(str::to_owned),
            exec: section.attr("Exec").map(str::to_owned),
            startup_wm_class: section.attr("StartupWMClass").map(str::to_owned),
            gpu: GpuPreference::from_desktop_entry(section.attr(GpuPreference::DESKTOP_ENTRY_KEY)),
        })
    }

    /// The program and its arguments, field codes removed.
    pub fn command(&self) -> Option<Vec<String>> {
        command_line(self.exec.as_deref()?)
    }
}

fn localized_name(
    section: &freedesktop_entry_parser::AttrSelector<'_, impl AsRef<str>>,
) -> Option<String> {
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|variable| std::env::var(variable).ok())
        .find(|value| !value.is_empty())
        .unwrap_or_default();
    name_for(section, &locale)
}

fn name_for(
    section: &freedesktop_entry_parser::AttrSelector<'_, impl AsRef<str>>,
    locale: &str,
) -> Option<String> {
    let (base, modifier) = locale.split_once('@').unwrap_or((locale, ""));
    let region = base.split('.').next()?;
    let language = region.split('_').next()?;
    let lookup = |key: &str| {
        section
            .attr_with_param("Name", key)
            .map(str::trim)
            .filter(|name| !name.is_empty())
    };
    let modified = |key: &str| {
        if modifier.is_empty() {
            None
        } else {
            lookup(&format!("{key}@{modifier}"))
        }
    };
    modified(region)
        .or_else(|| lookup(region))
        .or_else(|| modified(language))
        .or_else(|| lookup(language))
        .or_else(|| section.attr("Name").map(str::trim))
        .map(decode_value)
}

fn decode_value(value: &str) -> String {
    let mut decoded = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            decoded.push(character);
            continue;
        }
        match chars.next() {
            Some('s') => decoded.push(' '),
            Some('n') => decoded.push('\n'),
            Some('t') => decoded.push('\t'),
            Some('r') => decoded.push('\r'),
            Some('\\') => decoded.push('\\'),
            Some(other) => decoded.extend(['\\', other]),
            None => decoded.push('\\'),
        }
    }
    decoded
}

/// The program and its arguments in an `Exec=` value, field codes removed.
fn command_line(exec: &str) -> Option<Vec<String>> {
    let arguments: Vec<String> = split_exec(&decode_value(exec))
        .into_iter()
        .filter(|argument| !FIELD_CODES.contains(&argument.as_str()))
        .map(|argument| argument.replace("%%", "%"))
        .collect();
    (!arguments.is_empty()).then_some(arguments)
}

/// What the user calls the application `desktop_file` describes, when the file names it.
pub fn display_name(desktop_file: &Path) -> Option<String> {
    DesktopEntry::read(desktop_file)
        .ok()
        .and_then(|entry| entry.name)
        .filter(|name| !name.trim().is_empty())
}

/// The app_id the windows of the application `desktop_file` describes are expected to set: its
/// `StartupWMClass`, or else the file's name without `.desktop`.
pub fn app_id(desktop_file: &Path) -> Option<String> {
    let desktop_file = resolve_pinned_item(desktop_file);
    DesktopEntry::read(&desktop_file)
        .ok()
        .and_then(|entry| entry.startup_wm_class)
        .or_else(|| Some(desktop_file.file_stem()?.to_str()?.to_owned()))
}

/// Splits an `Exec=` value into arguments, honouring double quotes and backslash escapes.
fn split_exec(exec: &str) -> Vec<String> {
    let mut arguments = Vec::new();
    let mut current = String::new();
    let (mut quoted, mut escaped, mut started) = (false, false, false);
    for character in exec.chars() {
        match character {
            _ if escaped => {
                current.push(character);
                escaped = false;
            }
            '\\' => escaped = true,
            '"' => {
                quoted = !quoted;
                started = true;
            }
            space if space.is_whitespace() && !quoted => {
                if started || !current.is_empty() {
                    arguments.push(std::mem::take(&mut current));
                    started = false;
                }
            }
            other => current.push(other),
        }
    }
    if started || !current.is_empty() {
        arguments.push(current);
    }
    arguments
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fall_back_to_the_language_and_then_the_default() -> Result<()> {
        let entry = freedesktop_entry_parser::Entry::parse(
            "[Desktop Entry]\nName=Files\nName[fr]=Fichiers\nName[fr_CA]=Documents\n",
        )?;
        let section = entry.section(SECTION);
        assert_eq!(
            name_for(&section, "fr_CA.UTF-8").as_deref(),
            Some("Documents")
        );
        assert_eq!(
            name_for(&section, "fr_FR.UTF-8").as_deref(),
            Some("Fichiers")
        );
        assert_eq!(name_for(&section, "de_DE").as_deref(), Some("Files"));
        Ok(())
    }

    #[test]
    fn desktop_escapes_are_decoded_before_command_quotes() {
        assert_eq!(
            command(r#""/opt/My\sApp/app" --new-window"#),
            Some(vec!["/opt/My App/app".into(), "--new-window".into()])
        );
    }

    fn command(exec: &str) -> Option<Vec<String>> {
        DesktopEntry {
            name: None,
            icon: None,
            exec: Some(exec.to_owned()),
            startup_wm_class: None,
            gpu: GpuPreference::Default,
        }
        .command()
    }

    #[test]
    fn field_codes_are_dropped_and_quotes_kept_together() {
        assert_eq!(
            command(r#"env "MY VAR=1" /opt/app\ dir/app --name=%% %U"#),
            Some(vec![
                "env".to_owned(),
                "MY VAR=1".to_owned(),
                "/opt/app dir/app".to_owned(),
                "--name=%".to_owned(),
            ])
        );
    }

    #[test]
    fn the_app_id_is_the_startup_wm_class_when_there_is_one() {
        let directory =
            std::env::temp_dir().join(format!("crowndock-app-id-{}", std::process::id()));
        let classed = directory.join("org.example.Classed.desktop");
        let unclassed = directory.join("org.gnome.Nautilus.desktop");
        let written = std::fs::create_dir_all(&directory)
            .and_then(|()| {
                std::fs::write(
                    &classed,
                    "[Desktop Entry]\nName=Classed\nExec=classed\nStartupWMClass=classed-window\n",
                )
            })
            .and_then(|()| {
                std::fs::write(&unclassed, "[Desktop Entry]\nName=Files\nExec=nautilus\n")
            });
        if let Err(error) = written {
            panic!("write the test entries: {error}");
        }
        let ids = (app_id(&classed), app_id(&unclassed));
        let _ = std::fs::remove_dir_all(&directory);
        assert_eq!(ids.0.as_deref(), Some("classed-window"));
        assert_eq!(ids.1.as_deref(), Some("org.gnome.Nautilus"));
    }

    #[test]
    fn a_game_that_prefers_the_non_default_gpu_says_so() {
        let directory = std::env::temp_dir().join(format!("crowndock-gpu-{}", std::process::id()));
        let game = directory.join("game.desktop");
        let plain = directory.join("plain.desktop");
        let written = std::fs::create_dir_all(&directory)
            .and_then(|()| {
                std::fs::write(
                    &game,
                    "[Desktop Entry]\nName=Game\nExec=game\nPrefersNonDefaultGPU=true\n",
                )
            })
            .and_then(|()| std::fs::write(&plain, "[Desktop Entry]\nName=Plain\nExec=plain\n"));
        if let Err(error) = written {
            panic!("write the test entries: {error}");
        }
        let gpus = (
            DesktopEntry::read(&game).map(|entry| entry.gpu).ok(),
            DesktopEntry::read(&plain).map(|entry| entry.gpu).ok(),
        );
        let _ = std::fs::remove_dir_all(&directory);
        assert_eq!(gpus.0, Some(GpuPreference::NonDefault));
        assert_eq!(gpus.1, Some(GpuPreference::Default));
    }

    #[test]
    fn an_unreadable_entry_is_known_by_its_file_name() {
        assert_eq!(
            app_id(Path::new("/nonexistent/org.example.Gone.desktop")).as_deref(),
            Some("org.example.Gone")
        );
    }

    #[test]
    fn an_exec_of_only_field_codes_runs_nothing() {
        assert_eq!(command("%F"), None);
        assert_eq!(command(r#""""#), Some(vec![String::new()]));
    }
}
