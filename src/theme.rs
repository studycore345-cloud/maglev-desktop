//! Visual language for Maglev Desktop, ported from the Android app's design guide:
//! flat OLED surfaces, a single lime accent, Inter for reading, Space Mono for telemetry
//! and Silkscreen for the wordmark. Three font styles (Clean, Retro, Mono) are available.

#![allow(dead_code)]

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Stroke, Visuals,
};

use crate::models::{AccentChoice, FontStyle, Settings, ThemeChoice};

pub const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn tint(color: Color32, alpha: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), (alpha.clamp(0.0, 1.0) * 255.0) as u8)
}

#[derive(Clone, Debug)]
pub struct Palette {
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub raised: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_text: Color32,
    pub download: Color32,
    pub upload: Color32,
    pub paused: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub on_danger: Color32,
    pub backdrop: Color32,
}

fn accent_bright(accent: AccentChoice) -> u32 {
    match accent {
        AccentChoice::Lime => 0xCCFF00,
        AccentChoice::Cyan => 0x00E5FF,
        AccentChoice::Pink => 0xF864C8,
        AccentChoice::Orange => 0xFF9F1C,
        AccentChoice::Violet => 0xA78BFA,
    }
}

fn accent_deep(accent: AccentChoice) -> u32 {
    match accent {
        AccentChoice::Lime => 0x4D7C0F,
        AccentChoice::Cyan => 0x00697A,
        AccentChoice::Pink => 0xA8137F,
        AccentChoice::Orange => 0x9A4F00,
        AccentChoice::Violet => 0x6D28D9,
    }
}

impl Palette {
    pub fn for_mode(dark: bool, accent: AccentChoice) -> Self {
        let bright = rgb(accent_bright(accent));
        let deep = rgb(accent_deep(accent));
        if dark {
            Self {
                bg: rgb(0x05070A),
                sidebar: rgb(0x080B10),
                surface: rgb(0x0D1117),
                raised: rgb(0x161B22),
                border: rgb(0x1F2937),
                border_strong: rgb(0x6B7280),
                text: rgb(0xF3F4F6),
                muted: rgb(0x9CA3AF),
                faint: rgb(0x7D8590),
                accent: bright,
                on_accent: rgb(0x05070A),
                accent_text: bright,
                download: if accent == AccentChoice::Cyan { rgb(0x60A5FA) } else { rgb(0x00E5FF) },
                upload: bright,
                paused: rgb(0x8B949E),
                success: rgb(0x3DDC84),
                warning: rgb(0xFFB020),
                danger: rgb(0xFF4D79),
                on_danger: rgb(0x05070A),
                backdrop: Color32::from_black_alpha(215),
            }
        } else {
            Self {
                bg: rgb(0xF6F7F9),
                sidebar: rgb(0xFFFFFF),
                surface: rgb(0xFFFFFF),
                raised: rgb(0xEEF1F5),
                border: rgb(0xE2E6EC),
                border_strong: rgb(0x6B7280),
                text: rgb(0x0B0F14),
                muted: rgb(0x4B5563),
                faint: rgb(0x6B7280),
                accent: deep,
                on_accent: rgb(0xFFFFFF),
                accent_text: deep,
                download: rgb(0x00697A),
                upload: deep,
                paused: rgb(0x64748B),
                success: rgb(0x15803D),
                warning: rgb(0xB45309),
                danger: rgb(0xBE123C),
                on_danger: rgb(0xFFFFFF),
                backdrop: Color32::from_black_alpha(110),
            }
        }
    }

    pub fn download_text(&self, on_surface: bool) -> Color32 {
        if on_surface {
            self.download
        } else {
            self.download
        }
    }
}

/// Font slots used across the UI. Sizes are baked in and can be adjusted with `Fonts::sized`.
#[derive(Clone, Debug)]
pub struct Fonts {
    pub display: FontId,
    pub heading: FontId,
    pub body: FontId,
    pub body_strong: FontId,
    pub body_small: FontId,
    pub small: FontId,
    pub mono: FontId,
    pub mono_bold: FontId,
    pub mono_small: FontId,
    pub brand: FontId,
    pub brand_small: FontId,
}

fn fam(name: &str) -> FontFamily {
    FontFamily::Name(Arc::from(name))
}

impl Fonts {
    pub fn new(style: FontStyle) -> Self {
        let heading_family = match style {
            FontStyle::Clean => fam("maglev_heading"),
            FontStyle::Retro => fam("maglev_retro"),
            FontStyle::Mono => fam("maglev_mono_bold"),
        };
        let mono_family = match style {
            FontStyle::Clean => fam("maglev_telemetry"),
            FontStyle::Retro | FontStyle::Mono => fam("maglev_mono"),
        };
        let mono_bold_family = match style {
            FontStyle::Clean => fam("maglev_telemetry_bold"),
            FontStyle::Retro | FontStyle::Mono => fam("maglev_mono_bold"),
        };
        let heading_size = match style {
            FontStyle::Retro => 21.0,
            _ => 22.0,
        };
        Self {
            display: FontId::new(if style == FontStyle::Retro { 28.0 } else { 30.0 }, heading_family.clone()),
            heading: FontId::new(heading_size, heading_family),
            body: FontId::new(13.5, FontFamily::Proportional),
            body_strong: FontId::new(13.5, fam("maglev_strong")),
            body_small: FontId::new(12.5, FontFamily::Proportional),
            small: FontId::new(11.5, FontFamily::Proportional),
            mono: FontId::new(12.5, mono_family.clone()),
            mono_bold: FontId::new(12.5, mono_bold_family),
            mono_small: FontId::new(11.0, mono_family),
            brand: FontId::new(25.0, fam("maglev_brand")),
            brand_small: FontId::new(10.0, fam("maglev_brand")),
        }
    }

    pub fn sized(base: &FontId, size: f32) -> FontId {
        FontId::new(size, base.family.clone())
    }
}

#[derive(Clone, Debug)]
pub struct Theme {
    pub dark: bool,
    pub c: Palette,
    pub f: Fonts,
    pub style: FontStyle,
    pub accent: AccentChoice,
}

impl Theme {
    pub fn new(style: FontStyle, accent: AccentChoice, dark: bool) -> Self {
        Self { dark, c: Palette::for_mode(dark, accent), f: Fonts::new(style), style, accent }
    }

    /// Compute the current theme for text measuring outside a full apply (e.g. tests).
    pub fn rich<'a>(&self, text: &'a str, font: &FontId, color: Color32) -> egui::RichText {
        egui::RichText::new(text).font(font.clone()).color(color)
    }

    /// A single-line layout job for painter text with optional extra letter spacing.
    pub fn job(&self, text: &str, font: &FontId, color: Color32, letter_spacing: f32) -> LayoutJob {
        let mut job = LayoutJob::default();
        let mut format = TextFormat::default();
        format.font_id = font.clone();
        format.color = color;
        format.extra_letter_spacing = letter_spacing;
        job.append(text, 0.0, format);
        job
    }
}

/// The resolved theme for the given settings (call after `ctx.set_theme` has been applied).
pub fn resolve(settings: &Settings, ctx: &Context) -> Theme {
    let dark = match settings.theme {
        ThemeChoice::Dark => true,
        ThemeChoice::Light => false,
        ThemeChoice::System => ctx.theme() == egui::Theme::Dark,
    };
    Theme::new(settings.font_style, settings.accent, dark)
}

/// Install fonts, text styles, spacing and visuals, and return the resolved theme.
pub fn apply(ctx: &Context, settings: &Settings) -> Theme {
    let preference = match settings.theme {
        ThemeChoice::Dark => egui::ThemePreference::Dark,
        ThemeChoice::Light => egui::ThemePreference::Light,
        ThemeChoice::System => egui::ThemePreference::System,
    };
    ctx.set_theme(preference);

    install_fonts(ctx, settings.font_style);
    let fonts = Fonts::new(settings.font_style);
    let dark_theme = Theme::new(settings.font_style, settings.accent, true);
    let light_theme = Theme::new(settings.font_style, settings.accent, false);

    ctx.all_styles_mut(|style| {
        use egui::{FontFamily as FF, TextStyle as TS};
        style.text_styles.clear();
        style.text_styles.insert(TS::Small, fonts.small.clone());
        style.text_styles.insert(TS::Body, fonts.body.clone());
        style.text_styles.insert(TS::Monospace, fonts.mono.clone());
        style.text_styles.insert(TS::Button, fonts.body_strong.clone());
        style.text_styles.insert(TS::Heading, fonts.heading.clone());
        // Keep egui's default named styles for anything that asks for them by name.
        for (name, font) in [
            ("Display", fonts.display.clone()),
            ("Heading", fonts.heading.clone()),
            ("Body", fonts.body.clone()),
            ("BodyStrong", fonts.body_strong.clone()),
            ("Small", fonts.small.clone()),
            ("Mono", fonts.mono.clone()),
            ("Brand", fonts.brand.clone()),
        ] {
            style.text_styles.insert(TS::Name(Arc::from(name)), font);
        }
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size = egui::vec2(36.0, 34.0);
        style.spacing.window_margin = Margin::same(16);
        style.spacing.menu_margin = Margin::same(8);
        style.spacing.indent = 18.0;
        style.spacing.scroll.bar_width = 8.0;
        let _ = FF::Proportional;
    });

    ctx.set_visuals_of(egui::Theme::Dark, visuals(&dark_theme));
    ctx.set_visuals_of(egui::Theme::Light, visuals(&light_theme));

    let resolved = resolve(settings, ctx);
    // Apply spacing for the resolved mode once more (all_styles_mut already covered both).
    resolved
}

fn visuals(theme: &Theme) -> Visuals {
    let c = &theme.c;
    let mut v = if theme.dark { Visuals::dark() } else { Visuals::light() };
    v.dark_mode = theme.dark;
    v.override_text_color = Some(c.text);
    v.panel_fill = c.bg;
    v.window_fill = c.surface;
    v.window_stroke = Stroke::new(1.0, c.border);
    v.window_corner_radius = CornerRadius::same(16);
    v.menu_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = c.raised;
    v.faint_bg_color = c.raised;
    v.text_edit_bg_color = Some(c.raised);
    v.code.bg_color = c.raised;
    v.hyperlink_color = c.accent_text;
    v.warn_fg_color = c.warning;
    v.error_fg_color = c.danger;
    v.selection.bg_fill = tint(c.accent, 0.32);
    v.selection.stroke = Stroke::new(1.0, c.accent);
    v.text_cursor.stroke = Stroke::new(1.5, c.accent_text);
    v.window_shadow = egui::epaint::Shadow::NONE;
    v.popup_shadow = egui::epaint::Shadow::NONE;

    use egui::style::WidgetVisuals;
    let base = |bg_fill: Color32, weak_bg_fill: Color32, bg_stroke: Stroke, fg_stroke: Stroke, radius: u8| WidgetVisuals {
        bg_fill,
        weak_bg_fill,
        bg_stroke,
        fg_stroke,
        corner_radius: CornerRadius::same(radius),
        expansion: 0.0,
    };
    v.widgets.noninteractive = base(c.surface, c.surface, Stroke::new(1.0, c.border), Stroke::new(1.0, c.muted), 10);
    v.widgets.inactive = base(c.raised, c.raised, Stroke::new(1.0, c.border), Stroke::new(1.0, c.text), 10);
    v.widgets.hovered = base(c.border, c.border, Stroke::new(1.0, c.border_strong), Stroke::new(1.5, c.text), 10);
    v.widgets.active = base(c.raised, c.raised, Stroke::new(1.0, c.accent), Stroke::new(1.5, c.text), 10);
    v.widgets.open = base(c.raised, c.raised, Stroke::new(1.0, c.border_strong), Stroke::new(1.0, c.text), 10);
    v
}

fn install_fonts(ctx: &Context, style: FontStyle) {
    let mut fonts = FontDefinitions::default();
    let fallbacks: Vec<String> = fonts.font_data.keys().cloned().collect();

    let mut add = |name: &str, bytes: &'static [u8]| {
        fonts.font_data.insert(name.to_string(), Arc::new(FontData::from_static(bytes)));
    };
    add("maglev_inter", include_bytes!("../assets/fonts/Inter-Regular.ttf"));
    add("maglev_inter_medium", include_bytes!("../assets/fonts/Inter-Medium.ttf"));
    add("maglev_inter_semibold", include_bytes!("../assets/fonts/Inter-SemiBold.ttf"));
    add("maglev_inter_bold", include_bytes!("../assets/fonts/Inter-Bold.ttf"));
    add("maglev_space_mono", include_bytes!("../assets/fonts/SpaceMono-Regular.ttf"));
    add("maglev_space_mono_bold", include_bytes!("../assets/fonts/SpaceMono-Bold.ttf"));
    add("maglev_silkscreen", include_bytes!("../assets/fonts/Silkscreen-Regular.ttf"));
    add("maglev_silkscreen_bold", include_bytes!("../assets/fonts/Silkscreen-Bold.ttf"));

    let mut family = |name: &str, first: &[&str]| {
        let mut list: Vec<String> = first.iter().map(|s| s.to_string()).collect();
        list.extend(fallbacks.iter().cloned());
        fonts.families.insert(FontFamily::Name(Arc::from(name)), list);
    };

    family("maglev_heading", &["maglev_inter_bold", "maglev_inter_semibold"]);
    family("maglev_strong", &["maglev_inter_semibold", "maglev_inter_medium"]);
    family("maglev_telemetry", &["maglev_inter_medium", "maglev_inter_semibold"]);
    family("maglev_telemetry_bold", &["maglev_inter_semibold", "maglev_inter_bold"]);
    family("maglev_retro", &["maglev_silkscreen_bold", "maglev_silkscreen"]);
    family("maglev_mono", &["maglev_space_mono", "maglev_space_mono_bold"]);
    family("maglev_mono_bold", &["maglev_space_mono_bold", "maglev_space_mono"]);
    family("maglev_brand", &["maglev_silkscreen_bold", "maglev_silkscreen"]);

    // Also map the default families so plain widgets and fallback text use Inter / Space Mono.
    let mut proportional = vec!["maglev_inter".to_string()];
    proportional.extend(fallbacks.iter().cloned());
    fonts.families.insert(FontFamily::Proportional, proportional);
    let mut monospace = vec!["maglev_space_mono".to_string()];
    monospace.extend(fallbacks.iter().cloned());
    fonts.families.insert(FontFamily::Monospace, monospace);

    let _ = style;
    ctx.set_fonts(fonts);
}

/// Resolve a [`FontId`] for text that should keep the current family but change size.
pub fn font_of(size: f32, family: &FontFamily) -> FontId {
    FontId::new(size, family.clone())
}
