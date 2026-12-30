use std::{
    path::PathBuf,
    process::{Command, Stdio},
};

use crate::{
    desktop_entry::{DesktopAction, DesktopEntry},
    util::{non_default_gpu::GpuPreference, systemd_scope::scope_arguments},
};

/// Starts the application `desktop_file` describes, off the UI thread.
pub fn launch(desktop_file: PathBuf) {
    launch_with(desktop_file, DesktopEntry::command);
}

/// Runs `action` of the application `desktop_file` describes, off the UI thread, the way the
/// application itself starts.
pub fn launch_action(desktop_file: PathBuf, action: DesktopAction) {
    launch_with(desktop_file, move |_| Some(action.command));
}

fn launch_with(
    desktop_file: PathBuf,
    command: impl FnOnce(&DesktopEntry) -> Option<Vec<String>> + Send + 'static,
) {
    let launcher = std::thread::Builder::new()
        .name("crowndock-launch".into())
        .spawn(move || {
            let request = DesktopEntry::read(&desktop_file)
                .map(|entry| command(&entry).map(|argv| (argv, entry.gpu)));
            let Ok(Some((argv, gpu))) = request else {
                log::warn!("{} has nothing to run", desktop_file.display());
                return;
            };
            let app_id = desktop_file
                .file_stem()
                .map(|stem| stem.to_string_lossy())
                .unwrap_or_default();
            let started = detached(&scope_arguments(&app_id), &argv, gpu).status();
            if let Err(error) = started {
                log::warn!("launch {}: {error}", desktop_file.display());
            }
        });
    if let Err(error) = launcher {
        log::warn!("could not start the launcher thread: {error}");
    }
}

/// `argv` as it is, without a shell. `setsid --fork` puts it in a session and the systemd scope
/// of its own that `scope` asks for and returns at once, so the app outlives the dock and is
/// never left behind as the dock's zombie.
fn detached(scope: &[String], argv: &[String], gpu: GpuPreference) -> Command {
    let mut command = Command::new("setsid");
    command
        .arg("--fork")
        .args(scope)
        .args(argv)
        .envs(gpu.environment().iter().map(|(key, value)| (key, value)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_reach_the_program_without_a_shell() {
        let scope = ["systemd-run".to_owned(), "--".to_owned()];
        let argv = ["crownsettings", "sound; reboot", "$(id)"].map(str::to_owned);
        let command = detached(&scope, &argv, GpuPreference::Default);
        assert_eq!(command.get_program(), "setsid");
        let arguments: Vec<_> = command.get_args().collect();
        assert_eq!(
            arguments,
            [
                "--fork",
                "systemd-run",
                "--",
                "crownsettings",
                "sound; reboot",
                "$(id)"
            ]
        );
    }
}
