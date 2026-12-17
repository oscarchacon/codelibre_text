//! egui views. Each one draws a view model and reports what the user did as
//! [`UiEvent`](interface_adapters::controllers::ui_controller::UiEvent)s; views never change
//! application state themselves (the one exception, typing into the text area, is explained in
//! [`editor_view`]). Fixed labels come from the read-only
//! [`Translations`](entities::localization::Translations) they receive, in the interface language.

pub mod context_menu;
pub mod dialogs;
pub mod drag_select;
pub mod editor_view;
pub mod find_panel;
pub mod input_panel;
pub mod menu_bar;
pub mod minihtml_view;
pub mod minimap;
#[cfg(target_os = "macos")]
pub mod native_menu;
pub mod output_panel;
pub mod quick_panel;
pub mod row_padding;
pub mod scrolling;
pub mod side_bar;
pub mod status_bar;
pub mod tabs;
pub mod text_fonts;
pub mod text_layout;
pub mod theme;
