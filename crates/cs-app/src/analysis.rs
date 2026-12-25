//! Simulation workspace state and controls.
//!
//! The UI only orchestrates; physics lives in `circuitscope-analysis`.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::Duration;

use circuitscope_analysis::{
    CurrentResult, ThermalResult, ThermalSettings, assess_thermal, solve_thermal,
};
use circuitscope_core::{Board, ItemRef, LoadedProject};
use circuitscope_engines::{
    KithermEnvironment, KithermRequest, KithermResult, kitherm_environment, run_kitherm,
};
use eframe::egui::{self, Align, Button, Color32, FontId, Layout, RichText, Stroke, Ui, vec2};

use crate::assistant_ui::AssistantState;
use crate::datasheet_ui::DatasheetState;
use crate::document::Document;
use crate::pi_ui::PowerIntegrityState;
use crate::power_ui::PowerAnalysisState;
use crate::revision_ui::RevisionState;
use crate::signal_ui::SignalIntegrityState;
use crate::switching_ui::SwitchingState;
use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnalysisMode {
    Thermal,
    SignalIntegrity,
    Power,
    PowerIntegrity,
    Switching,
    RevisionLab,
}

#[derive(Debug)]
pub struct AnalysisState {
    pub mode: AnalysisMode,
    pub thermal_settings: ThermalSettings,
    pub thermal_powers_w: Vec<f64>,
    pub thermal_result: Option<ThermalResult>,
    pub thermal_error: Option<String>,
    pub thermal_overlay: bool,
    pub si: SignalIntegrityState,
    pub power: PowerAnalysisState,
    pub datasheet: DatasheetState,
    pub pi: PowerIntegrityState,
    pub switching: SwitchingState,
    pub revision: RevisionState,
    pub assistant: AssistantState,
    pub kitherm_environment: Option<KithermEnvironment>,
    pub kitherm_environment_error: Option<String>,
    pub kitherm_result: Option<KithermResult>,
    pub kitherm_error: Option<String>,
    pub kitherm_rx: Option<Receiver<(KithermRequest, Result<KithermResult, String>)>>,
    pub kitherm_running: bool,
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
            datasheet: DatasheetState::default(),
            pi: PowerIntegrityState::default(),
            switching: SwitchingState::default(),
            revision: RevisionState::default(),
            assistant: AssistantState::default(),
            kitherm_environment: None,
            kitherm_environment_error: None,
            kitherm_result: None,
            kitherm_error: None,
            kitherm_rx: None,
            kitherm_running: false,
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

    /// The current-density field that should be drawn in the 2D board view.
    pub fn visible_current(&self) -> Option<(&CurrentResult, usize)> {
        if self.mode != AnalysisMode::PowerIntegrity || !self.pi.overlay {
            return None;
        }
        let result = self.pi.result.as_ref()?;
        let layer = self
            .pi
            .overlay_layer
            .as_deref()
            .and_then(|name| result.layer_index(name))
            .or_else(|| {
                result
                    .max_density_layer
                    .as_deref()
                    .and_then(|name| result.layer_index(name))
            })
            .unwrap_or(0);
        Some((result, layer))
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
                    analysis.kitherm_result = None;
                    analysis.kitherm_error = None;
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
    export_markdown: bool,
    ask_assistant: bool,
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
    if outcome.export_markdown {
        match crate::report::export_markdown(&document.project.board, &document.analysis) {
            Ok(Some(path)) => {
                document.analysis.revision.report_status =
                    Some(format!("Report saved to {}", path.display()));
            }
            Ok(None) => {}
            Err(error) => {
                document.analysis.revision.report_status =
                    Some(format!("Report export failed: {error}"));
            }
        }
    }
    if outcome.ask_assistant {
        let report = crate::report::render_markdown(&document.project.board, &document.analysis);
        document.analysis.assistant.start_review(&report);
    }
}

fn workspace_mode_button(ui: &mut Ui, label: &str, selected: bool, width: f32) -> egui::Response {
    let (fill, stroke, text) = if selected {
        (
            theme::ACCENT_BG,
            Stroke::new(1.0, theme::ACCENT_DEEP),
            theme::ACCENT_BRIGHT,
        )
    } else {
        (Color32::TRANSPARENT, Stroke::NONE, theme::TEXT_DIM)
    };
    ui.add_sized(
        [width, 30.0],
        Button::new(
            RichText::new(label)
                .font(FontId::new(11.0, theme::family_semibold()))
                .color(text),
        )
        .fill(fill)
        .stroke(stroke)
        .corner_radius(7),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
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
    ui.label(
        RichText::new("ANALYSIS WORKSPACES")
            .font(FontId::new(9.0, theme::family_semibold()))
            .color(theme::TEXT_MUTED),
    );
    let button_width = ((ui.available_width() - 8.0) * 0.5).max(100.0);
    let mut next_mode = None;
    egui::Grid::new("analysis_workspace_modes")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            if workspace_mode_button(
                ui,
                "Power Analysis",
                analysis.mode == AnalysisMode::Power,
                button_width,
            )
            .clicked()
            {
                next_mode = Some(AnalysisMode::Power);
            }
            if workspace_mode_button(
                ui,
                "Thermal",
                analysis.mode == AnalysisMode::Thermal,
                button_width,
            )
            .clicked()
            {
                next_mode = Some(AnalysisMode::Thermal);
            }
            ui.end_row();
            if workspace_mode_button(
                ui,
                "Power Integrity",
                analysis.mode == AnalysisMode::PowerIntegrity,
                button_width,
            )
            .clicked()
            {
                next_mode = Some(AnalysisMode::PowerIntegrity);
            }
            if workspace_mode_button(
                ui,
                "Switching & EM",
                analysis.mode == AnalysisMode::Switching,
                button_width,
            )
            .clicked()
            {
                next_mode = Some(AnalysisMode::Switching);
            }
            ui.end_row();
            if workspace_mode_button(
                ui,
                "Signal Integrity",
                analysis.mode == AnalysisMode::SignalIntegrity,
                button_width,
            )
            .clicked()
            {
                next_mode = Some(AnalysisMode::SignalIntegrity);
            }
            if workspace_mode_button(
                ui,
                "Revision Lab",
                analysis.mode == AnalysisMode::RevisionLab,
                button_width,
            )
            .clicked()
            {
                next_mode = Some(AnalysisMode::RevisionLab);
            }
            ui.end_row();
        });
    if let Some(mode) = next_mode {
        analysis.mode = mode;
    }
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
            let power = crate::power_ui::show(
                ui,
                board,
                &mut analysis.power,
                &mut analysis.datasheet,
                selected_footprint,
            );
            outcome.apply_power_thermal |= power.apply_thermal;
        }
        AnalysisMode::PowerIntegrity => {
            crate::pi_ui::show(ui, board, &mut analysis.pi, selected_net);
        }
        AnalysisMode::Switching => {
            crate::switching_ui::show(ui, &mut analysis.switching);
        }
        AnalysisMode::RevisionLab => {
            let revision = crate::revision_ui::show(
                ui,
                board,
                &mut analysis.revision,
                &mut analysis.assistant,
            );
            outcome.export_markdown |= revision.export_markdown;
            outcome.ask_assistant |= revision.ask_assistant;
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
    poll_kitherm(ui, board, analysis);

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
    if (analysis.thermal_result.is_some()
        || analysis.thermal_error.is_some()
        || analysis.kitherm_result.is_some()
        || analysis.kitherm_error.is_some())
        && secondary_button(ui, "Clear result").clicked()
    {
        analysis.thermal_result = None;
        analysis.thermal_error = None;
        analysis.kitherm_result = None;
        analysis.kitherm_error = None;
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
            kitherm_panel(ui, board, analysis);
            ui.add_space(6.0);
            crate::widgets::hairline(ui);
            ui.add_space(6.0);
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
        analysis.kitherm_result = None;
        analysis.kitherm_error = None;
    }
    if analysis.thermal_overlay != overlay_before && analysis.thermal_result.is_some() {
        outcome.dirty_scene = true;
    }
    outcome
}

fn poll_kitherm(ui: &Ui, board: &Board, analysis: &mut AnalysisState) {
    if let Some(receiver) = analysis.kitherm_rx.take() {
        match receiver.try_recv() {
            Ok((request, result)) => {
                analysis.kitherm_running = false;
                let current = current_kitherm_request(board, analysis);
                if current.as_ref() == Some(&request) {
                    match result {
                        Ok(result) => {
                            analysis.kitherm_result = Some(result);
                            analysis.kitherm_error = None;
                        }
                        Err(error) => {
                            analysis.kitherm_error = Some(error);
                        }
                    }
                } else {
                    analysis.kitherm_result = None;
                    analysis.kitherm_error = Some(
                        "KiTherm result was discarded because the thermal inputs changed while it was running."
                            .to_owned(),
                    );
                }
            }
            Err(TryRecvError::Empty) => {
                analysis.kitherm_rx = Some(receiver);
            }
            Err(TryRecvError::Disconnected) => {
                analysis.kitherm_running = false;
                analysis.kitherm_error =
                    Some("KiTherm worker stopped without returning a result.".to_owned());
            }
        }
    }
    if analysis.kitherm_running {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
}

fn current_kitherm_request(board: &Board, analysis: &AnalysisState) -> Option<KithermRequest> {
    let powers_w = board
        .footprints
        .iter()
        .zip(&analysis.thermal_powers_w)
        .filter(|(footprint, power)| **power > 0.0 && !footprint.reference.trim().is_empty())
        .map(|(footprint, power)| (footprint.reference.clone(), *power))
        .collect::<Vec<_>>();
    if powers_w.is_empty() {
        return None;
    }
    Some(KithermRequest {
        board_path: board.source.path.clone(),
        powers_w,
        ambient_c: analysis.thermal_settings.ambient_c,
        convection_w_m2k: analysis.thermal_settings.convection_w_m2k,
    })
}

fn kitherm_panel(ui: &mut Ui, board: &Board, analysis: &mut AnalysisState) {
    ui.add_space(6.0);
    section_label(ui, "3D KiTherm");
    let request = current_kitherm_request(board, analysis);
    if let Some(environment) = &analysis.kitherm_environment {
        ui.horizontal(|ui| {
            badge(
                ui,
                if environment.available {
                    "READY"
                } else {
                    "NOT READY"
                },
                if environment.available {
                    theme::SUCCESS
                } else {
                    theme::WARNING
                },
            );
            ui.label(text_dim(environment.summary(), 9.8));
        });
        if let Some(python) = &environment.python {
            ui.label(text_dim(format!("Python: {python}"), 9.3));
        }
        for blocker in &environment.blockers {
            ui.label(
                RichText::new(format!("• {blocker}"))
                    .font(FontId::new(9.6, egui::FontFamily::Proportional))
                    .color(theme::WARNING),
            );
        }
    } else if let Some(error) = &analysis.kitherm_environment_error {
        ui.label(
            RichText::new(format!("KiTherm unavailable: {error}"))
                .font(FontId::new(9.6, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    } else {
        ui.label(text_dim(
            "Optional external GPL 3D thermal solver. Check the engine before running.",
            9.6,
        ));
    }
    ui.label(text_dim(
        "KiTherm uses its own Gmsh mesh, material, via and package model. This adapter maps the current thermal heat powers plus ambient and top/bottom convection.",
        9.4,
    ));

    let check_clicked = secondary_button(ui, "Check KiTherm").clicked();
    if check_clicked {
        match kitherm_environment() {
            Ok(environment) => {
                analysis.kitherm_environment = Some(environment);
                analysis.kitherm_environment_error = None;
            }
            Err(error) => {
                analysis.kitherm_environment = None;
                analysis.kitherm_environment_error = Some(error.to_string());
            }
        }
    }
    let environment_ready = analysis
        .kitherm_environment
        .as_ref()
        .is_some_and(|environment| environment.available);
    let can_run = environment_ready && !analysis.kitherm_running && request.is_some();
    let run_clicked = ui
        .add_enabled(
            can_run,
            Button::new(
                RichText::new("Run KiTherm 3D")
                    .font(FontId::new(11.5, theme::family_semibold()))
                    .color(theme::TEXT),
            )
            .fill(theme::CARD_HOVER)
            .stroke(Stroke::new(1.0, theme::BORDER_STRONG))
            .corner_radius(7)
            .min_size(vec2(0.0, 28.0)),
        )
        .clicked();
    if run_clicked && let Some(request) = request.clone() {
        let (sender, receiver) = mpsc::channel();
        let worker_request = request.clone();
        std::thread::spawn(move || {
            let result = run_kitherm(&worker_request).map_err(|error| error.to_string());
            let _ = sender.send((worker_request, result));
        });
        analysis.kitherm_rx = Some(receiver);
        analysis.kitherm_running = true;
        analysis.kitherm_result = None;
        analysis.kitherm_error = None;
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
    if !environment_ready && request.is_some() {
        ui.label(text_dim(
            "Check an installed KiTherm/Gmsh/solver engine to enable the 3D run.",
            9.3,
        ));
    } else if request.is_none() {
        ui.label(text_dim(
            "Assign at least one positive heat source before running KiTherm.",
            9.3,
        ));
    }
    if analysis.kitherm_running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text_dim(
                "KiTherm 3D is running on a temporary board copy…",
                9.8,
            ));
        });
    }
    if let Some(error) = &analysis.kitherm_error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.6, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
    if let Some(result) = &analysis.kitherm_result {
        kitherm_result_view(ui, result);
    }
    if analysis.kitherm_running {
        ui.ctx().request_repaint_after(Duration::from_millis(200));
    }
}

fn kitherm_result_view(ui: &mut Ui, result: &KithermResult) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        badge(ui, "KITHERM 3D", theme::SUCCESS);
        ui.label(
            RichText::new(format!(
                "Tmax {:.2} °C · Tmin {:.2} °C",
                result.t_max_c, result.t_min_c
            ))
            .font(FontId::new(12.0, theme::family_semibold()))
            .color(theme::TEXT),
        );
    });
    ui.label(text_dim(
        format!(
            "Source/body temperature from KiTherm; {:.3} W in / {:.3} W out · energy error {:.2e}% · {:.1} s",
            result.power_in_w, result.heat_out_w, result.energy_error_pct, result.elapsed_seconds
        ),
        9.8,
    ));
    let mut details = vec![result.version.clone()];
    if let Some(gmsh) = &result.gmsh {
        details.push(format!("Gmsh {gmsh}"));
    }
    if let Some(solver) = &result.solver_stack {
        details.push(solver.clone());
    }
    if let Some(backend) = &result.backend {
        details.push(format!("{backend} backend"));
    }
    if let (Some(nodes), Some(tets)) = (result.nodes, result.tets) {
        details.push(format!("{nodes} nodes / {tets} tets"));
    }
    ui.label(text_dim(details.join(" · "), 9.3));
    egui::CollapsingHeader::new(format!(
        "KiTherm source temperatures ({})",
        result.sources.len()
    ))
    .default_open(false)
    .show(ui, |ui| {
        for source in &result.sources {
            let mut line = format!(
                "{}: {:.3} W · Tmax {:.2} °C",
                source.reference, source.power_w, source.t_max_c
            );
            if let Some(rise) = source.rise_k {
                line.push_str(&format!(" · rise {:.2} K", rise));
            }
            if let Some(rth) = source.rth_k_per_w {
                line.push_str(&format!(" · Rth {:.2} K/W", rth));
            }
            ui.label(text_dim(line, 9.4));
        }
        if !result.boundaries.is_empty() {
            for boundary in &result.boundaries {
                ui.label(text_dim(
                    format!(
                        "{} [{}]: {:.3} W out",
                        boundary.name, boundary.kind, boundary.heat_out_w
                    ),
                    9.2,
                ));
            }
        }
    });
    egui::CollapsingHeader::new(format!(
        "KiTherm assumptions and warnings ({})",
        result.assumptions.len() + result.warnings.len()
    ))
    .default_open(false)
    .show(ui, |ui| {
        for assumption in &result.assumptions {
            ui.label(text_dim(format!("• {assumption}"), 9.2));
        }
        for warning in &result.warnings {
            ui.label(
                RichText::new(format!("• {warning}"))
                    .font(FontId::new(9.2, egui::FontFamily::Proportional))
                    .color(theme::WARNING),
            );
        }
    });
    ui.label(text_dim(
        "This is a KiTherm 3D board/package result, not the 2D board-plane estimate above. The temporary mesh is discarded after the run.",
        9.2,
    ));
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

    #[test]
    fn kitherm_request_maps_positive_powers_and_thermal_boundaries() {
        let mut document = fixture_document();
        assert!(current_kitherm_request(&document.project.board, &document.analysis).is_none());
        let powers = document
            .project
            .board
            .footprints
            .iter()
            .enumerate()
            .filter_map(|(index, footprint)| (footprint.reference == "R1").then_some((index, 0.5)))
            .collect::<Vec<_>>();
        assert_eq!(powers.len(), 1);
        document.analysis.thermal_powers_w[powers[0].0] = powers[0].1;
        document.analysis.thermal_settings.ambient_c = 35.0;
        document.analysis.thermal_settings.convection_w_m2k = 12.0;
        let request = current_kitherm_request(&document.project.board, &document.analysis).unwrap();
        assert_eq!(request.powers_w, vec![("R1".to_owned(), 0.5)]);
        assert_eq!(request.ambient_c, 35.0);
        assert_eq!(request.convection_w_m2k, 12.0);
    }
}
