//! Simulation workspace state and controls.
//!
//! The UI only orchestrates; physics lives in `circuitscope-analysis`.

use circuitscope_analysis::{ThermalResult, ThermalSettings, assess_thermal, solve_thermal};
use circuitscope_core::{Board, ItemRef, LoadedProject};
use eframe::egui::{self, Align, Button, Color32, FontId, Layout, RichText, Stroke, Ui, vec2};

use crate::document::Document;
use crate::power_ui::PowerAnalysisState;
use crate::signal_ui::SignalIntegrityState;
use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim, toggle_button};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisMode {
    Thermal,
    SignalIntegrity,
    Power,
}

#[derive(Debug, Clone)]
pub struct AnalysisState {
    pub mode: AnalysisMode,
    pub thermal_settings: ThermalSettings,
    pub thermal_powers_w: Vec<f64>,
    pub thermal_result: Option<ThermalResult>,
    pub thermal_error: Option<String>,
    pub thermal_overlay: bool,
    pub si: SignalIntegrityState,
    pub power: PowerAnalysisState,
}

impl AnalysisState {
    pub fn new(project: &LoadedProject) -> Self {
        Self {
            mode: AnalysisMode::Thermal,
            thermal_settings: ThermalSettings::default(),
            thermal_powers_w: vec![0.0; project.board.footprints.len()],
            thermal_result: None,
            thermal_error: None,
            thermal_overlay: true,
            si: SignalIntegrityState::default(),
            power: PowerAnalysisState::new(project),
        }
    }

    /// The result that should be drawn when the overlay is enabled.
    pub fn visible_thermal(&self) -> Option<&ThermalResult> {
        if self.mode == AnalysisMode::Thermal && self.thermal_overlay {
            self.thermal_result.as_ref()
        } else {
            None
        }
    }
}

impl Document {
    pub fn solve_thermal_analysis(&mut self) {
        let assessment = assess_thermal(
            &self.project.board,
            &self.analysis.thermal_powers_w,
            &self.analysis.thermal_settings,
        );
        if !assessment.available {
            self.analysis.thermal_result = None;
            self.analysis.thermal_error = Some(assessment.blockers.join(" "));
            self.scene_dirty = true;
            return;
        }
        match solve_thermal(
            &self.project.board,
            &self.analysis.thermal_powers_w,
            &self.analysis.thermal_settings,
        ) {
            Ok(result) => {
                self.analysis.thermal_result = Some(result);
                self.analysis.thermal_error = None;
            }
            Err(error) => {
                self.analysis.thermal_result = None;
                self.analysis.thermal_error = Some(error.to_string());
            }
        }
        self.scene_dirty = true;
    }

    pub fn apply_power_losses_to_thermal(&mut self) {
        let applied = {
            let board = &self.project.board;
            let analysis = &mut self.analysis;
            match analysis.power.apply_to_thermal(
                board,
                &mut analysis.thermal_powers_w,
                &mut analysis.thermal_settings,
            ) {
                Ok(report) => {
                    analysis.power.last_apply = Some(report);
                    analysis.power.apply_error = None;
                    analysis.mode = AnalysisMode::Thermal;
                    true
                }
                Err(error) => {
                    analysis.power.apply_error = Some(error);
                    false
                }
            }
        };
        if applied {
            self.solve_thermal_analysis();
        }
    }
}

#[derive(Default)]
struct PanelOutcome {
    solve: bool,
    analyze_signal: bool,
    apply_power_thermal: bool,
    dirty_scene: bool,
}

pub fn show(ui: &mut Ui, document: &mut Document, query: &mut String) {
    let selected_footprint = match document.selected {
        Some(ItemRef::Footprint(index) | ItemRef::Pad(index, _)) => Some(index),
        _ => None,
    };
    let selected_net = document.selected_net().map(str::to_owned);
    let outcome = {
        let project = &document.project;
        let analysis = &mut document.analysis;
        analysis_panel(
            ui,
            &project.board,
            analysis,
            query,
            selected_footprint,
            selected_net.as_deref(),
        )
    };
    if outcome.dirty_scene {
        document.scene_dirty = true;
    }
    if outcome.solve {
        document.solve_thermal_analysis();
    }
    if outcome.analyze_signal {
        document.run_signal_analysis();
    }
    if outcome.apply_power_thermal {
        document.apply_power_losses_to_thermal();
    }
}

fn analysis_panel(
    ui: &mut Ui,
    board: &Board,
    analysis: &mut AnalysisState,
    query: &mut String,
    selected_footprint: Option<usize>,
    selected_net: Option<&str>,
) -> PanelOutcome {
    let mut outcome = PanelOutcome::default();
    let mode_before = analysis.mode;
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("SIMULATION")
                .font(FontId::new(9.0, theme::family_semibold()))
                .color(theme::TEXT_MUTED),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if toggle_button(ui, "SI", analysis.mode == AnalysisMode::SignalIntegrity).clicked() {
                analysis.mode = AnalysisMode::SignalIntegrity;
            }
            if toggle_button(ui, "Thermal", analysis.mode == AnalysisMode::Thermal).clicked() {
                analysis.mode = AnalysisMode::Thermal;
            }
            if toggle_button(ui, "Power", analysis.mode == AnalysisMode::Power).clicked() {
                analysis.mode = AnalysisMode::Power;
            }
        });
    });
    if analysis.mode != mode_before {
        if analysis.mode != AnalysisMode::SignalIntegrity {
            analysis.si.playing = false;
        }
        outcome.dirty_scene = true;
    }
    ui.add_space(4.0);

    match analysis.mode {
        AnalysisMode::Thermal => {
            let thermal = thermal_panel(ui, board, analysis, query, selected_footprint);
            outcome.solve |= thermal.solve;
            outcome.dirty_scene |= thermal.dirty_scene;
        }
        AnalysisMode::SignalIntegrity => {
            outcome.analyze_signal =
                crate::signal_ui::show(ui, board, &mut analysis.si, selected_net);
        }
        AnalysisMode::Power => {
            let power = crate::power_ui::show(ui, board, &mut analysis.power, selected_footprint);
            outcome.apply_power_thermal |= power.apply_thermal;
        }
    }
    outcome
}

fn thermal_panel(
    ui: &mut Ui,
    board: &Board,
    analysis: &mut AnalysisState,
    query: &mut String,
    selected_footprint: Option<usize>,
) -> PanelOutcome {
    let mut outcome = PanelOutcome::default();
    let settings_before = analysis.thermal_settings.clone();
    let powers_before = analysis.thermal_powers_w.clone();
    let overlay_before = analysis.thermal_overlay;

    ui.horizontal(|ui| {
        ui.label(
            RichText::new("Board thermal · steady state")
                .font(FontId::new(13.0, theme::family_semibold()))
                .color(theme::TEXT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            badge(ui, "2D THERMAL", theme::WARNING);
        });
    });
    ui.add_space(2.0);
    ui.label(
        RichText::new(
            "Board-plane conduction with convection. This is not a junction, case, CFD, airflow \
             or radiation model.",
        )
        .font(FontId::new(10.5, egui::FontFamily::Proportional))
        .color(theme::TEXT_DIM),
    );
    ui.add_space(8.0);

    section_label(ui, "Conditions");
    drag_row(
        ui,
        "Ambient",
        &mut analysis.thermal_settings.ambient_c,
        0.5,
        0.0,
        120.0,
        " °C",
        1,
    );
    drag_row(
        ui,
        "Convection / side",
        &mut analysis.thermal_settings.convection_w_m2k,
        0.25,
        0.1,
        500.0,
        " W/m²K",
        2,
    );
    grid_row(ui, &mut analysis.thermal_settings.grid_mm);

    if let Some(index) = selected_footprint
        && let Some(footprint) = board.footprints.get(index)
        && let Some(power) = analysis.thermal_powers_w.get_mut(index)
    {
        section_label(ui, "Selected part");
        power_row(ui, footprint, power);
    }

    let assessment = assess_thermal(
        board,
        &analysis.thermal_powers_w,
        &analysis.thermal_settings,
    );
    ui.add_space(6.0);
    let solve_clicked = ui
        .add_enabled(
            assessment.available,
            Button::new(
                RichText::new("Solve thermal")
                    .font(FontId::new(12.5, theme::family_semibold()))
                    .color(Color32::from_rgb(4, 24, 22)),
            )
            .fill(theme::ACCENT)
            .stroke(Stroke::new(1.0, Color32::from_rgb(120, 246, 222)))
            .corner_radius(8)
            .min_size(vec2(0.0, 32.0)),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked();
    if solve_clicked {
        outcome.solve = true;
    }
    if (analysis.thermal_result.is_some() || analysis.thermal_error.is_some())
        && secondary_button(ui, "Clear result").clicked()
    {
        analysis.thermal_result = None;
        analysis.thermal_error = None;
        outcome.dirty_scene = true;
    }

    ui.add_space(3.0);
    if assessment.available {
        ui.horizontal(|ui| {
            badge(ui, "READY", theme::SUCCESS);
            let mut summary = format!(
                "{} source{} · {:.2} W",
                assessment.powered_components,
                if assessment.powered_components == 1 {
                    ""
                } else {
                    "s"
                },
                assessment.total_power_w
            );
            if let Some(cells) = assessment.estimated_cells {
                summary.push_str(&format!(" · {cells} cells"));
            }
            ui.add(egui::Label::new(text_dim(summary, 10.0)).truncate());
        });
    } else {
        ui.horizontal(|ui| {
            badge(ui, "NEEDS INPUT", theme::WARNING);
            ui.add(egui::Label::new(text_dim("See requirements below", 10.0)).truncate());
        });
        for blocker in assessment.blockers.iter().take(3) {
            ui.label(
                RichText::new(format!("• {blocker}"))
                    .font(FontId::new(10.0, egui::FontFamily::Proportional))
                    .color(theme::WARNING),
            );
        }
        if assessment.blockers.len() > 3 {
            ui.label(
                RichText::new(format!(
                    "• +{} more requirement(s)",
                    assessment.blockers.len() - 3
                ))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
            );
        }
    }
    if let Some(error) = &analysis.thermal_error {
        ui.add_space(3.0);
        ui.label(
            RichText::new(error)
                .font(FontId::new(10.5, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }

    if let Some((min_c, max_c)) = analysis
        .thermal_result
        .as_ref()
        .map(|result| (result.min_c, result.max_c))
    {
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            badge(ui, "SOLVED", theme::SUCCESS);
            ui.label(
                RichText::new(format!("{min_c:.2} – {max_c:.2} °C"))
                    .font(FontId::new(13.0, theme::family_semibold()))
                    .color(theme::TEXT),
            );
        });
        if let Some(result) = &analysis.thermal_result {
            ui.label(
                RichText::new(format!(
                    "Board-plane average {:.2} °C · applied {:.3} W",
                    result.average_c, result.applied_power_w
                ))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
            );
        }
        ui.add(egui::Checkbox::new(
            &mut analysis.thermal_overlay,
            "Show temperature overlay",
        ));
    }

    ui.add_space(6.0);
    let available_height = ui.available_height().max(80.0);
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .max_height(available_height)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            if let Some(result) = &analysis.thermal_result {
                let title = if result.warnings.is_empty() {
                    "Result details".to_owned()
                } else {
                    format!("Result details · {} warning(s)", result.warnings.len())
                };
                egui::CollapsingHeader::new(title)
                    .default_open(false)
                    .show(ui, |ui| result_summary(ui, result));
                ui.add_space(6.0);
                crate::widgets::hairline(ui);
                ui.add_space(6.0);
            }
            section_label(ui, "Heat sources");
            ui.horizontal(|ui| {
                ui.label(text_dim("Power is user-supplied per footprint.", 10.0));
            });
            ui.add_space(2.0);
            ui.add(
                egui::TextEdit::singleline(query)
                    .hint_text("Filter heat sources…")
                    .desired_width(f32::INFINITY)
                    .font(FontId::new(11.5, egui::FontFamily::Proportional)),
            );
            ui.add_space(4.0);

            let needle = query.trim().to_ascii_lowercase();
            let mut shown = 0usize;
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
                shown += 1;
                let power = analysis.thermal_powers_w.get_mut(index);
                if let Some(power) = power {
                    power_row(ui, footprint, power);
                }
            }
            if shown == 0 && board.footprints.is_empty() {
                ui.label(text_dim(
                    "No components were imported from this board.",
                    10.5,
                ));
            } else if shown == 0 {
                ui.label(text_dim("No components match this filter.", 10.5));
            } else {
                ui.label(text_dim(
                    format!("{shown} of {} components", board.footprints.len()),
                    10.0,
                ));
            }

            ui.add_space(8.0);
            section_label(ui, "Material and assumptions");
            material_controls(ui, &mut analysis.thermal_settings);
            ui.add_space(4.0);
            egui::CollapsingHeader::new("What the thermal model assumes")
                .default_open(false)
                .show(ui, |ui| {
                    for assumption in analysis.thermal_settings.assumptions() {
                        ui.label(text_dim(format!("• {assumption}"), 10.0));
                        ui.add_space(2.0);
                    }
                });
            ui.add_space(10.0);
        });

    if analysis.thermal_settings != settings_before || analysis.thermal_powers_w != powers_before {
        if analysis.thermal_result.take().is_some() {
            outcome.dirty_scene = true;
        }
        analysis.thermal_error = None;
    }
    if analysis.thermal_overlay != overlay_before && analysis.thermal_result.is_some() {
        outcome.dirty_scene = true;
    }
    outcome
}

#[allow(clippy::too_many_arguments)]
fn drag_row(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    speed: f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::DragValue::new(value)
                    .speed(speed)
                    .range(min..=max)
                    .fixed_decimals(decimals)
                    .suffix(suffix),
            );
        });
    });
}

fn grid_row(ui: &mut Ui, grid_mm: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(text_dim("Grid", 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            egui::ComboBox::from_id_salt("thermal_grid")
                .selected_text(format!("{grid_mm:.2} mm"))
                .show_ui(ui, |ui| {
                    for choice in [0.5_f64, 1.0, 2.0] {
                        ui.selectable_value(grid_mm, choice, format!("{choice:.2} mm"));
                    }
                });
        });
    });
}

fn power_row(ui: &mut Ui, footprint: &circuitscope_core::Footprint, power: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(&footprint.reference)
                .font(FontId::new(11.0, theme::family_semibold()))
                .color(theme::TEXT),
        );
        ui.add(egui::Label::new(text_dim(&footprint.value, 10.0)).truncate());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::DragValue::new(power)
                    .speed(0.01)
                    .range(0.0..=10_000.0)
                    .fixed_decimals(3)
                    .suffix(" W"),
            );
        });
    });
}

fn result_summary(ui: &mut Ui, result: &ThermalResult) {
    ui.label(
        RichText::new(format!(
            "Board-plane average {:.2} °C · ambient {:.2} °C · max rise {:.2} K",
            result.average_c,
            result.ambient_c,
            result.max_rise_c()
        ))
        .font(FontId::new(10.2, egui::FontFamily::Proportional))
        .color(theme::TEXT_DIM),
    );
    ui.label(
        RichText::new("Board temperature only — not a component junction or case temperature.")
            .font(FontId::new(10.2, egui::FontFamily::Proportional))
            .color(theme::TEXT_DIM),
    );
    ui.label(
        RichText::new(format!(
            "Applied {:.3} W · conv. loss {:.3} W · {} iterations · residual {:.2e}",
            result.applied_power_w,
            result.convective_loss_w,
            result.iterations,
            result.relative_residual
        ))
        .font(FontId::new(9.8, theme::family_mono()))
        .color(theme::TEXT_MUTED),
    );
    for warning in result.warnings.iter().take(2) {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
    if result.warnings.len() > 2 {
        ui.label(text_dim(
            format!("+{} more warning(s)", result.warnings.len() - 2),
            9.8,
        ));
    }
}

fn material_controls(ui: &mut Ui, settings: &mut ThermalSettings) {
    drag_row(
        ui,
        "Copper k",
        &mut settings.copper_conductivity_w_mk,
        5.0,
        1.0,
        1000.0,
        " W/mK",
        1,
    );
    drag_row(
        ui,
        "Dielectric k",
        &mut settings.dielectric_conductivity_w_mk,
        0.01,
        0.01,
        20.0,
        " W/mK",
        2,
    );
    drag_row(
        ui,
        "Fallback Cu thickness",
        &mut settings.fallback_copper_thickness_mm,
        0.001,
        0.001,
        1.0,
        " mm",
        3,
    );
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn fixture_document() -> Document {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        Document::new(circuitscope_kicad::import_project(path).unwrap())
    }

    #[test]
    fn thermal_overlay_is_scoped_to_the_thermal_mode() {
        let mut document = fixture_document();
        let target = document
            .project
            .board
            .footprints
            .iter()
            .position(|footprint| footprint.reference == "R1")
            .expect("fixture has R1");
        document.analysis.thermal_powers_w[target] = 0.25;
        document.analysis.thermal_settings.grid_mm = 1.0;
        document.analysis.thermal_settings.convection_w_m2k = 20.0;
        document.solve_thermal_analysis();
        assert!(document.analysis.thermal_result.is_some());
        assert!(document.analysis.visible_thermal().is_some());

        document.analysis.mode = AnalysisMode::SignalIntegrity;
        assert!(document.analysis.visible_thermal().is_none());
        document.analysis.mode = AnalysisMode::Thermal;
        assert!(document.analysis.visible_thermal().is_some());
        document.analysis.thermal_overlay = false;
        assert!(document.analysis.visible_thermal().is_none());
    }

    #[test]
    fn applying_power_losses_switches_to_thermal_and_solves() {
        let mut document = fixture_document();
        let target = document
            .project
            .board
            .footprints
            .iter()
            .position(|footprint| footprint.reference == "R1")
            .expect("fixture has R1");
        document.analysis.thermal_settings.grid_mm = 1.0;
        document.analysis.thermal_settings.convection_w_m2k = 20.0;
        document.analysis.power.losses[0].insert(
            "R1".to_owned(),
            circuitscope_analysis::LossEntry::manual(0.25),
        );
        document.apply_power_losses_to_thermal();
        assert_eq!(document.analysis.mode, AnalysisMode::Thermal);
        assert!((document.analysis.thermal_powers_w[target] - 0.25).abs() < 1.0e-12);
        assert!(document.analysis.thermal_result.is_some());
        assert!(document.analysis.power.last_apply.is_some());
    }
}
