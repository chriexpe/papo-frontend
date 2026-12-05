//! The call's layout dropdowns (`docs/design.md` §17.2, §17.3, §17.7): the stage's and the
//! viewer's layout ⌄, a tile's ⌄ (for that tile), and the pill's layout picker (the layouts,
//! where a pick shows the call here, then Picture in picture and Hide the call); and what a pick
//! does, saved on this device (`call_layouts`).
//!
//! Owns the dropdowns and their picks; the layouts' rules are `call_arrangement`'s, which stage
//! is drawn `call_stage_view`'s.

use rune::Tx;

use super::Shell;
use crate::call_arrangement::CallLayout;
use crate::call_layouts::LayoutSurface;
use crate::call_presentation::Elsewhere;
use crate::call_spotlight::TileKey;
use crate::menu::{Entry, MenuAction, MenuItem, OpenMenu, Placement};
use crate::strings;

/// The stage's layouts, in their dropdowns' order.
const STAGE_LAYOUTS: [CallLayout; 4] = [
    CallLayout::Automatic,
    CallLayout::Grid,
    CallLayout::Beside,
    CallLayout::Below,
];

impl Shell {
    /// The layout button: its dropdown under `trigger`, for `surface`; from a tile (`tile`),
    /// the choice spotlights it.
    pub(crate) fn open_call_layout(
        &mut self,
        surface: LayoutSurface,
        tile: Option<TileKey>,
        trigger: String,
        tx: &mut Tx,
    ) {
        let items = self.layout_items(surface, tile);
        self.open_call_menu(items, trigger, tx);
    }

    /// The pill's layout picker (Christian, 2026-12-02): the stage's layouts, where picking one
    /// shows the call here in it (ticked while it shows here); then Picture in picture (the
    /// floating video, ticked while it floats; only while someone's video is on); then Hide the
    /// call, while it shows here.
    pub(crate) fn open_call_view_menu(&mut self, trigger: String, tx: &mut Tx) {
        let elsewhere = self.calls.presentation.elsewhere();
        let video = self.call_pill().is_some_and(
            |pill| matches!(pill, crate::call::pill::Pill::Call(call) if call.video_available),
        );
        let chosen = self.calls.layouts.get(LayoutSurface::Stage);
        let mut items: Vec<Entry> = STAGE_LAYOUTS
            .iter()
            .map(|&layout| {
                Entry::Item(
                    MenuItem::plain(
                        &format!("call-layout-{}", layout.name()),
                        strings::call_layout_name(layout),
                        MenuAction::CallHereLayout(layout),
                        false,
                    )
                    .with_icon(layout_icon(layout))
                    .with_radio(elsewhere == Elsewhere::Here && layout == chosen),
                )
            })
            .collect();
        let floating = elsewhere == Elsewhere::Video;
        if video || floating {
            items.push(Entry::Divider);
            items.push(Entry::Item(
                MenuItem::plain(
                    "call-view-video",
                    strings::call_picture_in_picture(),
                    MenuAction::CallPlace(if floating {
                        Elsewhere::Pill
                    } else {
                        Elsewhere::Video
                    }),
                    false,
                )
                .with_icon(&crate::icons::PIP)
                .with_radio(floating),
            ));
        }
        if elsewhere == Elsewhere::Here {
            items.push(Entry::Divider);
            items.push(Entry::Item(MenuItem::plain(
                "call-view-hide",
                strings::call_hide_here(),
                MenuAction::CallPlace(Elsewhere::Pill),
                false,
            )));
        }
        self.open_call_menu(items, trigger, tx);
    }

    /// A layout picked from the pill's picker: chosen for the stage, and the call shown here in
    /// it.
    fn call_here_layout_chosen(&mut self, layout: CallLayout, tx: &mut Tx) {
        self.calls.presentation.show(Elsewhere::Here);
        self.call_layout_chosen(LayoutSurface::Stage, layout, None, tx);
    }

    /// A call layout or place picked from a dropdown.
    pub(super) fn call_view_picked(&mut self, action: &MenuAction, tx: &mut Tx) {
        match action {
            MenuAction::CallPlace(place) => self.call_place_chosen(*place),
            MenuAction::CallHereLayout(layout) => self.call_here_layout_chosen(*layout, tx),
            MenuAction::CallLayout {
                surface,
                layout,
                tile,
            } => self.call_layout_chosen(*surface, *layout, *tile, tx),
            _ => {}
        }
    }

    /// A place picked from the view dropdown.
    fn call_place_chosen(&mut self, place: Elsewhere) {
        self.calls.presentation.show(place);
        self.follow_call_videos();
    }

    fn open_call_menu(&mut self, items: Vec<Entry>, trigger: String, tx: &mut Tx) {
        self.nav.menu = Some(OpenMenu::with_entries(
            Placement::Below(trigger.clone()),
            trigger,
            items,
            crate::design::DEVICE_MENU_WIDTH_PT,
        ));
        tx.focus(crate::menu::MENU_KEY, true);
    }

    /// `surface`'s layouts, the current one ticked.
    fn layout_items(&self, surface: LayoutSurface, tile: Option<TileKey>) -> Vec<Entry> {
        let current = match surface {
            LayoutSurface::Stage => self.calls.layouts.get(surface),
            LayoutSurface::Viewer => self
                .calls
                .presentation
                .viewer()
                .map_or(self.calls.layouts.get(surface), |viewer| viewer.layout),
        };
        let choices: &[CallLayout] = match surface {
            LayoutSurface::Stage => &STAGE_LAYOUTS,
            LayoutSurface::Viewer => &[
                CallLayout::Automatic,
                CallLayout::Grid,
                CallLayout::Beside,
                CallLayout::Below,
                CallLayout::Alone,
            ],
        };
        choices
            .iter()
            .map(|&layout| {
                Entry::Item(
                    MenuItem::plain(
                        &format!("call-layout-{}", layout.name()),
                        strings::call_layout_name(layout),
                        MenuAction::CallLayout {
                            surface,
                            layout,
                            tile,
                        },
                        false,
                    )
                    .with_icon(layout_icon(layout))
                    .with_radio(layout == current),
                )
            })
            .collect()
    }

    /// A layout picked from a dropdown: saved for `surface` on this device and shown now; from a
    /// tile, that tile is spotlit; the Grid puts everyone back.
    fn call_layout_chosen(
        &mut self,
        surface: LayoutSurface,
        layout: CallLayout,
        tile: Option<TileKey>,
        tx: &mut Tx,
    ) {
        let grid = layout == CallLayout::Grid;
        match surface {
            LayoutSurface::Viewer => {
                // A spotlight layout with no picture takes the featured one.
                let shown = self
                    .calls
                    .presentation
                    .viewer()
                    .and_then(|viewer| viewer.tile);
                let tile = tile.or(shown).or_else(|| self.featured_tile());
                if grid {
                    self.calls.presentation.view(None);
                } else if let Some(tile) = tile {
                    self.calls.presentation.view(Some(tile));
                }
                // `view` turns a Grid into Automatic; the choice stands.
                self.calls.presentation.viewer_layout(layout);
            }
            LayoutSurface::Stage if grid => self.calls.spotlight.everyone(),
            LayoutSurface::Stage => {
                match tile {
                    Some(tile) => self.calls.spotlight.spotlight(tile),
                    // A spotlight layout: the featured picture takes the stage again.
                    None => self.calls.spotlight.feature_again(),
                }
            }
        }
        if let Some(write) = self.calls.layouts.choose(surface, layout) {
            self.write_call_layouts(write, tx);
        }
        self.follow_call_videos();
        self.schedule_call_wake(tx);
    }

    fn write_call_layouts(&mut self, write: crate::device_settings::Write, tx: &mut Tx) {
        self.run_write(
            write,
            |shell, ok, tx| {
                if let Some(next) = shell.calls.layouts.written(ok) {
                    shell.write_call_layouts(next, tx);
                }
            },
            tx,
        );
    }
}

/// A layout's icon, on its button and in the dropdown.
pub(crate) fn layout_icon(layout: CallLayout) -> &'static rune::Icon {
    use crate::icons::{GRID, LAYOUT_ALONE, LAYOUT_AUTO, LAYOUT_BELOW, LAYOUT_BESIDE};
    match layout {
        CallLayout::Automatic => &LAYOUT_AUTO,
        CallLayout::Grid => &GRID,
        CallLayout::Beside => &LAYOUT_BESIDE,
        CallLayout::Below => &LAYOUT_BELOW,
        CallLayout::Alone => &LAYOUT_ALONE,
    }
}
