//! The open menu over a layer that catches presses beside it. The menu stands on the dock,
//! centred on its icon and kept on the screen, whatever the height of the surface.

use crownui::{
    ext::{Key, Kind, Listener, NamedKey, NodeId},
    kit::{context_menu, menu_header, menu_item, menu_item_disabled, menu_separator},
    prelude::{
        AnyView, Cx, Element, Listeners, Runtime, Semantic, Size, Styled, View, bind, scroll_view,
        vstack,
    },
};

use super::{DockMenu, close, entries::MenuEntry, run};
use crate::dock::state::Dock;

/// Space between the menu and the dock, and between the menu and the screen's edges.
const MENU_GAP: f32 = 8.0;

/// Long action names are cut off at this width.
pub const MENU_MAX_WIDTH: f32 = 360.0;

pub struct MenuLayerKind {
    dock: Dock,
    menu: DockMenu,
}

impl Kind for MenuLayerKind {
    const NAME: &'static str = "dock_menu_layer";

    fn mount(self, cx: &mut Cx, node: NodeId) {
        let Self { dock, menu } = self;
        let foot = dock.metrics.lift(1.0) + dock.metrics.pill_height() + MENU_GAP;
        let rows = scroll_view(vstack(rows(dock, &menu)).items_stretch());
        let room = move |runtime: &mut Runtime| {
            (dock.surface.get(runtime).height - foot - MENU_GAP).max(0.0)
        };
        let size = cx.signal(Size::ZERO);
        let left = move |runtime: &mut Runtime| {
            let screen = dock.surface.get(runtime).width;
            menu_left(menu.anchor_x, size.get(runtime).width, screen)
        };
        let panel = cx.build(
            context_menu(rows)
                .max_h(bind(room))
                .max_w(MENU_MAX_WIDTH)
                .absolute()
                .bottom(foot)
                .left(bind(left))
                .label(menu.title)
                .focusable(false)
                .on_click(move |cx, _| close(cx, dock))
                .on_key_down(move |cx, event| {
                    if event.key == Key::Named(NamedKey::Escape) {
                        event.prevent_default();
                        close(cx, dock);
                    }
                }),
        );
        let measured = cx.observe_size(panel);
        cx.effect(move |runtime| {
            let measured = measured.get(runtime);
            size.set(runtime, measured);
        });
        cx.add_listener(
            node,
            Listener::PointerDown(Box::new(move |cx, _| close(cx, dock))),
        );
        cx.adopt_children(node, vec![panel]);
        cx.set_modal(panel);
        cx.request_focus(panel);
    }
}

pub fn menu_layer(dock: Dock, menu: DockMenu) -> Element<MenuLayerKind> {
    Element::new(MenuLayerKind { dock, menu })
        .absolute()
        .inset(0.0)
        .pointer_events_auto()
}

fn rows(dock: Dock, menu: &DockMenu) -> Vec<AnyView> {
    let mut rows = vec![menu_header(menu.title.clone()).boxed()];
    for (index, section) in menu.sections.iter().enumerate() {
        if index > 0 {
            rows.push(menu_separator().boxed());
        }
        rows.extend(section.iter().map(|entry| row(dock, entry)));
    }
    rows
}

fn row(dock: Dock, entry: &MenuEntry) -> AnyView {
    match entry.command.clone() {
        Some(command) => menu_item(entry.label.clone())
            .on_click(move |cx, _| run(cx, dock, &command))
            .boxed(),
        None => menu_item_disabled(entry.label.clone()).boxed(),
    }
}

/// The left edge of a menu `width` wide, centred on `anchor` as far as the screen allows.
fn menu_left(anchor: f32, width: f32, screen: f32) -> f32 {
    (anchor - width / 2.0)
        .min(screen - width - MENU_GAP)
        .max(MENU_GAP)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_is_centred_on_its_icon_and_stays_on_the_screen() {
        assert_eq!(menu_left(500.0, 200.0, 1000.0), 400.0);
        assert_eq!(menu_left(30.0, 200.0, 1000.0), MENU_GAP);
        assert_eq!(menu_left(980.0, 200.0, 1000.0), 1000.0 - 200.0 - MENU_GAP);
    }

    #[test]
    fn a_menu_wider_than_the_screen_starts_at_its_edge() {
        assert_eq!(menu_left(100.0, 400.0, 300.0), MENU_GAP);
    }
}
