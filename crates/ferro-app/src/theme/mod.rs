//! The app's brand colours (ADR 0011): one [`Theme`] for light mode and
//! one for dark mode, split 60 : 30 : 10.
//!
//! * **60, background:** `bg`, `surface`, `line`, `text` (white or near
//!   black).
//! * **30, primary:** `primary*`, the TaD Sage green: ribbon, tabs, icons,
//!   headings.
//! * **10, accent:** `accent`, rust orange: the primary button, the active
//!   tool, the current selection, the spot in the logo.
//!
//! Error, warning and X / Y / Z axis colours are semantic and stay outside
//! the theme. The source of truth is `brand/tokens.json`; a test keeps the
//! constants here equal to it.

pub mod spacing;
pub mod typography;
mod visuals;

use eframe::egui::{self, Color32};

/// The colours of one mode (light or dark), by role.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Theme {
    /// Viewport, dialogs, text fields (60).
    pub bg: Color32,
    /// Panels, Tool Strip, dock tabs (60).
    pub surface: Color32,
    /// Borders, separators, grid lines (60).
    pub line: Color32,
    /// Body text (60).
    pub text: Color32,
    /// Secondary text, hints, units (60).
    pub text_weak: Color32,
    /// Ribbon, active tab, icons, headings (30).
    pub primary: Color32,
    /// Hover and pressed states of primary items (30).
    pub primary_deep: Color32,
    /// Fill of secondary buttons and icon wells (30).
    pub primary_tint: Color32,
    /// Primary button, active tool, selection (10).
    pub accent: Color32,
    /// Text and icons drawn on `accent`.
    pub on_accent: Color32,
}

/// Light mode: white background.
pub const LIGHT: Theme = Theme {
    bg: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    surface: Color32::from_rgb(0xF4, 0xF6, 0xF5),
    line: Color32::from_rgb(0xDC, 0xE3, 0xE0),
    text: Color32::from_rgb(0x18, 0x20, 0x1D),
    text_weak: Color32::from_rgb(0x5C, 0x6B, 0x66),
    primary: Color32::from_rgb(0x3F, 0x5E, 0x57),
    primary_deep: Color32::from_rgb(0x2C, 0x45, 0x40),
    primary_tint: Color32::from_rgb(0xE3, 0xEC, 0xE9),
    accent: Color32::from_rgb(0xB8, 0x4E, 0x24),
    on_accent: Color32::from_rgb(0xFF, 0xFF, 0xFF),
};

/// Dark mode: near-black background, lighter green and orange so both
/// still read (accent 6.3 : 1 on `bg`).
pub const DARK: Theme = Theme {
    bg: Color32::from_rgb(0x12, 0x16, 0x14),
    surface: Color32::from_rgb(0x1A, 0x20, 0x1E),
    line: Color32::from_rgb(0x2C, 0x35, 0x32),
    text: Color32::from_rgb(0xE6, 0xEC, 0xE9),
    text_weak: Color32::from_rgb(0x95, 0xA5, 0x9F),
    primary: Color32::from_rgb(0x8F, 0xB3, 0xA8),
    primary_deep: Color32::from_rgb(0xA9, 0xC4, 0xBB),
    primary_tint: Color32::from_rgb(0x22, 0x30, 0x2C),
    accent: Color32::from_rgb(0xE9, 0x77, 0x4A),
    on_accent: Color32::from_rgb(0x12, 0x16, 0x14),
};

/// The logo's colours on one ground (see `crate::logo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LogoInks {
    /// Left face of the block.
    pub ink: Color32,
    /// Right face of the block.
    pub deep: Color32,
    /// Top face of the block.
    pub soft: Color32,
    /// Letters cut out of the faces (the ground colour).
    pub cut: Color32,
    /// The rust spot.
    pub accent: Color32,
}

/// Logo on a light ground.
pub const LOGO_LIGHT: LogoInks = LogoInks {
    ink: Color32::from_rgb(0x3F, 0x5E, 0x57),
    deep: Color32::from_rgb(0x2C, 0x45, 0x40),
    soft: Color32::from_rgb(0x8F, 0xAA, 0xA2),
    cut: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    accent: Color32::from_rgb(0xB8, 0x4E, 0x24),
};

/// Logo on a dark ground.
pub const LOGO_DARK: LogoInks = LogoInks {
    ink: Color32::from_rgb(0xA9, 0xC4, 0xBB),
    deep: Color32::from_rgb(0x7E, 0x9C, 0x93),
    soft: Color32::from_rgb(0x4E, 0x6B, 0x64),
    cut: Color32::from_rgb(0x12, 0x16, 0x14),
    accent: Color32::from_rgb(0xE9, 0x77, 0x4A),
};

/// Logo on the green app tile ([`APP_TILE`]).
pub const LOGO_APP: LogoInks = LogoInks {
    ink: Color32::from_rgb(0xF2, 0xF5, 0xF3),
    deep: Color32::from_rgb(0xC9, 0xD8, 0xD3),
    soft: Color32::from_rgb(0x7F, 0x9C, 0x94),
    cut: Color32::from_rgb(0x3F, 0x5E, 0x57),
    accent: Color32::from_rgb(0xE9, 0x77, 0x4A),
};

/// Fill of the app icon tile (TaD Sage, the same in both modes).
pub const APP_TILE: Color32 = Color32::from_rgb(0x3F, 0x5E, 0x57);

/// The colours of Ribbon and Tool Strip icons on one ground (see
/// `crate::ui::icons`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconInks {
    /// Outlines and thin or tiny parts (grey-black).
    pub line: Color32,
    /// Top face of a block (light).
    pub top: Color32,
    /// Left face of a block (mid).
    pub left: Color32,
    /// Right face of a block (dark).
    pub right: Color32,
    /// Created geometry or a snap point (second highlight).
    pub new: Color32,
    /// The modify action (the accent).
    pub modify: Color32,
}

/// Icons on a light ground.
pub const ICON_LIGHT: IconInks = IconInks {
    line: Color32::from_rgb(0x2B, 0x33, 0x30),
    top: Color32::from_rgb(0xDC, 0xE6, 0xE2),
    left: Color32::from_rgb(0x8F, 0xAA, 0xA2),
    right: Color32::from_rgb(0x5E, 0x7C, 0x74),
    new: Color32::from_rgb(0x3F, 0x5E, 0x57),
    modify: Color32::from_rgb(0xB8, 0x4E, 0x24),
};

/// Icons on a dark ground.
pub const ICON_DARK: IconInks = IconInks {
    line: Color32::from_rgb(0xC9, 0xD2, 0xCE),
    top: Color32::from_rgb(0x5E, 0x7C, 0x74),
    left: Color32::from_rgb(0x3F, 0x5E, 0x57),
    right: Color32::from_rgb(0x2C, 0x45, 0x40),
    new: Color32::from_rgb(0x8F, 0xB3, 0xA8),
    modify: Color32::from_rgb(0xE9, 0x77, 0x4A),
};

/// The icon inks for `dark_mode`.
pub fn icon_inks(dark_mode: bool) -> &'static IconInks {
    if dark_mode {
        &ICON_DARK
    } else {
        &ICON_LIGHT
    }
}

/// The theme for `dark_mode`.
pub fn for_mode(dark_mode: bool) -> &'static Theme {
    if dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// The theme `ui` is drawn with.
pub fn of(ui: &egui::Ui) -> &'static Theme {
    for_mode(ui.visuals().dark_mode)
}

/// The theme a painter's context is drawn with (icons, viewport overlays).
pub fn of_painter(painter: &egui::Painter) -> &'static Theme {
    for_mode(painter.ctx().global_style().visuals.dark_mode)
}

/// Give `ctx` the Ferro fonts, type scale, grid and visuals for both light
/// and dark mode and start in light mode (the default, whatever the system
/// setting; dark stays available through `ctx.set_theme`).
pub fn install(ctx: &egui::Context) {
    ctx.set_fonts(typography::fonts());
    ctx.set_visuals_of(egui::Theme::Light, visuals::visuals(&LIGHT, false));
    ctx.set_visuals_of(egui::Theme::Dark, visuals::visuals(&DARK, true));
    ctx.all_styles_mut(|style| {
        style.text_styles = typography::text_styles();
        spacing::apply(style);
    });
    ctx.set_theme(egui::Theme::Light);
}

/// Add `slider` with a rail that shows on the window fill: the rail in the
/// line colour, the part up to the handle in the accent.
pub fn slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) -> egui::Response {
    ui.scope(|ui| {
        // The rail takes the resting button fill, which is the window fill.
        let line = for_mode(ui.visuals().dark_mode).line;
        ui.visuals_mut().widgets.inactive.bg_fill = line;
        ui.spacing_mut().slider_width = spacing::SLIDER_WIDTH;
        ui.add(slider.trailing_fill(true))
    })
    .inner
}

/// A colour button (sRGB 0..1) with a thin outline in the line colour, so
/// a white or panel-coloured swatch still shows.
pub fn colour_button(ui: &mut egui::Ui, rgb: &mut [f32; 3]) -> egui::Response {
    let r = ui.color_edit_button_rgb(rgb);
    ui.painter().rect_stroke(
        r.rect,
        egui::CornerRadius::same(spacing::RADIUS),
        egui::Stroke::new(1.0, of(ui).line),
        egui::StrokeKind::Inside,
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const TOKENS: &str = include_str!("../../../../brand/tokens.json");

    fn hex(c: Color32) -> String {
        format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
    }

    fn theme_fields(t: &Theme) -> Vec<(&'static str, Color32)> {
        vec![
            ("bg", t.bg),
            ("surface", t.surface),
            ("line", t.line),
            ("text", t.text),
            ("text_weak", t.text_weak),
            ("primary", t.primary),
            ("primary_deep", t.primary_deep),
            ("primary_tint", t.primary_tint),
            ("accent", t.accent),
            ("on_accent", t.on_accent),
        ]
    }

    fn logo_fields(l: &LogoInks) -> Vec<(&'static str, Color32)> {
        vec![
            ("ink", l.ink),
            ("deep", l.deep),
            ("soft", l.soft),
            ("cut", l.cut),
            ("accent", l.accent),
        ]
    }

    fn icon_fields(i: &IconInks) -> Vec<(&'static str, Color32)> {
        vec![
            ("line", i.line),
            ("top", i.top),
            ("left", i.left),
            ("right", i.right),
            ("new", i.new),
            ("modify", i.modify),
        ]
    }

    fn check(section: &Value, fields: Vec<(&'static str, Color32)>) {
        let obj = section.as_object().expect("token section");
        let keys: Vec<&str> = fields.iter().map(|(k, _)| *k).collect();
        for (k, c) in &fields {
            assert_eq!(section[*k].as_str(), Some(hex(*c).as_str()), "token {k}");
        }
        for k in obj.keys() {
            assert!(
                keys.contains(&k.as_str()) || k == "tile",
                "token {k} missing in Rust"
            );
        }
    }

    #[test]
    fn constants_match_brand_tokens() {
        let v: Value = serde_json::from_str(TOKENS).expect("brand/tokens.json parses");
        check(&v["light"], theme_fields(&LIGHT));
        check(&v["dark"], theme_fields(&DARK));
        check(&v["logo"]["light"], logo_fields(&LOGO_LIGHT));
        check(&v["logo"]["dark"], logo_fields(&LOGO_DARK));
        check(&v["logo"]["app"], logo_fields(&LOGO_APP));
        check(&v["icon"]["light"], icon_fields(&ICON_LIGHT));
        check(&v["icon"]["dark"], icon_fields(&ICON_DARK));
        assert_eq!(
            v["logo"]["app"]["tile"].as_str(),
            Some(hex(APP_TILE).as_str())
        );
    }

    #[test]
    fn type_scale_and_grid_match_brand_tokens() {
        let v: Value = serde_json::from_str(TOKENS).expect("brand/tokens.json parses");
        let num = |s: &str, k: &str| v[s][k].as_f64().map(|x| x as f32);
        use spacing as sp;
        use typography as ty;
        for (k, x) in [
            ("caption", ty::CAPTION),
            ("body", ty::BODY),
            ("heading", ty::HEADING),
            ("title", ty::TITLE),
            ("display", ty::DISPLAY),
            ("mono", ty::MONO),
        ] {
            assert_eq!(num("type", k), Some(x), "type.{k}");
        }
        for (k, x) in [
            ("grid", sp::GRID),
            ("row", sp::ROW),
            ("tab_bar", sp::TAB_BAR),
            ("status_bar", sp::STATUS_BAR),
            ("gap_x", sp::GAP_X),
            ("gap_y", sp::GAP_Y),
            ("panel_pad", sp::PANEL_PAD),
            ("radius", f32::from(sp::RADIUS)),
            ("radius_popup", f32::from(sp::RADIUS_POPUP)),
        ] {
            assert_eq!(num("space", k), Some(x), "space.{k}");
        }
        // Sizes rise strictly along the scale, so no two roles look alike.
        let scale = [ty::CAPTION, ty::BODY, ty::HEADING, ty::TITLE, ty::DISPLAY];
        assert!(scale.windows(2).all(|w| w[0] < w[1]));
    }

    #[test]
    fn install_sets_fonts_text_styles_and_grid() {
        let ctx = egui::Context::default();
        install(&ctx);
        let style = ctx.global_style();
        assert_eq!(
            style.text_styles.get(&egui::TextStyle::Body),
            Some(&typography::body())
        );
        assert_eq!(
            style.text_styles.get(&egui::TextStyle::Heading),
            Some(&typography::title())
        );
        assert_eq!(style.spacing.interact_size.y, spacing::ROW);
        let fonts = typography::fonts();
        for name in [
            typography::UI_REGULAR,
            typography::UI_SEMIBOLD,
            typography::UI_MONO,
        ] {
            assert!(fonts.font_data.contains_key(name), "{name}");
        }
        assert_eq!(
            fonts.families[&egui::FontFamily::Proportional].first(),
            Some(&typography::UI_REGULAR.to_owned())
        );
        assert!(fonts.families.contains_key(&typography::semibold_family()));
    }

    /// WCAG relative luminance contrast.
    fn contrast(a: Color32, b: Color32) -> f32 {
        fn lum(c: Color32) -> f32 {
            let ch = |x: u8| {
                let x = x as f32 / 255.0;
                if x <= 0.039_28 {
                    x / 12.92
                } else {
                    ((x + 0.055) / 1.055).powf(2.4)
                }
            };
            0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
        }
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }

    #[test]
    fn text_and_accent_are_readable_in_both_modes() {
        for t in [&LIGHT, &DARK] {
            assert!(contrast(t.text, t.bg) >= 7.0);
            assert!(contrast(t.primary, t.bg) >= 4.5);
            assert!(contrast(t.accent, t.bg) >= 4.5, "accent as text on bg");
            assert!(
                contrast(t.on_accent, t.accent) >= 4.5,
                "label on accent button"
            );
            // Weak text stays above the 4.5 floor even on panels.
            assert!(contrast(t.text_weak, t.surface) >= 4.5);
        }
    }

    #[test]
    fn mode_picks_its_theme() {
        assert_eq!(for_mode(false), &LIGHT);
        assert_eq!(for_mode(true), &DARK);
    }

    #[test]
    fn install_sets_both_modes() {
        let ctx = egui::Context::default();
        ctx.set_theme(egui::Theme::Dark);
        install(&ctx);
        assert_eq!(ctx.theme(), egui::Theme::Light, "light is the default");
        assert_eq!(ctx.global_style().visuals.panel_fill, LIGHT.surface);
        ctx.set_theme(egui::Theme::Dark);
        assert_eq!(ctx.global_style().visuals.panel_fill, DARK.surface);
        assert_eq!(ctx.global_style().visuals.selection.bg_fill, DARK.accent);
    }

    #[test]
    fn widget_text_reads_on_its_fill_and_on_the_background() {
        for (t, dark) in [(&LIGHT, false), (&DARK, true)] {
            let v = visuals::visuals(t, dark);
            // Headings and selected tabs use strong text on panels and windows.
            assert!(
                contrast(v.strong_text_color(), v.panel_fill) >= 7.0,
                "strong text, dark={dark}"
            );
            assert!(contrast(v.strong_text_color(), v.window_fill) >= 7.0);
            assert!(contrast(v.text_color(), v.panel_fill) >= 7.0);
            let w = &v.widgets;
            for (name, s) in [
                ("inactive", &w.inactive),
                ("hovered", &w.hovered),
                ("active", &w.active),
                ("open", &w.open),
            ] {
                assert!(
                    contrast(s.fg_stroke.color, s.bg_fill) >= 4.5,
                    "{name} label on its fill, dark={dark}"
                );
            }
        }
    }
}
