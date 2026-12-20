#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use abkh_converter::{
    convert_docx, convert_text, office, ConvertOptions, SymbolMap, EMBEDDED_MAPPING,
};
use eframe::egui;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;

const ICON_RGBA: &[u8] = include_bytes!("../../assets/icon.rgba");

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([680.0, 620.0])
            .with_min_inner_size([520.0, 420.0])
            .with_icon(egui::IconData {
                rgba: ICON_RGBA.to_vec(),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    eframe::run_native(
        "abkh-converter-gui",
        options,
        Box::new(|_cc| Ok(Box::new(App::new()))),
    )
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum FontChoice {
    TimesNewRoman,
    Arial,
    Calibri,
}

impl FontChoice {
    fn label(&self) -> &'static str {
        match self {
            FontChoice::TimesNewRoman => "Times New Roman",
            FontChoice::Arial => "Arial",
            FontChoice::Calibri => "Calibri",
        }
    }
}

enum Status {
    Pending,
    Processing,
    Done(usize),
    Error(String),
}

fn status_text(status: &Status) -> egui::RichText {
    match status {
        Status::Pending => egui::RichText::new("Ожидает").color(egui::Color32::GRAY),
        Status::Processing => egui::RichText::new("Конвертация...").color(egui::Color32::from_rgb(59, 130, 246)),
        Status::Done(n) => egui::RichText::new(format!("Готово ({n} замен)"))
            .color(egui::Color32::from_rgb(46, 204, 113)),
        Status::Error(m) => egui::RichText::new(format!("Ошибка: {m}"))
            .color(egui::Color32::from_rgb(231, 76, 60)),
    }
}

struct FileItem {
    path: PathBuf,
    status: Status,
}

enum Msg {
    Started { index: usize },
    Done { index: usize, status: Status },
    Finished,
}

struct App {
    font_choice: FontChoice,
    out_dir: Option<PathBuf>,
    files: Vec<FileItem>,
    mapping: Arc<SymbolMap>,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    converting: bool,
    processed: usize,
    show_help: bool,
}

impl App {
    fn new() -> Self {
        let mapping = load_mapping();
        let (tx, rx) = mpsc::channel();
        Self {
            font_choice: FontChoice::TimesNewRoman,
            out_dir: None,
            files: Vec::new(),
            mapping: Arc::new(mapping),
            tx,
            rx,
            converting: false,
            processed: 0,
            show_help: false,
        }
    }

    fn append_paths(&mut self, paths: &[PathBuf]) {
        let mut expanded = Vec::new();
        expand_paths(paths, &mut expanded);
        let mut existing: HashSet<PathBuf> = self.files.iter().map(|f| f.path.clone()).collect();
        for path in expanded {
            if existing.insert(path.clone()) {
                self.files.push(FileItem {
                    path,
                    status: Status::Pending,
                });
            }
        }
    }
}

fn load_mapping() -> SymbolMap {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("mapping.txt");
            if let Ok(text) = std::fs::read_to_string(&p) {
                if let Ok(m) = SymbolMap::parse(&text) {
                    return m;
                }
            }
        }
    }
    SymbolMap::parse(EMBEDDED_MAPPING).expect("embedded mapping.txt must be valid")
}

fn output_path(src: &Path, out_dir: Option<&Path>) -> PathBuf {
    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = src
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = if ext.is_empty() {
        format!("{stem}_conv")
    } else {
        format!("{stem}_conv.{ext}")
    };
    match out_dir {
        Some(d) => d.join(name),
        None => src.with_file_name(name),
    }
}

fn is_doc(path: &Path) -> bool {
    path.extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .as_deref()
        == Some("doc")
}

fn convert_one(
    path: &Path,
    mapping: &SymbolMap,
    target_font: &str,
    out_dir: Option<&Path>,
    doc_converted: &HashMap<PathBuf, Result<Vec<u8>, String>>,
) -> Status {
    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "docx" => {
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(e) => return Status::Error(format!("{e}")),
            };
            let options = ConvertOptions {
                target_font: target_font.to_string(),
            };
            let output = match convert_docx(&bytes, mapping, &options) {
                Ok(o) => o,
                Err(e) => return Status::Error(format!("{e}")),
            };
            let out_path = output_path(path, out_dir);
            if let Err(e) = std::fs::write(&out_path, &output.bytes) {
                return Status::Error(format!("{e}"));
            }
            Status::Done(output.replacements)
        }
        "doc" => {
            let docx_bytes = match doc_converted.get(path) {
                Some(Ok(b)) => b.clone(),
                Some(Err(e)) => return Status::Error(e.clone()),
                None => return Status::Error("не удалось конвертировать .doc".to_string()),
            };
            let options = ConvertOptions {
                target_font: target_font.to_string(),
            };
            let output = match convert_docx(&docx_bytes, mapping, &options) {
                Ok(o) => o,
                Err(e) => return Status::Error(format!("{e}")),
            };
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default();
            let name = format!("{stem}_conv.docx");
            let out_path = match out_dir {
                Some(d) => d.join(name),
                None => path.with_file_name(name),
            };
            if let Err(e) = std::fs::write(&out_path, &output.bytes) {
                return Status::Error(format!("{e}"));
            }
            Status::Done(output.replacements)
        }
        _ => {
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(e) => return Status::Error(format!("{e}")),
            };
            if bytes.contains(&0) {
                return Status::Error("двоичный файл".to_string());
            }
            let text = match String::from_utf8(bytes) {
                Ok(t) => t,
                Err(_) => {
                    return Status::Error(
                        "двоичный файл или неверная кодировка (нужен UTF-8)".to_string(),
                    )
                }
            };
            let (out_text, count) = convert_text(&text, mapping);
            let out_path = output_path(path, out_dir);
            if let Err(e) = std::fs::write(&out_path, out_text.as_bytes()) {
                return Status::Error(format!("{e}"));
            }
            Status::Done(count)
        }
    }
}

fn expand_paths(paths: &[PathBuf], out: &mut Vec<PathBuf>) {
    for path in paths {
        if path.is_file() {
            out.push(path.clone());
        } else if path.is_dir() {
            walk_dir(path, out);
        }
    }
}

fn walk_dir(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_file() {
            out.push(path);
        } else if path.is_dir() {
            walk_dir(&path, out);
        }
    }
}

fn short_path(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let mut t: String = s.chars().take(max_chars).collect();
        t.push('…');
        t
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            self.append_paths(&dropped);
        }

        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Started { index } => {
                    if let Some(f) = self.files.get_mut(index) {
                        f.status = Status::Processing;
                    }
                }
                Msg::Done { index, status } => {
                    if let Some(f) = self.files.get_mut(index) {
                        f.status = status;
                    }
                    self.processed += 1;
                }
                Msg::Finished => {
                    self.converting = false;
                }
            }
        }

        if self.converting {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        egui::TopBottomPanel::bottom("controls").show(ctx, |ui| {
            ui.add_space(6.0);
            let total = self.files.len();
            ui.add(
                egui::ProgressBar::new(if total == 0 {
                    0.0
                } else {
                    self.processed as f32 / total as f32
                })
                .text(format!("Обработано {} из {}", self.processed, total)),
            );
            ui.add_space(4.0);
            ui.vertical_centered(|ui| {
                let button = egui::Button::new(
                    egui::RichText::new("Конвертировать всё").size(18.0).strong(),
                )
                .min_size(egui::vec2(240.0, 40.0));
                if ui
                    .add_enabled(!self.converting && !self.files.is_empty(), button)
                    .clicked()
                {
                    self.converting = true;
                    self.processed = 0;
                    for f in &mut self.files {
                        f.status = Status::Pending;
                    }
                    let files: Vec<PathBuf> = self.files.iter().map(|f| f.path.clone()).collect();
                    let mapping = Arc::clone(&self.mapping);
                    let target_font = self.font_choice.label().to_string();
                    let out_dir = self.out_dir.clone();
                    let tx = self.tx.clone();
                    std::thread::spawn(move || {
                        let doc_indices: Vec<usize> = files
                            .iter()
                            .enumerate()
                            .filter(|(_, p)| is_doc(p))
                            .map(|(i, _)| i)
                            .collect();
                        for &i in &doc_indices {
                            let _ = tx.send(Msg::Started { index: i });
                        }
                        let doc_paths: Vec<PathBuf> =
                            doc_indices.iter().map(|&i| files[i].clone()).collect();
                        let doc_converted = office::doc_to_docx_batch(&doc_paths);

                        for (i, p) in files.iter().enumerate() {
                            if !is_doc(p) {
                                let _ = tx.send(Msg::Started { index: i });
                            }
                            let status =
                                convert_one(p, &mapping, &target_font, out_dir.as_deref(), &doc_converted);
                            let _ = tx.send(Msg::Done { index: i, status });
                        }
                        let _ = tx.send(Msg::Finished);
                    });
                }
            });
            ui.add_space(6.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                egui::ComboBox::from_label("Целевой шрифт")
                    .selected_text(self.font_choice.label())
                    .show_ui(ui, |ui| {
                        for fc in [
                            FontChoice::TimesNewRoman,
                            FontChoice::Arial,
                            FontChoice::Calibri,
                        ] {
                            ui.selectable_value(&mut self.font_choice, fc, fc.label());
                        }
                    });
                ui.separator();
                ui.label("Папка сохранения:");
                let dir_text = match &self.out_dir {
                    Some(d) => d.display().to_string(),
                    None => "Рядом с исходным файлом".to_string(),
                };
                ui.label(dir_text);
                if ui.button("Выбрать папку...").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.out_dir = Some(dir);
                    }
                }
                if self.out_dir.is_some() && ui.small_button("Сброс").clicked() {
                    self.out_dir = None;
                }
                ui.separator();
                if ui
                    .button(egui::RichText::new("?").size(16.0).strong())
                    .clicked()
                {
                    self.show_help = true;
                }
            });

            ui.add_space(6.0);

            egui::Frame::group(ui.style()).show(ui, |ui| {
                ui.set_min_height(110.0);
                ui.allocate_ui_with_layout(
                    egui::vec2(ui.available_width(), 110.0),
                    egui::Layout::centered_and_justified(egui::Direction::TopDown),
                    |ui| {
                        ui.label(egui::RichText::new("Перетащите сюда файлы и папки").size(18.0));
                    },
                );
            });

            ui.add_space(6.0);

            ui.horizontal(|ui| {
                if ui.button("Добавить файлы").clicked() {
                    if let Some(picked) = rfd::FileDialog::new()
                        .add_filter(
                            "Документы и текст",
                            &[
                                "docx", "doc", "txt", "md", "csv", "tsv", "srt", "log", "xml",
                                "html",
                            ],
                        )
                        .pick_files()
                    {
                        self.append_paths(&picked);
                    }
                }
                if ui.button("Добавить папку").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        self.append_paths(&[dir]);
                    }
                }
                if ui
                    .add_enabled(!self.converting, egui::Button::new("Очистить"))
                    .clicked()
                {
                    self.files.clear();
                    self.processed = 0;
                }
            });

            ui.add_space(6.0);

            let mut remove: Option<usize> = None;

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for (idx, file) in self.files.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!self.converting, egui::Button::new("×"))
                                .clicked()
                            {
                                remove = Some(idx);
                            }
                            let path_text = short_path(&file.path.to_string_lossy(), 70);
                            ui.label(path_text);
                            ui.label(status_text(&file.status));
                        });
                    }
                });

            if let Some(idx) = remove {
                self.files.remove(idx);
            }
        });

        if self.show_help {
            let mut close = false;
            egui::Window::new("О программе")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
                .default_width(430.0)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        ui.label(
                            egui::RichText::new("Конвертер абхазских документов")
                                .size(18.0)
                                .strong(),
                        );
                        ui.add_space(6.0);
                        ui.label("Переводит текст из старых не-юникодных шрифтов (Arial Abkh, Times New Roman Abkh, Abkh) в современный Unicode.");
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Поддерживаемые файлы:").strong());
                        ui.label("• .docx — документы Word (конвертация шрифтов и текста)");
                        ui.label("• .doc — старый формат Word (конвертируется автоматически, нужен MS Word или LibreOffice)");
                        ui.label("• .txt, .md, .csv, .tsv, .srt, .log, .xml, .html — текстовые файлы (UTF-8)");
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new("Как пользоваться:").strong());
                        ui.label("1. Добавьте файлы или папки (перетаскиванием или кнопками).");
                        ui.label("2. Выберите целевой шрифт (Times New Roman, Arial, Calibri).");
                        ui.label("3. При необходимости выберите папку сохранения.");
                        ui.label("4. Нажмите «Конвертировать всё».");
                        ui.add_space(8.0);
                        ui.label("Результат сохраняется рядом с исходным файлом с суффиксом _conv (или в выбранной папке). Исходные файлы не изменяются.");
                        ui.add_space(8.0);
                        ui.label("Своя таблица замен: положите файл mapping.txt рядом с программой — он подхватится автоматически (иначе используется встроенная таблица).");
                    });
                    ui.add_space(8.0);
                    if ui.button("Закрыть").clicked() {
                        close = true;
                    }
                });
            if close {
                self.show_help = false;
            }
        }
    }
}
