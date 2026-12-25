//! Signal-integrity workspace UI and first-order transmission-line results.

use circuitscope_analysis::{
    CoupledPairAnalysis, LineKind, SignalError, SignalLine, SignalLossSettings, StepResponse,
    Termination, analyze_coupled_microstrip, extract_signal_line, net_layer_lengths, signal_loss,
    simulate_step_response,
};
use circuitscope_core::{Board, ItemRef};
use eframe::egui::{
    self, Align, Color32, FontId, Layout, RichText, Sense, Shape, Stroke, StrokeKind, Ui, pos2,
    vec2,
};

use crate::document::Document;
use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim, toggle_button};

#[derive(Debug, Clone)]
pub struct SignalIntegrityState {
    pub net: Option<String>,
    pub layer: Option<String>,
    pub termination: Termination,
    pub line: Option<SignalLine>,
    pub waveform: Option<StepResponse>,
    pub coupling_aggressor: Option<String>,
    pub coupling: Option<CoupledPairAnalysis>,
    pub coupling_error: Option<String>,
    pub loss: SignalLossSettings,
    pub error: Option<String>,
    pub animation_time_ns: f64,
    pub playing: bool,
}

impl Default for SignalIntegrityState {
    fn default() -> Self {
        Self {
            net: None,
            layer: None,
            termination: Termination::default(),
            line: None,
            waveform: None,
            coupling_aggressor: None,
            coupling: None,
            coupling_error: None,
            loss: SignalLossSettings::default(),
            error: None,
            animation_time_ns: 0.0,
            playing: false,
        }
    }
}

impl Document {
    pub fn selected_net(&self) -> Option<&str> {
        let board = &self.project.board;
        match &self.selected {
            Some(ItemRef::Net(name)) => Some(name),
            Some(ItemRef::Track(index)) => board.tracks.get(*index)?.net.as_deref(),
            Some(ItemRef::Via(index)) => board.vias.get(*index)?.net.as_deref(),
            Some(ItemRef::Pad(footprint_index, pad_index)) => board
                .footprints
                .get(*footprint_index)?
                .pads
                .get(*pad_index)?
                .net
                .as_deref(),
            Some(ItemRef::Zone(index)) => board.zones.get(*index)?.net.as_deref(),
            _ => None,
        }
    }

    pub fn run_signal_analysis(&mut self) {
        self.analysis.si.playing = false;
        self.analysis.si.animation_time_ns = 0.0;
        let Some(net) = self.selected_net().map(str::to_owned) else {
            self.analysis.si.line = None;
            self.analysis.si.waveform = None;
            self.analysis.si.error = Some(SignalError::NoNetSelected.to_string());
            return;
        };
        let layers = net_layer_lengths(&self.project.board, &net);
        if layers.is_empty() {
            self.analysis.si.line = None;
            self.analysis.si.waveform = None;
            self.analysis.si.error = Some(format!("Net `{net}` has no routed copper tracks."));
            return;
        }
        let layer = self
            .analysis
            .si
            .layer
            .clone()
            .filter(|layer| layers.iter().any(|(candidate, _)| candidate == layer))
            .or_else(|| default_layer(&self.project.board, &net));
        let Some(layer) = layer else {
            self.analysis.si.line = None;
            self.analysis.si.waveform = None;
            self.analysis.si.error = Some("Select a signal layer before analyzing.".to_owned());
            return;
        };
        self.analysis.si.net = Some(net.clone());
        self.analysis.si.layer = Some(layer.clone());
        let line = match extract_signal_line(&self.project.board, &net, &layer) {
            Ok(line) => line,
            Err(error) => {
                self.analysis.si.line = None;
                self.analysis.si.waveform = None;
                self.analysis.si.error = Some(error.to_string());
                return;
            }
        };

        if self.highlight_net.as_deref() != Some(net.as_str()) {
            self.highlight_net = Some(net);
            self.scene_dirty = true;
        }
        let termination = self.analysis.si.termination;
        match simulate_step_response(&line, termination) {
            Ok(waveform) => {
                self.analysis.si.line = Some(line);
                self.analysis.si.waveform = Some(waveform);
                self.analysis.si.error = None;
                self.analysis.si.animation_time_ns = 0.0;
                self.analysis.si.playing = false;
            }
            Err(error) => {
                self.analysis.si.line = Some(line);
                self.analysis.si.waveform = None;
                self.analysis.si.error = Some(error.to_string());
            }
        }
    }

    /// Run the coupled-microstrip modal estimate using the selected net as
    /// victim and `analysis.si.coupling_aggressor` as the aggressor.
    pub fn run_signal_coupling_analysis(&mut self) -> Result<(), String> {
        self.analysis.si.coupling = None;
        self.analysis.si.coupling_error = None;
        let Some(victim) = self.selected_net().map(str::to_owned) else {
            let error = "Select a victim net before analyzing coupling.".to_owned();
            self.analysis.si.coupling_error = Some(error.clone());
            return Err(error);
        };
        let layers = net_layer_lengths(&self.project.board, &victim);
        if layers.is_empty() {
            let error = format!("Victim net `{victim}` has no routed copper tracks.");
            self.analysis.si.coupling_error = Some(error.clone());
            return Err(error);
        }
        let layer = self
            .analysis
            .si
            .layer
            .clone()
            .filter(|layer| layers.iter().any(|(candidate, _)| candidate == layer))
            .or_else(|| default_layer(&self.project.board, &victim));
        let Some(layer) = layer else {
            let error = "Select a signal layer before analyzing coupling.".to_owned();
            self.analysis.si.coupling_error = Some(error.clone());
            return Err(error);
        };
        let Some(aggressor) = self.analysis.si.coupling_aggressor.clone() else {
            let error = "Select an aggressor net before analyzing coupling.".to_owned();
            self.analysis.si.coupling_error = Some(error.clone());
            return Err(error);
        };
        self.analysis.si.net = Some(victim.clone());
        self.analysis.si.layer = Some(layer.clone());
        match analyze_coupled_microstrip(&self.project.board, &victim, &aggressor, &layer) {
            Ok(result) => {
                self.analysis.si.coupling = Some(result);
                self.analysis.si.coupling_error = None;
                Ok(())
            }
            Err(error) => {
                let error = error.to_string();
                self.analysis.si.coupling_error = Some(error.clone());
                Err(error)
            }
        }
    }
}

/// Draw the signal-integrity panel. Returns true when the user asked to analyze.
pub fn show(
    ui: &mut Ui,
    board: &Board,
    signal: &mut SignalIntegrityState,
    selected_net: Option<&str>,
) -> bool {
    sync_signal_selection(board, signal, selected_net);
    let termination_before = signal.termination;
    let mut analyze_requested = false;

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Signal integrity")
                        .font(FontId::new(13.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = signal
                        .line
                        .as_ref()
                        .map(|line| line.line_kind.label().to_ascii_uppercase())
                        .unwrap_or_else(|| "MICROSTRIP / STRIPLINE".to_owned());
                    badge(ui, &label, theme::SIGNAL);
                });
            });
            ui.label(
                RichText::new(
                    "First-order microstrip/stripline geometry, ideal lossless step response and a \
                     user-configured attenuation estimate. Not a field solver, eye diagram, \
                     NEXT/FEXT or full lossy-transient simulation.",
                )
                .font(FontId::new(10.5, egui::FontFamily::Proportional))
                .color(theme::TEXT_DIM),
            );
            ui.add_space(6.0);

            section_label(ui, "Net and layer");
            let mut layer_changed = false;
            if let Some(net) = signal.net.clone() {
                ui.label(
                    RichText::new(&net)
                        .font(FontId::new(15.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                let layers = net_layer_lengths(board, &net);
                if layers.is_empty() {
                    ui.label(text_dim(
                        "This net has no routed copper tracks, so it cannot be extracted as a line.",
                        10.5,
                    ));
                } else {
                    ui.horizontal(|ui| {
                        ui.label(text_dim("Signal layer", 10.5));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let current = signal.layer.clone();
                            let mut next = None;
                            egui::ComboBox::from_id_salt("signal_integrity_layer")
                                .selected_text(current.as_deref().unwrap_or("Select layer"))
                                .show_ui(ui, |ui| {
                                    for (layer, length) in &layers {
                                        let selected = current.as_deref() == Some(layer.as_str());
                                        if ui
                                            .selectable_label(
                                                selected,
                                                format!("{layer} · {length:.1} mm"),
                                            )
                                            .clicked()
                                        {
                                            next = Some(layer.clone());
                                        }
                                    }
                                });
                            if let Some(layer) = next
                                && signal.layer.as_deref() != Some(layer.as_str())
                            {
                                signal.layer = Some(layer);
                                layer_changed = true;
                            }
                        });
                    });
                }
            } else {
                ui.label(text_dim(
                    "Select a net in the Nets tab, or click a track/pad, to choose a signal net.",
                    10.5,
                ));
            }
            if layer_changed {
                clear_signal_outputs(signal);
            }
            ui.add_space(6.0);

            section_label(ui, "Termination and edge");
            si_drag_row(
                ui,
                "Drive",
                &mut signal.termination.source_voltage_v,
                0.1,
                -1_000.0,
                1_000.0,
                " V",
                2,
            );
            si_drag_row(
                ui,
                "Rise time",
                &mut signal.termination.rise_time_ns,
                0.01,
                0.001,
                1_000.0,
                " ns",
                3,
            );
            si_impedance_row(
                ui,
                "Source Z",
                &mut signal.termination.source_impedance_ohm,
            );
            si_impedance_row(
                ui,
                "Load Z",
                &mut signal.termination.load_impedance_ohm,
            );
            if signal.termination.validate().is_err() {
                ui.label(
                    RichText::new(
                        "Rise time must be positive; impedances must be non-negative and not both zero.",
                    )
                    .font(FontId::new(10.0, egui::FontFamily::Proportional))
                    .color(theme::ERROR),
                );
            }

            ui.add_space(6.0);
            let can_analyze = signal.net.is_some()
                && signal.layer.is_some()
                && signal.termination.validate().is_ok();
            ui.horizontal(|ui| {
                let response = ui.add_enabled(
                    can_analyze,
                    egui::Button::new(
                        RichText::new("Analyze signal")
                            .font(FontId::new(12.5, theme::family_semibold()))
                            .color(Color32::from_rgb(4, 24, 22)),
                    )
                    .fill(theme::ACCENT)
                    .stroke(Stroke::new(1.0, Color32::from_rgb(120, 246, 222)))
                    .corner_radius(8)
                    .min_size(vec2(0.0, 32.0)),
                );
                if response.clicked() {
                    analyze_requested = true;
                }
                if signal.line.is_some()
                    && secondary_button(ui, "Clear").clicked()
                {
                    clear_signal_outputs(signal);
                }
            });
            if !can_analyze {
                let reason = if signal.net.is_none() {
                    "Select a routed net first."
                } else if signal.layer.is_none() {
                    "Select a signal layer first."
                } else {
                    "Fix the termination values before analyzing."
                };
                ui.label(text_dim(reason, 10.0));
            }
            if let Some(error) = &signal.error {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(error)
                        .font(FontId::new(10.2, egui::FontFamily::Proportional))
                    .color(theme::ERROR),
                );
            }
            if let Some(line) = &signal.line
                && line.reference_coverage < 0.995
            {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!(
                        "⚠ Reference plane coverage is {:.1}% for this route; the result is a \
                         first-order estimate. See the line warnings below.",
                        line.reference_coverage * 100.0
                    ))
                    .font(FontId::new(10.2, egui::FontFamily::Proportional))
                    .color(theme::WARNING),
                );
            }

            if let Some(line) = &signal.line {
                ui.add_space(8.0);
                crate::widgets::hairline(ui);
                ui.add_space(6.0);
                section_label(ui, "Extracted line");
                line_result(ui, line);
            }
            if let Some(line) = signal.line.clone() {
                loss_section(ui, &line, &mut signal.loss);
            }
            waveform_section(ui, signal);
            coupling_section(ui, board, signal);

            if let Some(line) = &signal.line {
                ui.add_space(6.0);
                egui::CollapsingHeader::new("Model assumptions and limitations")
                    .default_open(false)
                    .show(ui, |ui| {
                        for assumption in &line.assumptions {
            ui.label(text_dim(format!("• {assumption}"), 10.0));
                            ui.add_space(2.0);
                        }
                    });
                ui.add_space(10.0);
            }
        });

    if signal.termination != termination_before {
        // The extracted Z0/delay still describes the board; the waveform does
        // not describe the new termination until Analyze is run again.
        signal.waveform = None;
        signal.error = None;
        signal.animation_time_ns = 0.0;
        signal.playing = false;
    }
    analyze_requested
}

fn sync_signal_selection(
    board: &Board,
    signal: &mut SignalIntegrityState,
    selected_net: Option<&str>,
) {
    let net_changed = signal.net.as_deref() != selected_net;
    if net_changed {
        signal.net = selected_net.map(str::to_owned);
        signal.layer = selected_net.and_then(|net| default_layer(board, net));
        clear_signal_outputs(signal);
        return;
    }
    let Some(net) = selected_net else {
        return;
    };
    let layers = net_layer_lengths(board, net);
    let valid_layer = signal
        .layer
        .as_ref()
        .is_some_and(|layer| layers.iter().any(|(name, _)| name == layer));
    if !valid_layer {
        let had_layer = signal.layer.is_some();
        signal.layer = default_layer(board, net);
        if had_layer {
            clear_signal_outputs(signal);
        }
    }
}

fn default_layer(board: &Board, net: &str) -> Option<String> {
    net_layer_lengths(board, net)
        .into_iter()
        .max_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(layer, _)| layer)
}

fn clear_signal_outputs(signal: &mut SignalIntegrityState) {
    signal.line = None;
    signal.waveform = None;
    signal.coupling_aggressor = None;
    signal.coupling = None;
    signal.coupling_error = None;
    signal.error = None;
    signal.animation_time_ns = 0.0;
    signal.playing = false;
}

#[allow(clippy::too_many_arguments)]
fn si_drag_row(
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

fn si_impedance_row(ui: &mut Ui, label: &str, value: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::DragValue::new(value)
                    .speed(1.0)
                    .range(0.0..=1_000_000.0)
                    .custom_formatter(|value, _| format_impedance(value))
                    .custom_parser(parse_impedance),
            );
        });
    });
}

fn format_impedance(value: f64) -> String {
    if value.abs() >= 1.0e6 {
        format!("{:.2} MΩ", value / 1.0e6)
    } else if value.abs() >= 1.0e3 {
        format!("{:.2} kΩ", value / 1.0e3)
    } else {
        format!("{value:.1} Ω")
    }
}

fn parse_impedance(text: &str) -> Option<f64> {
    let text = text
        .trim()
        .trim_end_matches('Ω')
        .trim_end_matches("ohm")
        .trim();
    let lower = text.to_ascii_lowercase();
    let (number, scale) = if let Some(number) = lower.strip_suffix('k') {
        (number, 1.0e3)
    } else if let Some(number) = lower.strip_suffix('m') {
        (number, 1.0e6)
    } else {
        (lower.as_str(), 1.0)
    };
    number.trim().parse::<f64>().ok().map(|value| value * scale)
}

fn metric_row(ui: &mut Ui, label: &str, value: String) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.0));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(value)
                        .font(FontId::new(10.4, theme::family_mono()))
                        .color(theme::TEXT),
                )
                .truncate(),
            );
        });
    });
}

fn line_result(ui: &mut Ui, line: &SignalLine) {
    metric_row(ui, "Line kind", line.line_kind.label().to_owned());
    metric_row(ui, "Z0", format!("{:.1} Ω", line.z0_ohm));
    metric_row(
        ui,
        "Reference cover",
        format!("{:.1}%", line.reference_coverage * 100.0),
    );
    metric_row(ui, "Effective εr", format!("{:.3}", line.eps_eff));
    metric_row(ui, "Delay", format!("{:.4} ns/mm", line.delay_ns_per_mm));
    metric_row(ui, "Length", format!("{:.2} mm", line.length_mm));
    metric_row(
        ui,
        "One-way delay",
        format!("{:.3} ns", line.one_way_delay_ns),
    );
    metric_row(ui, "Width", format!("{:.3} mm", line.width_mm));
    if line.width_options_mm.len() > 1 {
        metric_row(
            ui,
            "Widths found",
            line.width_options_mm
                .iter()
                .map(|width| format!("{width:.3}"))
                .collect::<Vec<_>>()
                .join(" / "),
        );
    }
    metric_row(ui, "Reference", line.reference_layers.join(" / "));
    let height_label = match line.line_kind {
        LineKind::Microstrip => "Dielectric height",
        LineKind::Stripline => "Plane separation",
    };
    metric_row(
        ui,
        height_label,
        format!(
            "{:.3} mm · εr {:.2}",
            line.dielectric_height_mm, line.dielectric_er
        ),
    );
    for warning in &line.warnings {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
}

fn loss_section(ui: &mut Ui, line: &SignalLine, settings: &mut SignalLossSettings) {
    ui.add_space(6.0);
    crate::widgets::hairline(ui);
    ui.add_space(6.0);
    section_label(ui, "First-order loss estimate");
    ui.label(text_dim(
        "Skin-depth/surface-resistance conductor loss and standard dielectric attenuation at the user-set frequency. Not a field solver, eye diagram, radiation or NEXT/FEXT model.",
        9.5,
    ));
    let mut frequency_mhz = settings.frequency_hz / 1.0e6;
    let mut conductivity_ms_m = settings.copper_conductivity_s_m / 1.0e6;
    let mut loss_tangent = settings.dielectric_loss_tangent;
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(text_dim("Frequency", 10.2));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut frequency_mhz)
                        .speed(10.0)
                        .range(0.1..=100_000.0)
                        .fixed_decimals(2)
                        .suffix(" MHz"),
                )
                .changed();
        });
    });
    ui.horizontal(|ui| {
        ui.label(text_dim("Copper σ", 10.2));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut conductivity_ms_m)
                        .speed(0.5)
                        .range(1.0..=100.0)
                        .fixed_decimals(1)
                        .suffix(" MS/m"),
                )
                .changed();
        });
    });
    ui.horizontal(|ui| {
        ui.label(text_dim("Loss tangent", 10.2));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut loss_tangent)
                        .speed(0.001)
                        .range(0.0..=1.0)
                        .fixed_decimals(4),
                )
                .changed();
        });
    });
    if changed {
        settings.frequency_hz = frequency_mhz * 1.0e6;
        settings.copper_conductivity_s_m = conductivity_ms_m * 1.0e6;
        settings.dielectric_loss_tangent = loss_tangent;
    }
    ui.label(text_dim(
        "Conductivity and loss tangent are user assumptions; the board stackup loss tangent is not used.",
        9.1,
    ));
    match signal_loss(line, *settings) {
        Ok(loss) => {
            metric_row(ui, "Skin depth", format!("{:.3} µm", loss.skin_depth_um));
            metric_row(
                ui,
                "Surface resistance",
                format!("{:.5} Ω/sq", loss.surface_resistance_ohm_sq),
            );
            metric_row(
                ui,
                "Conductor R'",
                format!("{:.3} Ω/m", loss.conductor_resistance_ohm_per_m),
            );
            metric_row(
                ui,
                "Conductor loss",
                format!("{:.5} dB/mm", loss.conductor_attenuation_db_per_mm),
            );
            metric_row(
                ui,
                "Dielectric loss",
                format!("{:.5} dB/mm", loss.dielectric_attenuation_db_per_mm),
            );
            metric_row(
                ui,
                "Total loss",
                format!("{:.5} dB/mm", loss.total_attenuation_db_per_mm),
            );
            metric_row(
                ui,
                "Over line length",
                format!(
                    "{:.4} dB / {:.2} mm",
                    loss.total_attenuation_db, line.length_mm
                ),
            );
            for warning in &loss.warnings {
                ui.label(
                    RichText::new(format!("• {warning}"))
                        .font(FontId::new(9.4, egui::FontFamily::Proportional))
                        .color(theme::WARNING),
                );
            }
            egui::CollapsingHeader::new("Loss-model assumptions")
                .default_open(false)
                .show(ui, |ui| {
                    for assumption in &loss.assumptions {
                        ui.label(text_dim(format!("• {assumption}"), 9.2));
                    }
                });
        }
        Err(error) => {
            ui.label(
                RichText::new(error.to_string())
                    .font(FontId::new(9.8, egui::FontFamily::Proportional))
                    .color(theme::ERROR),
            );
        }
    }
}

fn coupling_section(ui: &mut Ui, board: &Board, signal: &mut SignalIntegrityState) {
    let Some(victim) = signal.net.clone() else {
        return;
    };
    let Some(layer) = signal.layer.clone() else {
        return;
    };
    ui.add_space(8.0);
    crate::widgets::hairline(ui);
    ui.add_space(6.0);
    section_label(ui, "aggressor / victim coupling");
    ui.label(text_dim(
        "First-order symmetric coupled-microstrip modal estimate from the nearest parallel edge spacing. It is not a NEXT/FEXT voltage, eye diagram or field-solver result.",
        9.5,
    ));
    let mut candidates = board
        .tracks
        .iter()
        .filter(|track| track.layer == layer)
        .filter_map(|track| track.net.as_deref())
        .filter(|net| *net != victim)
        .map(str::to_owned)
        .collect::<Vec<_>>();
    candidates.sort();
    candidates.dedup();
    if let Some(current) = signal.coupling_aggressor.as_deref()
        && !candidates.iter().any(|candidate| candidate == current)
    {
        signal.coupling_aggressor = None;
        signal.coupling = None;
        signal.coupling_error = None;
    }
    if candidates.is_empty() {
        ui.label(text_dim(
            "No other net has tracks on this layer, so there is no aggressor candidate.",
            9.6,
        ));
        return;
    }
    ui.horizontal(|ui| {
        ui.label(text_dim("Aggressor net", 9.6));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let current = signal.coupling_aggressor.clone();
            let mut next = None;
            egui::ComboBox::from_id_salt("signal_coupling_aggressor")
                .selected_text(current.as_deref().unwrap_or("Select aggressor"))
                .show_ui(ui, |ui| {
                    for candidate in &candidates {
                        if ui
                            .selectable_label(
                                current.as_deref() == Some(candidate.as_str()),
                                candidate,
                            )
                            .clicked()
                        {
                            next = Some(candidate.clone());
                        }
                    }
                });
            if let Some(next) = next
                && signal.coupling_aggressor.as_deref() != Some(next.as_str())
            {
                signal.coupling_aggressor = Some(next);
                signal.coupling = None;
                signal.coupling_error = None;
            }
        });
    });
    let mut analyze = false;
    if signal.coupling_aggressor.is_some() && secondary_button(ui, "Analyze coupling").clicked() {
        analyze = true;
    }
    if analyze {
        let Some(aggressor) = signal.coupling_aggressor.clone() else {
            return;
        };
        match analyze_coupled_microstrip(board, &victim, &aggressor, &layer) {
            Ok(result) => {
                signal.coupling = Some(result);
                signal.coupling_error = None;
            }
            Err(error) => {
                signal.coupling = None;
                signal.coupling_error = Some(error.to_string());
            }
        }
    }
    if let Some(error) = &signal.coupling_error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
    if let Some(result) = &signal.coupling {
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!(
                "{} (victim) ← {} (aggressor) on {}",
                result.victim_net, result.aggressor_net, result.layer
            ))
            .font(FontId::new(10.0, theme::family_semibold()))
            .color(theme::TEXT),
        );
        metric_row(ui, "Edge spacing", format!("{:.3} mm", result.spacing_mm));
        metric_row(
            ui,
            "Parallel overlap",
            format!("{:.2} mm", result.parallel_length_mm),
        );
        metric_row(
            ui,
            "Widths",
            format!(
                "victim {:.3} / aggressor {:.3} · model {:.3} mm",
                result.victim_width_mm, result.aggressor_width_mm, result.width_mm
            ),
        );
        metric_row(
            ui,
            "Z0 even (per line)",
            format!("{:.2} Ω", result.parameters.z0_even_ohm),
        );
        metric_row(
            ui,
            "Z0 odd (per line)",
            format!("{:.2} Ω", result.parameters.z0_odd_ohm),
        );
        metric_row(
            ui,
            "Coupling k",
            format!("{:.4}", result.parameters.coupling_coefficient),
        );
        metric_row(
            ui,
            "System Z0",
            format!("{:.2} Ω", result.parameters.system_impedance_ohm),
        );
        metric_row(
            ui,
            "Common-mode Z",
            format!("{:.2} Ω", result.parameters.common_mode_impedance_ohm),
        );
        metric_row(
            ui,
            "Differential Z",
            format!("{:.2} Ω", result.parameters.differential_impedance_ohm),
        );
        metric_row(
            ui,
            "εeff even / odd",
            format!(
                "{:.3} / {:.3}",
                result.parameters.eps_eff_even, result.parameters.eps_eff_odd
            ),
        );
        metric_row(
            ui,
            "Modal delay even / odd",
            format!(
                "{:.4} / {:.4} ns/mm",
                result.parameters.even_delay_ns_per_mm, result.parameters.odd_delay_ns_per_mm
            ),
        );
        ui.label(text_dim(
            "k = (Z0e − Z0o)/(Z0e + Z0o) is a modal coupling coefficient, not a crosstalk voltage. Both traces are assumed equal-width, parallel, zero-thickness and referenced to the same plane.",
            9.2,
        ));
        for warning in &result.warnings {
            ui.label(
                RichText::new(format!("• {warning}"))
                    .font(FontId::new(9.6, egui::FontFamily::Proportional))
                    .color(theme::WARNING),
            );
        }
        egui::CollapsingHeader::new("Coupled-line assumptions")
            .default_open(false)
            .show(ui, |ui| {
                for assumption in &result.assumptions {
                    ui.label(text_dim(format!("• {assumption}"), 9.4));
                }
            });
    }
}

fn waveform_section(ui: &mut Ui, signal: &mut SignalIntegrityState) {
    let Some(duration_ns) = signal
        .waveform
        .as_ref()
        .map(|waveform| waveform.duration_ns)
    else {
        return;
    };
    if duration_is_bad(duration_ns) {
        return;
    }
    if signal.playing {
        let dt = (ui.input(|input| input.stable_dt) as f64).clamp(0.0, 0.1);
        if dt > 0.0 {
            signal.animation_time_ns += dt * (duration_ns / 2.5);
            if signal.animation_time_ns > duration_ns {
                signal.animation_time_ns %= duration_ns;
            }
            ui.ctx().request_repaint();
        }
    }

    let Some((steady, gamma_source, gamma_load, peak)) = signal.waveform.as_ref().map(|waveform| {
        (
            waveform.steady_state_v,
            waveform.gamma_source,
            waveform.gamma_load,
            waveform.max_v,
        )
    }) else {
        return;
    };

    ui.add_space(8.0);
    crate::widgets::hairline(ui);
    ui.add_space(6.0);
    section_label(ui, "Step response");
    metric_row(ui, "Γ source", format!("{gamma_source:.3}"));
    metric_row(ui, "Γ load", format!("{gamma_load:.3}"));
    metric_row(ui, "Steady state", format!("{steady:.2} V"));
    metric_row(ui, "Peak", format!("{peak:.2} V"));
    ui.add_space(4.0);

    let mut playing = signal.playing;
    let mut time_ns = signal.animation_time_ns;
    ui.horizontal(|ui| {
        if toggle_button(ui, if playing { "Pause" } else { "Play" }, playing).clicked() {
            playing = !playing;
        }
        ui.label(
            RichText::new(format!("t = {time_ns:.3} ns"))
                .font(FontId::new(10.0, theme::family_mono()))
                .color(theme::TEXT_DIM),
        );
    });
    let slider = ui.add(
        egui::Slider::new(&mut time_ns, 0.0..=duration_ns)
            .show_value(false)
            .trailing_fill(true),
    );
    if slider.changed() {
        playing = false;
    }
    signal.playing = playing;
    signal.animation_time_ns = time_ns;

    let Some(waveform) = &signal.waveform else {
        return;
    };
    ui.label(
        RichText::new(format!(
            "source {:.2} V · load {:.2} V at the playhead",
            waveform.source_at(time_ns),
            waveform.load_at(time_ns)
        ))
        .font(FontId::new(9.8, egui::FontFamily::Proportional))
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(3.0);
    draw_signal_strip(ui, waveform, time_ns);
    ui.add_space(4.0);
    draw_signal_plot(ui, waveform, time_ns);
    for warning in &waveform.warnings {
        ui.label(
            RichText::new(format!("• {warning}"))
                .font(FontId::new(10.0, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
}

fn duration_is_bad(duration_ns: f64) -> bool {
    !duration_ns.is_finite() || duration_ns <= 0.0
}

fn draw_signal_strip(ui: &mut Ui, waveform: &StepResponse, time_ns: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let painter = ui.painter_at(rect);
    let segments = 64;
    let range = (waveform.max_v - waveform.min_v).max(1.0e-9);
    for segment in 0..segments {
        let start = segment as f64 / segments as f64;
        let end = (segment + 1) as f64 / segments as f64;
        let voltage = waveform.voltage_at_position((start + end) * 0.5, time_ns);
        let normalized = ((voltage - waveform.min_v) / range) as f32;
        let rect = egui::Rect::from_min_size(
            pos2(rect.left() + rect.width() * start as f32, rect.top()),
            vec2(rect.width() / segments as f32 + 0.5, rect.height()),
        );
        painter.rect_filled(rect, 0.0, theme::thermal_color(normalized, 255));
    }
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        Stroke::new(1.0, theme::BORDER_STRONG),
        StrokeKind::Inside,
    );
}

fn draw_signal_plot(ui: &mut Ui, waveform: &StepResponse, time_ns: f64) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 150.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::APP_BG);
    painter.rect_stroke(
        rect,
        egui::CornerRadius::same(4),
        Stroke::new(1.0, theme::BORDER),
        StrokeKind::Inside,
    );
    let plot = egui::Rect::from_min_max(
        pos2(rect.left() + 30.0, rect.top() + 20.0),
        pos2(rect.right() - 6.0, rect.bottom() - 20.0),
    );
    let low = waveform.min_v.min(0.0);
    let high = waveform.max_v.max(0.0);
    let span = (high - low).max(0.1);
    let lo = low - span * 0.08;
    let hi = high + span * 0.08;
    let map = |time: f64, voltage: f64| {
        let x = plot.left()
            + (time.clamp(0.0, waveform.duration_ns) / waveform.duration_ns) as f32 * plot.width();
        let y = plot.bottom() - ((voltage - lo) / (hi - lo)) as f32 * plot.height();
        pos2(x, y)
    };
    painter.line_segment(
        [
            pos2(plot.left(), plot.top()),
            pos2(plot.left(), plot.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER_STRONG),
    );
    painter.line_segment(
        [
            pos2(plot.left(), plot.bottom()),
            pos2(plot.right(), plot.bottom()),
        ],
        Stroke::new(1.0, theme::BORDER_STRONG),
    );
    for index in 1..4 {
        let x = plot.left() + plot.width() * index as f32 / 4.0;
        painter.line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.0, Color32::from_rgba_unmultiplied(30, 46, 62, 110)),
        );
    }
    painter.text(
        pos2(plot.left() - 4.0, plot.top()),
        egui::Align2::RIGHT_TOP,
        format!("{hi:.1}"),
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    painter.text(
        pos2(plot.left() - 4.0, plot.bottom()),
        egui::Align2::RIGHT_BOTTOM,
        format!("{lo:.1}"),
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    painter.text(
        pos2(plot.left(), rect.bottom() - 4.0),
        egui::Align2::LEFT_BOTTOM,
        "0",
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    painter.text(
        pos2(plot.right(), rect.bottom() - 4.0),
        egui::Align2::RIGHT_BOTTOM,
        format!("{:.2} ns", waveform.duration_ns),
        FontId::new(8.5, theme::family_mono()),
        theme::TEXT_MUTED,
    );
    let source_points: Vec<_> = waveform
        .times_ns
        .iter()
        .zip(&waveform.source_v)
        .map(|(time, voltage)| map(*time, *voltage))
        .collect();
    let load_points: Vec<_> = waveform
        .times_ns
        .iter()
        .zip(&waveform.load_v)
        .map(|(time, voltage)| map(*time, *voltage))
        .collect();
    painter.add(Shape::line(
        source_points,
        Stroke::new(1.2, theme::SIGNAL.gamma_multiply(0.75)),
    ));
    painter.add(Shape::line(load_points, Stroke::new(1.8, theme::ACCENT)));
    let steady_y = map(0.0, waveform.steady_state_v).y;
    painter.line_segment(
        [pos2(plot.left(), steady_y), pos2(plot.right(), steady_y)],
        Stroke::new(0.8, theme::TEXT_MUTED.gamma_multiply(0.55)),
    );
    let playhead_x = map(time_ns, 0.0).x;
    painter.line_segment(
        [
            pos2(playhead_x, plot.top()),
            pos2(playhead_x, plot.bottom()),
        ],
        Stroke::new(1.2, Color32::from_rgba_unmultiplied(255, 255, 255, 190)),
    );
    painter.text(
        pos2(rect.left() + 12.0, rect.top() + 5.0),
        egui::Align2::LEFT_TOP,
        "source",
        FontId::new(8.8, egui::FontFamily::Proportional),
        theme::SIGNAL.gamma_multiply(0.75),
    );
    painter.text(
        pos2(rect.left() + 52.0, rect.top() + 5.0),
        egui::Align2::LEFT_TOP,
        "load",
        FontId::new(8.8, egui::FontFamily::Proportional),
        theme::ACCENT,
    );
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use circuitscope_core::{FilledPolygon, Point, Zone};

    use super::*;

    fn project_with_bottom_plane() -> circuitscope_core::LoadedProject {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb");
        let mut project = circuitscope_kicad::import_project(path).unwrap();
        project.board.zones.push(Zone {
            net: Some("GND".to_owned()),
            name: Some("test reference plane".to_owned()),
            layers: vec!["B.Cu".to_owned()],
            priority: 0,
            fill_enabled: true,
            outline: vec![vec![
                Point::new(0.0, 0.0),
                Point::new(40.0, 0.0),
                Point::new(40.0, 30.0),
                Point::new(0.0, 30.0),
            ]],
            filled: vec![FilledPolygon {
                layer: "B.Cu".to_owned(),
                points: vec![
                    Point::new(0.0, 0.0),
                    Point::new(40.0, 0.0),
                    Point::new(40.0, 30.0),
                    Point::new(0.0, 30.0),
                ],
                island: false,
            }],
        });
        project
    }

    #[test]
    fn selected_net_is_derived_from_tracks_and_nets() {
        let project = project_with_bottom_plane();
        let board = &project.board;
        let track = board
            .tracks
            .iter()
            .position(|track| track.net.as_deref() == Some("VCC"))
            .expect("VCC track");
        let mut document = Document::new(project);
        document.select(Some(ItemRef::Track(track)));
        assert_eq!(document.selected_net(), Some("VCC"));
        document.select(Some(ItemRef::Net("VCC".to_owned())));
        assert_eq!(document.selected_net(), Some("VCC"));
    }

    #[test]
    fn signal_analysis_runs_from_a_selected_net() {
        let project = project_with_bottom_plane();
        let mut document = Document::new(project);
        document.select(Some(ItemRef::Net("VCC".to_owned())));
        document.run_signal_analysis();
        let signal = &document.analysis.si;
        assert_eq!(signal.net.as_deref(), Some("VCC"));
        assert_eq!(signal.layer.as_deref(), Some("F.Cu"));
        let line = signal.line.as_ref().expect("microstrip extraction");
        assert!(signal.error.is_none());
        assert!(signal.waveform.is_some());
        assert!(!signal.playing);
        assert!(line.reference_coverage > 0.999);
    }

    #[test]
    fn coupling_analysis_runs_for_a_selected_victim_and_aggressor() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/board_coupled_pair.kicad_pcb");
        let project = circuitscope_kicad::import_project(path).unwrap();
        let mut document = Document::new(project);
        document.select(Some(ItemRef::Net("VCC".to_owned())));
        document.analysis.si.coupling_aggressor = Some("AGGR".to_owned());
        document.run_signal_coupling_analysis().unwrap();
        let coupling = document
            .analysis
            .si
            .coupling
            .as_ref()
            .expect("coupled analysis");
        assert!((coupling.spacing_mm - 0.2).abs() < 1.0e-9);
        assert!(coupling.parameters.coupling_coefficient > 0.0);
        assert_eq!(document.analysis.si.net.as_deref(), Some("VCC"));
        assert_eq!(document.analysis.si.layer.as_deref(), Some("F.Cu"));
    }

    #[test]
    fn impedance_units_round_trip_through_the_drag_value_parser() {
        assert_eq!(format_impedance(1_000_000.0), "1.00 MΩ");
        assert_eq!(format_impedance(1_500.0), "1.50 kΩ");
        assert_eq!(format_impedance(50.0), "50.0 Ω");
        assert_eq!(parse_impedance("1.0 MΩ"), Some(1_000_000.0));
        assert_eq!(parse_impedance("1.5k"), Some(1_500.0));
        assert_eq!(parse_impedance("50"), Some(50.0));
        assert_eq!(parse_impedance("not a number"), None);
    }
}
