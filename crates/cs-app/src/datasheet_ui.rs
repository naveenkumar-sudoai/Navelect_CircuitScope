//! Component-scoped local datasheet reader.
//!
//! Text is reference material only. Nothing in this module writes into loss,
//! thermal, current, SI or switching state.

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::Duration;

use circuitscope_engines::{DatasheetText, extract_pdf_text};
use eframe::egui::{self, FontId, RichText, Ui};

use crate::power_ui::PowerAnalysisState;
use crate::theme;
use crate::widgets::{secondary_button, section_label, text_dim};

const MAX_EXTRACTED_CHARS: usize = 400_000;
const MAX_DISPLAY_CHARS: usize = 16_000;
const MAX_FILTERED_LINES: usize = 300;

#[derive(Debug, Default)]
pub struct DatasheetState {
    pub reference: Option<String>,
    pub path: Option<PathBuf>,
    pub loaded: Option<DatasheetText>,
    pub error: Option<String>,
    pub loading: bool,
    pub query: String,
    rx: Option<Receiver<Result<DatasheetText, String>>>,
}

impl DatasheetState {
    pub fn start_extraction(&mut self, reference: &str, path: PathBuf) {
        if self.loading {
            return;
        }
        self.reference = Some(reference.to_owned());
        self.path = Some(path.clone());
        self.loaded = None;
        self.error = None;
        self.loading = true;
        self.query.clear();
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            let result =
                extract_pdf_text(&path, MAX_EXTRACTED_CHARS).map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
        self.rx = Some(receiver);
    }

    pub fn poll(&mut self) -> bool {
        let Some(receiver) = self.rx.take() else {
            return false;
        };
        match receiver.try_recv() {
            Ok(result) => {
                self.loading = false;
                match result {
                    Ok(text) => {
                        self.loaded = Some(text);
                        self.error = None;
                    }
                    Err(error) => {
                        self.loaded = None;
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
                self.error =
                    Some("Datasheet worker stopped without returning a result.".to_owned());
                true
            }
        }
    }

    pub fn load_blocking(&mut self, reference: &str, path: PathBuf) -> Result<(), String> {
        self.reference = Some(reference.to_owned());
        self.path = Some(path.clone());
        self.loaded = None;
        self.error = None;
        self.loading = true;
        self.query.clear();
        match extract_pdf_text(&path, MAX_EXTRACTED_CHARS) {
            Ok(text) => {
                self.loaded = Some(text);
                self.loading = false;
                Ok(())
            }
            Err(error) => {
                self.loading = false;
                self.error = Some(error.to_string());
                Err(error.to_string())
            }
        }
    }
}

pub fn show(ui: &mut Ui, power: &PowerAnalysisState, state: &mut DatasheetState) {
    if state.poll() {
        ui.ctx().request_repaint();
    }
    if state.loading {
        ui.ctx().request_repaint_after(Duration::from_millis(150));
    }

    ui.add_space(8.0);
    section_label(ui, "Datasheet reader");
    ui.label(text_dim(
        "Reference text from a local PDF via optional Poppler pdftotext. Extraction does not OCR scanned pages and is never consumed by any solver.",
        9.5,
    ));
    if let Some(reference) = power.selected_component.as_deref() {
        if let Some(component) = power.inventory.component(reference)
            && let Some(datasheet) = &component.datasheet
        {
            ui.label(text_dim(
                format!("Inventory datasheet field: {}", datasheet.value),
                9.5,
            ));
        }
        if secondary_button(ui, format!("Open local datasheet for {reference}…")).clicked()
            && let Some(path) = rfd::FileDialog::new()
                .add_filter("PDF datasheet", &["pdf"])
                .pick_file()
        {
            state.start_extraction(reference, path);
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        }
    } else {
        ui.label(text_dim(
            "Select a component above to load its local datasheet PDF.",
            9.8,
        ));
    }

    if state.loading {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(text_dim("Extracting selectable PDF text…", 9.8));
        });
    }
    if let Some(error) = &state.error {
        ui.label(
            RichText::new(error)
                .font(FontId::new(9.8, egui::FontFamily::Proportional))
                .color(theme::ERROR),
        );
    }
    let Some(loaded) = &state.loaded else {
        return;
    };
    ui.label(text_dim(
        format!(
            "{} · {} · {} chars extracted · {} chars retained · {:.2} s",
            state.reference.as_deref().unwrap_or("(component)"),
            loaded.path.display(),
            loaded.extracted_chars,
            loaded.text.chars().count(),
            loaded.elapsed_seconds
        ),
        9.3,
    ));
    ui.label(
        RichText::new(format!("{} · {}", loaded.tool, loaded.version))
            .font(FontId::new(9.2, egui::FontFamily::Monospace))
            .color(theme::TEXT_MUTED),
    );
    for warning in &loaded.warnings {
        ui.label(
            RichText::new(warning)
                .font(FontId::new(9.5, egui::FontFamily::Proportional))
                .color(theme::WARNING),
        );
    }
    ui.horizontal(|ui| {
        ui.label(text_dim("Find in datasheet", 9.6));
        ui.add(egui::TextEdit::singleline(&mut state.query).desired_width(160.0));
    });
    let query = state.query.trim();
    let body = if query.is_empty() {
        loaded
            .text
            .chars()
            .take(MAX_DISPLAY_CHARS)
            .collect::<String>()
    } else {
        let query_lower = query.to_ascii_lowercase();
        loaded
            .text
            .lines()
            .filter(|line| line.to_ascii_lowercase().contains(&query_lower))
            .take(MAX_FILTERED_LINES)
            .collect::<Vec<_>>()
            .join("\n")
    };
    ui.label(text_dim(
        if query.is_empty() {
            format!("Showing at most {MAX_DISPLAY_CHARS} chars; refine with search for more.")
        } else {
            format!("Matching lines (first {MAX_FILTERED_LINES}); full text remains in memory.")
        },
        9.2,
    ));
    if body.trim().is_empty() {
        ui.label(text_dim(
            if query.is_empty() {
                "No selectable text was extracted."
            } else {
                "No lines match the search."
            },
            9.6,
        ));
    } else {
        egui::ScrollArea::vertical()
            .id_salt("power_datasheet_text")
            .max_height(240.0)
            .show(ui, |ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(body)
                            .font(FontId::new(9.5, egui::FontFamily::Monospace))
                            .color(theme::TEXT_DIM),
                    )
                    .wrap(),
                );
            });
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn datasheet_state_loads_the_fixture_pdf_in_the_background() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/datasheet_sample.pdf");
        if circuitscope_engines::pdftotext_environment().is_err() {
            return;
        }
        let mut state = DatasheetState::default();
        state.start_extraction("U1", path);
        for _ in 0..1000 {
            if state.poll() && !state.loading {
                break;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(!state.loading);
        assert!(state.error.is_none(), "{:?}", state.error);
        let loaded = state.loaded.as_ref().expect("datasheet text");
        assert!(loaded.text.contains("SGP40 Test Datasheet"));
    }

    #[test]
    fn datasheet_state_loads_the_fixture_pdf_blocking() {
        let path =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/datasheet_sample.pdf");
        if circuitscope_engines::pdftotext_environment().is_err() {
            return;
        }
        let mut state = DatasheetState::default();
        state.load_blocking("U1", path).unwrap();
        assert!(!state.loading);
        assert!(
            state
                .loaded
                .as_ref()
                .unwrap()
                .text
                .contains("Supply voltage")
        );
    }
}
