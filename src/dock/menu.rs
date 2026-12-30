//! The menu a right click on an icon opens above the dock. The dock's surface is only as tall as
//! the dock, so it grows to the output while the menu is open and gives the room back after.

mod entries;
mod layer;

use crownui::prelude::{
    Cx, KeyboardInteractivity, LayerExtent, Runtime, Styled, View, keyed, vstack,
};

use super::{
    apps::{AppKey, DockApp},
    details,
    state::Dock,
};
use crate::launcher;
use entries::{MenuCommand, MenuSection};

/// The menu of one icon, as it was when the icon was clicked.
#[derive(Debug, Clone, PartialEq)]
pub struct DockMenu {
    waiting_for: Option<DockApp>,
    initial_height: f32,
    title: String,
    sections: Vec<MenuSection>,
    /// The centre of the icon along the surface.
    anchor_x: f32,
}

/// Opens the menu of the icon `key` stands for, from what is already known of the app.
pub fn open(cx: &mut Cx, dock: Dock, key: &AppKey) {
    let found = dock.apps.with(cx, |apps| {
        apps.iter()
            .position(|app| app.key == *key)
            .map(|index| (index, apps.len(), apps[index].clone()))
    });
    let Some((index, tiles, app)) = found else {
        return;
    };
    let actions = app.entry.as_ref().and_then(|desktop_file| {
        dock.details.with(cx, |details| {
            details
                .get(desktop_file)
                .map(|details| details.actions.clone())
        })
    });
    let surface = dock.surface.with(cx, |surface| *surface);
    let menu = DockMenu {
        waiting_for: (app.entry.is_some() && actions.is_none()).then(|| app.clone()),
        initial_height: surface.height,
        title: details::name(cx, dock, &app),
        sections: entries::sections(&app, actions.unwrap_or_default()),
        anchor_x: dock.metrics.resting_icon(index, tiles, surface).center().x,
    };
    dock.menu.set(cx, Some(menu));
    cx.set_layer_height(LayerExtent::Output);
    if let Some(file) = app.entry {
        details::read(cx, dock, vec![file]);
    }
}

/// Puts the menu away, if one is open.
pub fn close(cx: &mut Cx, dock: Dock) {
    if dock.menu.with(cx, Option::is_none) {
        return;
    }
    dock.menu.set(cx, None);
    cx.set_layer_height(LayerExtent::Fixed(dock.metrics.surface_height()));
}

fn run(cx: &mut Cx, dock: Dock, command: &MenuCommand) {
    match command {
        MenuCommand::Launch(desktop_file) => launcher::launch(desktop_file.clone()),
        MenuCommand::RunAction(desktop_file, action) => {
            launcher::launch_action(desktop_file.clone(), action.clone());
        }
        MenuCommand::Pin(_) | MenuCommand::Unpin(_) => {
            dock.update_items(cx, |items| command.edit(items));
        }
    }
}

/// The open menu, once the surface has grown to hold it.
fn shown(runtime: &mut Runtime, dock: Dock) -> Option<DockMenu> {
    let mut menu = dock.menu.get(runtime)?;
    let height = dock.surface.get(runtime).height;
    if height == menu.initial_height && height <= dock.metrics.surface_height() as f32 {
        return None;
    }
    if let Some(app) = menu.waiting_for.take()
        && let Some(file) = &app.entry
        && let Some(data) = dock
            .details
            .with(runtime, |details| details.get(file).cloned())
    {
        if let Some(name) = data.name {
            menu.title = name;
        }
        menu.sections = entries::sections(&app, data.actions);
    }
    Some(menu)
}

/// Shows the open menu. While it is up it keeps the dock revealed and takes the keyboard.
pub fn menu_host(dock: Dock) -> impl View {
    keyed(
        move |runtime| shown(runtime, dock),
        move |cx, menu| {
            dock.update_presence(cx, |presence| presence.menu = menu.is_some());
            cx.set_keyboard_interactivity(if menu.is_some() {
                KeyboardInteractivity::Exclusive
            } else {
                KeyboardInteractivity::None
            });
            match menu {
                Some(menu) => layer::menu_layer(dock, menu).boxed(),
                None => vstack(()).display_none().boxed(),
            }
        },
    )
    .absolute()
    .inset(0.0)
}

#[cfg(test)]
mod tests {
    use crowntest::{Role, TestApp, role};
    use crownui::{
        ext::{PointerButton, PointerEvent, WindowEvent},
        prelude::{KeyboardInteractivity, LayerExtent, Point},
    };

    use super::layer;
    use crate::{
        desktop_entry::testing::{InstalledEntries, SETTINGS},
        dock::testing::{SURFACE, dock_row, laid_out_icons, windows},
        settings::{DockSettings, Metrics},
    };

    const OUTPUT_HEIGHT: u32 = 800;

    fn settings(entries: &InstalledEntries) -> DockSettings {
        DockSettings {
            items: vec![
                entries.path("crownos-settings.desktop"),
                entries.path("plain.desktop"),
            ],
            autohide: false,
            ..DockSettings::default()
        }
    }

    fn installed(name: &str) -> InstalledEntries {
        InstalledEntries::new(
            name,
            &[
                ("crownos-settings.desktop", SETTINGS),
                ("plain.desktop", "[Desktop Entry]\nName=Plain\nExec=plain\n"),
            ],
        )
    }

    fn start(entries: &InstalledEntries) -> TestApp {
        let height = strip_height() as f32;
        let mut app = TestApp::with_size(dock_row(settings(entries)), SURFACE.width, height);
        app.settle();
        app
    }

    /// The height of the surface while no menu is open.
    fn strip_height() -> u32 {
        Metrics::new(&DockSettings::default()).surface_height()
    }

    fn right_click(app: &mut TestApp, at: Point) {
        let event = PointerEvent {
            button: Some(PointerButton::Secondary),
            ..PointerEvent::mouse(at)
        };
        app.deliver(WindowEvent::PointerDown(event))
            .deliver(WindowEvent::PointerUp(event))
            .settle();
    }

    /// Opens the menu of icon `index` and gives the surface the room it asks for.
    fn open_menu(app: &mut TestApp, index: usize) {
        let icon = laid_out_icons(app)[index];
        right_click(app, icon.center());
        assert_eq!(app.ui().layer_height_request(), Some(LayerExtent::Output));
        app.resize(SURFACE.width as u32, OUTPUT_HEIGHT).settle();
    }

    fn keyboard(app: &mut TestApp) -> Option<KeyboardInteractivity> {
        app.inline()
            .last_surface()
            .and_then(|surface| surface.keyboard)
    }

    /// An app that offers `count` actions, each with a name as long as `padding` makes it.
    fn offering(name: &str, count: usize, padding: &str) -> InstalledEntries {
        let listed: String = (0..count).map(|index| format!("A{index};")).collect();
        let groups: String = (0..count)
            .map(|index| {
                format!(
                    "[Desktop Action A{index}]\nName=Action {index}{padding}\nExec=app {index}\n"
                )
            })
            .collect();
        let entry = format!("[Desktop Entry]\nName=App\nExec=app\nActions={listed}\n{groups}");
        InstalledEntries::new(
            name,
            &[
                ("crownos-settings.desktop", &entry),
                ("plain.desktop", "[Desktop Entry]\nName=Plain\nExec=plain\n"),
            ],
        )
    }

    fn row(label: &str) -> crowntest::Query {
        role(Role::MenuItem).name(label)
    }

    fn assert_closed(app: &mut TestApp) {
        app.settle();
        assert!(!app.exists(role(Role::Menu)));
        assert_eq!(
            app.ui().layer_height_request(),
            Some(LayerExtent::Fixed(strip_height()))
        );
        assert_eq!(keyboard(app), Some(KeyboardInteractivity::None));
    }

    #[test]
    fn the_home_action_replaces_open_and_stays_when_files_is_running() {
        let files = "[Desktop Entry]\nName=Files\nExec=files %U\nActions=Home;\nStartupWMClass=files\n\
            [Desktop Action Home]\nName=Open Home Folder\nExec=files\n";
        let entries = InstalledEntries::new("menu-home", &[("files.desktop", files)]);
        let mut config = settings(&entries);
        config.items = vec![entries.path("files.desktop")];
        let mut app = TestApp::with_size(dock_row(config), SURFACE.width, strip_height() as f32);
        app.settle();
        for count in [0, 1] {
            if count > 0 {
                app.app_windows(windows("files", count, true)).settle();
            }
            open_menu(&mut app, 0);
            assert!(!app.exists(row("Open")));
            assert!(app.exists(row("Open Home Folder")));
            app.press_key("Escape").settle();
            app.resize(SURFACE.width as u32, strip_height()).settle();
        }
    }

    #[test]
    fn the_settings_menu_offers_its_pages_above_the_icon() {
        let entries = installed("menu-settings");
        let mut app = start(&entries);
        open_menu(&mut app, 0);
        for label in ["Open", "Sound", "Display", "Network", "Remove from Dock"] {
            assert!(
                app.exists(row(label)),
                "{label}: {}",
                app.semantics_snapshot()
            );
        }
        let menu = app.find(role(Role::Menu).name("CrownOS Settings")).bounds;
        let icon = laid_out_icons(&mut app)[0];
        assert!(menu.max_y() < icon.min_y(), "{menu:?} covers {icon:?}");
        assert!((menu.center().x - icon.center().x).abs() < 0.5);
        assert_eq!(keyboard(&mut app), Some(KeyboardInteractivity::Exclusive));
    }

    #[test]
    fn nothing_takes_the_keyboard_until_the_surface_has_room_for_the_menu() {
        let entries = installed("menu-room");
        let mut app = start(&entries);
        let icon = laid_out_icons(&mut app)[0];
        right_click(&mut app, icon.center());
        assert!(!app.exists(role(Role::Menu)));
        assert_ne!(keyboard(&mut app), Some(KeyboardInteractivity::Exclusive));
    }

    #[test]
    fn a_right_click_reads_no_file() {
        let entries = installed("menu-unread");
        let mut app = start(&entries);
        drop(entries);
        open_menu(&mut app, 0);
        assert!(app.exists(row("Sound")));
    }

    #[test]
    fn a_long_list_of_actions_scrolls_inside_the_screen() {
        let entries = offering("menu-long", 60, "");
        let mut app = start(&entries);
        open_menu(&mut app, 0);
        let menu = app.find(role(Role::Menu)).bounds;
        assert!(menu.min_y() >= 0.0, "{menu:?} leaves the screen");
        assert!(app.find(row("Action 59")).bounds.min_y() > menu.max_y());

        app.focus(row("Action 59")).settle();
        let last = app.find(row("Action 59")).bounds;
        assert!(last.max_y() <= menu.max_y(), "{last:?} is out of {menu:?}");
    }

    #[test]
    fn a_long_name_does_not_widen_the_menu_without_bound() {
        let entries = offering("menu-wide", 1, &" and more".repeat(80));
        let mut app = start(&entries);
        open_menu(&mut app, 0);
        let menu = app.find(role(Role::Menu)).bounds;
        assert!(menu.size.width <= layer::MENU_MAX_WIDTH, "{menu:?}");
    }

    #[test]
    fn a_menu_put_away_leaves_the_screen_to_the_windows_before_the_surface_shrinks() {
        let entries = installed("menu-input");
        let mut app = start(&entries);
        open_menu(&mut app, 0);
        let reaches_above_the_dock = |app: &mut TestApp| {
            let dock_top = (OUTPUT_HEIGHT - strip_height()) as f32;
            let Some(surface) = app.inline().last_surface() else {
                panic!("the dock was not drawn");
            };
            // Without a region the whole surface takes input.
            surface.input_region.as_ref().is_none_or(|region| {
                region
                    .iter()
                    .any(|rect| rect.size.width > 0.0 && rect.min_y() < dock_top)
            })
        };
        assert!(reaches_above_the_dock(&mut app));
        app.press_key("Escape").settle();
        assert!(!reaches_above_the_dock(&mut app));
        assert_closed(&mut app);
    }

    #[test]
    fn the_arrow_keys_walk_the_rows_and_escape_puts_the_menu_away() {
        let entries = installed("menu-keys");
        let mut app = start(&entries);
        open_menu(&mut app, 0);
        app.press_key("ArrowDown").press_key("ArrowDown").settle();
        assert!(app.find(row("Sound")).states.focused);
        app.press_key("ArrowUp").settle();
        assert!(app.find(row("Open")).states.focused);
        app.press_key("Escape");
        assert_closed(&mut app);
    }

    #[test]
    fn a_press_beside_the_menu_only_puts_it_away() {
        let entries = installed("menu-outside");
        let mut app = start(&entries);
        open_menu(&mut app, 0);
        app.ui().take_app_icon_requests();
        let other = laid_out_icons(&mut app)[1].center();
        app.pointer_down(other.x, other.y)
            .pointer_up(other.x, other.y);
        assert_closed(&mut app);
    }

    #[test]
    fn an_app_no_desktop_file_describes_cannot_be_kept() {
        let entries = installed("menu-unknown");
        let mut app = start(&entries);
        app.app_windows(windows("org.example.Unknown", 1, true))
            .settle();
        open_menu(&mut app, 2);
        assert!(app.find(row("Keep in Dock")).states.disabled);
        assert_eq!(app.count(role(Role::MenuItem)), 1);
    }
}
