#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(not(target_arch = "wasm32"))]
mod gui {

    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, Sender};

    use abkh_converter::{convert_docx, convert_text, default_mapping, ConvertOptions, SymbolMap};
    use eframe::egui;

    const FONTS: [&str; 3] = ["Times New Roman", "Arial", "Calibri"];
    const SUPPORTED_EXTENSIONS: [&str; 10] = [
        "docx", "txt", "md", "csv", "tsv", "srt", "log", "xml", "html", "doc",
    ];
    const FONT_PATH: &str = r"C:\Windows\Fonts\segoeui.ttf";

    enum FileStatus {
        Pending,
        Done(usize),
        SkippedDoc,
        Error(String),
    }

    impl FileStatus {
        fn label(&self) -> String {
            match self {
                FileStatus::Pending => "Ожидает".to_string(),
                FileStatus::Done(n) => format!("Готово ({} замен)", n),
                FileStatus::SkippedDoc => "Пропущен (.doc не поддерживается)".to_string(),
                FileStatus::Error(msg) => format!("Ошибка: {}", msg),
            }
        }

        fn is_finished(&self) -> bool {
            !matches!(self, FileStatus::Pending)
        }
    }

    struct FileItem {
        path: PathBuf,
        status: FileStatus,
    }

    enum Msg {
        Status(usize, FileStatus),
        Finished,
    }

    struct App {
        items: Vec<FileItem>,
        target_font: String,
        mapping: SymbolMap,
        mapping_name: String,
        mapping_error: Option<String>,
        rx: Option<Receiver<Msg>>,
        running: bool,
    }

    impl App {
        fn new(cc: &eframe::CreationContext<'_>) -> Self {
            install_fonts(&cc.egui_ctx);
            Self {
                items: Vec::new(),
                target_font: FONTS[0].to_string(),
                mapping: default_mapping(),
                mapping_name: "встроенная".to_string(),
                mapping_error: None,
                rx: None,
                running: false,
            }
        }

        fn add_path(&mut self, path: &Path) {
            if self.running {
                return;
            }
            if path.is_dir() {
                self.add_folder(path);
            } else if is_supported(path) {
                self.push_item(path.to_path_buf());
            }
        }

        fn add_folder(&mut self, dir: &Path) {
            let entries = match std::fs::read_dir(dir) {
                Ok(entries) => entries,
                Err(_) => return,
            };
            let mut paths: Vec<PathBuf> = entries
                .filter_map(|entry| entry.ok())
                .map(|entry| entry.path())
                .filter(|path| path.is_file() && is_supported(path))
                .collect();
            paths.sort();
            for path in paths {
                self.push_item(path);
            }
        }

        fn push_item(&mut self, path: PathBuf) {
            let already = self
                .items
                .iter()
                .any(|item| item.path.as_path() == path.as_path());
            if !already {
                self.items.push(FileItem {
                    path,
                    status: FileStatus::Pending,
                });
            }
        }

        fn handle_dropped(&mut self, ctx: &egui::Context) {
            let dropped = ctx.input(|i| i.raw.dropped_files.clone());
            for file in dropped {
                if let Some(path) = file.path {
                    self.add_path(&path);
                }
            }
        }

        fn load_mapping(&mut self) {
            let picked = rfd::FileDialog::new()
                .add_filter("mapping", &["txt"])
                .pick_file();
            let Some(path) = picked else { return; };
            match std::fs::read_to_string(&path) {
                Ok(text) => match SymbolMap::from_str(&text) {
                    Ok(map) => {
                        self.mapping = map;
                        self.mapping_name = path
                            .file_name()
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_else(|| path.to_string_lossy().into_owned());
                        self.mapping_error = None;
                    }
                    Err(err) => {
                        self.mapping_error = Some(format!("Ошибка разбора таблицы: {}", err));
                    }
                },
                Err(err) => {
                    self.mapping_error = Some(format!("Не удалось прочитать файл: {}", err));
                }
            }
        }

        fn start_conversion(&mut self) {
            if self.running || self.items.is_empty() {
                return;
            }
            for item in &mut self.items {
                item.status = FileStatus::Pending;
            }
            let paths: Vec<PathBuf> = self.items.iter().map(|item| item.path.clone()).collect();
            let mapping = self.mapping.clone();
            let target_font = self.target_font.clone();
            let (tx, rx) = mpsc::channel();
            let spawned = std::thread::Builder::new()
                .name("abkh-convert".to_string())
                .spawn(move || worker(paths, mapping, target_font, tx));
            match spawned {
                Ok(_) => {
                    self.rx = Some(rx);
                    self.running = true;
                }
                Err(err) => {
                    let msg = format!("не удалось запустить поток: {}", err);
                    for item in &mut self.items {
                        item.status = FileStatus::Error(msg.clone());
                    }
                }
            }
        }

        fn poll_worker(&mut self, ctx: &egui::Context) {
            let mut finished = false;
            if let Some(rx) = self.rx.as_ref() {
                for msg in rx.try_iter() {
                    match msg {
                        Msg::Status(index, status) => {
                            if let Some(item) = self.items.get_mut(index) {
                                item.status = status;
                            }
                        }
                        Msg::Finished => finished = true,
                    }
                }
            }
            if finished {
                self.running = false;
                self.rx = None;
            }
            if self.running {
                ctx.request_repaint();
            }
        }

        fn top_panel(&mut self, ctx: &egui::Context) {
            egui::TopBottomPanel::top("settings").show(ctx, |ui| {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    egui::ComboBox::from_label("Целевой шрифт")
                        .selected_text(self.target_font.clone())
                        .width(180.0)
                        .show_ui(ui, |ui| {
                            for font in FONTS {
                                ui.selectable_value(&mut self.target_font, font.to_string(), font);
                            }
                        });
                    if ui
                        .add_enabled(!self.running, egui::Button::new("Своя таблица..."))
                        .clicked()
                    {
                        self.load_mapping();
                    }
                    ui.label(format!("Таблица: {}", self.mapping_name));
                });
                if let Some(err) = &self.mapping_error {
                    ui.colored_label(egui::Color32::from_rgb(220, 60, 60), err);
                }
                ui.add_space(6.0);
            });
        }

        fn bottom_panel(&mut self, ctx: &egui::Context) {
            egui::TopBottomPanel::bottom("bottom").show(ctx, |ui| {
                ui.add_space(8.0);
                let total = self.items.len();
                let done = self
                    .items
                    .iter()
                    .filter(|item| item.status.is_finished())
                    .count();
                let fraction = if total == 0 {
                    0.0
                } else {
                    done as f32 / total as f32
                };
                ui.label(format!("Обработано {} из {}", done, total));
                ui.add(egui::ProgressBar::new(fraction).show_percentage());
                ui.add_space(6.0);
                ui.vertical_centered(|ui| {
                    let button = egui::Button::new(
                        egui::RichText::new("Конвертировать всё").size(18.0).strong(),
                    );
                    let enabled = !self.running && !self.items.is_empty();
                    if ui.add_enabled(enabled, button).clicked() {
                        self.start_conversion();
                    }
                });
                ui.add_space(8.0);
            });
        }

        fn central_panel(&mut self, ctx: &egui::Context) {
            egui::CentralPanel::default().show(ctx, |ui| {
                egui::Frame::none()
                    .fill(ui.visuals().extreme_bg_color)
                    .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.set_min_size(egui::vec2(ui.available_width(), 120.0));
                        ui.vertical_centered(|ui| {
                            ui.add_space(44.0);
                            ui.label(
                                egui::RichText::new("Перетащите файлы или папки сюда").size(16.0),
                            );
                        });
                    });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let can_edit = !self.running;
                    if ui
                        .add_enabled(can_edit, egui::Button::new("Добавить файлы"))
                        .clicked()
                    {
                        let picked = rfd::FileDialog::new()
                            .add_filter(
                                "Документы",
                                &[
                                    "docx", "txt", "md", "csv", "tsv", "srt", "log", "xml",
                                    "html", "doc",
                                ],
                            )
                            .pick_files();
                        if let Some(paths) = picked {
                            for path in paths {
                                self.add_path(&path);
                            }
                        }
                    }
                    if ui
                        .add_enabled(can_edit, egui::Button::new("Добавить папку"))
                        .clicked()
                    {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            self.add_folder(&dir);
                        }
                    }
                    if ui
                        .add_enabled(can_edit, egui::Button::new("Очистить список"))
                        .clicked()
                    {
                        self.items.clear();
                    }
                });

                ui.add_space(6.0);
                ui.separator();

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if self.items.is_empty() {
                            ui.add_space(8.0);
                            ui.weak("Список файлов пуст");
                        }
                        let mut to_remove: Option<usize> = None;
                        for (idx, item) in self.items.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let name = item
                                    .path
                                    .file_name()
                                    .map(|name| name.to_string_lossy().into_owned())
                                    .unwrap_or_else(|| item.path.to_string_lossy().into_owned());
                                ui.add(egui::Label::new(name).truncate());
                                if ui
                                    .add_enabled(!self.running, egui::Button::new("×"))
                                    .clicked()
                                {
                                    to_remove = Some(idx);
                                }
                                let color = match &item.status {
                                    FileStatus::Pending => ui.visuals().weak_text_color(),
                                    FileStatus::Done(_) => egui::Color32::from_rgb(40, 160, 70),
                                    FileStatus::SkippedDoc => egui::Color32::from_rgb(200, 140, 20),
                                    FileStatus::Error(_) => egui::Color32::from_rgb(220, 60, 60),
                                };
                                ui.colored_label(color, item.status.label());
                            });
                        }
                        if let Some(idx) = to_remove {
                            if idx < self.items.len() {
                                self.items.remove(idx);
                            }
                        }
                    });
            });
        }
    }

    impl eframe::App for App {
        fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
            self.poll_worker(ctx);
            self.handle_dropped(ctx);
            self.top_panel(ctx);
            self.bottom_panel(ctx);
            self.central_panel(ctx);
        }
    }

    fn install_fonts(ctx: &egui::Context) {
        let font_bytes = match std::fs::read(FONT_PATH) {
            Ok(bytes) => bytes,
            Err(_) => return,
        };
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "segoe_ui".to_owned(),
            egui::FontData::from_owned(font_bytes).into(),
        );
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe_ui".to_owned());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("segoe_ui".to_owned());
        ctx.set_fonts(fonts);
    }

    fn is_supported(path: &Path) -> bool {
        let ext = match path.extension().and_then(|ext| ext.to_str()) {
            Some(ext) => ext.to_ascii_lowercase(),
            None => return false,
        };
        SUPPORTED_EXTENSIONS.contains(&ext.as_str())
    }

    fn output_path(input: &Path) -> PathBuf {
        let stem = input
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_else(|| "output".to_string());
        let file_name = match input.extension() {
            Some(ext) => format!("{}_conv.{}", stem, ext.to_string_lossy()),
            None => format!("{}_conv", stem),
        };
        match input.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.join(file_name),
            _ => PathBuf::from(file_name),
        }
    }

    fn worker(paths: Vec<PathBuf>, mapping: SymbolMap, target_font: String, tx: Sender<Msg>) {
        for (index, path) in paths.iter().enumerate() {
            let status = convert_one(path, &mapping, &target_font);
            if tx.send(Msg::Status(index, status)).is_err() {
                break;
            }
        }
        let _ = tx.send(Msg::Finished);
    }

    fn convert_one(path: &Path, mapping: &SymbolMap, target_font: &str) -> FileStatus {
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if ext == "doc" {
            return FileStatus::SkippedDoc;
        }
        let out_path = output_path(path);
        if ext == "docx" {
            let input = match std::fs::read(path) {
                Ok(bytes) => bytes,
                Err(err) => return FileStatus::Error(format!("чтение: {}", err)),
            };
            let options = ConvertOptions {
                target_font: target_font.to_string(),
            };
            return match convert_docx(&input, mapping, &options) {
                Ok(output) => match std::fs::write(&out_path, &output.bytes) {
                    Ok(()) => FileStatus::Done(output.replacements),
                    Err(err) => FileStatus::Error(format!("запись: {}", err)),
                },
                Err(err) => FileStatus::Error(err.to_string()),
            };
        }
        let input = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => return FileStatus::Error(format!("чтение: {}", err)),
        };
        let text = match std::str::from_utf8(&input) {
            Ok(text) => text,
            Err(_) => return FileStatus::Error("не UTF-8 (бинарный файл)".to_string()),
        };
        let (converted, count) = convert_text(text, mapping);
        match std::fs::write(&out_path, converted.as_bytes()) {
            Ok(()) => FileStatus::Done(count),
            Err(err) => FileStatus::Error(format!("запись: {}", err)),
        }
    }

    pub fn run() -> eframe::Result<()> {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([760.0, 640.0]),
            ..Default::default()
        };
        eframe::run_native(
            "Конвертер шрифтов (Abkh -> Unicode)",
            options,
            Box::new(|cc| Ok(Box::new(App::new(cc)))),
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    if let Err(e) = gui::run() {
        eprintln!("Ошибка GUI: {e}");
        std::process::exit(1);
    }
}

#[cfg(target_arch = "wasm32")]
fn main() {
    eprintln!("abkh-converter-gui: GUI недоступен на wasm32 — используйте WASM-экспорт библиотеки abkh_converter.");
}