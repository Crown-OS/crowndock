//! Private `.desktop` files for the tests, removed again when a test ends.

use std::path::PathBuf;

/// The Settings entry that CrownOS ships, with its page actions.
pub const SETTINGS: &str = "[Desktop Entry]\nType=Application\nName=CrownOS Settings\n\
    Exec=crownsettings\nStartupWMClass=crownsettings\n\
    Actions=OpenSound;OpenDisplay;OpenNetwork;\n\n\
    [Desktop Action OpenSound]\nName=Sound\nExec=crownsettings sound\n\n\
    [Desktop Action OpenDisplay]\nName=Display\nExec=crownsettings display\n\n\
    [Desktop Action OpenNetwork]\nName=Network\nExec=crownsettings network\n";

pub struct InstalledEntries(PathBuf);

impl InstalledEntries {
    /// Writes `entries`, each a file name and its text, into a directory of their own.
    pub fn new(name: &str, entries: &[(&str, &str)]) -> Self {
        let directory =
            std::env::temp_dir().join(format!("crowndock-{name}-{}", std::process::id()));
        let written = std::fs::create_dir_all(&directory).and_then(|()| {
            entries
                .iter()
                .try_for_each(|(file, text)| std::fs::write(directory.join(file), text))
        });
        if let Err(error) = written {
            panic!("write the test entries: {error}");
        }
        Self(directory)
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }

    /// Where the entries are, as the list of places to search.
    pub fn directories(&self) -> &[PathBuf] {
        std::slice::from_ref(&self.0)
    }
}

impl Drop for InstalledEntries {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
