use std::collections::BTreeSet;

use circuitscope_core::{Board, Footprint, ItemRef, PadKind, Severity, StackupKind};
use eframe::egui::{self, Align, CornerRadius, FontId, Frame, Layout, RichText, Stroke, Ui};

use crate::document::Document;
use crate::theme;
use crate::widgets::{badge, ghost_button, metric_row, scroll_area, section_label, severity_color};

pub enum InspectorAction {
    Select(ItemRef),
    ClearSelection,
    Fit,
}

pub fn show(ui: &mut Ui, document: &Document) -> Option<InspectorAction> {
    let mut action = None;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("INSPECTOR")
                .font(FontId::new(9.0, theme::family_semibold()))
                .color(theme::TEXT_MUTED),
        );
        if document.selected.is_some() {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ghost_button(ui, "Board overview").clicked() {
                    action = Some(InspectorAction::ClearSelection);
                }
            });
        }
    });
    ui.add_space(2.0);
    crate::widgets::subtle_divider(ui);
    ui.add_space(2.0);

    scroll_area(ui, |ui| match &document.selected {
        None => board_overview(ui, document, &mut action),
        Some(ItemRef::Board) => board_overview(ui, document, &mut action),
        Some(ItemRef::Footprint(index)) => footprint_inspector(ui, document, *index, &mut action),
        Some(ItemRef::Pad(footprint, pad)) => {
            pad_inspector(ui, document, *footprint, *pad, &mut action)
        }
        Some(ItemRef::Track(index)) => track_inspector(ui, document, *index, &mut action),
        Some(ItemRef::Via(index)) => via_inspector(ui, document, *index, &mut action),
        Some(ItemRef::Zone(index)) => zone_inspector(ui, document, *index, &mut action),
        Some(ItemRef::Net(name)) => net_inspector(ui, document, name, &mut action),
        Some(ItemRef::Layer(name)) => layer_inspector(ui, document, name),
    });
    action
}

fn board_overview(ui: &mut Ui, document: &Document, action: &mut Option<InspectorAction>) {
    let board = &document.project.board;
    ui.label(
        RichText::new(&document.project.name)
            .font(FontId::new(22.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    ui.horizontal(|ui| {
        badge(ui, "BOARD", theme::SIGNAL);
        if board.outline.bounds.is_none() {
            badge(ui, "OUTLINE MISSING", theme::WARNING);
        } else if board.outline.closed {
            badge(ui, "OUTLINE CLOSED", theme::SUCCESS);
        } else {
            badge(ui, "OUTLINE OPEN / FALLBACK", theme::WARNING);
        }
    });
    ui.add_space(4.0);
    if ghost_button(ui, "Fit both views").clicked() {
        *action = Some(InspectorAction::Fit);
    }

    section(ui, "Source");
    metric_row(ui, "File", &file_label(&document.project.board_path));
    metric_row(
        ui,
        "Format",
        board.source.format_version.as_deref().unwrap_or("unknown"),
    );
    metric_row(
        ui,
        "Generator",
        &format!(
            "{} {}",
            board.source.generator.as_deref().unwrap_or("unknown"),
            board.source.generator_version.as_deref().unwrap_or("")
        ),
    );
    prop_text(
        ui,
        "Path",
        &document.project.board_path.display().to_string(),
        3,
    );

    section(ui, "Geometry");
    if let Some(bounds) = board.bounds() {
        metric_row(
            ui,
            "Extent",
            &format!("{:.2} × {:.2} mm", bounds.width(), bounds.height()),
        );
    } else {
        no_value(ui, "Extent");
    }
    metric_row(
        ui,
        "Thickness",
        &if board.thickness_mm > 0.0 {
            format!("{:.3} mm", board.thickness_mm)
        } else {
            "not specified".to_owned()
        },
    );
    metric_row(ui, "Copper layers", &board.copper_layers.len().to_string());
    metric_row(ui, "Footprints", &board.stats.footprints.to_string());
    metric_row(ui, "Pads", &board.stats.pads.to_string());
    metric_row(ui, "Tracks", &board.stats.tracks.to_string());
    metric_row(
        ui,
        "Track length",
        &format!("{:.2} mm", board.stats.track_length_mm),
    );
    metric_row(ui, "Vias", &board.stats.vias.to_string());
    metric_row(ui, "Zones", &board.stats.zones.to_string());
    metric_row(ui, "Nets", &board.stats.nets.to_string());

    section(ui, "Stackup");
    if board.stackup.is_empty() {
        ui.label(
            RichText::new("No stackup was defined in the board file.")
                .font(FontId::new(11.0, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    } else {
        for layer in &board.stackup {
            ui.horizontal(|ui| {
                let marker = match layer.kind {
                    StackupKind::Copper => theme::COPPER,
                    StackupKind::Dielectric => theme::ACCENT,
                    StackupKind::SolderMask => theme::SUCCESS,
                    _ => theme::TEXT_MUTED,
                };
                let (swatch, _) =
                    ui.allocate_exact_size(egui::vec2(2.0, 17.0), egui::Sense::hover());
                ui.painter()
                    .rect_filled(swatch, CornerRadius::same(2), marker);
                ui.label(
                    RichText::new(&layer.name)
                        .font(FontId::new(10.0, theme::family_mono()))
                        .color(theme::TEXT_DIM),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(
                            layer
                                .thickness_mm
                                .map(format_thickness)
                                .unwrap_or_else(|| "—".into()),
                        )
                        .font(FontId::new(9.5, theme::family_mono()))
                        .color(theme::TEXT_MUTED),
                    );
                });
            });
            if let Some(material) = &layer.material {
                let detail = match (layer.epsilon_r, layer.loss_tangent) {
                    (Some(er), Some(loss)) => format!("{material} · εr {er:.2} · tanδ {loss:.3}"),
                    (Some(er), None) => format!("{material} · εr {er:.2}"),
                    _ => material.clone(),
                };
                ui.label(
                    RichText::new(detail)
                        .font(FontId::new(9.6, egui::FontFamily::Proportional))
                        .color(theme::TEXT_MUTED),
                );
            }
        }
    }

    section(ui, "Findings");
    let errors = board
        .findings
        .iter()
        .filter(|finding| finding.severity == Severity::Error)
        .count();
    let warnings = board
        .findings
        .iter()
        .filter(|finding| finding.severity == Severity::Warning)
        .count();
    let infos = board
        .findings
        .iter()
        .filter(|finding| finding.severity == Severity::Info)
        .count();
    ui.label(
        RichText::new(format!(
            "{errors} errors  ·  {warnings} warnings  ·  {infos} information"
        ))
        .font(FontId::new(11.0, theme::family_mono()))
        .color(theme::TEXT_DIM),
    );
    if let Some(first) = board.findings.first() {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            crate::widgets::dot(ui, severity_color(first.severity), 10.0);
            ui.label(
                RichText::new(&first.title)
                    .font(FontId::new(11.2, theme::family_semibold()))
                    .color(theme::TEXT),
            );
        });
        ui.label(
            RichText::new(&first.detail)
                .font(FontId::new(10.3, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }

    section(ui, "Provenance");
    ui.label(
        RichText::new("KICAD FILE")
            .font(FontId::new(9.0, theme::family_semibold()))
            .color(theme::SIGNAL),
    );
    ui.label(
        RichText::new(
            "Geometry, stackup, component and net values above come from the imported KiCad board. Track length is centreline geometry, not an extracted electrical parameter.",
        )
        .font(FontId::new(10.4, egui::FontFamily::Proportional))
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(5.0);
    ui.label(
        RichText::new("VISUAL ESTIMATE")
            .font(FontId::new(9.0, theme::family_semibold()))
            .color(theme::WARNING),
    );
    ui.label(
        RichText::new(
            "3D package bodies use a coarse envelope derived from package type. STEP/VRML tessellation is not enabled in this foundation build.",
        )
        .font(FontId::new(10.4, egui::FontFamily::Proportional))
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(5.0);
    Frame::new()
        .fill(theme::ACCENT_BG)
        .stroke(Stroke::new(1.0, theme::ACCENT_DEEP))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::same(9))
        .show(ui, |ui| {
            ui.label(
                RichText::new(
                    "Import and visualisation are active. No thermal, current-density, parasitic or electromagnetic simulation results are loaded or implied.",
                )
                .font(FontId::new(10.3, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
            );
        });
    ui.add_space(14.0);
}

fn footprint_inspector(
    ui: &mut Ui,
    document: &Document,
    index: usize,
    action: &mut Option<InspectorAction>,
) {
    let board = &document.project.board;
    let Some(footprint) = board.footprints.get(index) else {
        no_value(ui, "Component");
        return;
    };
    let reference = if footprint.reference.trim().is_empty() {
        "Unreferenced"
    } else {
        &footprint.reference
    };
    ui.label(
        RichText::new(reference)
            .font(FontId::new(23.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    if !footprint.value.is_empty() {
        ui.label(
            RichText::new(&footprint.value)
                .font(FontId::new(13.5, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
        );
    }
    ui.horizontal(|ui| {
        badge(ui, "COMPONENT", theme::ACCENT);
        if footprint
            .attributes
            .iter()
            .any(|attribute| attribute == "dnp")
        {
            badge(ui, "DNP", theme::WARNING);
        }
        if footprint
            .attributes
            .iter()
            .any(|attribute| attribute == "board_only")
        {
            badge(ui, "BOARD ONLY", theme::TEXT_DIM);
        }
    });
    ui.label(
        RichText::new(&footprint.library_id)
            .font(FontId::new(10.3, theme::family_mono()))
            .color(theme::TEXT_MUTED),
    );

    section(ui, "Identity");
    if let Some(mpn) = find_property(footprint, &["mpn", "manufacturer part", "part number"]) {
        metric_row(ui, "MPN", mpn);
    } else {
        no_value(ui, "MPN");
    }
    if let Some(manufacturer) = find_property(footprint, &["manufacturer"]) {
        metric_row(ui, "Manufacturer", manufacturer);
    } else {
        no_value(ui, "Manufacturer");
    }
    if let Some(lcsc) = find_property(footprint, &["lcsc"]) {
        metric_row(ui, "LCSC", lcsc);
    } else {
        no_value(ui, "LCSC");
    }
    if let Some(datasheet) = find_property(footprint, &["datasheet"]) {
        metric_row(ui, "Datasheet", datasheet);
    } else if !footprint.description.trim().is_empty() {
        ui.label(
            RichText::new(&footprint.description)
                .font(FontId::new(10.4, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    } else {
        ui.label(
            RichText::new("No manufacturer part metadata in the board file.")
                .font(FontId::new(10.4, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }

    section(ui, "Placement");
    metric_row(ui, "Layer", &footprint.layer);
    metric_row(ui, "Side", if footprint.is_back { "Bottom" } else { "Top" });
    metric_row(
        ui,
        "Position",
        &format!(
            "X {:.3}  Y {:.3} mm",
            footprint.position.x, footprint.position.y
        ),
    );
    metric_row(ui, "Rotation", &format!("{:.1}°", footprint.rotation_deg));
    metric_row(ui, "Pads", &footprint.pads.len().to_string());
    if let Some(bounds) = footprint.bounds {
        metric_row(
            ui,
            "Envelope",
            &format!("{:.2} × {:.2} mm", bounds.width(), bounds.height()),
        );
    }
    if !footprint.attributes.is_empty() {
        metric_row(ui, "Attributes", &footprint.attributes.join(", "));
    }

    let nets: BTreeSet<String> = footprint
        .pads
        .iter()
        .filter_map(|pad| pad.net.clone())
        .collect();
    section(ui, "Connected nets");
    if nets.is_empty() {
        ui.label(
            RichText::new("No pad is assigned to a net.")
                .font(FontId::new(10.4, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    } else {
        net_chips(ui, &nets, action);
        ui.label(
            RichText::new(
                "A net name is imported connectivity metadata. It is not an operating current.",
            )
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
        );
    }

    section(ui, "Pads");
    egui::CollapsingHeader::new(format!("{} pads", footprint.pads.len()))
        .default_open(footprint.pads.len() <= 8)
        .show(ui, |ui| {
            for (pad_index, pad) in footprint.pads.iter().enumerate() {
                let label = format!(
                    "{}  ·  {}  ·  {}",
                    if pad.number.is_empty() {
                        "—"
                    } else {
                        &pad.number
                    },
                    pad.net.as_deref().unwrap_or("no net"),
                    pad_kind_label(pad.kind)
                );
                if ui
                    .selectable_label(
                        false,
                        RichText::new(label).font(FontId::new(10.3, theme::family_mono())),
                    )
                    .clicked()
                {
                    *action = Some(InspectorAction::Select(ItemRef::Pad(index, pad_index)));
                }
            }
        });

    section(ui, "3D model reference");
    if footprint.models.is_empty() {
        ui.label(
            RichText::new("No model path in the board file. The 3D view uses a package envelope.")
                .font(FontId::new(10.4, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    } else {
        let shown = footprint.models.iter().take(4);
        for model in shown {
            ui.add(
                egui::Label::new(
                    RichText::new(&model.path)
                        .font(FontId::new(9.8, theme::family_mono()))
                        .color(theme::TEXT_DIM),
                )
                .wrap(),
            );
        }
        if footprint.models.len() > 4 {
            ui.label(
                RichText::new(format!(
                    "+ {} more model reference(s)",
                    footprint.models.len() - 4
                ))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
            );
        }
        ui.label(
            RichText::new("Model files referenced by the board are not tessellated in this build. The 3D body is an estimate.")
                .font(FontId::new(10.2, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }

    item_findings(ui, board, &ItemRef::Footprint(index));
}

fn pad_inspector(
    ui: &mut Ui,
    document: &Document,
    footprint_index: usize,
    pad_index: usize,
    action: &mut Option<InspectorAction>,
) {
    let board = &document.project.board;
    let Some(footprint) = board.footprints.get(footprint_index) else {
        return;
    };
    let Some(pad) = footprint.pads.get(pad_index) else {
        return;
    };
    ui.label(
        RichText::new(format!("Pad {}", pad.number))
            .font(FontId::new(23.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    ui.label(
        RichText::new(format!(
            "{}  ·  {}",
            if footprint.reference.is_empty() {
                "Unreferenced"
            } else {
                &footprint.reference
            },
            if footprint.value.is_empty() {
                "—"
            } else {
                &footprint.value
            }
        ))
        .font(FontId::new(12.0, egui::FontFamily::Proportional))
        .color(theme::TEXT_DIM),
    );
    ui.horizontal(|ui| {
        badge(ui, "PAD", theme::SIGNAL);
        badge(ui, pad_kind_label(pad.kind), theme::TEXT_DIM);
    });

    section(ui, "Geometry");
    metric_row(
        ui,
        "Position",
        &format!("X {:.3}  Y {:.3} mm", pad.position.x, pad.position.y),
    );
    metric_row(
        ui,
        "Size",
        &format!("{:.3} × {:.3} mm", pad.size[0], pad.size[1]),
    );
    metric_row(ui, "Shape", pad_shape_label(pad.shape));
    metric_row(ui, "Rotation", &format!("{:.1}°", pad.rotation_deg));
    if let Some(drill) = &pad.drill {
        metric_row(
            ui,
            "Drill",
            &format!(
                "{:.3} × {:.3} mm{}",
                drill.x_mm,
                drill.y_mm,
                if drill.oval { " oval" } else { "" }
            ),
        );
        metric_row(
            ui,
            "Plating",
            if pad.plated { "plated" } else { "non-plated" },
        );
    }

    section(ui, "Connectivity");
    if let Some(net) = &pad.net {
        net_row(ui, net, action);
    } else {
        ui.label(
            RichText::new("No net assigned.")
                .font(FontId::new(10.6, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }
    section(ui, "Layers");
    for layer in &pad.layers {
        ui.label(
            RichText::new(layer)
                .font(FontId::new(10.0, theme::family_mono()))
                .color(theme::TEXT_DIM),
        );
    }
    ui.label(
        RichText::new("Pad position, size, drill and layer membership are imported verbatim from the board file.")
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
}

fn track_inspector(
    ui: &mut Ui,
    document: &Document,
    index: usize,
    action: &mut Option<InspectorAction>,
) {
    let board = &document.project.board;
    let Some(track) = board.tracks.get(index) else {
        return;
    };
    ui.label(
        RichText::new(format!("Track {}", index + 1))
            .font(FontId::new(22.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    ui.horizontal(|ui| {
        badge(ui, "COPPER", theme::COPPER);
        badge(ui, track.kind_label(), theme::TEXT_DIM);
    });
    section(ui, "Geometry");
    metric_row(ui, "Layer", &track.layer);
    metric_row(ui, "Width", &format!("{:.3} mm", track.width_mm));
    metric_row(
        ui,
        "Centreline length",
        &format!("{:.3} mm", track.length_mm),
    );
    metric_row(ui, "Start", &point_label(track.start));
    metric_row(ui, "End", &point_label(track.end));
    if let Some(mid) = track.mid {
        metric_row(ui, "Arc midpoint", &point_label(mid));
    }
    section(ui, "Net");
    if let Some(net) = &track.net {
        net_row(ui, net, action);
    } else {
        ui.label(
            RichText::new("No net assigned.")
                .font(FontId::new(10.6, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }
    ui.label(
        RichText::new("Length is the geometric centreline length from the file. No impedance, current density or voltage drop is calculated here.")
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
}

fn via_inspector(
    ui: &mut Ui,
    document: &Document,
    index: usize,
    action: &mut Option<InspectorAction>,
) {
    let board = &document.project.board;
    let Some(via) = board.vias.get(index) else {
        return;
    };
    ui.label(
        RichText::new(format!("Via {}", index + 1))
            .font(FontId::new(22.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    ui.horizontal(|ui| {
        badge(ui, "VIA", theme::COPPER);
        badge(ui, via_kind_label(via.kind), theme::TEXT_DIM);
    });
    section(ui, "Geometry");
    metric_row(
        ui,
        "Position",
        &format!("X {:.3}  Y {:.3} mm", via.position.x, via.position.y),
    );
    metric_row(ui, "Pad diameter", &format!("{:.3} mm", via.diameter_mm));
    metric_row(ui, "Drill", &format!("{:.3} mm", via.drill_mm));
    metric_row(
        ui,
        "Span",
        &format!("{} → {}", via.start_layer, via.end_layer),
    );
    section(ui, "Net");
    if let Some(net) = &via.net {
        net_row(ui, net, action);
    } else {
        ui.label(
            RichText::new("No net assigned.")
                .font(FontId::new(10.6, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }
    ui.label(
        RichText::new("Via geometry is imported from the board file. Electrical extraction and current capacity are solver work, not shown here.")
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
}

fn zone_inspector(
    ui: &mut Ui,
    document: &Document,
    index: usize,
    action: &mut Option<InspectorAction>,
) {
    let board = &document.project.board;
    let Some(zone) = board.zones.get(index) else {
        return;
    };
    ui.label(
        RichText::new(zone.name.as_deref().unwrap_or("Copper zone"))
            .font(FontId::new(22.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    ui.horizontal(|ui| {
        badge(ui, "ZONE", theme::COPPER);
        if zone.fill_enabled && zone.filled.is_empty() {
            badge(ui, "NOT FILLED", theme::WARNING);
        }
    });
    section(ui, "Geometry");
    metric_row(ui, "Priority", &zone.priority.to_string());
    metric_row(ui, "Outline loops", &zone.outline.len().to_string());
    metric_row(ui, "Filled polygons", &zone.filled.len().to_string());
    metric_row(ui, "Layers", &zone.layers.join(", "));
    for fill in &zone.filled {
        if let Some(bounds) = circuitscope_core::polygon_bounds(&fill.points) {
            metric_row(
                ui,
                &format!("Fill · {}", fill.layer),
                &format!("{:.2} × {:.2} mm", bounds.width(), bounds.height()),
            );
        }
    }
    section(ui, "Net");
    if let Some(net) = &zone.net {
        net_row(ui, net, action);
    } else {
        ui.label(
            RichText::new("No net assigned.")
                .font(FontId::new(10.6, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }
    ui.label(
        RichText::new("Only filled copper is rendered. A zone outline without fill data is not treated as copper.")
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
}

fn net_inspector(
    ui: &mut Ui,
    document: &Document,
    name: &str,
    action: &mut Option<InspectorAction>,
) {
    let board = &document.project.board;
    let Some(net) = board.nets.get(name) else {
        no_value(ui, "Net");
        return;
    };
    ui.label(
        RichText::new(&net.name)
            .font(FontId::new(22.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    ui.horizontal(|ui| {
        badge(ui, "NET HIGHLIGHT", theme::ACCENT);
    });
    section(ui, "Signals");
    metric_row(ui, "Pads", &net.pads.to_string());
    metric_row(ui, "Track segments", &net.track_segments.to_string());
    metric_row(
        ui,
        "Copper length",
        &format!("{:.2} mm", net.track_length_mm),
    );
    metric_row(ui, "Vias", &net.vias.to_string());
    metric_row(ui, "Zones", &net.zones.to_string());
    if !net.copper_layers.is_empty() {
        metric_row(ui, "Layers", &net.copper_layers.join(", "));
    }
    section(ui, "Connected components");
    ui.label(
        RichText::new(net.components.join("  ·  "))
            .font(FontId::new(10.6, egui::FontFamily::Proportional))
            .color(theme::TEXT_DIM),
    );
    ui.add_space(5.0);
    if ghost_button(ui, "Clear highlight").clicked() {
        *action = Some(InspectorAction::ClearSelection);
    }
    ui.add_space(6.0);
    ui.label(
        RichText::new("A net groups copper by name. Current magnitude, direction and voltage drop require operating conditions and a solver result.")
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
}

fn layer_inspector(ui: &mut Ui, document: &Document, name: &str) {
    let board = &document.project.board;
    let Some(layer) = board.layer(name) else {
        no_value(ui, "Layer");
        return;
    };
    let Some(layer_view) = document
        .layers
        .iter()
        .find(|candidate| candidate.name == name)
    else {
        no_value(ui, "Layer");
        return;
    };
    ui.label(
        RichText::new(&layer.name)
            .font(FontId::new(22.0, theme::family_semibold()))
            .color(theme::TEXT),
    );
    if let Some(user_name) = &layer.user_name
        && user_name != &layer.name
    {
        ui.label(
            RichText::new(user_name)
                .font(FontId::new(11.5, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
        );
    }
    ui.horizontal(|ui| {
        badge(
            ui,
            if layer_view.is_copper {
                "COPPER LAYER"
            } else {
                "TECHNICAL LAYER"
            },
            if layer_view.is_copper {
                theme::COPPER
            } else {
                theme::TEXT_DIM
            },
        );
    });
    section(ui, "Definition");
    metric_row(ui, "Ordinal", &layer.ordinal.to_string());
    metric_row(ui, "Type", layer_kind_label(layer.kind));
    metric_row(
        ui,
        "Visible in 2D",
        if layer_view.visible_2d { "yes" } else { "no" },
    );
    metric_row(
        ui,
        "Visible in 3D",
        if layer_view.visible_3d { "yes" } else { "no" },
    );
    metric_row(ui, "Imported items", &layer_view.content.to_string());
    if let Some(index) = layer_view.copper_index {
        let usage = board.copper_usage_on_layer(name);
        section(ui, "Copper content");
        metric_row(ui, "Index", &format!("{} (top = 0)", index));
        metric_row(ui, "Pads", &usage.pads.to_string());
        metric_row(ui, "Track segments", &usage.tracks.to_string());
        metric_row(
            ui,
            "Track length",
            &format!("{:.2} mm", usage.track_length_mm),
        );
        metric_row(ui, "Vias", &usage.vias.to_string());
        metric_row(ui, "Zone fills", &usage.zone_fills.to_string());
    }
    section(ui, "Stackup");
    if let Some(entry) = board.stackup.iter().find(|entry| entry.name == name) {
        metric_row(ui, "Kind", &format!("{:?}", entry.kind));
        if let Some(thickness) = entry.thickness_mm {
            metric_row(ui, "Thickness", &format!("{thickness:.3} mm"));
        }
        if let Some(material) = &entry.material {
            metric_row(ui, "Material", material);
        }
        if let Some(er) = entry.epsilon_r {
            metric_row(ui, "εr", &format!("{er:.3}"));
        }
        if let Some(loss) = entry.loss_tangent {
            metric_row(ui, "Loss tangent", &format!("{loss:.4}"));
        }
    } else {
        ui.label(
            RichText::new("This layer has no stackup entry in the board file.")
                .font(FontId::new(10.4, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }
    ui.add_space(8.0);
    ui.label(
        RichText::new("Visibility here applies to the active 2D or 3D view. The 3D view uses copper and silkscreen layers.")
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
}

fn item_findings(ui: &mut Ui, board: &Board, item: &ItemRef) {
    let findings: Vec<_> = board
        .findings
        .iter()
        .filter(|finding| {
            finding.item == *item
                || matches!(
                    (&finding.item, item),
                    (ItemRef::Pad(footprint, _), ItemRef::Footprint(index)) if footprint == index
                )
        })
        .collect();
    if findings.is_empty() {
        return;
    }
    section(ui, "Findings");
    for finding in findings {
        ui.horizontal(|ui| {
            crate::widgets::dot(ui, severity_color(finding.severity), 10.0);
            ui.label(
                RichText::new(&finding.title)
                    .font(FontId::new(10.8, theme::family_semibold()))
                    .color(theme::TEXT),
            );
        });
        ui.label(
            RichText::new(&finding.detail)
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    }
}

fn net_chips(ui: &mut Ui, nets: &BTreeSet<String>, action: &mut Option<InspectorAction>) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for net in nets {
            let response = ui.add(
                egui::Button::new(
                    RichText::new(net)
                        .font(FontId::new(10.4, theme::family_mono()))
                        .color(theme::TEXT_DIM),
                )
                .fill(theme::CARD)
                .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
                .corner_radius(CornerRadius::same(5)),
            );
            if response.on_hover_text("Highlight net").clicked() {
                *action = Some(InspectorAction::Select(ItemRef::Net(net.clone())));
            }
        }
    });
}

fn net_row(ui: &mut Ui, net: &str, action: &mut Option<InspectorAction>) {
    ui.horizontal(|ui| {
        let response = ui.add(
            egui::Button::new(
                RichText::new(net)
                    .font(FontId::new(10.6, theme::family_mono()))
                    .color(theme::ACCENT_BRIGHT),
            )
            .fill(theme::ACCENT_BG)
            .stroke(Stroke::new(1.0, theme::ACCENT_DEEP))
            .corner_radius(CornerRadius::same(5)),
        );
        if response.on_hover_text("Highlight net").clicked() {
            *action = Some(InspectorAction::Select(ItemRef::Net(net.to_owned())));
        }
        ui.label(
            RichText::new("from KiCad connectivity")
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::TEXT_MUTED),
        );
    });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(12.0);
    section_label(ui, title);
    ui.add_space(2.0);
}

fn prop_text(ui: &mut Ui, label: &str, value: &str, max_lines: usize) {
    ui.label(
        RichText::new(label)
            .font(FontId::new(10.0, egui::FontFamily::Proportional))
            .color(theme::TEXT_MUTED),
    );
    let mut text = value.to_owned();
    if text.chars().count() > max_lines * 64 {
        text = text.chars().take(max_lines * 63).collect::<String>() + "…";
    }
    ui.add(
        egui::Label::new(
            RichText::new(text)
                .font(FontId::new(10.0, theme::family_mono()))
                .color(theme::TEXT_DIM),
        )
        .wrap(),
    );
}

fn no_value(ui: &mut Ui, label: &str) {
    metric_row(ui, label, "—  not in file");
}

fn file_label(path: &std::path::Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("board file")
        .to_owned()
}

fn find_property<'a>(footprint: &'a Footprint, needles: &[&str]) -> Option<&'a str> {
    footprint
        .properties
        .iter()
        .find(|(key, value)| {
            let key = key.to_ascii_lowercase();
            !value.trim().is_empty() && needles.iter().any(|needle| key.contains(needle))
        })
        .map(|(_, value)| value.as_str())
}

fn point_label(point: circuitscope_core::Point) -> String {
    format!("X {:.3}  Y {:.3} mm", point.x, point.y)
}

fn pad_kind_label(kind: PadKind) -> &'static str {
    match kind {
        PadKind::ThroughHole => "through-hole",
        PadKind::Smd => "SMD",
        PadKind::Connector => "connector",
        PadKind::NpThroughHole => "non-plated hole",
        PadKind::Other => "other",
    }
}

fn pad_shape_label(shape: circuitscope_core::PadShape) -> &'static str {
    match shape {
        circuitscope_core::PadShape::Circle => "circle",
        circuitscope_core::PadShape::Rect => "rectangle",
        circuitscope_core::PadShape::Oval => "oval",
        circuitscope_core::PadShape::RoundRect => "rounded rectangle",
        circuitscope_core::PadShape::Trapezoid => "trapezoid",
        circuitscope_core::PadShape::Custom => "custom (envelope shown)",
        circuitscope_core::PadShape::Other => "other",
    }
}

fn layer_kind_label(kind: circuitscope_core::LayerKind) -> &'static str {
    match kind {
        circuitscope_core::LayerKind::Signal => "signal",
        circuitscope_core::LayerKind::Power => "power",
        circuitscope_core::LayerKind::Mixed => "mixed",
        circuitscope_core::LayerKind::Jumper => "jumper",
        circuitscope_core::LayerKind::User => "user",
        circuitscope_core::LayerKind::Other => "other",
    }
}

fn via_kind_label(kind: circuitscope_core::ViaKind) -> &'static str {
    match kind {
        circuitscope_core::ViaKind::Through => "through",
        circuitscope_core::ViaKind::Blind => "blind",
        circuitscope_core::ViaKind::Micro => "micro",
        circuitscope_core::ViaKind::Other => "other",
    }
}

fn format_thickness(value: f64) -> String {
    format!("{value:.3} mm")
}

trait TrackDisplay {
    fn kind_label(&self) -> &'static str;
}

impl TrackDisplay for circuitscope_core::Track {
    fn kind_label(&self) -> &'static str {
        match self.kind {
            circuitscope_core::TrackKind::Segment => "segment",
            circuitscope_core::TrackKind::Arc => "arc",
        }
    }
}
