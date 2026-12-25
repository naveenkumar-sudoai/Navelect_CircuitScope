//! Revision Lab: baseline-board loading and structural revision comparison.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use circuitscope_analysis::{
    BoardRevision, RevisionComponent, RevisionDiff, RevisionNet, compare_revisions, summarize_board,
};
use circuitscope_core::Board;
use eframe::egui::{self, Align, FontId, Layout, RichText, Ui};

use crate::assistant_ui::AssistantState;
use crate::theme;
use crate::widgets::{badge, secondary_button, section_label, text_dim};

#[derive(Debug, Default)]
pub struct RevisionState {
    pub current: Option<BoardRevision>,
    pub baseline: Option<BoardRevision>,
    pub baseline_path: Option<PathBuf>,
    pub diff: Option<RevisionDiff>,
    pub error: Option<String>,
    pub loading: bool,
    rx: Option<Receiver<Result<(BoardRevision, RevisionDiff), String>>>,
    pub report_status: Option<String>,
}

impl RevisionState {
    pub fn sync_current(&mut self, board: &Board) {
        if self.current.is_none() {
            self.current = Some(summarize_board(board));
        }
    }

    pub fn start_baseline(&mut self, path: PathBuf) {
        if self.loading {
            return;
        }
        let Some(current) = self.current.clone() else {
            self.error = Some("The current board revision is not ready.".to_owned());
            return;
        };
        self.loading = true;
        self.error = None;
        self.baseline = None;
        self.diff = None;
        self.baseline_path = Some(path.clone());
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result = circuitscope_kicad::import_board(&path)
                .map_err(|error| error.to_string())
                .map(|board| {
                    let baseline = summarize_board(&board);
                    let diff = compare_revisions(&baseline, &current);
                    (baseline, diff)
                });
            let _ = sender.send(result);
        });
        self.rx = Some(receiver);
    }

    pub fn load_baseline_blocking(&mut self, board: &Board, path: PathBuf) -> Result<(), String> {
        self.sync_current(board);
        let current = self
            .current
            .clone()
            .ok_or_else(|| "The current board revision is not ready.".to_owned())?;
        let baseline_board =
            circuitscope_kicad::import_board(&path).map_err(|error| error.to_string())?;
        let baseline = summarize_board(&baseline_board);
        let diff = compare_revisions(&baseline, &current);
        self.baseline = Some(baseline);
        self.diff = Some(diff);
        self.baseline_path = Some(path);
        self.error = None;
        self.loading = false;
        Ok(())
    }

    pub fn poll(&mut self) -> bool {
        let Some(receiver) = self.rx.take() else {
            return false;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.loading = false;
                match result {
                    Ok((baseline, diff)) => {
                        self.baseline = Some(baseline);
                        self.diff = Some(diff);
                        self.error = None;
                    }
                    Err(error) => {
                        self.baseline = None;
                        self.diff = None;
                        self.error = Some(error);
                    }
                }
                true
            }
            Err(TryRecvError::Empty) => {
                self.rx = Some(receiver);
                false
            }
            Err(TryRecvError::Disconnected) => {
                self.loading = false;
                self.error = Some("Revision worker stopped without returning a result.".to_owned());
                true
            }
        }
    }

    pub fn clear_baseline(&mut self) {
        self.baseline = None;
        self.diff = None;
        self.baseline_path = None;
        self.error = None;
    }
}

#[derive(Default)]
pub struct RevisionOutcome {
    pub export_markdown: bool,
    pub ask_assistant: bool,
}

pub fn show(
    ui: &mut Ui,
    board: &Board,
    state: &mut RevisionState,
    assistant: &mut AssistantState,
) -> RevisionOutcome {
    let changed = state.poll();
    if changed {
        ui.ctx().request_repaint();
    }
    if state.loading {
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }
    state.sync_current(board);
    let mut outcome = RevisionOutcome::default();
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .show(ui, |ui| {
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Revision Lab")
                        .font(FontId::new(13.0, theme::family_semibold()))
                        .color(theme::TEXT),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    badge(ui, "STRUCTURAL DIFF", theme::WARNING);
                });
            });
            ui.label(text_dim(
                "Compare the current board's structural revision to another .kicad_pcb. The summary fingerprint is FNV-1a over design metadata, components, nets and stackup: structural, not cryptographic, and it excludes electrical analysis results.",
                10.1,
            ));
            ui.add_space(6.0);

            if let Some(current) = &state.current {
                section_label(ui, "Current board");
                revision_summary(ui, current);
            }

            ui.add_space(6.0);
            section_label(ui, "Baseline board");
            if state.current.is_some()
                && secondary_button(ui, "Choose baseline .kicad_pcb").clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("KiCad PCB", &["kicad_pcb"])
                    .pick_file()
            {
                state.start_baseline(path);
                ui.ctx().request_repaint_after(Duration::from_millis(150));
            }
            if state.loading {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(text_dim("Loading and summarizing the baseline board…", 9.8));
                });
            }
            if let Some(path) = &state.baseline_path {
                ui.label(text_dim(format!("File: {}", path.display()), 9.4));
            }
            if let Some(baseline) = &state.baseline {
                revision_summary(ui, baseline);
                if secondary_button(ui, "Clear baseline").clicked() {
                    state.clear_baseline();
                }
            } else if !state.loading && state.baseline_path.is_none() {
                ui.label(text_dim(
                    "Choose another board file as the baseline. The comparison direction is baseline → current.",
                    9.5,
                ));
            }
            if let Some(error) = &state.error {
                ui.label(
                    RichText::new(error)
                        .font(FontId::new(9.8, egui::FontFamily::Proportional))
                        .color(theme::ERROR),
                );
            }

            if let Some(diff) = &state.diff {
                ui.add_space(6.0);
                section_label(ui, "Revision comparison");
                diff_view(ui, diff);
            }

            ui.add_space(8.0);
            section_label(ui, "Engineering report");
            ui.label(text_dim(
                "Export a Markdown report containing the board summary, revision comparison, power/operating context, thermal/KiTherm, DC current, switching/RLC, SI and all assumptions/warnings.",
                9.5,
            ));
            if secondary_button(ui, "Export Markdown report").clicked() {
                outcome.export_markdown = true;
            }
            if let Some(status) = &state.report_status {
                ui.label(text_dim(status, 9.4));
            }
            outcome.ask_assistant |= crate::assistant_ui::show(ui, assistant);
            ui.add_space(8.0);
        });
    outcome
}

fn revision_summary(ui: &mut Ui, revision: &BoardRevision) {
    ui.label(text_dim(
        format!(
            "{} · fingerprint {}",
            revision.file_name, revision.fingerprint
        ),
        9.8,
    ));
    ui.label(text_dim(
        format!(
            "{} footprints · {} pads · {} tracks ({:.2} mm) · {} vias · {} nets · {} zones · {} findings ({} error)",
            revision.footprint_count,
            revision.pad_count,
            revision.track_count,
            revision.track_length_mm,
            revision.via_count,
            revision.nets.len(),
            revision.zone_count,
            revision.finding_count,
            revision.error_finding_count
        ),
        9.4,
    ));
    ui.label(text_dim(
        format!(
            "{:.2} mm board · copper {:?} · {} stackup layers",
            revision.board_thickness_mm,
            revision.copper_layers,
            revision.stackup.len()
        ),
        9.2,
    ));
}

fn diff_view(ui: &mut Ui, diff: &RevisionDiff) {
    ui.label(
        RichText::new(format!(
            "Baseline {} → current {}",
            diff.baseline_fingerprint, diff.current_fingerprint
        ))
        .font(FontId::new(9.5, egui::FontFamily::Monospace))
        .color(theme::TEXT_DIM),
    );
    if diff.identical {
        ui.label(
            RichText::new("No structural differences in the modeled summary.")
                .font(FontId::new(11.0, theme::family_semibold()))
                .color(theme::SUCCESS),
        );
        return;
    }
    ui.label(text_dim(
        format!(
            "{} component(s) added · {} removed · {} changed · {} net(s) added · {} removed · {} changed",
            diff.added_components.len(),
            diff.removed_components.len(),
            diff.changed_components.len(),
            diff.added_nets.len(),
            diff.removed_nets.len(),
            diff.changed_nets.len()
        ),
        9.5,
    ));
    if !diff.added_components.is_empty() || !diff.removed_components.is_empty() {
        egui::CollapsingHeader::new("Component additions and removals")
            .default_open(true)
            .show(ui, |ui| {
                for component in &diff.added_components {
                    ui.label(text_dim(format!("+ {}", component_label(component)), 9.2));
                }
                for component in &diff.removed_components {
                    ui.label(text_dim(format!("− {}", component_label(component)), 9.2));
                }
            });
    }
    if !diff.changed_components.is_empty() {
        egui::CollapsingHeader::new("Changed components")
            .default_open(true)
            .show(ui, |ui| {
                for component in &diff.changed_components {
                    ui.label(text_dim(
                        format!("{} ({})", component.key, component.reference),
                        9.3,
                    ));
                    for change in &component.changes {
                        ui.label(text_dim(
                            format!(
                                "  {}: {} → {}",
                                change.field, change.baseline, change.current
                            ),
                            9.0,
                        ));
                    }
                }
            });
    }
    if !diff.added_nets.is_empty() || !diff.removed_nets.is_empty() || !diff.changed_nets.is_empty()
    {
        egui::CollapsingHeader::new("Net changes")
            .default_open(false)
            .show(ui, |ui| {
                for net in &diff.added_nets {
                    ui.label(text_dim(format!("+ {}", net_label(net)), 9.2));
                }
                for net in &diff.removed_nets {
                    ui.label(text_dim(format!("− {}", net_label(net)), 9.2));
                }
                for net in &diff.changed_nets {
                    ui.label(text_dim(format!("{}:", net.net), 9.2));
                    for change in &net.changes {
                        ui.label(text_dim(
                            format!(
                                "  {}: {} → {}",
                                change.field, change.baseline, change.current
                            ),
                            9.0,
                        ));
                    }
                }
            });
    }
    if !diff.metadata_changes.is_empty()
        || !diff.stackup_changes.is_empty()
        || !diff.count_changes.is_empty()
    {
        egui::CollapsingHeader::new("Metadata, stackup and counts")
            .default_open(false)
            .show(ui, |ui| {
                for change in diff
                    .metadata_changes
                    .iter()
                    .chain(&diff.stackup_changes)
                    .chain(&diff.count_changes)
                {
                    ui.label(text_dim(
                        format!("{}: {} → {}", change.field, change.baseline, change.current),
                        9.0,
                    ));
                }
            });
    }
    ui.label(text_dim(
        "The comparison is structural and summary-level; geometry is not diffed segment-by-segment and electrical analysis outputs are not part of the board revision.",
        9.1,
    ));
}

fn component_label(component: &RevisionComponent) -> String {
    format!(
        "{} = {} ({}) at ({:.2}, {:.2}) mm on {}",
        component.key,
        component.value,
        component.library_id,
        component.position.x,
        component.position.y,
        component.layer
    )
}

fn net_label(net: &RevisionNet) -> String {
    format!(
        "{} · {} pads · {:.2} mm track",
        net.name, net.pads, net.track_length_mm
    )
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    fn fixture_path() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/board_kicad10.kicad_pcb")
    }

    fn fixture_board() -> Board {
        circuitscope_kicad::import_board(fixture_path()).unwrap()
    }

    #[test]
    fn compares_a_board_with_itself_as_baseline() {
        let board = fixture_board();
        let mut state = RevisionState::default();
        state.sync_current(&board);
        state.start_baseline(fixture_path());
        for _ in 0..1000 {
            if state.poll() && !state.loading {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!state.loading);
        assert!(state.error.is_none(), "{:?}", state.error);
        let diff = state.diff.as_ref().expect("revision diff");
        assert!(diff.identical);
        assert_eq!(
            state.baseline.as_ref().unwrap().fingerprint,
            state.current.as_ref().unwrap().fingerprint
        );
    }

    #[test]
    fn blocking_baseline_compare_is_synchronous() {
        let board = fixture_board();
        let mut state = RevisionState::default();
        state.sync_current(&board);
        state
            .load_baseline_blocking(&board, fixture_path())
            .unwrap();
        assert!(state.diff.as_ref().unwrap().identical);
        assert!(state.baseline.is_some());
    }
}
