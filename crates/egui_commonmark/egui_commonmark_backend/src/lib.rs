//! Shared code for egui_commonmark and egui_commonmark_macro. Breaking changes will happen and
//! should ideally not be relied upon. Only items that can been seen in this documentation
//! can be safely used directly.

#[doc(hidden)]
pub mod alerts;
#[doc(hidden)]
mod box_lines;
#[cfg(feature = "better_syntax_highlighting")]
mod code_colours;
#[cfg(feature = "better_syntax_highlighting")]
mod code_languages;
pub mod details;
#[doc(hidden)]
#[cfg(feature = "mermaid")]
pub mod diagram;
#[doc(hidden)]
pub mod elements;
#[doc(hidden)]
pub mod glue;
#[doc(hidden)]
pub mod html;
#[doc(hidden)]
pub mod html_table;
#[cfg(feature = "mermaid")]
mod mermaid_theme;
pub mod misc;
#[doc(hidden)]
pub mod pulldown;
#[doc(hidden)]
pub mod text_places;
pub mod typography;

#[cfg(feature = "embedded_image")]
mod data_url_loader;

// For ease of use in proc macros
#[doc(hidden)]
pub use {
    alerts::{alert_ui, Alert, AlertBundle},
    // Pretty much every single element in this module is used by the proc macros
    elements::*,
    misc::{prepare_show, CodeBlock, CommonMarkOptions, Image, Link},
    typography::{Measurement, TypographyConfig},
};

// The only struct that is allowed to use directly. (If one does not need egui_commonmark)
pub use misc::CommonMarkCache;

#[cfg(feature = "math")]
pub use misc::{
    cached_inline_math_height, cached_inline_math_size, render_math, seed_inline_math_size_for_test,
};

#[cfg(feature = "math")]
pub use misc::warm_math_fonts;

/// Takes [`egui::Ui`], the math text to be rendered and whether it is inline
pub type RenderMathFn = dyn Fn(&mut egui::Ui, &str, bool);
/// Takes [`egui::Ui`] and the html text to be rendered/used
pub type RenderHtmlFn = dyn Fn(&mut egui::Ui, &str);
