use abkh_converter::{
    convert_docx, convert_text, office, ConvertOptions, SymbolMap, DEFAULT_TARGET_FONT,
    EMBEDDED_MAPPING,
};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

const USAGE: &str = "abkh-converter <путь1> [путь2 ...] [--font \"Times New Roman\"] [--map custom.txt] [--out-dir ./converted] [--recursive] [--no-pause]";

#[derive(Debug, PartialEq)]
struct CliArgs {
    paths: Vec<String>,
    font: String,
    map: Option<String>,
    out_dir: Option<String>,
    recursive: bool,
    no_pause: bool,
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut cli = CliArgs {
        paths: Vec::new(),
        font: DEFAULT_TARGET_FONT.to_string(),
        map: None,
        out_dir: None,
        recursive: false,
        no_pause: false,
    };

    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "--help" || arg == "-h" {
            return Err(USAGE.to_string());
        } else if arg == "--recursive" {
            cli.recursive = true;
        } else if arg == "--no-pause" {
            cli.no_pause = true;
        } else if arg == "--font" || arg == "--map" || arg == "--out-dir" {
            let value = args
                .get(i + 1)
                .ok_or_else(|| format!("Ошибка: для {arg} не указано значение"))?;
            i += 1;
            assign_flag(&mut cli, arg, value)?;
        } else if let Some((flag, value)) = arg.split_once('=') {
            if flag.starts_with("--") && matches!(flag, "--font" | "--map" | "--out-dir") {
                assign_flag(&mut cli, flag, value)?;
            } else if flag.starts_with("--") {
                return Err(format!("Ошибка: неизвестный параметр {flag}"));
            } else {
                cli.paths.push(args[i].clone());
            }
        } else if arg.starts_with("--") {
            return Err(format!("Ошибка: неизвестный параметр {arg}"));
        } else {
            cli.paths.push(args[i].clone());
        }
        i += 1;
    }

    Ok(cli)
}

fn assign_flag(cli: &mut CliArgs, flag: &str, value: &str) -> Result<(), String> {
    match flag {
        "--font" => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                return Err("Ошибка: пустое значение --font".to_string());
            }
            cli.font = trimmed.to_string();
        }
        "--map" => cli.map = Some(value.to_string()),
        "--out-dir" => cli.out_dir = Some(value.to_string()),
        _ => return Err(format!("Ошибка: неизвестный параметр {flag}")),
    }
    Ok(())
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

fn collect_files(paths: &[String], recursive: bool) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for raw in paths {
        let path = PathBuf::from(raw);
        match fs::metadata(&path) {
            Ok(meta) if meta.is_file() => files.push(path),
            Ok(meta) if meta.is_dir() => {
                if collect_dir(&path, recursive, &mut files).is_err() {
                    println!("Пропущено: {raw}");
                }
            }
            _ => println!("Пропущено: {raw}"),
        }
    }
    files
}

fn collect_dir(dir: &Path, recursive: bool, files: &mut Vec<PathBuf>) -> io::Result<()> {
    let mut entries: Vec<PathBuf> = fs::read_dir(dir)?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_file() {
            files.push(path);
        } else if path.is_dir() && recursive {
            collect_dir(&path, recursive, files)?;
        }
    }
    Ok(())
}

fn wait_enter() {
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        println!("{USAGE}");
        wait_enter();
        return;
    }

    let cli = match parse_args(&args) {
        Ok(cli) => cli,
        Err(e) => {
            if e == USAGE {
                println!("{USAGE}");
                return;
            }
            println!("{e}");
            std::process::exit(1);
        }
    };

    let mapping = match &cli.map {
        Some(path) => {
            let text = match fs::read_to_string(path) {
                Ok(text) => text,
                Err(err) => {
                    println!("Ошибка: не удалось прочитать файл таблицы {path}: {err}");
                    std::process::exit(1);
                }
            };
            match SymbolMap::parse(&text) {
                Ok(mapping) => mapping,
                Err(err) => {
                    println!("Ошибка: неверная таблица {path}: {err}");
                    std::process::exit(1);
                }
            }
        }
        None => match SymbolMap::parse(EMBEDDED_MAPPING) {
            Ok(mapping) => mapping,
            Err(err) => {
                println!("Ошибка: встроенная таблица: {err}");
                std::process::exit(1);
            }
        },
    };

    if let Some(dir) = &cli.out_dir {
        if let Err(err) = fs::create_dir_all(dir) {
            println!("Ошибка: не удалось создать папку {dir}: {err}");
            std::process::exit(1);
        }
    }

    let options = ConvertOptions {
        target_font: cli.font.clone(),
    };
    let out_dir = cli.out_dir.as_deref().map(Path::new);
    let files = collect_files(&cli.paths, cli.recursive);

    let mut converted = 0usize;
    let mut replacements_total = 0usize;
    let mut skipped_binary = 0usize;
    let mut errors = 0usize;

    let doc_paths: Vec<PathBuf> = files.iter().filter(|p| is_doc(p)).cloned().collect();
    if !doc_paths.is_empty() {
        println!("Конвертация {} .doc файлов...", doc_paths.len());
    }
    let doc_converted = office::doc_to_docx_batch(&doc_paths);

    for path in &files {
        let ext = path
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "docx" => {
                let bytes = match fs::read(path) {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        println!("Ошибка: {}: {err}", path.display());
                        errors += 1;
                        continue;
                    }
                };
                let output = match convert_docx(&bytes, &mapping, &options) {
                    Ok(output) => output,
                    Err(err) => {
                        println!("Ошибка: {}: {err}", path.display());
                        errors += 1;
                        continue;
                    }
                };
                let out_path = output_path(path, out_dir);
                if let Err(err) = fs::write(&out_path, &output.bytes) {
                    println!("Ошибка: {}: {err}", out_path.display());
                    errors += 1;
                    continue;
                }
                println!(
                    "Готово: {} -> {} ({} замен)",
                    path.display(),
                    out_path.display(),
                    output.replacements
                );
                converted += 1;
                replacements_total += output.replacements;
            }
            "doc" => {
                let docx_bytes = match doc_converted.get(path) {
                    Some(Ok(bytes)) => bytes.clone(),
                    Some(Err(err)) => {
                        println!("Ошибка: {}: {err}", path.display());
                        errors += 1;
                        continue;
                    }
                    None => {
                        println!("Ошибка: {}: не удалось конвертировать .doc", path.display());
                        errors += 1;
                        continue;
                    }
                };
                let output = match convert_docx(&docx_bytes, &mapping, &options) {
                    Ok(output) => output,
                    Err(err) => {
                        println!("Ошибка: {}: {err}", path.display());
                        errors += 1;
                        continue;
                    }
                };
                let stem = path
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default();
                let name = format!("{stem}_conv.docx");
                let out_path = match out_dir {
                    Some(d) => d.join(&name),
                    None => path.with_file_name(&name),
                };
                if let Err(err) = fs::write(&out_path, &output.bytes) {
                    println!("Ошибка: {}: {err}", out_path.display());
                    errors += 1;
                    continue;
                }
                println!(
                    "Готово: {} -> {} ({} замен)",
                    path.display(),
                    out_path.display(),
                    output.replacements
                );
                converted += 1;
                replacements_total += output.replacements;
            }
            _ => {
                let bytes = match fs::read(path) {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        println!("Ошибка: {}: {err}", path.display());
                        errors += 1;
                        continue;
                    }
                };
                let text = match String::from_utf8(bytes) {
                    Ok(text) if !text.contains('\0') => text,
                    _ => {
                        println!(
                            "Пропущен: {} — двоичный файл или неверная кодировка (нужен UTF-8).",
                            path.display()
                        );
                        skipped_binary += 1;
                        continue;
                    }
                };
                let (out_text, count) = convert_text(&text, &mapping);
                let out_path = output_path(path, out_dir);
                if let Err(err) = fs::write(&out_path, out_text.as_bytes()) {
                    println!("Ошибка: {}: {err}", out_path.display());
                    errors += 1;
                    continue;
                }
                println!(
                    "Готово: {} -> {} ({} замен)",
                    path.display(),
                    out_path.display(),
                    count
                );
                converted += 1;
                replacements_total += count;
            }
        }
    }

    println!(
        "Обработано: {converted} файлов, {replacements_total} замен. Двоичных пропущено: {skipped_binary}, ошибок: {errors}."
    );

    if !cli.no_pause {
        println!("Нажмите Enter для выхода...");
        wait_enter();
    }

    if errors > 0 {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn parse_mixed_args() {
        let cli = parse_args(&args(&[
            "file.docx",
            "--font",
            "Arial",
            "--recursive",
            "--no-pause",
        ]))
        .unwrap();
        assert_eq!(cli.paths, vec!["file.docx".to_string()]);
        assert_eq!(cli.font, "Arial");
        assert!(cli.recursive);
        assert!(cli.no_pause);
        assert_eq!(cli.map, None);
        assert_eq!(cli.out_dir, None);
    }

    #[test]
    fn parse_equals_args() {
        let cli = parse_args(&args(&[
            "a.txt",
            "--font=Arial",
            "--out-dir=./out",
            "--map=custom.txt",
        ]))
        .unwrap();
        assert_eq!(cli.paths, vec!["a.txt".to_string()]);
        assert_eq!(cli.font, "Arial");
        assert_eq!(cli.out_dir.as_deref(), Some("./out"));
        assert_eq!(cli.map.as_deref(), Some("custom.txt"));
    }

    #[test]
    fn parse_unknown_flag() {
        assert!(parse_args(&args(&["--bogus"])).is_err());
    }

    #[test]
    fn parse_missing_font_value() {
        assert!(parse_args(&args(&["--font"])).is_err());
    }

    #[test]
    fn parse_empty_args_defaults() {
        let cli = parse_args(&[]).unwrap();
        assert!(cli.paths.is_empty());
        assert_eq!(cli.font, DEFAULT_TARGET_FONT);
        assert_eq!(cli.map, None);
        assert_eq!(cli.out_dir, None);
        assert!(!cli.recursive);
        assert!(!cli.no_pause);
    }

    #[test]
    fn parse_help_returns_usage() {
        assert_eq!(parse_args(&args(&["--help"])), Err(USAGE.to_string()));
        assert_eq!(parse_args(&args(&["-h"])), Err(USAGE.to_string()));
    }

    #[test]
    fn parse_empty_font_value_is_error() {
        assert!(parse_args(&args(&["--font="])).is_err());
        assert!(parse_args(&args(&["--font", "   "])).is_err());
    }

    #[test]
    fn output_path_without_out_dir() {
        let out = output_path(Path::new("C:/x/file.docx"), None);
        assert!(out.ends_with("file_conv.docx"));
        assert_eq!(out.parent(), Some(Path::new("C:/x")));
    }

    #[test]
    fn output_path_with_out_dir() {
        let out = output_path(Path::new("C:/x/file.docx"), Some(Path::new("./out")));
        assert!(out.starts_with(Path::new("./out")));
        assert!(out.ends_with("file_conv.docx"));
    }
}