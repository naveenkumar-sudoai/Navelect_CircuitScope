//! Switching and electromagnetic analysis workspace.
//!
//! The current slice exposes a FastHenry-backed U-loop impedance tool and a
//! lumped series-RLC step/ringing model. It does not yet map arbitrary board
//! copper into a FastHenry deck or provide coupled-line/full-wave EM.

use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use circuitscope_analysis::{RlcStepResponse, RlcStepSettings, series_rlc_step_response};
use circuitscope_engines::{
    FastHenryEnvironment, FastHenryLoopRequest, FastHenryLoopResult, fasthenry_environment,
    run_fasthenry_loop,
};
use eframe::egui::{self, Align, Button, Color32, FontId, Layout, RichText, Ui, vec2};

use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim};

#[derive(Debug)]
pub struct SwitchingState {
    pub loop_request: FastHenryLoopRequest,
    pub environment: Option<FastHenryEnvironment>,
    pub environment_error: Option<String>,
    pub loop_result: Option<FastHenryLoopResult>,
    pub loop_error: Option<String>,
    pub running: bool,
    rx: Option<Receiver<(FastHenryLoopRequest, Result<FastHenryLoopResult, String>)>>,
    pub rlc_inductance_nh: f64,
    pub rlc_resistance_ohm: f64,
    pub rlc_capacitance_nf: f64,
    pub rlc_step_voltage_v: f64,
    pub rlc_response: Option<RlcStepResponse>,
    pub rlc_error: Option<String>,
}

impl Default for SwitchingState {
    fn default() -> Self {
        let loop_request = FastHenryLoopRequest::default();
        Self {
            rlc_inductance_nh: 20.753,
            rlc_resistance_ohm: 0.061577,
            rlc_capacitance_nf: 1.0,
            rlc_step_voltage_v: 24.0,
            loop_request,
            environment: None,
            environment_error: None,
            loop_result: None,
            loop_error: None,
            running: false,
            rx: None,
            rlc_response: None,
            rlc_error: None,
        }
    }
}

impl SwitchingState {
    pub fn start(&mut self) -> bool {
        if self.running {
            return false;
        }
        self.loop_result = None;
        self.loop_error = None;
        self.running = true;
        let request = self.loop_request.clone();
        let worker_request = request.clone();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = run_fasthenry_loop(&worker_request).map_err(|error| error.to_string());
            let _ = sender.send((worker_request, result));
        });
        self.rx = Some(receiver);
        true
    }

    pub fn poll(&mut self) -> bool {
        let Some(receiver) = self.rx.take() else {
            return false;
        };
        match receiver.try_recv() {
            Ok((request, result)) => {
                self.running = false;
                if request == self.loop_request {
                    match result {
                        Ok(result) => {
                            self.loop_result = Some(result);
                            self.loop_error = None;
                        }
                        Err(error) => {
                            self.loop_result = None;
                            self.loop_error = Some(error);
                        }
                    }
                } else {
                    self.loop_result = None;
                    self.loop_error = Some(
                        "FastHenry result was discarded because the loop inputs changed while it was running."
                            .to_owned(),
                    );
                }
                true
            }
            Err(TryRecvError::Empty) => {
                self.rx = Some(receiver);
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.running = false;
                self.loop_error =
                    Some("FastHenry worker stopped without returning a result.".to_owned());
                true
            }
        }
    }

    pub fn calculate_rlc(&mut self) {
        let settings = RlcStepSettings {
            inductance_h: self.rlc_inductance_nh * 1.0e-9,
            resistance_ohm: self.rlc_resistance_ohm,
            capacitance_f: self.rlc_capacitance_nf * 1.0e-9,
            step_voltage_v: self.rlc_step_voltage_v,
        };
        match series_rlc_step_response(&settings) {
            Ok(response) => {
                self.rlc_response = Some(response);
                self.rlc_error = None;
            }
            Err(error) => {
                self.rlc_response = None;
                self.rlc_error = Some(error.to_string());
            }
        }
    }
}

pub fn show(ui: &mut Ui, state: &mut SwitchingState) {
    let changed = state.poll();
    if changed {
        ui.ctx().request_repaint();
    }
    if state.environment.is_none() && state.environment_error.is_none() {
        match fasthenry_environment() {
            Ok(environment) => state.environment = Some(environment),
            Err(error) => state.environment_error = Some(error.to_string()),
        }
    }
    if state.running {
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Switching & EM")
                        .font(FontId::new(13.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    badge(ui, "FASTHENRY + RLC", theme::WARNING);
                });
            });
            ui.label(text_dim(
                "FastHenry U-loop impedance and lumped RLC ringing are available. U-loop dimensions are user-entered, not extracted from board copper; board-copper extraction, coupling and full-wave EM remain separate gaps.",
                10.1,
            ));
            ui.add_space(6.0);
            loop_section(ui, state);
            ui.add_space(8.0);
            rlc_section(ui, state);
            ui.add_space(8.0);
            section_label(ui, "Coupling and full-wave");
            ui.label(text_dim(
                "FasterCap and openEMS are not integrated in this build; no capacitance extraction, aggressor/victim coupling or full-wave EM numbers are generated.",
                9.6,
            ));
            ui.add_space(8.0);
        });
}

fn loop_section(ui: &mut Ui, state: &mut SwitchingState) {
    section_label(ui, "U-loop impedance (FastHenry)");
    if let Some(environment) = &state.environment {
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
            ui.label(text_dim(
                format!(
                    "{} · {}",
                    environment.version,
                    environment.executable.display()
                ),
                9.4,
            ));
        });
    } else if let Some(error) = &state.environment_error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.6, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    } else {
        ui.label(text_dim(
            "Optional external FastHenry executable. Check the engine before running.",
            9.6,
        ));
    }
    ui.label(text_dim(
        "The deck is a U-shaped rectangular loop: two parallel sides of length L, a far crossbar of width W and an open source side of width W. Source/component bodies and actual board zones are not included.",
        9.4,
    ));
    let environment_ready = state
        .environment
        .as_ref()
        .is_some_and(|environment| environment.available);
    if secondary_button(ui, "Check FastHenry").clicked() {
        match fasthenry_environment() {
            Ok(environment) => {
                state.environment = Some(environment);
                state.environment_error = None;
            }
            Err(error) => {
                state.environment = None;
                state.environment_error = Some(error.to_string());
            }
        }
    }
    let inputs_before = state.loop_request.clone();
    pi_row(
        ui,
        "Loop length",
        &mut state.loop_request.length_mm,
        1.0,
        0.1,
        1_000.0,
        " mm",
        3,
    );
    pi_row(
        ui,
        "Loop width",
        &mut state.loop_request.width_mm,
        0.5,
        0.1,
        1_000.0,
        " mm",
        3,
    );
    pi_row(
        ui,
        "Conductor width",
        &mut state.loop_request.conductor_width_mm,
        0.05,
        0.01,
        100.0,
        " mm",
        3,
    );
    pi_row(
        ui,
        "Conductor thickness",
        &mut state.loop_request.conductor_thickness_mm,
        0.005,
        0.001,
        10.0,
        " mm",
        4,
    );
    let mut frequency_mhz = state.loop_request.frequency_hz / 1.0e6;
    if pi_value(
        ui,
        "Frequency",
        &mut frequency_mhz,
        0.05,
        0.001,
        1_000.0,
        " MHz",
        3,
    ) {
        state.loop_request.frequency_hz = frequency_mhz * 1.0e6;
    }
    let mut conductivity_ms_m = state.loop_request.conductivity_s_m / 1.0e6;
    if pi_value(
        ui,
        "Copper conductivity",
        &mut conductivity_ms_m,
        0.5,
        10.0,
        65.0,
        " MS/m",
        1,
    ) {
        state.loop_request.conductivity_s_m = conductivity_ms_m * 1.0e6;
    }
    egui::CollapsingHeader::new("FastHenry mesh")
        .default_open(false)
        .show(ui, |ui| {
            usize_row(
                ui,
                "Width filaments",
                &mut state.loop_request.width_subdivisions,
            );
            usize_row(
                ui,
                "Thickness filaments",
                &mut state.loop_request.thickness_subdivisions,
            );
        });
    if inputs_before != state.loop_request {
        state.loop_result = None;
        state.loop_error = None;
    }
    let can_run = environment_ready && !state.running;
    if ui
        .add_enabled(
            can_run,
            Button::new(
                RichText::new("Run FastHenry loop")
                    .font(FontId::new(11.5, theme::family_semibold()))
                    .color(Color32::from_rgb(4, 24, 22)),
            )
            .fill(theme::ACCENT)
            .stroke(egui::Stroke::new(1.0, Color32::from_rgb(120, 246, 222)))
            .corner_radius(7)
            .min_size(vec2(0.0, 30.0)),
        )
        .clicked()
    {
        state.start();
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    if state.running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text_dim("Solving the FastHenry loop…", 9.8));
        });
    }
    if !environment_ready && state.environment.is_none() {
        ui.label(text_dim("Check FastHenry to enable the loop solve.", 9.3));
    }
    if let Some(error) = &state.loop_error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
    if let Some(result) = &state.loop_result {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            badge(ui, "FASTHENRY", theme::SUCCESS);
            ui.label(
                RichText::new(format!(
                    "R {:.4} mΩ · L {:.3} nH",
                    result.resistance_ohm * 1000.0,
                    result.inductance_h * 1.0e9
                ))
                .font(FontId::new(12.0, theme::family_semibold()))
                .color(theme::TEXT),
            );
        });
        ui.label(text_dim(
            format!(
                "{} · X {:.6} Ω at {:.3} MHz · {} filaments · {:.3} s",
                result.version,
                result.reactance_ohm,
                result.request.frequency_hz / 1.0e6,
                result
                    .filaments
                    .map_or_else(|| "?".to_owned(), |value| value.to_string()),
                result.elapsed_seconds
            ),
            9.4,
        ));
        if !result.warnings.is_empty() {
            for warning in &result.warnings {
                ui.label(
                    RichText::new(format!("• {warning}"))
                        .font(FontId::new(9.2, egui::FontFamily::Proportional))
                        .color(theme::WARNING),
                );
            }
        }
        if secondary_button(ui, "Use R/L for RLC").clicked() {
            state.rlc_inductance_nh = result.inductance_h * 1.0e9;
            state.rlc_resistance_ohm = result.resistance_ohm;
            state.rlc_response = None;
            state.rlc_error = None;
        }
        egui::CollapsingHeader::new("FastHenry assumptions and warnings")
            .default_open(false)
            .show(ui, |ui| {
                for assumption in &result.assumptions {
                    ui.label(text_dim(format!("• {assumption}"), 9.2));
                }
            });
    }
}

fn rlc_section(ui: &mut Ui, state: &mut SwitchingState) {
    section_label(ui, "RLC overshoot / ringing");
    ui.label(text_dim(
        "Lumped series R-L-C driven by an ideal voltage step; output is capacitor voltage. Zero initial current and voltage. Capacitance is user-supplied; no coupling or distributed field model.",
        9.4,
    ));
    pi_row(
        ui,
        "Loop inductance",
        &mut state.rlc_inductance_nh,
        0.5,
        0.001,
        1_000_000.0,
        " nH",
        3,
    );
    pi_row(
        ui,
        "Loop resistance",
        &mut state.rlc_resistance_ohm,
        0.001,
        0.0,
        1_000.0,
        " Ω",
        6,
    );
    pi_row(
        ui,
        "Capacitance",
        &mut state.rlc_capacitance_nf,
        0.1,
        0.001,
        1_000_000.0,
        " nF",
        3,
    );
    pi_row(
        ui,
        "Bus step",
        &mut state.rlc_step_voltage_v,
        1.0,
        0.0,
        100_000.0,
        " V",
        2,
    );
    if secondary_button(ui, "Calculate RLC ringing").clicked() {
        state.calculate_rlc();
    }
    if let Some(error) = &state.rlc_error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
    if let Some(response) = &state.rlc_response {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            badge(ui, "RLC", theme::SUCCESS);
            ui.label(
                RichText::new(format!(
                    "{} · ζ {:.3} · ringing {:.2} MHz",
                    response.kind.label(),
                    response.damping_ratio,
                    response.damped_frequency_hz / 1.0e6
                ))
                .font(FontId::new(11.5, theme::family_semibold()))
                .color(theme::TEXT),
            );
        });
        ui.label(text_dim(
            format!(
                "Overshoot {:.2} % · peak {:.2} V · natural {:.2} MHz · settling {:.3} µs",
                response.overshoot_percent,
                response.peak_voltage_v,
                response.natural_frequency_hz / 1.0e6,
                response.settling_time_s.unwrap_or_default() * 1.0e6
            ),
            9.6,
        ));
        egui::CollapsingHeader::new("RLC assumptions")
            .default_open(false)
            .show(ui, |ui| {
                for assumption in &response.assumptions {
                    ui.label(text_dim(format!("• {assumption}"), 9.2));
                }
            });
    }
}

#[allow(clippy::too_many_arguments)]
fn pi_row(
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

#[allow(clippy::too_many_arguments)]
fn pi_value(
    ui: &mut Ui,
    label: &str,
    value: &mut f64,
    speed: f64,
    min: f64,
    max: f64,
    suffix: &str,
    decimals: usize,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = ui
                .add(
                    egui::DragValue::new(value)
                        .speed(speed)
                        .range(min..=max)
                        .fixed_decimals(decimals)
                        .suffix(suffix),
                )
                .changed();
        });
    });
    changed
}

fn usize_row(ui: &mut Ui, label: &str, value: &mut usize) {
    ui.horizontal(|ui| {
        ui.label(text_dim(label, 10.5));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add(egui::DragValue::new(value).speed(1.0).range(1..=64));
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_rlc_inputs_produce_ringing_metrics() {
        let mut state = SwitchingState::default();
        state.calculate_rlc();
        assert!(state.rlc_error.is_none());
        let response = state.rlc_response.as_ref().expect("RLC response");
        assert!(response.damping_ratio > 0.0);
        assert!(response.overshoot_percent > 0.0);
        assert!(response.peak_voltage_v > state.rlc_step_voltage_v);
    }

    #[test]
    fn invalid_rlc_inputs_are_reported_without_a_stale_response() {
        let mut state = SwitchingState::default();
        state.calculate_rlc();
        assert!(state.rlc_response.is_some());
        state.rlc_capacitance_nf = 0.0;
        state.calculate_rlc();
        assert!(state.rlc_response.is_none());
        assert!(state.rlc_error.is_some());
    }

    #[test]
    fn optional_background_fasthenry_run() {
        if std::env::var("CIRCUITSCOPE_FASTHENRY_TEST").ok().as_deref() != Some("1") {
            return;
        }
        let mut state = SwitchingState::default();
        state.loop_request.width_subdivisions = 2;
        state.loop_request.thickness_subdivisions = 1;
        assert!(state.start());
        for _ in 0..1000 {
            if state.poll() && !state.running {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!state.running);
        assert!(state.loop_error.is_none(), "{:?}", state.loop_error);
        let result = state.loop_result.as_ref().expect("FastHenry loop result");
        assert!(result.resistance_ohm > 0.0);
        assert!(result.inductance_h > 0.0);
    }
}
