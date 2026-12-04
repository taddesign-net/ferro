//! The app's fonts and type scale (`brand/README.md`, Type and grid): one UI face (Noto Sans)
//! in a regular and a semibold weight, one monospaced face, six sizes.
//!
//! Every label picks a role here; no panel writes its own font size.

use eframe::egui::{FontData, FontDefinitions, FontFamily, FontId, RichText, TextStyle};
use std::collections::BTreeMap;
use std::sync::Arc;

/// Name of the regular UI face in the font definitions.
pub const UI_REGULAR: &str = "ferro-ui";
/// Name of the semibold UI face; also the name of its font family.
pub const UI_SEMIBOLD: &str = "ferro-ui-semibold";
/// Name of the monospaced face.
pub const UI_MONO: &str = "ferro-ui-mono";

/// Captions: Ribbon group names, status bar, badges, secondary hints (points).
pub const CAPTION: f32 = 11.0;
/// Body text: labels, buttons, tabs, tree rows, fields, menus (points).
pub const BODY: f32 = 12.0;
/// Panel section headings, semibold (points).
pub const HEADING: f32 = 13.0;
/// Dialog and page titles, semibold (points).
pub const TITLE: f32 = 16.0;
/// The Start screen's display line, semibold (points).
pub const DISPLAY: f32 = 26.0;
/// Monospaced text: logs, the command line, shortcuts (points).
pub const MONO: f32 = 11.5;

const REGULAR_TTF: &[u8] = include_bytes!("../../assets/fonts/NotoSans-Regular.ttf");
const SEMIBOLD_TTF: &[u8] = include_bytes!("../../assets/fonts/NotoSans-SemiBold.ttf");
const MONO_TTF: &[u8] = include_bytes!("../../assets/fonts/NotoSansMono-Regular.ttf");

/// The semibold UI family.
pub fn semibold_family() -> FontFamily {
    FontFamily::Name(UI_SEMIBOLD.into())
}

/// Caption font.
pub fn caption() -> FontId {
    FontId::proportional(CAPTION)
}

/// Body font.
pub fn body() -> FontId {
    FontId::proportional(BODY)
}

/// Body size in the semibold weight: selected tabs, emphasised values.
pub fn strong() -> FontId {
    FontId::new(BODY, semibold_family())
}

/// Caption size in the semibold weight: small section labels.
pub fn caption_strong() -> FontId {
    FontId::new(CAPTION, semibold_family())
}

/// Panel section heading font.
pub fn heading() -> FontId {
    FontId::new(HEADING, semibold_family())
}

/// Dialog and page title font.
pub fn title() -> FontId {
    FontId::new(TITLE, semibold_family())
}

/// Start screen display font.
pub fn display() -> FontId {
    FontId::new(DISPLAY, semibold_family())
}

/// Monospaced font.
pub fn mono() -> FontId {
    FontId::monospace(MONO)
}

/// `text` as a dialog or page title.
pub fn title_text(text: impl Into<String>) -> RichText {
    RichText::new(text).font(title())
}

/// `text` in the semibold body weight.
pub fn strong_text(text: impl Into<String>) -> RichText {
    RichText::new(text).font(strong())
}

/// `text` as a weak caption.
pub fn caption_text(text: impl Into<String>) -> RichText {
    RichText::new(text).font(caption()).weak()
}

/// egui's default fonts with the Ferro faces first: Noto Sans for the
/// proportional family, Noto Sans Mono for the monospaced one, and a
/// semibold family that falls back to the same chain.
pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    for (name, bytes) in [
        (UI_REGULAR, REGULAR_TTF),
        (UI_SEMIBOLD, SEMIBOLD_TTF),
        (UI_MONO, MONO_TTF),
    ] {
        f.font_data
            .insert(name.to_owned(), Arc::new(FontData::from_static(bytes)));
    }
    let fallback = f
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut prop = vec![UI_REGULAR.to_owned()];
    prop.extend(fallback.iter().cloned());
    let mut semi = vec![UI_SEMIBOLD.to_owned(), UI_REGULAR.to_owned()];
    semi.extend(fallback);
    let mut mono = vec![UI_MONO.to_owned()];
    mono.extend(
        f.families
            .get(&FontFamily::Monospace)
            .cloned()
            .unwrap_or_default(),
    );
    f.families.insert(FontFamily::Proportional, prop);
    f.families.insert(semibold_family(), semi);
    f.families.insert(FontFamily::Monospace, mono);
    f
}

/// egui's text styles on the scale: `Small` is a caption, `Heading` a
/// title.
pub fn text_styles() -> BTreeMap<TextStyle, FontId> {
    BTreeMap::from([
        (TextStyle::Small, caption()),
        (TextStyle::Body, body()),
        (TextStyle::Button, body()),
        (TextStyle::Monospace, mono()),
        (TextStyle::Heading, title()),
    ])
}
