use std::collections::HashSet;

use crate::theme::Look;
use egui::{FontData, FontDefinitions, FontFamily};
use egui_commonmark_extended::{
    EMPHASIS_FONT_FAMILY, HEADING_FONT_FAMILY, STRONG_EMPHASIS_FONT_FAMILY, STRONG_FONT_FAMILY,
};
use fontique::{
    Blob, Collection, CollectionOptions, FamilyId, FontStyle, FontWeight, FontWidth, GenericFamily,
    Script, SourceCache, SourceKind,
};
use serde::{Deserialize, Serialize};

/// Markdown font presets that emulate how popular markdown viewers pick fonts.
///
/// A preset reorders the app's font chains so the first installed face matches
/// what the emulated viewer would show on Linux. CSS-generic keywords
/// (`-apple-system`, `BlinkMacSystemFont`, `system-ui`, `ui-monospace`,
/// `sans-serif`, `monospace`) have no literal family behind them, so they are
/// transcribed to the concrete faces a Linux browser resolves them to:
/// `system-ui`/UI aliases become GNOME's Adwaita Sans / Cantarell, and generic
/// monospace becomes Noto Sans Mono / DejaVu Sans Mono. Anything still missing
/// falls through to the app's own fallback chain, so Unicode/CJK coverage and
/// bold rendering never regress when switching presets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum FontPreset {
    /// The app's own look: best installed general-purpose sans for body text,
    /// egui's bundled monospace face for code.
    #[default]
    Current,
    /// github.com rendered markdown (Primer `.markdown-body`): body
    /// `"Mona Sans VF", -apple-system, BlinkMacSystemFont, "Segoe UI",
    /// "Noto Sans", Helvetica, Arial, sans-serif`; code `ui-monospace,
    /// SFMono-Regular, "SF Mono", Menlo, Consolas, "Liberation Mono",
    /// monospace`.
    Github,
    /// VS Code markdown preview (`markdown.preview.fontFamily` default plus
    /// the Linux `editor.fontFamily` default for code): body `-apple-system,
    /// BlinkMacSystemFont, "Segoe WPC", "Segoe UI", system-ui, "Ubuntu",
    /// "Droid Sans", sans-serif`; code `'Droid Sans Mono', monospace`.
    Vscode,
}

impl FontPreset {
    pub(crate) const ALL: [FontPreset; 3] =
        [FontPreset::Current, FontPreset::Github, FontPreset::Vscode];

    /// Menu label for this preset.
    pub(crate) fn label(self) -> &'static str {
        match self {
            FontPreset::Current => "Default",
            FontPreset::Github => "GitHub",
            FontPreset::Vscode => "VS Code",
        }
    }

    /// One-line explanation of what the preset emulates, shown as menu hover text.
    pub(crate) fn description(self) -> &'static str {
        match self {
            FontPreset::Current => {
                "This app's default: best installed sans + bundled mono code font."
            }
            FontPreset::Github => {
                "github.com style: Mona Sans / Segoe UI / Noto Sans body, SF Mono / Liberation Mono code."
            }
            FontPreset::Vscode => {
                "VS Code preview style: Segoe UI / system UI body, Droid Sans Mono code."
            }
        }
    }

    /// `(body line-height, code line-height)` multipliers fed to the renderer.
    /// GitHub: `.markdown-body{line-height:1.5}`, `pre{line-height:1.45}`.
    /// VS Code preview default: `--markdown-line-height: 1.6`, code 1.357em.
    pub(crate) fn line_heights(self) -> (f32, f32) {
        match self {
            FontPreset::Current => (1.5, 1.3),
            FontPreset::Github => (1.5, 1.45),
            FontPreset::Vscode => (1.6, 1.36),
        }
    }

    /// Body families from the emulated viewer's CSS stack, in resolution
    /// order. `None` keeps the app's own primary sans selection.
    ///
    /// Pure macOS keywords (`-apple-system`, `BlinkMacSystemFont`) are skipped.
    /// `"Adwaita Sans"` directly follows `"Segoe UI"` because modern fontconfig
    /// setups substitute Segoe UI with GNOME's Adwaita Sans, which is what
    /// Linux browsers actually render for stacks asking for Segoe UI first.
    fn body_families(self) -> Option<&'static [&'static str]> {
        match self {
            FontPreset::Current => None,
            FontPreset::Github => Some(GITHUB_BODY_FAMILIES),
            FontPreset::Vscode => Some(VSCODE_BODY_FAMILIES),
        }
    }

    /// Code families from the emulated viewer's monospace stack, in resolution
    /// order. Empty keeps egui's bundled monospace first.
    fn mono_families(self) -> &'static [&'static str] {
        match self {
            // GitHub puts ui-monospace first; on Linux browsers that resolves
            // through fontconfig's generic monospace alias before any of the
            // named proprietary faces are reached, so the Linux defaults lead.
            FontPreset::Github => GITHUB_MONO_FAMILIES,
            // VS Code webviews always inject editor.fontFamily; its Linux
            // default is 'Droid Sans Mono', monospace.
            FontPreset::Vscode => VSCODE_MONO_FAMILIES,
            FontPreset::Current => &[],
        }
    }
}

/// Discrete base text sizes shared by every font preset. Unlike the presets
/// themselves — which only choose typefaces and line heights — the size class
/// is one app-wide setting with a single shared default, so switching presets
/// never changes the text size on its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum TextSizeClass {
    Small,
    #[default]
    Normal,
    Large,
    ExtraLarge,
    Huge,
}

impl TextSizeClass {
    pub(crate) const ALL: [TextSizeClass; 5] = [
        TextSizeClass::Small,
        TextSizeClass::Normal,
        TextSizeClass::Large,
        TextSizeClass::ExtraLarge,
        TextSizeClass::Huge,
    ];

    /// Menu label including the concrete pixel size.
    pub(crate) fn label(self) -> &'static str {
        match self {
            TextSizeClass::Small => "Small (14px)",
            TextSizeClass::Normal => "Normal (16px)",
            TextSizeClass::Large => "Large (18px)",
            TextSizeClass::ExtraLarge => "Extra large (20px)",
            TextSizeClass::Huge => "Huge (24px)",
        }
    }

    /// Base body size in px. Headings and code cascade from this because the
    /// renderer derives every document size from `TextStyle::Body`.
    pub(crate) fn px(self) -> f32 {
        match self {
            TextSizeClass::Small => 14.0,
            TextSizeClass::Normal => 16.0,
            TextSizeClass::Large => 18.0,
            TextSizeClass::ExtraLarge => 20.0,
            TextSizeClass::Huge => 24.0,
        }
    }
}

/// Primer `.markdown-body` body stack without macOS-only aliases; the generic
/// `sans-serif` tail is covered by the app's existing fallback chain.
///
/// GitHub prepends its open-source Mona Sans (primer/primitives#1332); it
/// renders only where installed locally because GitHub ships no markdown
/// webfont. `"Noto Sans Backtick Fix"` is intentionally skipped: it is a
/// `local()`-only `@font-face` shim covering just U+60, not a real family.
const GITHUB_BODY_FAMILIES: &[&str] = &[
    "Mona Sans VF",
    "Mona Sans",
    "Segoe UI",
    "Adwaita Sans", // fontconfig substitutes Segoe UI with Adwaita Sans on modern GNOME
    "Noto Sans",
    "Helvetica",
    "Arial",
];

/// Primer `.markdown-body` code stack. Generic monospace leads because
/// `ui-monospace` precedes every named face in the CSS and resolves on Linux.
const GITHUB_MONO_FAMILIES: &[&str] = &[
    "Noto Sans Mono",
    "DejaVu Sans Mono",
    "SFMono-Regular",
    "SF Mono",
    "Menlo",
    "Consolas",
    "Liberation Mono",
];

/// VS Code preview body stack without macOS-only aliases; `system-ui` is
/// transcribed to its common desktop resolutions and `sans-serif` remains
/// covered by the app's existing fallback chain.
const VSCODE_BODY_FAMILIES: &[&str] = &[
    "Segoe WPC",
    "Segoe UI",
    "Adwaita Sans", // system-ui on GNOME 47+
    "Cantarell",    // system-ui on older GNOME releases
    "Ubuntu",
    "Droid Sans",
];

/// VS Code preview code stack: the Linux `editor.fontFamily` default followed
/// by the generic monospace resolutions.
const VSCODE_MONO_FAMILIES: &[&str] = &["Droid Sans Mono", "Noto Sans Mono", "DejaVu Sans Mono"];

/// Apply the shared base text size class to the context styles. Headings and
/// code cascade because the renderer derives document sizes from
/// `TextStyle::Body`.
fn apply_text_size_class(ctx: &egui::Context, size: TextSizeClass) {
    let base = size.px();
    ctx.all_styles_mut(|style| {
        use egui::{FontId, TextStyle};
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(base));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(base * 2.0));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(base - 2.0));
    });
}

struct ScriptFallback {
    key: &'static str,
    script: [u8; 4],
    required_glyphs: &'static str,
    /// The script's English name as it appears in family names ("Noto Sans
    /// Thai", "Noto Sans CJK SC"). Only consulted when the platform's own
    /// fallback list offers no usable proportional face; see
    /// `select_script_fallback`.
    name_hint: &'static str,
}

// ISO 15924 identifiers and coverage samples describe scripts, not font
// families. The platform backend's fallback list is asked first; the name hint
// is a second source for when that list is unusable (fontconfig can answer
// with a single bitmap or monospace family).
const SCRIPT_FALLBACKS: &[ScriptFallback] = &[
    ScriptFallback {
        key: "SystemHanFallback",
        script: *b"Hani",
        required_glyphs: "中文测试繁體",
        name_hint: "CJK",
    },
    ScriptFallback {
        key: "SystemHiraganaFallback",
        script: *b"Hira",
        required_glyphs: "かな",
        name_hint: "CJK",
    },
    ScriptFallback {
        key: "SystemKatakanaFallback",
        script: *b"Kana",
        required_glyphs: "カナ",
        name_hint: "CJK",
    },
    ScriptFallback {
        key: "SystemHangulFallback",
        script: *b"Hang",
        required_glyphs: "한글",
        name_hint: "CJK",
    },
    ScriptFallback {
        key: "SystemArabicFallback",
        script: *b"Arab",
        required_glyphs: "اب",
        name_hint: "Arabic",
    },
    ScriptFallback {
        key: "SystemHebrewFallback",
        script: *b"Hebr",
        required_glyphs: "אב",
        name_hint: "Hebrew",
    },
    ScriptFallback {
        key: "SystemDevanagariFallback",
        script: *b"Deva",
        required_glyphs: "नमस्तेहिन्दी",
        name_hint: "Devanagari",
    },
    ScriptFallback {
        key: "SystemThaiFallback",
        script: *b"Thai",
        required_glyphs: "สวัสดีภาษาไทย",
        name_hint: "Thai",
    },
];

const SIGNS_FAMILY: &str = "Noto Sans Math";

const GENERIC_FALLBACKS: &[(GenericFamily, &str, &str)] = &[
    (GenericFamily::Math, "SystemMathFallback", "→"),
    (GenericFamily::SansSerif, "SystemSymbolFallback", "⚠"),
];

#[derive(Clone)]
struct SelectedFont {
    blob: Blob<u8>,
    index: u32,
    family_id: FamilyId,
    family: String,
    source: String,
    weight: FontWeight,
}

impl SelectedFont {
    fn identity(&self) -> (u64, u32) {
        (self.blob.id(), self.index)
    }

    fn data(&self) -> FontData {
        let mut data = FontData::from_owned(self.blob.data().to_vec());
        data.index = self.index;
        data
    }
}

struct InstalledFont {
    key: String,
    selected: SelectedFont,
    required_glyphs: &'static str,
    primary: bool,
}

fn font_has_glyphs(blob: &Blob<u8>, index: u32, required_glyphs: &str) -> bool {
    ttf_parser::Face::parse(blob.data(), index)
        .map(|face| {
            required_glyphs
                .chars()
                .all(|c| face.glyph_index(c).is_some())
        })
        .unwrap_or(false)
}

fn source_description(source: &SourceKind) -> String {
    match source {
        SourceKind::Memory(_) => "<memory>".to_owned(),
        SourceKind::Path(path) => path.display().to_string(),
    }
}

fn select_from_families(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    family_ids: &[FamilyId],
    weight: FontWeight,
    required_glyphs: &str,
    require_true_bold: bool,
) -> Option<SelectedFont> {
    select_from_families_where(
        collection,
        source_cache,
        family_ids,
        weight,
        required_glyphs,
        require_true_bold,
        &|_, _| true,
    )
}

/// `select_from_families`, additionally rejecting faces `accept` refuses.
fn select_from_families_where(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    family_ids: &[FamilyId],
    weight: FontWeight,
    required_glyphs: &str,
    require_true_bold: bool,
    accept: &dyn Fn(&Blob<u8>, u32) -> bool,
) -> Option<SelectedFont> {
    for family_id in family_ids {
        let Some(family) = collection.family(*family_id) else {
            continue;
        };
        let mut candidates: Vec<_> = family
            .fonts()
            .iter()
            .filter(|font| {
                font.style() == FontStyle::Normal
                    && (!require_true_bold || font.weight() >= FontWeight::BOLD)
            })
            .collect();
        candidates.sort_by(|left, right| {
            face_order(left.width(), left.weight(), weight).cmp(&face_order(
                right.width(),
                right.weight(),
                weight,
            ))
        });

        for font in candidates {
            let Some(blob) = font.load(Some(source_cache)) else {
                continue;
            };
            if !font_has_glyphs(&blob, font.index(), required_glyphs)
                || !accept(&blob, font.index())
            {
                continue;
            }
            return Some(SelectedFont {
                blob,
                index: font.index(),
                family_id: *family_id,
                family: family.name().to_owned(),
                source: source_description(font.source().kind()),
                weight: font.weight(),
            });
        }
    }
    None
}

/// How well a face of a family fits a body font of `weight`: lower is better.
/// Width comes first, as in CSS font matching: a family may hold Condensed
/// faces at the same weight as its normal ones (Fedora's Noto Sans, Open
/// Sans), and those tie on weight, so the first in collection order won and
/// body text came out condensed (#339). Weight decides among faces of the
/// same width.
fn face_order(width: FontWidth, face_weight: FontWeight, weight: FontWeight) -> (u32, u32) {
    let width_distance = (width.ratio() - FontWidth::NORMAL.ratio()).abs();
    let weight_distance = (face_weight.value() - weight.value()).abs();
    // Non-negative and finite, so their bits order as the numbers do.
    (width_distance.to_bits(), weight_distance.to_bits())
}

fn fallback_family_ids(
    collection: &mut Collection,
    script: [u8; 4],
    locale: Option<&str>,
) -> Vec<FamilyId> {
    let script = Script::from_bytes(script);
    match locale {
        Some(locale) => collection.fallback_families((script, locale)).collect(),
        None => collection.fallback_families(script).collect(),
    }
}

fn face_is_proportional(blob: &Blob<u8>, index: u32) -> bool {
    ttf_parser::Face::parse(blob.data(), index)
        .map(|face| !face.is_monospaced())
        .unwrap_or(false)
}

/// Families whose name contains `hint` as a whole word, best body-text
/// candidates first: "Sans" before unmarked before "Serif" before "Mono", then
/// shorter names (the base family before its "UI"/"Looped" variants).
fn rank_script_named_families<'a>(
    names: impl IntoIterator<Item = &'a str>,
    hint: &str,
) -> Vec<&'a str> {
    let mut matching: Vec<&str> = names
        .into_iter()
        .filter(|name| name.split_whitespace().any(|word| word == hint))
        .collect();
    let class = |name: &str| {
        let words: Vec<&str> = name.split_whitespace().collect();
        if words.contains(&"Mono") {
            3
        } else if words.contains(&"Serif") {
            2
        } else if words.contains(&"Sans") {
            0
        } else {
            1
        }
    };
    matching.sort_by(|a, b| {
        class(a)
            .cmp(&class(b))
            .then(a.len().cmp(&b.len()))
            .then(a.cmp(b))
    });
    matching.dedup();
    matching
}

/// Pick the face for one script fallback.
///
/// Fontique's fontconfig backend can answer a script with a single family that
/// is useless for prose: on a stock Arch system Thai resolves to `Misc Fixed`
/// (a PCF bitmap font that cannot be loaded, so Thai rendered as tofu while
/// Noto Sans Thai sat installed) and Hebrew to `Liberation Mono` (so Hebrew
/// prose was set in a monospace face). The platform list is still asked first,
/// minus monospace faces; then families named after the script; then the
/// generic sans-serif families. A monospace platform answer is kept as the
/// last resort, which is what was installed before.
fn select_script_fallback(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    spec: &ScriptFallback,
    locale: Option<&str>,
) -> Option<SelectedFont> {
    let platform = fallback_family_ids(collection, spec.script, locale);
    let select = |collection: &mut Collection,
                  source_cache: &mut SourceCache,
                  families: &[FamilyId],
                  proportional_only: bool| {
        select_from_families_where(
            collection,
            source_cache,
            families,
            FontWeight::NORMAL,
            spec.required_glyphs,
            false,
            if proportional_only {
                &face_is_proportional
            } else {
                &|_, _| true
            },
        )
    };
    if let Some(selected) = select(collection, source_cache, &platform, true) {
        return Some(selected);
    }
    let names: Vec<String> = collection.family_names().map(str::to_owned).collect();
    let named: Vec<FamilyId> =
        rank_script_named_families(names.iter().map(String::as_str), spec.name_hint)
            .into_iter()
            .filter_map(|name| collection.family_id(name))
            .collect();
    if let Some(selected) = select(collection, source_cache, &named, true) {
        return Some(selected);
    }
    let sans: Vec<FamilyId> = collection
        .generic_families(GenericFamily::SansSerif)
        .collect();
    if let Some(selected) = select(collection, source_cache, &sans, true) {
        return Some(selected);
    }
    select(collection, source_cache, &platform, false)
}

fn installed_fonts_cover(installed: &[InstalledFont], glyphs: &str) -> bool {
    installed
        .iter()
        .any(|font| font_has_glyphs(&font.selected.blob, font.selected.index, glyphs))
}

fn install_regular_font(
    definitions: &mut FontDefinitions,
    installed: &mut Vec<InstalledFont>,
    loaded_faces: &mut HashSet<(u64, u32)>,
    key: &'static str,
    selected: SelectedFont,
    required_glyphs: &'static str,
    primary: bool,
) {
    if !loaded_faces.insert(selected.identity()) {
        return;
    }
    log::info!(
        "Loaded system font {} ({}, weight {}) from {} (face index {})",
        key,
        selected.family,
        selected.weight.value(),
        selected.source,
        selected.index
    );
    definitions
        .font_data
        .insert(key.to_owned(), selected.data().into());
    if let Some(family) = definitions.families.get_mut(&FontFamily::Proportional) {
        if primary {
            family.insert(0, key.to_owned())
        } else {
            family.push(key.to_owned())
        }
    }
    if let Some(family) = definitions.families.get_mut(&FontFamily::Monospace) {
        family.push(key.to_owned());
    }
    installed.push(InstalledFont {
        key: key.to_owned(),
        selected,
        required_glyphs,
        primary,
    });
}

fn install_regular_fonts(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    definitions: &mut FontDefinitions,
    locale: Option<&str>,
    preferred_family: Option<&str>,
    preset_body_families: Option<&'static [&'static str]>,
    include_fallbacks: bool,
) -> Vec<InstalledFont> {
    let mut installed = Vec::new();
    let mut loaded_faces = HashSet::new();

    if let Some(name) = preferred_family {
        match collection.family_id(name) {
            Some(family_id) => {
                if let Some(selected) = select_from_families(
                    collection,
                    source_cache,
                    &[family_id],
                    FontWeight::NORMAL,
                    "Aa",
                    false,
                ) {
                    install_regular_font(
                        definitions,
                        &mut installed,
                        &mut loaded_faces,
                        "SystemSans",
                        selected,
                        "Aa",
                        true,
                    );
                } else {
                    log::warn!(
                        "Preferred font '{name}' has no usable regular face; falling back to system default."
                    );
                }
            }
            None => {
                log::warn!("Preferred font '{name}' not found; falling back to system default.");
            }
        }
    }

    // A preset's body families lead the primary sans chain when no user-picked
    // family was installed (the picker's choice outranks the preset's emulated
    // stack). Each stack name is tried in the emulated viewer's resolution
    // order; a total miss falls through to the app's own auto-detection.
    if installed.is_empty() {
        if let Some(preset_families) = preset_body_families {
            let family_ids: Vec<FamilyId> = preset_families
                .iter()
                .filter_map(|name| collection.family_id(name))
                .collect();
            if let Some(selected) = select_from_families(
                collection,
                source_cache,
                &family_ids,
                FontWeight::NORMAL,
                "Aa",
                false,
            ) {
                install_regular_font(
                    definitions,
                    &mut installed,
                    &mut loaded_faces,
                    "SystemSans",
                    selected,
                    "Aa",
                    true,
                );
            } else {
                log::warn!(
                    "Preset body families {preset_families:?} had no usable regular face; falling back to system default."
                );
            }
        }
    }

    // Auto-detect the system sans-serif only if no preferred family was
    // requested, or the preferred family couldn't be installed above.
    if installed.is_empty() {
        let families: Vec<_> = collection
            .generic_families(GenericFamily::SansSerif)
            .collect();
        if let Some(selected) = select_from_families(
            collection,
            source_cache,
            &families,
            FontWeight::NORMAL,
            "Aa",
            false,
        ) {
            install_regular_font(
                definitions,
                &mut installed,
                &mut loaded_faces,
                "SystemSans",
                selected,
                "Aa",
                true,
            );
        }
    }

    if !include_fallbacks {
        return installed;
    }

    // A script's own face comes before the signs' face, which has Arabic
    // letters too, but only for formulas: they never join (devlog 270). The
    // CJK faces come after it: they have arrows as wide as an ideograph and
    // above the line (devlog 248). Other maths fonts stay behind.
    let install_scripts = |collection: &mut Collection,
                           source_cache: &mut SourceCache,
                           definitions: &mut FontDefinitions,
                           installed: &mut Vec<InstalledFont>,
                           loaded_faces: &mut HashSet<(u64, u32)>,
                           cjk: bool| {
        for spec in SCRIPT_FALLBACKS {
            if (spec.name_hint == "CJK") != cjk
                || installed_fonts_cover(installed, spec.required_glyphs)
            {
                continue;
            }
            let selected = select_script_fallback(collection, source_cache, spec, locale);
            if let Some(selected) = selected {
                install_regular_font(
                    definitions,
                    installed,
                    loaded_faces,
                    spec.key,
                    selected,
                    spec.required_glyphs,
                    false,
                );
            }
        }
    };
    install_scripts(
        collection,
        source_cache,
        definitions,
        &mut installed,
        &mut loaded_faces,
        false,
    );
    let signs = collection.family_id(SIGNS_FAMILY).and_then(|family| {
        let weight = FontWeight::NORMAL;
        select_from_families(collection, source_cache, &[family], weight, "→", false)
    });
    if let Some(selected) = signs.filter(|_| !installed_fonts_cover(&installed, "→")) {
        install_regular_font(
            definitions,
            &mut installed,
            &mut loaded_faces,
            "SystemSigns",
            selected,
            "→",
            false,
        );
    }
    install_scripts(
        collection,
        source_cache,
        definitions,
        &mut installed,
        &mut loaded_faces,
        true,
    );

    for &(generic, key, glyphs) in GENERIC_FALLBACKS {
        if installed_fonts_cover(&installed, glyphs) {
            continue;
        }
        let families: Vec<_> = collection.generic_families(generic).collect();
        let Some(selected) = select_from_families(
            collection,
            source_cache,
            &families,
            FontWeight::NORMAL,
            glyphs,
            false,
        ) else {
            continue;
        };
        install_regular_font(
            definitions,
            &mut installed,
            &mut loaded_faces,
            key,
            selected,
            glyphs,
            false,
        );
    }
    installed
}

fn push_unique(
    destination: &mut Vec<String>,
    seen: &mut HashSet<String>,
    names: impl IntoIterator<Item = String>,
) {
    for name in names {
        if seen.insert(name.clone()) {
            destination.push(name)
        }
    }
}

fn build_strong_family(
    primary_regular: Option<&str>,
    primary_bold: Option<&str>,
    default_proportional: &[String],
    fallback_bold: &[String],
    proportional: &[String],
) -> Vec<String> {
    let mut family = Vec::new();
    let mut seen = HashSet::new();
    push_unique(
        &mut family,
        &mut seen,
        primary_bold.into_iter().map(str::to_owned),
    );
    push_unique(
        &mut family,
        &mut seen,
        primary_regular.into_iter().map(str::to_owned),
    );
    push_unique(&mut family, &mut seen, default_proportional.iter().cloned());
    push_unique(&mut family, &mut seen, fallback_bold.iter().cloned());
    push_unique(&mut family, &mut seen, proportional.iter().cloned());
    family
}

fn install_strong_font_family(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    definitions: &mut FontDefinitions,
    installed: &[InstalledFont],
    default_proportional: &[String],
) -> usize {
    let mut loaded_faces: HashSet<_> = installed
        .iter()
        .map(|font| font.selected.identity())
        .collect();
    let mut primary_regular = None;
    let mut primary_bold = None;
    let mut fallback_bold = Vec::new();
    let mut count = 0;

    for regular in installed {
        if regular.primary {
            primary_regular = Some(regular.key.clone())
        }
        let Some(selected) = select_from_families(
            collection,
            source_cache,
            &[regular.selected.family_id],
            FontWeight::BOLD,
            regular.required_glyphs,
            true,
        ) else {
            continue;
        };
        if !loaded_faces.insert(selected.identity()) {
            continue;
        }
        let key = format!("{}Bold", regular.key);
        log::info!(
            "Loaded strong font {} ({}, weight {}) from {} (face index {})",
            key,
            selected.family,
            selected.weight.value(),
            selected.source,
            selected.index
        );
        definitions
            .font_data
            .insert(key.clone(), selected.data().into());
        count += 1;
        if regular.primary {
            primary_bold = Some(key)
        } else {
            fallback_bold.push(key)
        }
    }

    let proportional = definitions
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let strong = build_strong_family(
        primary_regular.as_deref(),
        primary_bold.as_deref(),
        default_proportional,
        &fallback_bold,
        &proportional,
    );
    if primary_regular.is_some() && primary_bold.is_none() {
        log::warn!("No true bold face found for the primary system sans; using regular fallback.");
    }
    definitions
        .families
        .insert(FontFamily::Name(STRONG_FONT_FAMILY.into()), strong);
    count
}

/// Load fonts through platform generic-family and script/locale fallback rules.
///
/// Fontique delegates to fontconfig on Linux/FreeBSD, DirectWrite on Windows,
/// CoreText on Apple platforms, and the system configuration on Android.
///
/// `preferred_family` optionally names a specific installed family (matched
/// case-insensitively) to use as the primary proportional font instead of the
/// auto-detected system sans-serif; an unset or unresolvable preference falls
/// back to today's auto-detect behavior.
/// Lead the monospace chain with the preset's code face, keeping egui's
/// bundled monospace (and any installed fallbacks) as fallback. Returns
/// whether a preset face was installed.
fn install_preset_mono_font(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
    definitions: &mut FontDefinitions,
    mono_families: &'static [&'static str],
) -> bool {
    let family_ids: Vec<FamilyId> = mono_families
        .iter()
        .filter_map(|name| collection.family_id(name))
        .collect();
    let Some(selected) = select_from_families(
        collection,
        source_cache,
        &family_ids,
        FontWeight::NORMAL,
        "{}",
        false,
    ) else {
        log::warn!(
            "Preset mono families {mono_families:?} had no usable face; keeping the bundled monospace."
        );
        return false;
    };
    definitions
        .font_data
        .insert("PresetMono".to_owned(), selected.data().into());
    if let Some(family) = definitions.families.get_mut(&FontFamily::Monospace) {
        family.insert(0, "PresetMono".to_owned());
    }
    true
}

/// Bundled monochrome emoji face, appended last to both family chains.
///
/// Color-emoji coverage comes first via the system NotoColorEmoji face (see
/// `install_emoji_fonts`); this monochrome face fills any emoji codepoints
/// the color font lacks. Appended last so it only supplies glyphs nothing
/// else covers.
/// (See docs/devlog/014-font-fallback.md.)
///
/// Embedded in the binary. It used to be read at runtime from
/// `concat!(env!("CARGO_MANIFEST_DIR"), …)`, which is the *build machine's*
/// checkout path, so every distributed binary silently lacked it.
const EMOJI_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/NotoEmoji-Regular.ttf");

/// System color-emoji face, appended after the regular system fallbacks but
/// before the monochrome emoji face. epaint 0.37 (`color_fonts`) rasterizes
/// CBDT, sbix and COLR glyphs itself.
const COLOR_EMOJI_FONT_PATHS: &[&str] = &[
    "/usr/share/fonts/noto/NotoColorEmoji.ttf", // Arch (noto-fonts-emoji)
    "/usr/share/fonts/TTF/NotoColorEmoji.ttf",  // Arch (older layout)
    "/usr/share/fonts/truetype/noto/NotoColorEmoji.ttf", // Debian/Ubuntu (fonts-noto-color-emoji)
];

/// The families the bundled fallbacks go into: the regular chains and the
/// strong one, which `install_strong_font_family` builds from the regular
/// chain before these faces exist. Without it `**bold 💻**` drew a box.
fn fallback_families() -> [FontFamily; 3] {
    [
        FontFamily::Proportional,
        FontFamily::Monospace,
        FontFamily::Name(STRONG_FONT_FAMILY.into()),
    ]
}

/// Install emoji faces into the fallback chains.
///
/// Which face draws a character is decided by its presentation (UTS #51):
/// the vendored epaint's font fallback sends emoji-presentation clusters
/// (default emoji, U+FE0F) to a color face and everything else, including
/// U+FE0E and symbols such as ▶ ⚠ ✔, to a face without color glyphs
/// (`crates/epaint/PATCH.md`). The crates.io build, on stock epaint, still
/// draws color emoji but without that presentation handling.
fn install_emoji_fonts(definitions: &mut FontDefinitions, include_color: bool) {
    let color_paths: &[&str] = if include_color {
        COLOR_EMOJI_FONT_PATHS
    } else {
        &[]
    };
    for path in color_paths {
        match std::fs::read(path) {
            Ok(bytes) => {
                definitions
                    .font_data
                    .insert("ColorEmoji".to_owned(), FontData::from_owned(bytes).into());
                for family in fallback_families() {
                    if let Some(chain) = definitions.families.get_mut(&family) {
                        // Insert ahead of epaint's built-in monochrome emoji
                        // faces, which would otherwise claim the glyph first.
                        let pos = chain
                            .iter()
                            .position(|n| n == "NotoEmoji-Regular" || n == "emoji-icon-font")
                            .unwrap_or(chain.len());
                        chain.insert(pos, "ColorEmoji".to_owned());
                    }
                }
                log::info!("Loaded system color emoji font from {path}");
                break;
            }
            Err(e) => log::debug!("Color emoji font {path} unavailable: {e}"),
        }
    }
    definitions.font_data.insert(
        "NotoEmoji".to_owned(),
        FontData::from_static(EMOJI_FONT_BYTES).into(),
    );
    for family in fallback_families() {
        if let Some(chain) = definitions.families.get_mut(&family) {
            chain.push("NotoEmoji".to_owned());
        }
    }
}

/// A 29-glyph subset of DejaVu Sans with the symbols md-viewer's own UI uses:
/// ⊞ ⊟ ↻ (explorer), ☾ ✓ (View menu), ← ↑ → ↓ ✕ ● (find bar, history, error
/// bar) and a few close relatives (#255).
///
/// egui 0.37 dropped `emoji-icon-font` from its defaults, which used to draw
/// ⊞ ⊟ ↻, and none of the remaining bundled faces has ☾ ✓ ✕. Without DejaVu or
/// Noto Symbols installed these painted as missing-glyph boxes. Made with:
///
/// ```text
/// pyftsubset /usr/share/fonts/TTF/DejaVuSans.ttf --no-hinting --layout-features='' \
///   --output-file=assets/fonts/DejaVuSans-UiSymbols.ttf \
///   --unicodes=U+00D7,U+2190-2193,U+21BB,U+21BA,U+27F3,U+2248,U+2260,U+229E,U+229F,\
///   U+229D,U+25B2,U+25B6,U+25BC,U+25C0,U+25CF,U+25CB,U+2600,U+263E,U+26A0,\
///   U+2713,U+2714,U+2715,U+2716,U+2717,U+2026,U+00B7
/// ```
///
/// (ttf-dejavu 2.37). License in `THIRD_PARTY_NOTICES`.
const UI_SYMBOL_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/DejaVuSans-UiSymbols.ttf");

/// Source Serif 4 at weight 440 and optical size 32, for headings: Latin,
/// Greek and Cyrillic with common punctuation. Made from Google Fonts'
/// variable font with:
///
/// ```text
/// fonttools varLib.instancer SourceSerif4[opsz,wght].ttf wght=440 opsz=32 -o inst.ttf
/// pyftsubset inst.ttf --no-hinting --layout-features=kern,mark,mkmk,ccmp,locl \
///   --output-file=assets/fonts/SourceSerif4-Headings.ttf \
///   --unicodes=U+0020-007E,U+00A0-024F,U+0300-036F,U+0370-03FF,U+0400-052F,\
///   U+1E00-1EFF,U+2010-2027,U+2030-203A,U+20AC,U+2122,U+2212,U+2248,U+2260,U+2264,U+2265
/// ```
///
/// License in `THIRD_PARTY_NOTICES`.
const HEADING_FONT_BYTES: &[u8] = include_bytes!("../assets/fonts/SourceSerif4-Headings.ttf");

/// Literata for Folio's documents, with the characters of
/// `SourceSerif4-Headings.ttf` and made the same way (and `liga`), from Google
/// Fonts' `Literata[opsz,wght].ttf`: text at wght=400 opsz=18, strong text at
/// wght=680 opsz=18, headings at wght=600 opsz=36. The italics are from
/// `Literata-Italic[opsz,wght].ttf`, like text and strong text.
///
/// License in `THIRD_PARTY_NOTICES`.
const LITERATA: [(&str, &[u8]); 5] = [
    (
        "LiterataText",
        include_bytes!("../assets/fonts/Literata-Text.ttf"),
    ),
    (
        "LiterataStrong",
        include_bytes!("../assets/fonts/Literata-Strong.ttf"),
    ),
    (
        "LiterataHeadings",
        include_bytes!("../assets/fonts/Literata-Headings.ttf"),
    ),
    (
        LITERATA_ITALIC,
        include_bytes!("../assets/fonts/Literata-Italic.ttf"),
    ),
    (
        "LiterataStrongItalic",
        include_bytes!("../assets/fonts/Literata-StrongItalic.ttf"),
    ),
];

const LITERATA_ITALIC: &str = "LiterataItalic";

/// Whether the fonts in use have real italics; without, emphasis is slanted.
pub(crate) fn has_italics(ctx: &egui::Context) -> bool {
    let emphasis = FontFamily::Name(EMPHASIS_FONT_FAMILY.into());
    ctx.fonts(|fonts| {
        let chain = fonts.definitions().families.get(&emphasis);
        chain.is_some_and(|chain| chain.first().is_some_and(|name| name == LITERATA_ITALIC))
    })
}

/// The family of a document's text. In every look but Folio it is the
/// interface's own chain.
pub(crate) const READING_FONT_FAMILY: &str = "DocumentText";

/// The interface's own bold, whatever face the document has.
pub(crate) const INTERFACE_STRONG_FONT_FAMILY: &str = "InterfaceStrong";

/// Register the document text's family, and in Folio the book face for it and
/// for strong text. A family or preset the user picked wins, as for headings.
fn install_reading_font_family(definitions: &mut FontDefinitions, look: Look, serif: bool) {
    let mut chain = definitions
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let strong = FontFamily::Name(STRONG_FONT_FAMILY.into());
    let mut emphasis = chain.clone();
    let mut strong_emphasis = definitions
        .families
        .get(&strong)
        .cloned()
        .unwrap_or_default();
    definitions.families.insert(
        FontFamily::Name(INTERFACE_STRONG_FONT_FAMILY.into()),
        strong_emphasis.clone(),
    );
    if look == Look::Folio && serif {
        for (name, bytes) in LITERATA {
            let data = FontData::from_static(bytes);
            definitions.font_data.insert(name.to_owned(), data.into());
        }
        chain.insert(0, "LiterataText".to_owned());
        let strong = definitions.families.entry(strong).or_default();
        strong.insert(0, "LiterataStrong".to_owned());
        emphasis.insert(0, LITERATA_ITALIC.to_owned());
        strong_emphasis.insert(0, "LiterataStrongItalic".to_owned());
    }
    // Registered always, as egui panics on an unknown family.
    for (name, chain) in [
        (EMPHASIS_FONT_FAMILY, emphasis),
        (STRONG_EMPHASIS_FONT_FAMILY, strong_emphasis),
    ] {
        definitions
            .families
            .insert(FontFamily::Name(name.into()), chain);
    }
    definitions
        .families
        .insert(FontFamily::Name(READING_FONT_FAMILY.into()), chain);
}

/// Register the headings' family: the bundled serif ahead of the document's
/// own chain, or that chain alone when the user picked a family or a preset
/// that emulates another viewer (devlog 237). Registered always, since egui
/// panics on an unknown family.
fn install_heading_font_family(definitions: &mut FontDefinitions, look: Look, serif: bool) {
    // Slate's headings are bold, in whatever family the document has.
    let base = match look {
        Look::Slate | Look::Folio => FontFamily::Name(STRONG_FONT_FAMILY.into()),
        Look::Paper | Look::Forest => FontFamily::Proportional,
    };
    let mut chain = definitions.families.get(&base).cloned().unwrap_or_default();
    if look == Look::Paper && serif {
        definitions.font_data.insert(
            "HeadingSerif".to_owned(),
            FontData::from_static(HEADING_FONT_BYTES).into(),
        );
        chain.insert(0, "HeadingSerif".to_owned());
    }
    if look == Look::Folio && serif {
        chain.insert(0, "LiterataHeadings".to_owned());
    }
    definitions
        .families
        .insert(FontFamily::Name(HEADING_FONT_FAMILY.into()), chain);
}

/// Install the faces md-viewer bundles as last-resort fallbacks: the emoji
/// faces, then the UI symbol face. Appended last, so any installed font and
/// the bundled emoji face still draw a character they have.
fn install_bundled_fallbacks(definitions: &mut FontDefinitions, include_color: bool) {
    install_emoji_fonts(definitions, include_color);
    definitions.font_data.insert(
        "UiSymbols".to_owned(),
        FontData::from_static(UI_SYMBOL_FONT_BYTES).into(),
    );
    for family in fallback_families() {
        if let Some(chain) = definitions.families.get_mut(&family) {
            chain.push("UiSymbols".to_owned());
        }
    }
}

/// Which faces [`FontLoader::definitions`] installs.
///
/// Loading every script and emoji fallback took about 180 ms of each launch
/// (devlog 100), most of it the CJK face, whatever the document contained.
/// `Base` is what a document in the primary face's own scripts needs for its
/// first frame; `Full` is the complete set, built on a background thread when
/// the startup text does not need it right away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FontScope {
    /// Primary sans with its bold, the preset's mono face, and egui's bundled
    /// faces plus the bundled monochrome emoji face.
    Base,
    /// `Base` plus every script and symbol fallback and the system color emoji.
    Full,
}

/// Builds font definitions from the platform's font collection.
///
/// Holds the fontique collection so that building `Base` and then `Full` in
/// one place does not enumerate the system fonts twice.
pub(crate) struct FontLoader {
    collection: Collection,
    source_cache: SourceCache,
    locale: Option<String>,
}

impl FontLoader {
    pub(crate) fn new() -> Self {
        Self {
            collection: Collection::new(CollectionOptions::default()),
            source_cache: SourceCache::default(),
            locale: sys_locale::get_locale(),
        }
    }

    /// Font definitions led by the user's picked family (font picker) or the
    /// preset's emulated stack.
    pub(crate) fn definitions(
        &mut self,
        preferred_family: Option<&str>,
        preset: FontPreset,
        look: Look,
        scope: FontScope,
    ) -> FontDefinitions {
        let started = std::time::Instant::now();
        let full = scope == FontScope::Full;
        let mut definitions = FontDefinitions::default();
        let defaults = definitions
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        let installed = install_regular_fonts(
            &mut self.collection,
            &mut self.source_cache,
            &mut definitions,
            self.locale.as_deref(),
            preferred_family,
            preset.body_families(),
            full,
        );
        let bold_count = install_strong_font_family(
            &mut self.collection,
            &mut self.source_cache,
            &mut definitions,
            &installed,
            &defaults,
        );
        let preset_mono_families = preset.mono_families();
        let preset_mono = if preset_mono_families.is_empty() {
            false
        } else {
            install_preset_mono_font(
                &mut self.collection,
                &mut self.source_cache,
                &mut definitions,
                preset_mono_families,
            )
        };
        install_bundled_fallbacks(&mut definitions, full);
        let serif = preferred_family.is_none() && preset == FontPreset::Current;
        install_reading_font_family(&mut definitions, look, serif);
        install_heading_font_family(&mut definitions, look, serif);
        if installed.is_empty() {
            log::warn!("No suitable system font fallbacks found; using egui defaults.");
        } else {
            log::info!(
                "Selected {} font faces ({scope:?}) for locale {:?} in {:.1} ms",
                installed.len() + bold_count + usize::from(preset_mono),
                self.locale,
                started.elapsed().as_secs_f64() * 1000.0
            );
        }
        definitions
    }
}

/// Install built definitions and the text-size class.
pub(crate) fn install_fonts(
    ctx: &egui::Context,
    definitions: FontDefinitions,
    size: TextSizeClass,
) {
    ctx.set_fonts(definitions);
    apply_text_size_class(ctx, size);
}

/// Build and install the full font set. Used for runtime changes of family,
/// preset or size, where every fallback is wanted at once.
pub(crate) fn setup_fonts(
    ctx: &egui::Context,
    preferred_family: Option<&str>,
    preset: FontPreset,
    size: TextSizeClass,
    look: Look,
) {
    let definitions =
        FontLoader::new().definitions(preferred_family, preset, look, FontScope::Full);
    install_fonts(ctx, definitions, size);
}

/// Faces of a `Base` set that count as covering a character: the text faces
/// only. Emoji faces are left out on purpose: the full set puts the system
/// color emoji ahead of them, so a character only they cover would change
/// face once the full set lands.
const BASE_TEXT_FACES: &[&str] = &[
    "SystemSans",
    "SystemSansBold",
    "PresetMono",
    "Ubuntu-Light",
    "Hack",
];

/// Whether every character in `texts` has a glyph in one of the base set's
/// text faces.
///
/// When it does, the base set draws these texts exactly as the full set
/// would: fallbacks are appended after these faces, so they never take over a
/// character the base faces already cover. Emoji-presentation characters are
/// the exception (the color face takes them), so they always count as
/// uncovered. ASCII is skipped (every primary
/// face covers it, and documents are mostly ASCII), as are control characters
/// and the byte-order mark, which no face draws.
pub(crate) fn base_covers<'a>(
    definitions: &FontDefinitions,
    texts: impl IntoIterator<Item = &'a str>,
) -> bool {
    let faces: Vec<ttf_parser::Face<'_>> = BASE_TEXT_FACES
        .iter()
        .filter_map(|key| definitions.font_data.get(*key))
        .filter_map(|data| ttf_parser::Face::parse(data.bytes(), data.index).ok())
        .collect();
    // Stops at the first uncovered character: a document that needs the
    // fallbacks usually shows one early, and the answer is all that is used.
    let mut checked: HashSet<char> = HashSet::new();
    let mut utf8 = [0u8; 4];
    for text in texts {
        for c in text.chars() {
            if c.is_ascii() || c.is_control() || c == '\u{feff}' || !checked.insert(c) {
                continue;
            }
            // An emoji-presentation character (or the U+FE0F selector) is
            // drawn by the color emoji face once the full set is in, even
            // when a base text face has a glyph for it (DejaVu Sans has
            // 😀), so the base set would draw it differently.
            if c == '\u{fe0f}'
                || epaint::text::has_emoji_presentation(c.encode_utf8(&mut utf8))
                || !faces.iter().any(|face| face.glyph_index(c).is_some())
            {
                return false;
            }
        }
    }
    true
}

/// Enumerate the family names the font picker should offer: one canonical
/// name per family, filtered to families that can actually serve as the
/// document body font.
///
/// Fontique's raw `family_names()` is unusable for a picker. On a stock Arch
/// system it reports 742 names for only 317 distinct families — every
/// localized name and weight-instance name ("Noto Sans Black", …) is a
/// separate entry that resolves to the base family and would pick the very
/// same regular face — and roughly two thirds of the listed names
/// (script-specific families such as "Noto Sans Devanagari", emoji and
/// symbol faces) have no basic-Latin coverage, so picking them silently fell
/// back to the auto-detected default. The body-font gate here is the same
/// one `install_regular_fonts` applies when installing a picked family, so
/// every listed name is guaranteed to take effect.
///
/// Costs one face load per candidate (every face of script-only families is
/// probed and rejected) — around half a second on a stock Arch system — so
/// callers run this off the UI thread (see the egui workflow's async phase).
pub(crate) fn scan_pickable_font_families() -> Vec<String> {
    let mut collection = Collection::new(CollectionOptions::default());
    let mut source_cache = SourceCache::default();
    pickable_family_names(&mut collection, &mut source_cache)
}

fn pickable_family_names(
    collection: &mut Collection,
    source_cache: &mut SourceCache,
) -> Vec<String> {
    let mut names: Vec<String> = collection.family_names().map(str::to_owned).collect();
    names.sort_by_key(|name| name.to_lowercase());
    names.dedup();
    names.retain(|name| {
        let Some(id) = collection.family_id(name) else {
            return false;
        };
        // Keep only each family's canonical (first-seen) name so aliases —
        // localized names and weight-instance names — collapse into a single
        // entry instead of five rows that all pick the same regular face.
        let canonical = collection.family_name(id).map(str::to_owned);
        if canonical.as_deref() != Some(name.as_str()) {
            return false;
        }
        select_from_families(
            collection,
            source_cache,
            &[id],
            FontWeight::NORMAL,
            "Aa",
            false,
        )
        .is_some()
    });
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The face `select_from_families_where` tries first among `faces`
    /// (width, weight), for a body font of `weight`.
    fn first_face(faces: &[(FontWidth, f32)], weight: f32) -> (FontWidth, f32) {
        let target = FontWeight::new(weight);
        *faces
            .iter()
            .min_by_key(|(width, face_weight)| {
                face_order(*width, FontWeight::new(*face_weight), target)
            })
            .unwrap()
    }

    /// #339: Fedora's Noto Sans family holds four widths at every weight,
    /// Condensed first in collection order.
    #[test]
    fn a_family_with_condensed_faces_gives_the_normal_width_face() {
        let noto = [
            (FontWidth::CONDENSED, 400.0),
            (FontWidth::EXTRA_CONDENSED, 400.0),
            (FontWidth::NORMAL, 400.0),
            (FontWidth::SEMI_CONDENSED, 400.0),
            (FontWidth::CONDENSED, 700.0),
            (FontWidth::NORMAL, 700.0),
        ];
        assert_eq!(first_face(&noto, 400.0), (FontWidth::NORMAL, 400.0));
        assert_eq!(first_face(&noto, 700.0), (FontWidth::NORMAL, 700.0));
    }

    #[test]
    fn width_comes_before_weight_and_weight_decides_within_a_width() {
        // A normal-width face of another weight beats a condensed face of
        // the exact weight, as in CSS font matching.
        let faces = [(FontWidth::CONDENSED, 400.0), (FontWidth::NORMAL, 300.0)];
        assert_eq!(first_face(&faces, 400.0), (FontWidth::NORMAL, 300.0));
        // A family of condensed faces only still gives the closest weight,
        // and the closest width among them.
        let condensed = [
            (FontWidth::EXTRA_CONDENSED, 400.0),
            (FontWidth::CONDENSED, 700.0),
            (FontWidth::CONDENSED, 400.0),
        ];
        assert_eq!(first_face(&condensed, 400.0), (FontWidth::CONDENSED, 400.0));
        // Expanded faces are as far from normal as condensed ones.
        let wide = [
            (FontWidth::EXPANDED, 400.0),
            (FontWidth::SEMI_CONDENSED, 400.0),
        ];
        assert_eq!(first_face(&wide, 400.0), (FontWidth::SEMI_CONDENSED, 400.0));
    }

    /// Today's full set built the way `setup_fonts` built it before the
    /// Base/Full split (devlog 100): every helper with fallbacks and color
    /// emoji on.
    fn reference_full_definitions(preset: FontPreset) -> FontDefinitions {
        let mut collection = Collection::new(CollectionOptions::default());
        let mut source_cache = SourceCache::default();
        let locale = sys_locale::get_locale();
        let mut definitions = FontDefinitions::default();
        let defaults = definitions
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        let installed = install_regular_fonts(
            &mut collection,
            &mut source_cache,
            &mut definitions,
            locale.as_deref(),
            None,
            preset.body_families(),
            true,
        );
        install_strong_font_family(
            &mut collection,
            &mut source_cache,
            &mut definitions,
            &installed,
            &defaults,
        );
        let mono = preset.mono_families();
        if !mono.is_empty() {
            install_preset_mono_font(&mut collection, &mut source_cache, &mut definitions, mono);
        }
        install_bundled_fallbacks(&mut definitions, true);
        install_reading_font_family(&mut definitions, Look::Paper, false);
        install_heading_font_family(&mut definitions, Look::Paper, preset == FontPreset::Current);
        definitions
    }

    fn sorted_keys(definitions: &FontDefinitions) -> Vec<String> {
        let mut keys: Vec<String> = definitions.font_data.keys().cloned().collect();
        keys.sort();
        keys
    }

    #[test]
    fn each_look_has_its_heading_face() {
        let headings = FontFamily::Name(HEADING_FONT_FAMILY.into());
        let strong = FontFamily::Name(STRONG_FONT_FAMILY.into());
        let fonts =
            |look, preset| FontLoader::new().definitions(None, preset, look, FontScope::Base);

        let slate = fonts(Look::Slate, FontPreset::Current);
        assert_eq!(slate.families[&headings], slate.families[&strong]);
        let paper = fonts(Look::Paper, FontPreset::Current);
        assert_eq!(paper.families[&headings][0], "HeadingSerif");
        // A preset names the document's faces, headings included.
        let github = fonts(Look::Paper, FontPreset::Github);
        assert!(!github.font_data.contains_key("HeadingSerif"));
        let folio = fonts(Look::Folio, FontPreset::Current);
        let reading = FontFamily::Name(READING_FONT_FAMILY.into());
        assert_eq!(folio.families[&headings][0], "LiterataHeadings");
        assert_eq!(folio.families[&strong][0], "LiterataStrong");
        assert_eq!(folio.families[&reading][0], "LiterataText");
        let emphasis = FontFamily::Name(EMPHASIS_FONT_FAMILY.into());
        assert_eq!(folio.families[&emphasis][0], LITERATA_ITALIC);
        let strong_emphasis = FontFamily::Name(STRONG_EMPHASIS_FONT_FAMILY.into());
        assert_eq!(folio.families[&strong_emphasis][0], "LiterataStrongItalic");
        assert_eq!(slate.families[&strong_emphasis], slate.families[&strong]);
        // The interface keeps its own face.
        assert_ne!(folio.families[&FontFamily::Proportional][0], "LiterataText");
        let folio_github = fonts(Look::Folio, FontPreset::Github);
        assert!(!folio_github.font_data.contains_key("LiterataText"));
        let forest = fonts(Look::Forest, FontPreset::Current);
        assert_eq!(
            forest.families[&headings],
            forest.families[&FontFamily::Proportional]
        );
    }

    #[test]
    fn full_scope_matches_the_set_installed_before_the_split() {
        for preset in [FontPreset::default(), FontPreset::Github] {
            let reference = reference_full_definitions(preset);
            let full = FontLoader::new().definitions(None, preset, Look::Paper, FontScope::Full);
            assert_eq!(sorted_keys(&full), sorted_keys(&reference), "{preset:?}");
            for family in [
                FontFamily::Proportional,
                FontFamily::Monospace,
                FontFamily::Name(STRONG_FONT_FAMILY.into()),
                FontFamily::Name(HEADING_FONT_FAMILY.into()),
            ] {
                assert_eq!(
                    full.families.get(&family),
                    reference.families.get(&family),
                    "{preset:?} {family:?}"
                );
            }
        }
    }

    #[test]
    fn base_scope_leaves_out_script_symbol_and_color_emoji_faces() {
        let base = FontLoader::new().definitions(
            None,
            FontPreset::default(),
            Look::Paper,
            FontScope::Base,
        );
        if !base.font_data.contains_key("SystemSans") {
            return; // no system fonts available in this environment
        }
        assert!(
            base.font_data.contains_key("NotoEmoji"),
            "bundled emoji face kept"
        );
        for key in base.font_data.keys() {
            assert!(
                !key.contains("Fallback") && key != "ColorEmoji",
                "base set loaded deferred face {key}"
            );
        }
    }

    #[test]
    fn base_covers_latin_text_and_not_other_scripts() {
        let base = FontLoader::new().definitions(
            None,
            FontPreset::default(),
            Look::Paper,
            FontScope::Base,
        );
        if !base.font_data.contains_key("SystemSans") {
            return; // no system fonts available in this environment
        }
        assert!(base_covers(
            &base,
            ["# Title\n\nPlain prose, `code` and **bold**."]
        ));
        assert!(base_covers(
            &base,
            ["café über Straße", "\u{feff}BOM-led file"]
        ));
        assert!(base_covers(&base, std::iter::empty::<&str>()));
        // No Latin UI sans covers CJK or emoji, on any platform CI runs on.
        for other in ["中文", "😀", "\u{2764}\u{fe0f}"] {
            assert!(
                !base_covers(&base, ["ASCII first ", other]),
                "{other} must take the full-set path"
            );
        }
        // Whether the primary face covers these depends on the platform:
        // Noto Sans (Arch) does not cover Arabic, DejaVu Sans (Ubuntu) and
        // Segoe UI (Windows) do. Where it does, the full set draws them with
        // that same face, so skipping the fallbacks is right. Check against
        // an independent per-face lookup.
        for other in ["عربي", "עברית", "ภาษาไทย", "नमस्ते"] {
            let faces: Vec<ttf_parser::Face<'_>> = BASE_TEXT_FACES
                .iter()
                .filter_map(|key| base.font_data.get(*key))
                .filter_map(|data| ttf_parser::Face::parse(data.bytes(), data.index).ok())
                .collect();
            let expected = other
                .chars()
                .all(|c| faces.iter().any(|face| face.glyph_index(c).is_some()));
            assert_eq!(
                base_covers(&base, ["ASCII first ", other]),
                expected,
                "{other}"
            );
        }
    }

    #[test]
    fn emoji_presentation_is_uncovered_even_when_a_base_face_has_the_glyph() {
        // Some primary sans faces carry emoji glyphs (DejaVu Sans has 😀).
        // The full set still draws emoji-presentation characters with the
        // color face, so they must send startup down the full-set path.
        // The bundled monochrome emoji face stands in for such a primary.
        let mut definitions = FontDefinitions::default();
        definitions.font_data.insert(
            "SystemSans".to_owned(),
            FontData::from_static(EMOJI_FONT_BYTES).into(),
        );
        assert!(!base_covers(&definitions, ["😀"]));
        assert!(!base_covers(&definitions, ["\u{2764}\u{fe0f}"]));
        // Text presentation stays with the text face, in both sets.
        assert!(base_covers(&definitions, ["\u{2600}"]));
    }

    #[test]
    fn chrome_symbols_render_with_the_base_set() {
        // Non-ASCII characters drawn by the app's own chrome (menu labels,
        // tooltips) that the base set covers. On a base-set startup they must not wait
        // for the background fallbacks. Any base face counts here, emoji
        // faces included: chrome does not depend on which face wins.
        let base = FontLoader::new().definitions(
            None,
            FontPreset::default(),
            Look::Paper,
            FontScope::Base,
        );
        let faces: Vec<ttf_parser::Face<'_>> = base
            .font_data
            .values()
            .filter_map(|data| ttf_parser::Face::parse(data.bytes(), data.index).ok())
            .collect();
        for c in "→—☀".chars() {
            assert!(
                faces.iter().any(|face| face.glyph_index(c).is_some()),
                "chrome glyph {c} (U+{:04X}) missing from the base set",
                c as u32
            );
        }
    }

    #[test]
    fn view_menu_symbols_come_from_the_full_set() {
        // The View menu's "✓" (U+2713) and "☾" (U+263E) are in neither the
        // usual primary sans nor egui's bundled faces; the full set's symbol
        // fallback draws them. Loading that fallback up front costs ~40 ms per
        // launch, so it stays deferred: the menu opened before the full set
        // lands (~150 ms after the first frame) shows them as boxes for that
        // moment (devlog 100). This pins that the full set covers them.
        let full = FontLoader::new().definitions(
            None,
            FontPreset::default(),
            Look::Paper,
            FontScope::Full,
        );
        // Only where a symbol fallback was installed: without one (Windows
        // CI) nothing draws these, before or after the split.
        if !full.font_data.contains_key("SystemSymbolFallback") {
            return;
        }
        let faces: Vec<ttf_parser::Face<'_>> = full
            .font_data
            .values()
            .filter_map(|data| ttf_parser::Face::parse(data.bytes(), data.index).ok())
            .collect();
        for c in "✓☾".chars() {
            assert!(
                faces.iter().any(|face| face.glyph_index(c).is_some()),
                "no face in the full set draws {c} (U+{:04X})",
                c as u32
            );
        }
    }

    /// Maths fonts have Arabic letters that stand alone; the face that draws
    /// Arabic text has to have the script's joined forms (devlog 270).
    #[test]
    fn arabic_is_drawn_by_a_face_that_joins_its_letters() {
        let full = FontLoader::new().definitions(
            None,
            FontPreset::default(),
            Look::Slate,
            FontScope::Full,
        );
        for (family, keys) in &full.families {
            let drawing = keys.iter().find_map(|key| {
                let data = full.font_data.get(key)?;
                let face = ttf_parser::Face::parse(data.bytes(), data.index).ok()?;
                face.glyph_index('ب').map(|_| (key, face))
            });
            let Some((key, face)) = drawing else { continue };
            let joins = face.tables().gsub.is_some_and(|gsub| {
                gsub.scripts
                    .into_iter()
                    .any(|script| script.tag == ttf_parser::Tag::from_bytes(b"arab"))
            });
            // Apple's fonts have their rules in a table of their own.
            let joins = joins || face.tables().morx.is_some();
            assert!(joins, "{key} draws Arabic letters unjoined in {family:?}");
        }
    }

    #[test]
    fn reported_scripts_use_full_coverage_samples() {
        let sample = |script| {
            SCRIPT_FALLBACKS
                .iter()
                .find(|fallback| fallback.script == script)
                .unwrap()
                .required_glyphs
        };
        assert_eq!(sample(*b"Deva"), "नमस्तेहिन्दी");
        assert_eq!(sample(*b"Thai"), "สวัสดีภาษาไทย");
        assert!(sample(*b"Hani").contains('测'));
        assert!(sample(*b"Hani").contains('體'));
    }

    #[test]
    fn script_named_families_rank_sans_and_base_family_first() {
        let names = [
            "Noto Serif Thai",
            "Noto Sans Thai Looped",
            "Noto Sans Thai",
            "Noto Sans Mono Thai",
            "Thaiyai Display",
            "Noto Rashi Hebrew",
            "Noto Sans Hebrew",
            "Noto Serif Hebrew",
        ];
        assert_eq!(
            rank_script_named_families(names, "Thai"),
            [
                "Noto Sans Thai",
                "Noto Sans Thai Looped",
                "Noto Serif Thai",
                "Noto Sans Mono Thai"
            ],
            "whole-word match only, Sans before Serif before Mono, base before variants"
        );
        assert_eq!(
            rank_script_named_families(names, "Hebrew"),
            ["Noto Sans Hebrew", "Noto Rashi Hebrew", "Noto Serif Hebrew"]
        );
        assert!(rank_script_named_families(names, "Arabic").is_empty());
    }

    /// Thai rendered as tofu and Hebrew in Liberation Mono because fontconfig
    /// answered each script with one unusable family. Needs the Noto script
    /// families installed.
    #[test]
    #[ignore = "requires installed Noto Sans Thai / Hebrew fonts"]
    fn script_fallbacks_are_proportional_faces() {
        let mut collection = Collection::new(CollectionOptions::default());
        let mut source_cache = SourceCache::default();
        let mut definitions = FontDefinitions::default();
        let installed = install_regular_fonts(
            &mut collection,
            &mut source_cache,
            &mut definitions,
            Some("en-US"),
            None,
            None,
            true,
        );
        for key in ["SystemThaiFallback", "SystemHebrewFallback"] {
            let font = installed
                .iter()
                .find(|font| font.key == key)
                .unwrap_or_else(|| panic!("{key} was not installed"));
            assert!(
                face_is_proportional(&font.selected.blob, font.selected.index),
                "{key} is monospace: {}",
                font.selected.family
            );
        }
    }

    #[test]
    fn default_latin_precedes_script_bold_without_primary_system_sans() {
        let strong = build_strong_family(
            None,
            None,
            &["DefaultLatin".into()],
            &["HanBold".into()],
            &["DefaultLatin".into(), "Han".into()],
        );
        assert_eq!(strong, ["DefaultLatin", "HanBold", "Han"]);
    }

    #[test]
    fn primary_regular_and_bold_stay_together() {
        let strong = build_strong_family(
            Some("SystemSans"),
            Some("SystemSansBold"),
            &["DefaultLatin".into()],
            &["HanBold".into()],
            &["SystemSans".into(), "Han".into()],
        );
        assert_eq!(
            strong,
            [
                "SystemSansBold",
                "SystemSans",
                "DefaultLatin",
                "HanBold",
                "Han"
            ]
        );
    }

    #[test]
    #[ignore = "requires installed system fonts"]
    fn unknown_preferred_family_falls_back_to_auto_detect() {
        let mut collection = Collection::new(CollectionOptions::default());
        let mut source_cache = SourceCache::default();
        let mut definitions = FontDefinitions::default();
        let installed = install_regular_fonts(
            &mut collection,
            &mut source_cache,
            &mut definitions,
            None,
            Some("Definitely Not An Installed Font Name 12345"),
            None,
            true,
        );
        assert!(
            installed.iter().any(|f| f.primary),
            "auto-detect fallback should still install a primary font"
        );
    }

    #[test]
    #[ignore = "requires installed system fonts"]
    fn known_preferred_family_becomes_primary() {
        let mut collection = Collection::new(CollectionOptions::default());
        let mut source_cache = SourceCache::default();

        // Discover whatever the system's default sans-serif family is, then
        // request it explicitly by name and confirm it round-trips as
        // primary. Avoids hardcoding a font name that may not exist on every
        // machine/CI image.
        let mut baseline_definitions = FontDefinitions::default();
        let baseline = install_regular_fonts(
            &mut collection,
            &mut source_cache,
            &mut baseline_definitions,
            None,
            None,
            None,
            true,
        );
        let Some(baseline_primary) = baseline.iter().find(|f| f.primary) else {
            return; // no system fonts available in this environment
        };
        let family_name = baseline_primary.selected.family.clone();

        let mut definitions = FontDefinitions::default();
        let installed = install_regular_fonts(
            &mut collection,
            &mut source_cache,
            &mut definitions,
            None,
            Some(&family_name),
            None,
            true,
        );
        let primary = installed
            .iter()
            .find(|f| f.primary)
            .expect("primary font installed");
        assert_eq!(primary.selected.family, family_name);
    }

    #[test]
    #[ignore = "requires installed system fonts"]
    fn pickable_family_list_is_deduplicated_and_body_capable() {
        let names = scan_pickable_font_families();
        assert!(!names.is_empty(), "no pickable families found");

        // Sorted case-insensitively, no duplicate names.
        let mut sorted = names.clone();
        sorted.sort_by_key(|name| name.to_lowercase());
        assert_eq!(names, sorted, "pickable family list must stay sorted");

        // One canonical name per family, and every listed family must pass
        // the same body-font gate used when installing a picked family —
        // otherwise picking it silently falls back to the default again.
        let mut collection = Collection::new(CollectionOptions::default());
        let total = collection.family_names().count();
        let mut source_cache = SourceCache::default();
        let mut seen_ids = HashSet::new();
        for name in &names {
            let id = collection
                .family_id(name)
                .unwrap_or_else(|| panic!("listed family {name:?} does not resolve"));
            assert!(
                seen_ids.insert(id),
                "duplicate family id behind {name:?} — alias leak"
            );
            assert_eq!(
                collection.family_name(id).map(str::to_owned).as_deref(),
                Some(name.as_str()),
                "{name:?} is an alias, not the family's canonical name"
            );
            assert!(
                select_from_families(
                    &mut collection,
                    &mut source_cache,
                    &[id],
                    FontWeight::NORMAL,
                    "Aa",
                    false,
                )
                .is_some(),
                "listed family {name:?} cannot serve as a body font"
            );
        }
        assert!(
            names.len() < total,
            "aliases and script-only families should be filtered ({}/{})",
            names.len(),
            total
        );
    }

    #[test]
    #[ignore = "requires installed multilingual regular and bold fonts"]
    fn installed_fonts_cover_reported_scripts() {
        let context = egui::Context::default();
        setup_fonts(
            &context,
            None,
            FontPreset::default(),
            TextSizeClass::default(),
            Look::Paper,
        );
        context.begin_pass(Default::default());
        let regular = egui::FontId::proportional(16.0);
        let strong = egui::FontId::new(16.0, FontFamily::Name(STRONG_FONT_FAMILY.into()));
        let samples = [
            "中文测试繁體",
            "かなカナ",
            "한글",
            "नमस्तेहिन्दी",
            "สวัสดีภาษาไทย",
            "عربي",
            "עברית",
        ];
        let missing_regular: Vec<_> = samples
            .iter()
            .filter(|sample| !context.fonts_mut(|fonts| fonts.has_glyphs(&regular, sample)))
            .collect();
        let missing_strong: Vec<_> = samples
            .iter()
            .filter(|sample| !context.fonts_mut(|fonts| fonts.has_glyphs(&strong, sample)))
            .collect();
        context.end_pass().drop_without_applying_deltas();
        assert!(
            missing_regular.is_empty(),
            "regular chain lacks {missing_regular:?}"
        );
        assert!(
            missing_strong.is_empty(),
            "strong chain lacks {missing_strong:?}"
        );
    }

    #[test]
    fn preset_family_lists_follow_the_emulated_css_stacks() {
        // GitHub (Primer .markdown-body) leads with its locally-installed Mona
        // Sans, asks for Segoe UI before Noto Sans, and ends the named part of
        // its body stack at Arial.
        let github_body = FontPreset::Github
            .body_families()
            .expect("github body list");
        assert_eq!(github_body[..3], ["Mona Sans VF", "Mona Sans", "Segoe UI"]);
        assert!(github_body.contains(&"Noto Sans"));
        assert_eq!(*github_body.last().expect("non-empty"), "Arial");

        // VS Code preview lists Ubuntu and Droid Sans behind the system-ui
        // resolutions.
        let vscode_body = FontPreset::Vscode
            .body_families()
            .expect("vscode body list");
        let ubuntu_pos = vscode_body
            .iter()
            .position(|f| *f == "Ubuntu")
            .expect("ubuntu in vscode stack");
        let adwaita_pos = vscode_body
            .iter()
            .position(|f| *f == "Adwaita Sans")
            .expect("adwaita sans in vscode stack");
        assert!(adwaita_pos < ubuntu_pos, "system-ui precedes Ubuntu");

        // The default preset keeps the app's own sans selection.
        assert_eq!(FontPreset::Current.body_families(), None);
        assert!(FontPreset::Current.mono_families().is_empty());
    }

    /// The bundled monochrome face must be registered on every machine, not
    /// only on the one that built the binary. Runs without system fonts.
    #[test]
    fn bundled_emoji_face_is_always_registered_last() {
        let mut definitions = FontDefinitions::default();
        install_emoji_fonts(&mut definitions, true);
        assert!(
            definitions.font_data.contains_key("NotoEmoji"),
            "bundled emoji face missing from font_data"
        );
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            assert_eq!(
                definitions.families[&family].last().map(String::as_str),
                Some("NotoEmoji"),
                "bundled emoji face must be the last fallback in {family:?}"
            );
        }
    }

    /// `**bold 💻**` drew a missing-glyph box: the strong family is built
    /// from the regular chain before the bundled fallbacks are appended, so
    /// it had no emoji face. Runs without system fonts.
    #[test]
    fn strong_family_gets_the_bundled_fallbacks() {
        let mut definitions = FontDefinitions::default();
        let regular = definitions.families[&FontFamily::Proportional].clone();
        definitions
            .families
            .insert(FontFamily::Name(STRONG_FONT_FAMILY.into()), regular);
        install_bundled_fallbacks(&mut definitions, true);
        let strong_family = &definitions.families[&FontFamily::Name(STRONG_FONT_FAMILY.into())];
        for face in &definitions.families[&FontFamily::Proportional] {
            assert!(
                strong_family.contains(face),
                "strong family lacks the regular chain's {face}: {strong_family:?}"
            );
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let strong = egui::FontId::new(16.0, FontFamily::Name(STRONG_FONT_FAMILY.into()));
        for sample in ["💻", "🐛", "✅", "✓", "☾"] {
            assert!(
                ctx.fonts_mut(|fonts| fonts.has_glyphs(&strong, sample)),
                "strong family cannot draw {sample}"
            );
        }
    }

    /// The bundled face on its own covers and inks the document emoji.
    /// Runs without system fonts, so CI exercises the fallback path.
    #[test]
    fn bundled_emoji_face_alone_renders_doc_emoji() {
        let mut definitions = FontDefinitions::default();
        install_emoji_fonts(&mut definitions, true);
        definitions.font_data.retain(|k, _| k == "NotoEmoji");
        *definitions
            .families
            .get_mut(&FontFamily::Proportional)
            .unwrap() = vec!["NotoEmoji".to_owned()];
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font_id = egui::FontId::proportional(16.0);
        for ch in [
            '\u{1F7E2}',
            '\u{1F534}',
            '\u{1F535}',
            '\u{26AA}',
            '\u{2705}',
        ] {
            assert!(
                ctx.fonts_mut(|f| f.has_glyph(&font_id, ch)),
                "bundled emoji face lacks {ch}"
            );
            let job = egui::text::LayoutJob::simple(
                ch.to_string(),
                font_id.clone(),
                egui::Color32::WHITE,
                f32::INFINITY,
            );
            let ink = ctx.fonts_mut(|f| {
                let galley = f.layout_job(job);
                let uv = galley.rows[0].glyphs[0].uv_rect;
                let image = f.image();
                let [w, h] = image.size;
                let mut count = 0usize;
                for y in (uv.min[1] as usize).min(h)..(uv.max[1] as usize).min(h) {
                    for x in (uv.min[0] as usize).min(w)..(uv.max[0] as usize).min(w) {
                        if image[(x, y)].a() > 16 {
                            count += 1;
                        }
                    }
                }
                count
            });
            assert!(ink > 20, "bundled emoji {ch} rasterized blank ({ink} px)");
        }
    }

    /// The code-block copy button's labels are covered without any system
    /// font. egui 0.37 dropped `emoji-icon-font` from its defaults, and the
    /// old label (U+1F5D0) then painted as a missing-glyph box (devlog 093).
    #[test]
    fn code_block_copy_icons_render_without_system_fonts() {
        let mut definitions = FontDefinitions::default();
        install_emoji_fonts(&mut definitions, true);
        // Mirror a machine with no system fonts, as on CI: drop a colour
        // emoji face the host may have contributed.
        definitions.font_data.remove("ColorEmoji");
        for chain in definitions.families.values_mut() {
            chain.retain(|name| name != "ColorEmoji");
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font_id = egui::FontId::proportional(14.0);
        for label in [
            egui_commonmark_extended::COPY_ICON,
            egui_commonmark_extended::COPIED_ICON,
        ] {
            let missing: Vec<String> = label
                .chars()
                .filter(|&ch| !ctx.fonts_mut(|f| f.has_glyph(&font_id, ch)))
                .map(|ch| format!("U+{:04X}", ch as u32))
                .collect();
            assert!(
                missing.is_empty(),
                "copy button label {label:?} has no glyph for {missing:?}"
            );
        }
    }

    /// Every symbol md-viewer's own UI shows (explorer, menus, find bar, error
    /// bar) has a glyph without any system font (#255). egui 0.37 dropped
    /// `emoji-icon-font`, which used to draw ⊞ ⊟ ↻, and no bundled face has
    /// ☾ ✓ ✕, so on a system without DejaVu or Noto Symbols they painted as
    /// missing-glyph boxes.
    #[test]
    fn ui_symbols_render_without_system_fonts() {
        let mut definitions = FontDefinitions::default();
        install_bundled_fallbacks(&mut definitions, true);
        definitions.font_data.remove("ColorEmoji");
        for chain in definitions.families.values_mut() {
            chain.retain(|name| name != "ColorEmoji");
        }
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();

        // Symbol blocks (arrows, math operators, technical, shapes, misc
        // symbols, dingbats) and ×, anywhere in the app's non-test source.
        let source = include_str!("main.rs");
        // `\nmod tests {` rather than the `#[cfg(test)]` line before it: a
        // Windows checkout has CRLF line endings.
        let app = &source[..source.find("\nmod tests {").expect("test module marker")];
        let mut symbols: Vec<char> = app
            .chars()
            .filter(|&c| matches!(c as u32, 0x2190..=0x2BFF | 0xD7))
            .collect();
        symbols.sort_unstable();
        symbols.dedup();
        assert!(
            symbols.contains(&'\u{2713}'),
            "scan found no UI symbols: {symbols:?}"
        );

        for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
            let font_id = egui::FontId::new(14.0, family.clone());
            let missing: Vec<String> = symbols
                .iter()
                .filter(|&&ch| !ctx.fonts_mut(|f| f.has_glyph(&font_id, ch)))
                .map(|ch| format!("{ch} U+{:04X}", *ch as u32))
                .collect();
            assert!(
                missing.is_empty(),
                "{family:?} has no glyph for {missing:?}"
            );
        }
    }

    #[test]
    #[ignore = "requires installed system fonts"]
    fn emoji_fallback_face_resolves_for_doc_emoji() {
        // Build the same definitions setup_fonts() would install: egui
        // defaults + the bundled monochrome emoji face appended last.
        let mut definitions = FontDefinitions::default();
        install_emoji_fonts(&mut definitions, true);
        // The color-glyph check needs the system color emoji font, which only
        // the Linux paths in COLOR_EMOJI_FONT_PATHS provide; where it is
        // absent (e.g. macOS) the fallback asserts above still ran, and the
        // color path is exercised wherever the font exists.
        let color_face_installed = definitions.font_data.contains_key("ColorEmoji");

        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        // Fonts aren't built until the first Context::run() pass.
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font_id = egui::FontId::proportional(16.0);
        // Debug: font_data keys and family list as egui sees them.
        ctx.fonts(|f| {
            let defs = f.definitions();
            eprintln!(
                "font_data keys: {:?}",
                defs.font_data.keys().collect::<Vec<_>>()
            );
            eprintln!(
                "Proportional chain: {:?}",
                defs.families.get(&FontFamily::Proportional)
            );
            eprintln!(
                "Monospace chain: {:?}",
                defs.families.get(&FontFamily::Monospace)
            );
        });
        // Isolate which individual face supplies each glyph: one font per chain.
        let mut with_ours = FontDefinitions::default();
        install_emoji_fonts(&mut with_ours, true);
        // egui 0.37's defaults no longer bundle NotoEmoji-Regular (only with
        // epaint's `monochrome_emoji_fonts`), so only our bundled copy is
        // checked here.
        {
            let label = "bundled:NotoEmoji";
            let name = "NotoEmoji";
            let mut single = with_ours.clone();
            single.font_data.retain(|k, _| k == name);
            *single.families.get_mut(&FontFamily::Proportional).unwrap() = vec![name.to_owned()];
            let ctx2 = egui::Context::default();
            ctx2.set_fonts(single);
            ctx2.run_ui(egui::RawInput::default(), |_| {})
                .drop_without_applying_deltas();
            let font_id = egui::FontId::proportional(16.0);
            let results: Vec<bool> = ctx2.fonts_mut(|f| {
                [
                    '\u{1F7E2}',
                    '\u{1F534}',
                    '\u{1F535}',
                    '\u{26AA}',
                    '\u{2705}',
                ]
                .iter()
                .map(|&ch| f.has_glyph(&font_id, ch))
                .collect()
            });
            eprintln!("face {label}: 🟢🔴🔵⚪✅ = {results:?}");
        }

        for ch in [
            '\u{1F7E2}',
            '\u{1F534}',
            '\u{1F535}',
            '\u{26AA}',
            '\u{2705}',
        ] {
            let resolved = ctx.fonts_mut(|f| f.has_glyph(&font_id, ch));
            assert!(
                resolved,
                "emoji {ch} should resolve through the fallback chain to NotoEmoji"
            );
        }

        // End-to-end ink check: rasterize each emoji and require actual
        // coverage in the atlas, so a cmap hit with an empty outline fails.
        for ch in ['\u{1F7E2}', '\u{1F534}', '\u{2705}'] {
            let job = egui::text::LayoutJob::simple(
                ch.to_string(),
                font_id.clone(),
                egui::Color32::WHITE,
                f32::INFINITY,
            );
            let ink = ctx.fonts_mut(|f| {
                let galley = f.layout_job(job);
                let glyph = &galley.rows[0].glyphs[0];
                let uv = glyph.uv_rect;
                let image = f.image(); // full atlas
                let [w, h] = image.size;
                let (x0, y0) = (uv.min[0] as usize, uv.min[1] as usize);
                let (x1, y1) = (uv.max[0] as usize, uv.max[1] as usize);
                let mut count = 0usize;
                for y in y0.min(h)..y1.min(h) {
                    for x in x0.min(w)..x1.min(w) {
                        if image[(x, y)].a() > 16 {
                            count += 1;
                        }
                    }
                }
                count
            });
            eprintln!("ink pixels for {ch:?}: {ink}");
            assert!(
                ink > 20,
                "emoji {ch} rasterized blank (only {ink} ink pixels)"
            );
        }

        // Color check (requires vendored epaint with the swash patch): each
        // doc emoji must resolve to the ColorEmoji face and produce genuinely
        // colored atlas pixels — saturated red/green RGB channels.
        if !color_face_installed {
            eprintln!("skip color-glyph check: no system color emoji font on this platform");
            return;
        }
        for (ch, want_channel) in [('\u{1F7E2}', "green"), ('\u{1F534}', "red")] {
            let job = egui::text::LayoutJob::simple(
                ch.to_string(),
                font_id.clone(),
                egui::Color32::WHITE,
                f32::INFINITY,
            );
            let (colored, channel_peak) = ctx.fonts_mut(|f| {
                let galley = f.layout_job(job);
                let glyph = &galley.rows[0].glyphs[0];
                let uv = glyph.uv_rect;
                let image = f.image();
                let [w, h] = image.size;
                let mut peak = 0u8;
                for y in uv.min[1] as usize..(uv.max[1] as usize).min(h) {
                    for x in uv.min[0] as usize..(uv.max[0] as usize).min(w) {
                        let px = image[(x, y)];
                        let m = match want_channel {
                            "green" => px.g(),
                            _ => px.r(),
                        };
                        // Require the color channel to dominate its counterpart.
                        let other = match want_channel {
                            "green" => px.r(),
                            _ => px.g(),
                        };
                        if px.a() > 32 && m > 48 && m as u16 > other as u16 + 16 {
                            peak = peak.max(m);
                        }
                    }
                }
                (glyph.is_color, peak)
            });
            eprintln!(
                "{ch:?}: colored flag = {colored}, {want_channel} channel peak = {channel_peak}"
            );
            // Debug: dump first few atlas pixels from the glyph region.
            ctx.fonts(|f| {
                let _ = f;
            });
            let job2 = egui::text::LayoutJob::simple(
                ch.to_string(),
                font_id.clone(),
                egui::Color32::WHITE,
                f32::INFINITY,
            );
            ctx.fonts_mut(|f| {
                let galley = f.layout_job(job2);
                let uv = galley.rows[0].glyphs[0].uv_rect;
                let image = f.image();
                let mut shown = 0;
                for y in uv.min[1] as usize..uv.max[1] as usize {
                    for x in uv.min[0] as usize..uv.max[0] as usize {
                        let px = image[(x, y)];
                        if px.a() > 0 && shown < 8 {
                            eprintln!("  atlas px ({x},{y}) = {:?}", px);
                            shown += 1;
                        }
                    }
                }
            });
            assert!(colored, "emoji {ch} did not take the color-glyph path");
            assert!(
                channel_peak > 128,
                "emoji {ch} rendered without color (peak {want_channel} = {channel_peak})"
            );
        }
    }

    #[test]
    #[ignore = "requires installed system fonts"]
    fn color_emoji_face_never_claims_ui_symbols() {
        // The real chain the app installs: egui defaults, then the emoji faces.
        let mut definitions = FontDefinitions::default();
        install_emoji_fonts(&mut definitions, true);
        assert!(
            definitions.font_data.contains_key("ColorEmoji"),
            "no system color emoji font; the test would prove nothing"
        );
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font_id = egui::FontId::proportional(16.0);
        let is_color = |ch: char| {
            ctx.fonts_mut(|f| {
                let job = egui::text::LayoutJob::simple(
                    ch.to_string(),
                    font_id.clone(),
                    egui::Color32::WHITE,
                    f32::INFINITY,
                );
                f.layout_job(job).rows[0].glyphs[0].is_color
            })
        };
        // Default-emoji characters render from the color face...
        for ch in ['\u{1F7E2}', '\u{1F534}', '\u{26AA}', '\u{2705}'] {
            assert!(is_color(ch), "{ch} should render in color");
        }
        // ...but general UI symbols must not, even though Noto Color Emoji
        // maps them: they are text-presentation characters, and the vendored
        // epaint's fallback prefers a face without color glyphs for those
        // (crates/epaint/PATCH.md). Stock 0.37 would take the first face.
        for ch in [
            '\u{25B6}', '\u{25BC}', '\u{26A0}', '\u{2714}', '\u{2192}', '\u{2713}',
        ] {
            assert!(
                !is_color(ch),
                "{ch} (UI symbol) must not render from the color emoji face"
            );
        }
    }

    /// U+FE0F (VS16) requests emoji presentation for a character that is text
    /// by default. `❤️` is `U+2764 U+FE0F`; without VS16 handling the color
    /// face refuses U+2764 (not a default emoji) and the heart renders as a
    /// white text glyph. A bare `❤` must stay text, and VS16 itself must not
    /// draw anything.
    #[test]
    #[ignore = "requires installed system fonts"]
    fn vs16_requests_the_color_face_for_text_default_characters() {
        let mut definitions = FontDefinitions::default();
        install_emoji_fonts(&mut definitions, true);
        assert!(
            definitions.font_data.contains_key("ColorEmoji"),
            "no system NotoColorEmoji.ttf; the test would prove nothing"
        );
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font_id = egui::FontId::proportional(16.0);
        let glyphs = |text: &str| {
            ctx.fonts_mut(|f| {
                let job = egui::text::LayoutJob::simple(
                    text.to_owned(),
                    font_id.clone(),
                    egui::Color32::WHITE,
                    f32::INFINITY,
                );
                f.layout_job(job).rows[0]
                    .glyphs
                    .iter()
                    .map(|g| (g.chr, g.is_color, g.advance_width))
                    .collect::<Vec<_>>()
            })
        };
        // Lay out the bare heart first, so a cache shared between the two
        // paths would make the VS16 heart (or the bare one) come out wrong.
        let bare = glyphs("\u{2764}");
        let vs16 = glyphs("\u{2764}\u{FE0F}");
        let bare_again = glyphs("\u{2764}");
        eprintln!("bare={bare:?} vs16={vs16:?} bare_again={bare_again:?}");
        assert!(!bare[0].1, "bare ❤ must stay a text glyph");
        assert!(vs16[0].1, "❤ followed by VS16 must use the color face");
        assert_eq!(vs16[1].0, '\u{FE0F}');
        assert_eq!(vs16[1].2, 0.0, "VS16 must not take up space");
        assert!(!bare_again[0].1, "VS16 lookup leaked into the bare-❤ cache");
    }

    #[test]
    #[ignore = "requires installed system fonts"]
    fn fe0e_requests_a_text_face_and_zwj_takes_no_space() {
        let mut definitions = FontDefinitions::default();
        install_emoji_fonts(&mut definitions, true);
        assert!(
            definitions.font_data.contains_key("ColorEmoji"),
            "no system NotoColorEmoji.ttf; the test would prove nothing"
        );
        let ctx = egui::Context::default();
        ctx.set_fonts(definitions);
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let font_id = egui::FontId::proportional(16.0);
        let glyphs = |text: &str| {
            ctx.fonts_mut(|f| {
                let job = egui::text::LayoutJob::simple(
                    text.to_owned(),
                    font_id.clone(),
                    egui::Color32::WHITE,
                    f32::INFINITY,
                );
                f.layout_job(job).rows[0]
                    .glyphs
                    .iter()
                    .map(|g| (g.chr, g.is_color, g.advance_width))
                    .collect::<Vec<_>>()
            })
        };
        // Bare first, then FE0E, then bare again: a cache shared between the
        // two lookups would turn one of the bare rockets monochrome.
        let bare = glyphs("\u{1F680}");
        let text = glyphs("\u{1F680}\u{FE0E}");
        let bare_again = glyphs("\u{1F680}");
        let zwj = glyphs("\u{1F468}\u{200D}\u{1F469}");
        eprintln!("bare={bare:?} fe0e={text:?} bare_again={bare_again:?} zwj={zwj:?}");
        assert!(bare[0].1, "bare 🚀 is a default emoji and stays color");
        assert!(!text[0].1, "🚀 followed by FE0E must use a text face");
        // egui 0.37 reports each glyph of a cluster with the cluster's base
        // char, so the selector is identified by position, not by `chr`.
        assert_eq!(text.len(), 2, "🚀 + FE0E lays out as two glyphs: {text:?}");
        assert_eq!(text[1].2, 0.0, "FE0E must not take up space");
        assert!(bare_again[0].1, "FE0E lookup leaked into the bare-🚀 cache");
        assert_eq!(zwj.len(), 3, "👨 ZWJ 👩 lays out as three glyphs: {zwj:?}");
        assert_eq!(zwj[1].2, 0.0, "ZWJ must not take up space");
        assert!(zwj[0].1 && zwj[2].1, "ZWJ neighbours stay color emoji");
    }

    /// #108: a mixed-direction line is laid out in visual order (UAX #9).
    ///
    /// This needs the vendored epaint's bidi layout (emilk/egui#8822, see
    /// `crates/epaint/PATCH.md`); stock epaint 0.37 keeps logical order. Only
    /// glyph positions matter, so egui's default fonts are enough: a missing
    /// glyph still gets a position, and the bidi levels come from the chars.
    #[test]
    fn mixed_direction_line_is_in_visual_order() {
        let ctx = egui::Context::default();
        ctx.run_ui(egui::RawInput::default(), |_| {})
            .drop_without_applying_deltas();
        let text = "English \u{627}\u{644}\u{639}\u{631}\u{628}\u{64A}\u{629} 123 \u{5E2}\u{5D1}\u{5E8}\u{5D9}\u{5EA} end.";
        let glyphs = ctx.fonts_mut(|f| {
            let job = egui::text::LayoutJob::simple(
                text.to_owned(),
                egui::FontId::proportional(16.0),
                egui::Color32::WHITE,
                f32::INFINITY,
            );
            f.layout_job(job).rows[0]
                .glyphs
                .iter()
                .map(|g| (g.chr, g.pos.x))
                .collect::<Vec<_>>()
        });
        let x = |c: char| {
            glyphs
                .iter()
                .find(|(chr, _)| *chr == c)
                .unwrap_or_else(|| panic!("no glyph for {c:?}: {glyphs:?}"))
                .1
        };
        // Logical order: English, Arabic (ا…ة), 123, Hebrew (ע…ת), end.
        // Visual order, left to right: English, Hebrew, 123, Arabic, end.
        assert!(x('E') < x('\u{5EA}'), "English starts the line");
        assert!(
            x('\u{5EA}') < x('\u{5E2}'),
            "Hebrew word reads right to left"
        );
        assert!(
            x('\u{5E2}') < x('1'),
            "Hebrew (later in logical order) sits left of 123"
        );
        assert!(x('1') < x('3'), "digits stay left to right");
        assert!(
            x('3') < x('\u{629}'),
            "Arabic (earlier in logical order) sits right of 123"
        );
        assert!(
            x('\u{629}') < x('\u{627}'),
            "Arabic word reads right to left"
        );
        assert!(x('\u{627}') < x('d'), "the line ends with English");
    }

    #[test]
    fn preset_mono_lists_lead_with_linux_generic_monospace_resolutions() {
        assert_eq!(
            FontPreset::Github.mono_families()[..2],
            ["Noto Sans Mono", "DejaVu Sans Mono"]
        );
        assert_eq!(
            FontPreset::Vscode.mono_families(),
            ["Droid Sans Mono", "Noto Sans Mono", "DejaVu Sans Mono"]
        );
    }

    #[test]
    #[ignore = "requires installed system fonts"]
    fn github_preset_resolves_its_body_stack_when_fonts_exist() {
        let mut collection = Collection::new(CollectionOptions::default());
        let mut source_cache = SourceCache::default();
        let mut definitions = FontDefinitions::default();
        let installed = install_regular_fonts(
            &mut collection,
            &mut source_cache,
            &mut definitions,
            None,
            None,
            FontPreset::Github.body_families(),
            true,
        );
        let Some(primary) = installed.iter().find(|f| f.primary) else {
            return; // no system fonts available in this environment
        };
        let stack = FontPreset::Github
            .body_families()
            .expect("github body list");
        assert!(
            stack.contains(&primary.selected.family.as_str()),
            "preset lead {:?} must come from the emulated stack",
            primary.selected.family
        );
    }

    /// fontique 0.11.1 panicked while building its collection when
    /// fontconfig exposed no fonts at all (`font_sort(..).unwrap()` on
    /// `NoMatch`), so md-viewer died before its first frame. fontconfig reads
    /// `FONTCONFIG_FILE` once per process, so the check runs in a child copy of
    /// this test binary pointed at an empty configuration.
    #[cfg(target_os = "linux")]
    #[test]
    fn startup_fonts_survive_a_fontconfig_with_no_fonts() {
        const CHILD: &str = "MDV_NO_FONTS_CHILD";
        const MARKER: &str = "no-fonts child: fonts built";
        if std::env::var_os(CHILD).is_some() {
            let definitions = FontLoader::new().definitions(
                None,
                FontPreset::Current,
                Look::Paper,
                FontScope::Full,
            );
            let chain = &definitions.families[&FontFamily::Proportional];
            assert!(!chain.is_empty(), "no proportional faces at all");
            for key in ["NotoEmoji", "UiSymbols"] {
                assert!(
                    definitions.font_data.contains_key(key) && chain.iter().any(|n| n == key),
                    "bundled face {key} missing: {chain:?}"
                );
            }
            // The font picker builds its own collection on a thread.
            let _ = scan_pickable_font_families();
            println!("{MARKER}");
            return;
        }

        let dir = std::env::temp_dir().join(format!("mdv-no-fonts-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let config = dir.join("fonts.conf");
        std::fs::write(
            &config,
            "<?xml version=\"1.0\"?>\n<fontconfig></fontconfig>\n",
        )
        .unwrap();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "system_fonts::tests::startup_fonts_survive_a_fontconfig_with_no_fonts",
                "--nocapture",
                "--test-threads=1",
            ])
            .env(CHILD, "1")
            .env("FONTCONFIG_FILE", &config)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && stdout.contains(MARKER),
            "child failed ({}):\n{stdout}\n{stderr}",
            output.status
        );
    }
}
