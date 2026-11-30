//! The colour tokens (`docs/design.md` §4): the four themes' neutral
//! lightnesses, the accent, feedback, presence and search colours, and the
//! mixes built from them, authored in OKLCH and converted to Rune colours
//! here, with the WCAG contrast the floors are tested with. Highlights are
//! fitted to their floors by `floors`.
//!
//! The neutrals take the user's background colour (`background`); grain is
//! drawn over the surfaces, not mixed into them.

use rune::color::srgb_decode;
use rune::{Color, oklch};

use super::CodeInk;
use super::background::{Accent, Background, BackgroundColour, ChromeFill};
use super::floors::{self, Text, highlight, in_gamut};
use super::theme::Theme;

/// Every accent's OKLCH chroma.
const ACCENT_CHROMA: f32 = 0.18;
/// The opacity of the accent behind selected text.
const TEXT_SELECTION_ALPHA: f32 = 0.3;
/// A link's OKLCH chroma; it takes the accent's hue.
const LINK_CHROMA: f32 = 0.15;
/// The mention red's OKLCH hue in degrees (`docs/design.md` §4).
const MENTION_HUE_DEGREES: f32 = 25.0;
/// The mention red's OKLCH chroma, as the mock draws it.
const MENTION_CHROMA: f32 = 0.20;
/// The danger colour's OKLCH hue in degrees: the mention red's.
const DANGER_HUE_DEGREES: f32 = 25.0;
/// The success colour's OKLCH hue in degrees: the online green's.
const SUCCESS_HUE_DEGREES: f32 = 150.0;
/// The danger colour's OKLCH chroma: washed out, not vivid.
const DANGER_CHROMA: f32 = 0.11;
/// The success colour's OKLCH chroma.
const SUCCESS_CHROMA: f32 = 0.09;
/// The warning colour's OKLCH chroma; its hue moves with the theme.
const WARNING_CHROMA: f32 = 0.09;
/// The mention highlight's default OKLCH hue in degrees: amber
/// (`docs/design.md` §4); Settings › Conversations › Message highlights
/// changes it.
pub(crate) const MENTION_HIGHLIGHT_HUE_DEGREES: f32 = 75.0;
/// The reply highlight's default OKLCH hue in degrees: teal (§4). The
/// highlight is drawn once the backend says which replies ping (B-006);
/// its hue is the user's already.
pub(crate) const REPLY_HIGHLIGHT_HUE_DEGREES: f32 = 196.0;
/// Available's OKLCH hue, chroma, and lightness on dark and light themes
/// (§4, Other colours added for D5).
pub(super) const PRESENCE_ONLINE: Oklch = Oklch {
    hue_degrees: 150.0,
    chroma: 0.17,
    dark: 0.72,
    light: 0.57,
};
/// Away's OKLCH hue, chroma and lightnesses; a search match's underline
/// takes the same.
pub(super) const PRESENCE_AWAY: Oklch = Oklch {
    hue_degrees: 82.0,
    chroma: 0.15,
    dark: 0.78,
    light: 0.59,
};
/// The opacity of the black that dims the app behind a popup.
const SCRIM_ALPHA: f32 = 0.5;
/// The opacity of a popup's black shadow.
const POPUP_SHADOW_ALPHA: f32 = 0.45;
/// How far a light theme's settings tile moves from the pill towards
/// `text.primary`, in linear light as the mock does (§8, Open). On dark
/// themes nothing lighter than the pill keeps 13:1, so the tile is the pill
/// and the panel behind it the sidebar (Christian, 2026-11-23).
const LIGHT_TILE_SHARE: f32 = 0.035;
/// `accent.soft`'s share of the accent, mixed into `surface.content` in
/// OKLab: 20 % on dark themes, 12 % on light ones (§4). The link is fitted
/// to it, not the other way round.
const ACCENT_SOFT_SHARE: (f32, f32) = (0.20, 0.12);
/// The accent's share of `surface.selected`, mixed in OKLab: 10 % on dark
/// themes, 9 % on light ones (§4), a target `floors` gives way from.
const SELECTED_SHARE: (f32, f32) = (0.10, 0.09);
/// The accent's share of `surface.pill.selected`, mixed into the pill in
/// OKLab: 14 % on dark themes, 12 % on light ones (Christian, 2026-11-28:
/// a little stronger than the pane's selected row).
const PILL_SELECTED_SHARE: (f32, f32) = (0.14, 0.12);
/// A link's target OKLCH lightness on dark and light themes; `floors`
/// moves it where a surface it sits on needs more (Teal and Green, which
/// read brighter, come out darker on light themes).
const LINK_LIGHTNESS: (f32, f32) = (0.76, 0.50);
/// OLED's sidebar is black, where the mix shows nothing (1.01:1), so its
/// selected row mixes into this lightness instead: the result sits at
/// `surface.hover`'s lightness with the accent's tint, as Graphite's does
/// (Christian, 2026-11-23: 1.15:1 against the pane).
const OLED_SELECTED_BASE_LIGHTNESS: f32 = 0.139;

/// A colour authored as an OKLCH hue and chroma, at one lightness on dark
/// themes and another on light ones.
pub(super) struct Oklch {
    pub(super) hue_degrees: f32,
    pub(super) chroma: f32,
    pub(super) dark: f32,
    pub(super) light: f32,
}

impl Oklch {
    /// The colour at the theme's lightness. Where sRGB cannot hold the
    /// chroma there (Available's 0.17 at L 0.57 holds 0.158), only the
    /// chroma is lowered, as §4's highlights do, so the lightness the
    /// contrast rests on stays as authored.
    fn on(&self, dark: bool) -> Color {
        let lightness = if dark { self.dark } else { self.light };
        let chroma = in_gamut(lightness, self.chroma, self.hue_degrees);
        oklch(lightness, chroma, self.hue_degrees)
    }
}

/// A theme's colours, ready to draw with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Palette {
    /// The server rail: `rail_fill`'s first colour, the one contrast is
    /// measured on.
    pub(crate) surface_rail: Color,
    /// The channel list: `sidebar_fill`'s first colour.
    pub(crate) surface_sidebar: Color,
    /// What the rail is filled with: a gradient with two or three
    /// background colours.
    pub(crate) rail_fill: ChromeFill,
    /// What the channel and DM lists are filled with.
    pub(crate) sidebar_fill: ChromeFill,
    /// A settings row's tile (§8): the pill, on light themes a step
    /// towards the text.
    pub(crate) surface_tile: Color,
    /// The settings panel behind the tiles: the sidebar on dark themes,
    /// the pill on light ones.
    pub(crate) surface_panel: Color,
    /// A row under the pointer.
    pub(crate) surface_hover: Color,
    /// A row or button under the pointer or the keyboard on a pill, a menu
    /// or a panel grown from one: a visible step from `surface.pill` (the
    /// pane's `surface.hover` sits within 0.005 of Graphite's pill).
    pub(crate) surface_pill_hover: Color,
    /// The chosen or opened row in a list on a pill (the @ and : pickers,
    /// Ctrl+K, search suggestions and hits, New message, pins) and an open
    /// pill button: the accent mixed into the pill.
    pub(crate) surface_pill_selected: Color,
    /// The selected channel: the accent mixed into the sidebar.
    pub(crate) surface_selected: Color,
    /// The message list.
    pub(crate) surface_content: Color,
    /// Floating pills: the header pills and the composer.
    pub(crate) surface_pill: Color,
    /// Code blocks, and the inside of a form field.
    pub(crate) surface_code: Color,
    /// Pane edges and dividers; a popup's outline.
    pub(crate) line_subtle: Color,
    /// Emphasised edges: a form field's outline.
    pub(crate) line_strong: Color,
    /// A pill's outline.
    pub(crate) line_pill: Color,
    /// Message text, names, unread channels.
    pub(crate) text_primary: Color,
    /// Read channels, reactions, field labels, secondary links.
    pub(crate) text_secondary: Color,
    /// Timestamps, labels, placeholders.
    pub(crate) text_muted: Color,
    /// The accent: the caret, the primary button, a focused field's outline.
    pub(crate) accent: Color,
    /// Text drawn on the accent: black or white, whichever contrasts more.
    pub(crate) accent_on: Color,
    /// Selected text's highlight: the accent, translucent.
    pub(crate) text_selection: Color,
    /// Links: the accent's hue, lighter on dark themes.
    pub(crate) link: Color,
    /// Errors: a feedback line, an invalid field's outline, a button that
    /// destroys something.
    pub(crate) danger: Color,
    /// Text drawn on the danger colour: black or white, whichever contrasts
    /// more.
    pub(crate) danger_on: Color,
    /// Warnings: a feedback line that lets the person go on.
    pub(crate) warning: Color,
    /// Success: a met requirement.
    pub(crate) success: Color,
    /// Mentions of you: the badges' count pill.
    pub(crate) mention: Color,
    /// The count drawn on the mention colour: white, by Christian's choice
    /// (`docs/design.md` §3, Badges), held to 3:1.
    pub(crate) mention_on: Color,
    /// A mention's chip, behind its text in the link colour: the accent
    /// mixed into `surface.content` in OKLab, 20 % dark and 10 % light.
    pub(crate) accent_soft: Color,
    /// `highlight.mention`: the background of a message that mentions you,
    /// with no bar beside it (§4, Highlights: the rule at the mention hue).
    pub(crate) highlight_mention: Color,
    /// Keyboard focus: a 1.5 pt solid ring, the accent eased toward the
    /// surfaces as far as 3:1 allows (`floors::focus_ring`).
    pub(crate) focus_ring: Color,
    /// Presence marks (§10, Presence): Available, Away, Busy (the badge
    /// red) and Offline (`text.muted`). Drawn from D5b (members pane,
    /// profile card); until then only the contrast tests read them.
    pub(crate) presence_online: Color,
    pub(crate) presence_away: Color,
    pub(crate) presence_busy: Color,
    pub(crate) presence_offline: Color,
    /// `call.speaking` (§17): talking rings on the stage, the sidebar and the call pill;
    /// `presence.online`'s values.
    pub(crate) call_speaking: Color,
    /// The 2 pt underline under a matched word in search results. Drawn
    /// from D5c (search); until then only the contrast tests read it.
    pub(crate) search_match: Color,
    /// Highlighted code's token colours.
    pub(crate) code: CodeInk,
    /// What dims the app behind a popup.
    pub(crate) scrim: Color,
    /// A popup's shadow.
    pub(crate) popup_shadow: Color,
}

impl Palette {
    /// `theme` with the default accent and background colour.
    #[cfg(test)]
    pub(crate) fn new(theme: Theme) -> Palette {
        Palette::with(
            theme,
            Accent::default(),
            &Background::default(),
            MENTION_HIGHLIGHT_HUE_DEGREES,
        )
    }

    /// `theme` with the user's `accent`, `background` and mention
    /// highlight hue: the design's values as targets, each fitted to its
    /// floors (`floors`).
    pub(crate) fn with(
        theme: Theme,
        accent: Accent,
        background: &Background,
        mention_hue_degrees: f32,
    ) -> Palette {
        let lightness = theme.lightness();
        let dark = theme.is_dark();
        let pick = |pair: (f32, f32)| if dark { pair.0 } else { pair.1 };
        let accent_choice = accent;
        let accent_hue = accent.hue_degrees();
        let accent = oklch(pick((0.70, 0.555)), ACCENT_CHROMA, accent_hue);
        let danger = oklch(pick((0.74, 0.52)), DANGER_CHROMA, DANGER_HUE_DEGREES);
        let mention = oklch(pick((0.66, 0.60)), MENTION_CHROMA, MENTION_HUE_DEGREES);
        let (warning_lightness, warning_hue) = if dark { (0.82, 80.0) } else { (0.50, 65.0) };
        let textual = |l: f32| background.neutral(l, true);
        let mut text = Text {
            primary: textual(lightness.text_primary),
            secondary: textual(lightness.text_secondary),
            muted: textual(lightness.text_muted),
            // Fitted below, once the surfaces it sits on are known.
            link: oklch(pick(LINK_LIGHTNESS), LINK_CHROMA, accent_hue),
        };
        // A surface text sits on: the tint, as much of it as the text allows.
        let surface_with = |colour: Option<BackgroundColour>, l: f32| {
            let (chroma, hue) = background.tint(colour, l, false);
            floors::tinted_surface(l, chroma, hue, &text)
        };
        let surface = |l: f32| surface_with(background.first(), l);
        let neutral = |l: f32| background.neutral(l, false);
        let rail_fill = ChromeFill::new(background, |colour| {
            surface_with(colour, lightness.surface_rail)
        });
        let sidebar_fill = ChromeFill::new(background, |colour| {
            surface_with(colour, lightness.surface_sidebar)
        });
        let sidebar = sidebar_fill.first();
        let content = surface(lightness.surface_content);
        let code = surface(lightness.surface_code);
        let pill = surface(lightness.surface_pill);
        let hover = surface(lightness.surface_hover);
        let pill_hover = surface(lightness.surface_pill_hover);
        let selected = selected_row(theme, sidebar, background, accent, &text);
        let (surface_tile, surface_panel) = if dark {
            (pill, sidebar)
        } else {
            let tile = mix_linear(pill, text.primary, LIGHT_TILE_SHARE);
            (floors::readable_background(tile, dark, &text), pill)
        };
        let pill_selected = pill_selected(pill, pill_hover, accent, dark, &text);
        let accent_soft = mix_oklab(content, accent, pick(ACCENT_SOFT_SHARE));
        text.link = floors::link(
            pick(LINK_LIGHTNESS),
            LINK_CHROMA,
            accent_hue,
            dark,
            &[content, pill, hover, sidebar, code, selected, accent_soft],
        );
        let mut palette = Palette {
            surface_rail: rail_fill.first(),
            surface_sidebar: sidebar,
            rail_fill,
            sidebar_fill,
            surface_tile,
            surface_panel,
            surface_hover: hover,
            surface_pill_hover: pill_hover,
            surface_pill_selected: pill_selected,
            surface_selected: selected,
            surface_content: content,
            surface_pill: pill,
            surface_code: code,
            line_subtle: neutral(lightness.line_subtle),
            line_strong: neutral(lightness.line_strong),
            line_pill: neutral(lightness.line_pill),
            text_primary: text.primary,
            text_secondary: text.secondary,
            text_muted: text.muted,
            accent,
            accent_on: text_on(accent),
            text_selection: accent.alpha(TEXT_SELECTION_ALPHA),
            link: text.link,
            danger,
            danger_on: text_on(danger),
            warning: oklch(warning_lightness, WARNING_CHROMA, warning_hue),
            success: oklch(pick((0.76, 0.50)), SUCCESS_CHROMA, SUCCESS_HUE_DEGREES),
            mention,
            mention_on: Color::WHITE,
            accent_soft,
            highlight_mention: highlight(theme, mention_hue_degrees, &text),
            focus_ring: accent, // fitted below, on the surfaces it is drawn on
            presence_online: PRESENCE_ONLINE.on(dark),
            presence_away: PRESENCE_AWAY.on(dark),
            presence_busy: mention,
            presence_offline: text.muted,
            call_speaking: PRESENCE_ONLINE.on(dark),
            search_match: PRESENCE_AWAY.on(dark),
            code: CodeInk::new(dark, code, accent_choice),
            scrim: Color::BLACK.alpha(SCRIM_ALPHA),
            popup_shadow: Color::BLACK.alpha(POPUP_SHADOW_ALPHA),
        };
        palette.focus_ring = floors::focus_ring(&palette);
        palette
    }
}

/// `surface.selected`: the accent mixed into the sidebar (OLED's from a
/// lifted black, so it shows on the black sidebar), held to the text floors.
fn selected_row(
    theme: Theme,
    sidebar: Color,
    background: &Background,
    accent: Color,
    text: &Text,
) -> Color {
    let dark = theme.is_dark();
    let base = match theme {
        Theme::Oled => background.neutral(OLED_SELECTED_BASE_LIGHTNESS, false),
        _ => sidebar,
    };
    let share = if dark {
        SELECTED_SHARE.0
    } else {
        SELECTED_SHARE.1
    };
    floors::readable_background(mix_oklab(base, accent, share), dark, text)
}

/// `surface.pill.selected`: the pill hover's step with the accent's tint.
/// A mix alone keeps the pill's lightness on a dark theme's pill, which
/// already sits at the text's ceiling, so only its hue would show.
fn pill_selected(pill: Color, pill_hover: Color, accent: Color, dark: bool, text: &Text) -> Color {
    let share = if dark {
        PILL_SELECTED_SHARE.0
    } else {
        PILL_SELECTED_SHARE.1
    };
    let tint = mix_oklab(pill, accent, share);
    floors::readable_background(at_lightness_of(tint, pill_hover), dark, text)
}

/// `tint`'s hue and chroma at `step`'s lightness (the chroma as far as sRGB
/// shows it there).
fn at_lightness_of(tint: Color, step: Color) -> Color {
    let [_, a, b, _] = tint.to_oklab();
    let (chroma, hue_degrees) = (a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0));
    let lightness = step.to_oklab()[0];
    oklch(
        lightness,
        in_gamut(lightness, chroma, hue_degrees),
        hue_degrees,
    )
}

/// `share` of the way from `base` to `tint`, in `OKLab`, so the mix keeps
/// close to the base's perceived lightness and the text on it stays
/// readable.
fn mix_oklab(base: Color, tint: Color, share: f32) -> Color {
    let (from, to) = (base.to_oklab(), tint.to_oklab());
    let mut mixed = [0.0; 4];
    for (channel, (a, b)) in mixed.iter_mut().zip(from.iter().zip(to.iter())) {
        *channel = a + (b - a) * share;
    }
    Color::from_oklab(mixed)
}

/// `share` of the way from `base` to `tint` in linear light.
fn mix_linear(base: Color, tint: Color, share: f32) -> Color {
    Color {
        r: base.r + (tint.r - base.r) * share,
        g: base.g + (tint.g - base.g) * share,
        b: base.b + (tint.b - base.b) * share,
        a: base.a,
    }
}

/// Black or white, whichever contrasts more with `background`.
fn text_on(background: Color) -> Color {
    let (black, white) = (Color::BLACK, Color::WHITE);
    if contrast(black, background) >= contrast(white, background) {
        black
    } else {
        white
    }
}

/// WCAG 2 contrast ratio. Rune colours are linear sRGB, so the relative
/// luminance is a weighted sum of the channels as they are.
pub(crate) fn contrast(a: Color, b: Color) -> f32 {
    let luminance = |c: Color| 0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b;
    let (la, lb) = (luminance(a), luminance(b));
    let (light, dark) = if la > lb { (la, lb) } else { (lb, la) };
    (light + 0.05) / (dark + 0.05)
}

/// A colour given as 8-bit sRGB channels (a server's `#RRGGBB`).
pub(crate) fn srgb8(channels: [u8; 3]) -> Color {
    let [r, g, b] = channels.map(|channel| srgb_decode(f32::from(channel) / 255.0));
    Color { r, g, b, a: 1.0 }
}
