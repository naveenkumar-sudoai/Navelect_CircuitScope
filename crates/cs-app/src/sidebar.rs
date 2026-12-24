use std::cmp::Ordering;

use circuitscope_core::{Footprint, ItemRef, Severity};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, RichText, Sense, Stroke, Ui, vec2,
};

use crate::document::{Document, LayerView};
use crate::theme;
use crate::widgets::{badge, empty_state, ghost_button, section_label};
use crate::workspace::{LeftTab, ViewMode};

enum SidebarAction {
    Select(ItemRef),
    SelectNet(String),
    ToggleLayer2D(usize),
    ToggleLayer3D(usize),
    IsolateLayer(usize),
}

pub fn show(
    ui: &mut Ui,
    document: &mut Document,
    view_mode: ViewMode,
    tab: &mut LeftTab,
    query: &mut String,
) {
    let issue_count = document.project.board.findings.len();
    ui.add_space(8.0);
    ui.label(
        RichText::new("PROJECT EXPLORER")
            .font(FontId::new(9.0, theme::family_semibold()))
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(2.0);

    let tab_width = ((ui.available_width() - 3.0 * (LeftTab::ALL.len() - 1) as f32)
        / LeftTab::ALL.len() as f32)
        .max(44.0);
    let previous_tab = *tab;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0;
        ui.spacing_mut().button_padding = vec2(3.0, 6.0);
        for candidate in LeftTab::ALL {
            let label = if candidate == LeftTab::Issues && issue_count > 0 {
                format!("Issues {issue_count}")
            } else {
                candidate.label().to_owned()
            };
            let selected = *tab == candidate;
            let response = ui.add(
                egui::Button::new(
                    RichText::new(label)
                        .font(FontId::new(11.0, theme::family_semibold()))
                        .color(if selected {
                            theme::ACCENT_BRIGHT
                        } else {
                            theme::TEXT_DIM
                        }),
                )
                .fill(if selected {
                    theme::ACCENT_BG
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if selected {
                    Stroke::new(1.0, theme::ACCENT_DEEP)
                } else {
                    Stroke::NONE
                })
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(tab_width, 30.0)),
            );
            if response.clicked() {
                *tab = candidate;
            }
        }
    });
    if previous_tab != *tab {
        query.clear();
    }
    ui.add_space(6.0);
    crate::widgets::subtle_divider(ui);
    ui.add_space(4.0);

    let action = match *tab {
        LeftTab::Layers => layers_tab(ui, document, view_mode),
        LeftTab::Components => components_tab(ui, document, query),
        LeftTab::Nets => nets_tab(ui, document, query),
        LeftTab::Issues => issues_tab(ui, document),
        LeftTab::Analysis => {
            crate::analysis::show(ui, document, query);
            None
        }
    };

    if let Some(action) = action {
        match action {
            SidebarAction::Select(item) => document.select(Some(item)),
            SidebarAction::SelectNet(name) => document.select_net(&name),
            SidebarAction::ToggleLayer2D(index) => document.toggle_visibility_2d(index),
            SidebarAction::ToggleLayer3D(index) => document.toggle_visibility_3d(index),
            SidebarAction::IsolateLayer(index) => document.isolate_layer(index, view_mode),
        }
    }
}

fn layers_tab(ui: &mut Ui, document: &Document, view_mode: ViewMode) -> Option<SidebarAction> {
    let mut action = None;
    let selected_layer = match &document.selected {
        Some(ItemRef::Layer(name)) => document.layers.iter().position(|layer| &layer.name == name),
        _ => None,
    };
    let selected_active = selected_layer.is_some_and(|index| {
        document
            .layers
            .get(index)
            .is_some_and(|layer| layer_active_in_view(layer, view_mode))
    });
    ui.horizontal(|ui| {
        let heading = match view_mode {
            ViewMode::TwoD => format!(
                "VISIBILITY  ·  2D {}",
                document.view2d.side.label().to_ascii_uppercase()
            ),
            ViewMode::ThreeD => "VISIBILITY  ·  3D".to_owned(),
        };
        ui.label(
            RichText::new(heading)
                .font(FontId::new(9.0, theme::family_semibold()))
                .color(theme::TEXT_MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let solo = ui.add_enabled(
                selected_active,
                egui::Button::new(
                    RichText::new("Solo")
                        .font(FontId::new(9.5, theme::family_semibold()))
                        .color(if selected_active {
                            theme::TEXT_DIM
                        } else {
                            theme::TEXT_MUTED
                        }),
                )
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(5))
                .min_size(vec2(0.0, 22.0)),
            );
            if solo
                .on_hover_text("Show only the selected layer in this view")
                .clicked()
                && let Some(index) = selected_layer
            {
                action = Some(SidebarAction::IsolateLayer(index));
            }
        });
    });
    ui.add_space(4.0);

    let mut document_action = action;
    let mut draw_layer = |ui: &mut Ui, layer: &LayerView, index: usize| {
        if let Some(next) = layer_row(ui, layer, index, view_mode, &document.selected) {
            document_action = Some(next);
        }
    };

    crate::widgets::scroll_area(ui, |ui| {
        section_label(ui, "Copper");
        for (index, layer) in document.layers.iter().enumerate() {
            if layer.is_copper {
                draw_layer(ui, layer, index);
            }
        }
        ui.add_space(10.0);
        section_label(ui, "Technical");
        let mut shown = 0;
        for (index, layer) in document.layers.iter().enumerate() {
            if layer.is_copper {
                continue;
            }
            let is_silk = layer.name.contains("Silk");
            if view_mode == ViewMode::ThreeD && !is_silk {
                continue;
            }
            draw_layer(ui, layer, index);
            shown += 1;
        }
        if shown == 0 {
            empty_state(
                ui,
                "No technical layers",
                "The imported board has no silkscreen, fabrication or outline graphics.",
            );
        }
        ui.add_space(8.0);
        if view_mode == ViewMode::ThreeD {
            ui.label(
                RichText::new(
                    "3D shows copper and silkscreen. Use the 2D view to inspect masks, paste, fab and courtyard layers.",
                )
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
            );
        }
    });
    document_action
}

fn layer_active_in_view(layer: &LayerView, view_mode: ViewMode) -> bool {
    match view_mode {
        ViewMode::TwoD => true,
        ViewMode::ThreeD => layer.is_copper || layer.name.contains("Silk"),
    }
}

fn layer_row(
    ui: &mut Ui,
    layer: &LayerView,
    index: usize,
    view_mode: ViewMode,
    selected: &Option<ItemRef>,
) -> Option<SidebarAction> {
    let mut action = None;
    let is_selected = matches!(selected, Some(ItemRef::Layer(name)) if name == &layer.name);
    let active = layer_active_in_view(layer, view_mode);
    let mut visible = match view_mode {
        ViewMode::TwoD => layer.visible_2d,
        ViewMode::ThreeD => layer.visible_3d,
    };

    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 7.0;
        let checkbox = ui.add_enabled(active, egui::Checkbox::new(&mut visible, ""));
        if checkbox.changed() {
            action = Some(match view_mode {
                ViewMode::TwoD => SidebarAction::ToggleLayer2D(index),
                ViewMode::ThreeD => SidebarAction::ToggleLayer3D(index),
            });
        }
        let (swatch, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
        ui.painter().rect_filled(
            swatch,
            CornerRadius::same(3),
            if active {
                layer.color
            } else {
                layer.color.gamma_multiply(0.35)
            },
        );
        let name_color = if is_selected {
            theme::ACCENT_BRIGHT
        } else if active {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        };
        let label = ui.selectable_label(
            is_selected,
            RichText::new(&layer.name)
                .font(FontId::new(11.2, theme::family_mono()))
                .color(name_color),
        );
        if label.clicked() {
            action = Some(SidebarAction::Select(ItemRef::Layer(layer.name.clone())));
        }
        if !active {
            label.on_hover_text("Not shown in the active view");
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(layer.content.to_string())
                    .font(FontId::new(9.5, theme::family_mono()))
                    .color(theme::TEXT_MUTED),
            );
        });
        if is_selected {
            let (marker, _) = ui.allocate_exact_size(vec2(2.0, 18.0), Sense::hover());
            ui.painter().rect_filled(marker, 1.0, theme::ACCENT);
        }
    });
    if let Some(user_name) = &layer.user_name
        && user_name != &layer.name
    {
        row.response
            .on_hover_text(format!("{}  ·  {} items", user_name, layer.content));
    }
    action
}

struct PartRow {
    index: usize,
    reference: String,
    value: String,
    library: String,
    secondary: String,
}

fn components_tab(ui: &mut Ui, document: &Document, query: &mut String) -> Option<SidebarAction> {
    let board = &document.project.board;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("COMPONENTS")
                .font(FontId::new(9.0, theme::family_semibold()))
                .color(theme::TEXT_MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(board.footprints.len().to_string())
                    .font(FontId::new(9.5, theme::family_mono()))
                    .color(theme::TEXT_MUTED),
            );
        });
    });
    ui.add_space(3.0);
    ui.add(
        egui::TextEdit::singleline(query)
            .hint_text("Search reference, value, MPN, LCSC…")
            .desired_width(f32::INFINITY)
            .font(FontId::new(11.5, egui::FontFamily::Proportional)),
    );
    ui.add_space(6.0);

    let needle = query.trim().to_ascii_lowercase();
    let mut rows = Vec::new();
    for (index, footprint) in board.footprints.iter().enumerate() {
        let mut haystack = format!(
            "{} {} {}",
            footprint.reference, footprint.value, footprint.library_id
        );
        for (key, value) in &footprint.properties {
            haystack.push(' ');
            haystack.push_str(key);
            haystack.push(' ');
            haystack.push_str(value);
        }
        if !needle.is_empty() && !haystack.to_ascii_lowercase().contains(&needle) {
            continue;
        }
        let library = footprint
            .library_id
            .rsplit(':')
            .next()
            .unwrap_or(&footprint.library_id)
            .to_owned();
        let secondary = component_secondary(footprint);
        rows.push(PartRow {
            index,
            reference: footprint.reference.clone(),
            value: footprint.value.clone(),
            library,
            secondary,
        });
    }
    rows.sort_by(|a, b| natural_reference_cmp(&a.reference, &b.reference));

    let count = rows.len();
    let mut action = None;
    if rows.is_empty() {
        empty_state(
            ui,
            if needle.is_empty() {
                "No components"
            } else {
                "No matching components"
            },
            if needle.is_empty() {
                "No footprints were imported from this board."
            } else {
                "Try a reference designator, value, manufacturer part number or LCSC code."
            },
        );
        return None;
    }
    crate::widgets::scroll_area(ui, |ui| {
        for row in &rows {
            let selected = matches!(
                document.selected,
                Some(ItemRef::Footprint(index)) if index == row.index
            );
            if component_row(ui, row, selected).clicked() {
                action = Some(SidebarAction::Select(ItemRef::Footprint(row.index)));
            }
        }
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!("{count} of {} components", board.footprints.len()))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    });
    action
}

fn component_row(ui: &mut Ui, row: &PartRow, selected: bool) -> egui::Response {
    let height = 46.0;
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click());
    let painter = ui.painter_at(rect);
    if selected {
        painter.rect_filled(rect, CornerRadius::same(6), theme::ACCENT_BG);
    } else if response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(6), theme::CARD);
    }
    if selected {
        painter.rect_filled(
            egui::Rect::from_min_size(rect.left_top() + vec2(0.0, 6.0), vec2(2.0, height - 12.0)),
            1.0,
            theme::ACCENT,
        );
    }

    let reference_color = if selected {
        theme::ACCENT_BRIGHT
    } else {
        theme::TEXT
    };
    let reference = painter.layout_no_wrap(
        row.reference.clone(),
        FontId::new(12.0, theme::family_semibold()),
        reference_color,
    );
    let reference_width = reference.size().x;
    painter.galley(
        rect.left_top() + vec2(10.0, 6.0),
        reference,
        reference_color,
    );
    painter.text(
        rect.left_top() + vec2(10.0 + reference_width + 8.0, 8.0),
        Align2::LEFT_TOP,
        truncate(&row.value, 18),
        FontId::new(11.0, egui::FontFamily::Proportional),
        theme::TEXT_DIM,
    );

    let mut secondary = row.library.clone();
    if !row.secondary.is_empty() {
        secondary.push_str("  ·  ");
        secondary.push_str(&row.secondary);
    }
    painter.text(
        rect.left_bottom() + vec2(10.0, -6.0),
        Align2::LEFT_BOTTOM,
        truncate(&secondary, 38),
        FontId::new(9.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn component_secondary(footprint: &Footprint) -> String {
    let mut fields = Vec::new();
    for (key, value) in &footprint.properties {
        let lower = key.to_ascii_lowercase();
        if value.trim().is_empty() {
            continue;
        }
        if lower.contains("lcsc") {
            fields.push(format!("LCSC {value}"));
        } else if lower.contains("mpn") || lower.contains("manufacturer part") {
            fields.push(value.clone());
        }
    }
    fields.sort();
    fields.dedup();
    fields.join("  ·  ")
}

fn nets_tab(ui: &mut Ui, document: &Document, query: &mut String) -> Option<SidebarAction> {
    let board = &document.project.board;
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("NETS")
                .font(FontId::new(9.0, theme::family_semibold()))
                .color(theme::TEXT_MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(
                RichText::new(board.nets.len().to_string())
                    .font(FontId::new(9.5, theme::family_mono()))
                    .color(theme::TEXT_MUTED),
            );
        });
    });
    ui.add_space(3.0);
    ui.add(
        egui::TextEdit::singleline(query)
            .hint_text("Search nets…")
            .desired_width(f32::INFINITY)
            .font(FontId::new(11.5, egui::FontFamily::Proportional)),
    );
    ui.add_space(6.0);

    let needle = query.trim().to_ascii_lowercase();
    let nets: Vec<_> = board
        .nets
        .values()
        .filter(|net| needle.is_empty() || net.name.to_ascii_lowercase().contains(&needle))
        .collect();
    if nets.is_empty() {
        empty_state(ui, "No matching nets", "Try a different net name.");
        return None;
    }
    let mut action = None;
    crate::widgets::scroll_area(ui, |ui| {
        for net in nets {
            let selected = document.highlight_net.as_deref() == Some(net.name.as_str());
            let (rect, response) =
                ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::click());
            let painter = ui.painter_at(rect);
            if selected {
                painter.rect_filled(rect, CornerRadius::same(6), theme::ACCENT_BG);
                painter.rect_filled(
                    egui::Rect::from_min_size(rect.left_top() + vec2(0.0, 7.0), vec2(2.0, 24.0)),
                    1.0,
                    theme::ACCENT,
                );
            } else if response.hovered() {
                painter.rect_filled(rect, CornerRadius::same(6), theme::CARD);
            }
            painter.text(
                rect.left_top() + vec2(10.0, 6.0),
                Align2::LEFT_TOP,
                truncate(&net.name, 24),
                FontId::new(11.0, theme::family_mono()),
                if selected {
                    theme::ACCENT_BRIGHT
                } else {
                    theme::TEXT
                },
            );
            painter.text(
                rect.left_bottom() + vec2(10.0, -6.0),
                Align2::LEFT_BOTTOM,
                format!(
                    "{} pads  ·  {:.1} mm copper  ·  {} vias",
                    net.pads, net.track_length_mm, net.vias
                ),
                FontId::new(9.2, egui::FontFamily::Proportional),
                theme::TEXT_MUTED,
            );
            if response
                .on_hover_text(if selected {
                    "Clear net highlight"
                } else {
                    "Highlight connected copper and inspect this net"
                })
                .clicked()
            {
                action = Some(SidebarAction::SelectNet(net.name.clone()));
            }
        }
        ui.add_space(6.0);
        ui.label(
            RichText::new("Click a net to highlight its copper in the 2D and 3D views.")
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    });
    action
}

fn issues_tab(ui: &mut Ui, document: &Document) -> Option<SidebarAction> {
    let findings = &document.project.board.findings;
    let errors = findings
        .iter()
        .filter(|finding| finding.severity == Severity::Error)
        .count();
    let warnings = findings
        .iter()
        .filter(|finding| finding.severity == Severity::Warning)
        .count();
    let infos = findings
        .iter()
        .filter(|finding| finding.severity == Severity::Info)
        .count();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        if errors > 0 {
            badge(ui, &format!("{errors} ERRORS"), theme::ERROR);
        }
        if warnings > 0 {
            badge(ui, &format!("{warnings} WARNINGS"), theme::WARNING);
        }
        if infos > 0 {
            badge(ui, &format!("{infos} INFO"), theme::SIGNAL);
        }
    });
    ui.add_space(3.0);
    ui.label(
        RichText::new("Structural checks from import. This is not an electrical DRC sign-off.")
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
    ui.add_space(5.0);

    let mut action = None;
    crate::widgets::scroll_area(ui, |ui| {
        for finding in findings {
            let color = match finding.severity {
                Severity::Info => theme::SIGNAL,
                Severity::Warning => theme::WARNING,
                Severity::Error => theme::ERROR,
            };
            egui::Frame::new()
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        crate::widgets::dot(ui, color, 10.0);
                        ui.label(
                            RichText::new(&finding.title)
                                .font(FontId::new(11.5, theme::family_semibold()))
                                .color(theme::TEXT),
                        );
                    });
                    ui.add(
                        egui::Label::new(
                            RichText::new(&finding.detail)
                                .font(FontId::new(10.3, egui::FontFamily::Proportional))
                                .color(theme::TEXT_DIM),
                        )
                        .wrap(),
                    );
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(&finding.code)
                                .font(FontId::new(9.0, theme::family_mono()))
                                .color(theme::TEXT_MUTED),
                        );
                        if !matches!(finding.item, ItemRef::Board) {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ghost_button(ui, "Inspect").clicked() {
                                    action = Some(SidebarAction::Select(finding.item.clone()));
                                }
                            });
                        }
                    });
                });
            ui.add_space(2.0);
        }
    });
    action
}

fn natural_reference_cmp(a: &str, b: &str) -> Ordering {
    let split = |value: &str| -> (String, u64) {
        let pivot = value
            .rfind(|character: char| !character.is_ascii_digit())
            .map(|index| index + 1)
            .unwrap_or(0);
        let prefix = value[..pivot].to_ascii_lowercase();
        let number = value[pivot..].parse::<u64>().unwrap_or(0);
        (prefix, number)
    };
    split(a).cmp(&split(b)).then_with(|| a.cmp(b))
}

fn truncate(value: &str, limit: usize) -> String {
    if value.chars().count() <= limit {
        return value.to_owned();
    }
    let mut result: String = value.chars().take(limit.saturating_sub(1)).collect();
    result.push('…');
    result
}
