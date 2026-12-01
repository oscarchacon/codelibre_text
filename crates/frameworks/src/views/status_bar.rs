//! Status bar: caret position, plugins' statuses and messages on the left; indentation, line
//! endings, encoding and syntax on the right, each shown as its `show_*` setting says. As in
//! Sublime, a click on the indentation, the line endings or the encoding opens its menu
//! (`Indentation`, `Line Endings`, `Encoding.sublime-menu`), on the syntax the palette.

use egui::{RichText, Sense, Ui};
use entities::localization::Translations;
use entities::menu::{ContextMenuTarget, StatusBarMenu};
use interface_adapters::controllers::ui_controller::UiEvent;
use interface_adapters::view_models::{ContextMenuViewModel, StatusBarViewModel};

use super::menu_bar;
use super::theme::Chrome;

pub fn show(
    ui: &mut Ui,
    chrome: &Chrome,
    text: &Translations,
    status: &StatusBarViewModel,
    menu: Option<&ContextMenuViewModel>,
    events: &mut Vec<UiEvent>,
) {
    let small = |s: &str| RichText::new(s).size(12.0).color(chrome.fg_dim);
    ui.horizontal_centered(|ui| {
        ui.add_space(8.0);
        if status.overwrite {
            ui.label(RichText::new("OVR").size(12.0).color(chrome.fg_dim));
            ui.add_space(8.0);
        }
        ui.label(small(&status.position));
        for plugin_status in &status.plugin_statuses {
            ui.add_space(12.0);
            ui.label(small(plugin_status));
        }
        if let Some(message) = &status.message {
            ui.add_space(16.0);
            ui.label(RichText::new(message).size(12.0).color(chrome.fg));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(8.0);
            if let Some(syntax) = &status.syntax {
                let link = ui.add(egui::Label::new(small(syntax)).sense(Sense::CLICK));
                if link.on_hover_text(text.tr("Set syntax")).clicked() {
                    events.push(UiEvent::SyntaxClicked);
                }
                ui.add_space(14.0);
            }
            let parts = [
                (&status.encoding, StatusBarMenu::Encoding),
                (&status.line_ending, StatusBarMenu::LineEndings),
                (&status.indentation, StatusBarMenu::Indentation),
            ];
            for (caption, kind) in parts {
                if let Some(caption) = caption {
                    menu_part(ui, small(caption), kind, menu, events);
                    ui.add_space(14.0);
                }
            }
        });
    });
}

/// A part of the status bar that opens its menu on a click. While the menu is open it says so
/// every frame; its entries come a frame later, as a context menu's.
fn menu_part(
    ui: &mut Ui,
    caption: RichText,
    kind: StatusBarMenu,
    menu: Option<&ContextMenuViewModel>,
    events: &mut Vec<UiEvent>,
) {
    let target = ContextMenuTarget::StatusBar(kind);
    let button = egui::Button::new(caption).frame(false);
    egui::menu::menu_custom_button(ui, button, |ui| {
        events.push(UiEvent::ContextMenu(Some(target.clone())));
        let Some(menu) = menu.filter(|m| m.target == target) else {
            return;
        };
        ui.set_min_width(220.0);
        menu_bar::entries(ui, &menu.entries, events);
    });
}
