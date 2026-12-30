//! `dock.ron` and the desktop's theme as they are edited: by the settings app, by hand, or by
//! another dock.

use crownconfig::{SectionWatch, ThemeSettings};
use crownui::{
    kit::{Theme, apply_motion_profile},
    prelude::Cx,
};

use super::{presence, state::Dock};
use crate::settings::{DockSettings, Metrics};

pub fn follow(cx: &mut Cx, dock: Dock, settings: DockSettings, theme: ThemeSettings) {
    follow_edits(
        cx,
        crownconfig::watch_section(DockSettings::SECTION, settings),
        move |cx, settings| apply(cx, dock, settings),
    );
    let watch = ThemeSettings::watch();
    let current = watch.current();
    if current != theme {
        apply_motion_profile(cx, current.appearance.animations);
        retint(cx, dock, &current);
    }
    follow_edits(cx, watch, move |cx, settings| {
        apply_motion_profile(cx, settings.appearance.animations);
        retint(cx, dock, &settings);
    });
}

fn follow_edits<T: Clone + Send + Sync + 'static>(
    cx: &mut Cx,
    mut watch: SectionWatch<T>,
    apply: impl Fn(&mut Cx, T) + 'static,
) {
    let edited = async move {
        let settings = watch.changed().await;
        (watch, settings)
    };
    cx.spawn(edited, move |cx, (watch, settings)| {
        apply(cx, settings);
        follow_edits(cx, watch, apply);
    });
}

fn retint(cx: &mut Cx, dock: Dock, settings: &ThemeSettings) {
    let theme = Theme::from_settings(settings);
    if dock.theme.with(cx, |current| *current != theme) {
        dock.theme.set(cx, theme);
    }
}

fn apply(cx: &mut Cx, dock: Dock, settings: DockSettings) {
    let reshaped = dock.settings.with(cx, |current| {
        Metrics::new(&settings) != dock.metrics
            || settings.layer != current.layer
            || settings.autohide != current.autohide
    });
    if reshaped {
        log::info!("dock.ron reshapes the dock; restart crowndock to apply it fully");
    }
    dock.settings.set(cx, settings);
    dock.refresh(cx);
    presence::changed(cx, dock);
}
