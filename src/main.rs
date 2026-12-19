use std::collections::HashSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process;

use abkh_converter::{
    convert_docx, convert_text, default_mapping, ConvertOptions, SymbolMap,
};

const USAGE: &str = "Использование:
  abkh-converter <путь1> [путь2 ...] [--font \"Times New Roman\"] [--map mapping.txt] [--out-dir ./converted] [--recursive]

Параметры:
  --font <шрифт>      Целевой шрифт для .docx (по умолчанию \"Times New Roman\")
  --map <файл>        Внешняя карта символов
  --out-dir <папка>   Записывать результаты в указанную папку
  --recursive         Рекурсивно обходить подпапки
  -h, --help          Показать справку";

const DOC_SKIP_MESSAGE: &str = "формат .doc не поддерживается, пересохраните в .docx";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Docx,
    Doc,
    Text,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Args {
    inputs: Vec<PathBuf>,
    font: String,
    map: Option<PathBuf>,
    out_dir: Option<PathBuf>,
    recursive: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParseOutcome {
    Run(Args),
    Help,
}

fn classify(path: &Path) -> FileKind {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if ext.eq_ignore_ascii_case("docx") => FileKind::Docx,
        Some(ext) if ext.eq_ignore_ascii_case("doc") => FileKind::Doc,
        _ => FileKind::Text,
    }
}

fn output_path(input: &Path, out_dir: Option<&Path>) -> PathBuf {
    let stem = input
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| "output".to_string());
    let file_name = match input.extension() {
        Some(ext) => format!("{}_conv.{}", stem, ext.to_string_lossy()),
        None => format!("{}_conv", stem),
    };
    match out_dir {
        Some(dir) => dir.join(file_name),
        None => input.with_file_name(file_name),
    }
}

fn take_value<I: Iterator<Item = String>>(
    flag: &str,
    inline: Option<String>,
    it: &mut I,
) -> Result<String, String> {
    let value = match inline {
        Some(v) => v,
        None => it
            .next()
            .ok_or_else(|| format!("флаг --{} требует значение", flag))?,
    };
    if value.is_empty() {
        return Err(format!("флаг --{} требует непустое значение", flag));
    }
    Ok(value)
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<ParseOutcome, String> {
    let mut it = args.into_iter();
    let mut inputs = Vec::new();
    let mut font = "Times New Roman".to_string();
    let mut map = None;
    let mut out_dir = None;
    let mut recursive = false;

    while let Some(arg) = it.next() {
        if arg == "--help" || arg == "-h" {
            return Ok(ParseOutcome::Help);
        }
        if let Some(rest) = arg.strip_prefix("--") {
            let (name, inline) = match rest.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (rest, None),
            };
            match name {
                "font" => font = take_value("font", inline, &mut it)?,
                "map" => map = Some(PathBuf::from(take_value("map", inline, &mut it)?)),
                "out-dir" => {
                    out_dir = Some(PathBuf::from(take_value("out-dir", inline, &mut it)?))
                }
                "recursive" => {
                    if inline.is_some() {
                        return Err("флаг --recursive не принимает значения".to_string());
                    }
                    recursive = true;
                }
                _ => return Err(format!("неизвестный флаг: --{}", name)),
            }
        } else if arg.starts_with('-') && arg.len() > 1 {
            return Err(format!("неизвестный флаг: {}", arg));
        } else {
            inputs.push(PathBuf::from(arg));
        }
    }

    Ok(ParseOutcome::Run(Args {
        inputs,
        font,
        map,
        out_dir,
        recursive,
    }))
}

#[derive(Debug, Default)]
struct Stats {
    processed: usize,
    skipped: usize,
    replaced: usize,
}

struct ProcessContext<'a> {
    mapping: &'a SymbolMap,
    options: &'a ConvertOptions,
    out_dir: Option<&'a Path>,
}

fn collect_path(input: &Path, recursive: bool, files: &mut Vec<PathBuf>, stats: &mut Stats) {
    let meta = match fs::metadata(input) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("Не удалось прочитать {}: {}", input.display(), e);
            stats.skipped += 1;
            return;
        }
    };
    if meta.is_file() {
        files.push(input.to_path_buf());
        return;
    }
    if meta.is_dir() {
        let rd = match fs::read_dir(input) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("Не удалось прочитать каталог {}: {}", input.display(), e);
                stats.skipped += 1;
                return;
            }
        };
        let mut entries = Vec::new();
        for entry in rd {
            match entry {
                Ok(ent) => entries.push(ent),
                Err(e) => {
                    eprintln!("Ошибка чтения каталога {}: {}", input.display(), e);
                    stats.skipped += 1;
                }
            }
        }
        entries.sort_by_key(|e| e.path());
        for ent in entries {
            let p = ent.path();
            match ent.metadata() {
                Ok(m) if m.is_dir() => {
                    if recursive {
                        collect_path(&p, recursive, files, stats);
                    }
                }
                Ok(m) if m.is_file() => files.push(p),
                Ok(_) => {}
                Err(e) => {
                    eprintln!("Не удалось прочитать {}: {}", p.display(), e);
                    stats.skipped += 1;
                }
            }
        }
        return;
    }
    eprintln!("Пропущен неподдерживаемый путь: {}", input.display());
    stats.skipped += 1;
}

fn claim_output(path: &Path, used: &mut HashSet<PathBuf>, stats: &mut Stats) -> bool {
    if used.contains(path) {
        eprintln!(
            "Предупреждение: файл {} уже создан другим входным файлом, пропущен",
            path.display()
        );
        stats.skipped += 1;
        return false;
    }
    used.insert(path.to_path_buf());
    true
}

fn write_output(
    out_path: &Path,
    bytes: &[u8],
    used: &mut HashSet<PathBuf>,
    stats: &mut Stats,
) -> bool {
    match fs::write(out_path, bytes) {
        Ok(()) => true,
        Err(e) => {
            used.remove(out_path);
            eprintln!("Ошибка записи {}: {}", out_path.display(), e);
            stats.skipped += 1;
            false
        }
    }
}

fn process_file(
    path: &Path,
    ctx: &ProcessContext,
    used: &mut HashSet<PathBuf>,
    stats: &mut Stats,
) {
    match classify(path) {
        FileKind::Doc => {
            eprintln!("{}", DOC_SKIP_MESSAGE);
            stats.skipped += 1;
        }
        FileKind::Docx => {
            let bytes = match fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("Ошибка чтения {}: {}", path.display(), e);
                    stats.skipped += 1;
                    return;
                }
            };
            match convert_docx(&bytes, ctx.mapping, ctx.options) {
                Ok(out) => {
                    let out_path = output_path(path, ctx.out_dir);
                    if !claim_output(&out_path, used, stats) {
                        return;
                    }
                    if write_output(&out_path, &out.bytes, used, stats) {
                        stats.processed += 1;
                        stats.replaced += out.replacements;
                        println!(
                            "Готово: {} -> {} (замен: {})",
                            path.display(),
                            out_path.display(),
                            out.replacements
                        );
                    }
                }
                Err(e) => {
                    eprintln!("Ошибка: {}", e);
                    stats.skipped += 1;
                }
            }
        }
        FileKind::Text => {
            let bytes = match fs::read(path) {
                Ok(b) => b,
                Err(e) => {
                    eprintln!("Ошибка чтения {}: {}", path.display(), e);
                    stats.skipped += 1;
                    return;
                }
            };
            let text = match std::str::from_utf8(&bytes) {
                Ok(t) => t,
                Err(_) => {
                    eprintln!(
                        "Предупреждение: {} не является текстом UTF-8 (похоже на бинарный файл), пропущен",
                        path.display()
                    );
                    stats.skipped += 1;
                    return;
                }
            };
            let (converted, count) = convert_text(text, ctx.mapping);
            let out_path = output_path(path, ctx.out_dir);
            if !claim_output(&out_path, used, stats) {
                return;
            }
            if write_output(&out_path, converted.as_bytes(), used, stats) {
                stats.processed += 1;
                stats.replaced += count;
                println!(
                    "Готово: {} -> {} (замен: {})",
                    path.display(),
                    out_path.display(),
                    count
                );
            }
        }
    }
}

fn main() {
    let parsed = match parse_args(env::args().skip(1)) {
        Ok(outcome) => outcome,
        Err(msg) => {
            eprintln!("Ошибка: {}", msg);
            eprintln!("{}", USAGE);
            process::exit(2);
        }
    };

    let args = match parsed {
        ParseOutcome::Help => {
            println!("{}", USAGE);
            return;
        }
        ParseOutcome::Run(args) => args,
    };

    if args.inputs.is_empty() {
        eprintln!("{}", USAGE);
        process::exit(2);
    }

    let mapping = match &args.map {
        Some(map_path) => {
            let content = match fs::read_to_string(map_path) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("Ошибка чтения карты {}: {}", map_path.display(), e);
                    process::exit(2);
                }
            };
            match SymbolMap::from_str(&content) {
                Ok(m) => m,
                Err(e) => {
                    eprintln!("Ошибка разбора карты {}: {}", map_path.display(), e);
                    process::exit(2);
                }
            }
        }
        None => default_mapping(),
    };

    if let Some(dir) = &args.out_dir {
        if let Err(e) = fs::create_dir_all(dir) {
            eprintln!("Ошибка создания каталога {}: {}", dir.display(), e);
            process::exit(2);
        }
    }

    let options = ConvertOptions {
        target_font: args.font.clone(),
    };

    let mut stats = Stats::default();
    let mut files = Vec::new();
    for input in &args.inputs {
        collect_path(input, args.recursive, &mut files, &mut stats);
    }

    let ctx = ProcessContext {
        mapping: &mapping,
        options: &options,
        out_dir: args.out_dir.as_deref(),
    };
    let mut used = HashSet::new();
    for file in &files {
        process_file(file, &ctx, &mut used, &mut stats);
    }

    println!("Обработано файлов: {}", stats.processed);
    println!("Пропущено: {}", stats.skipped);
    println!("Заменено символов: {}", stats.replaced);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn classify_by_extension_case_insensitive() {
        assert_eq!(classify(Path::new("a.docx")), FileKind::Docx);
        assert_eq!(classify(Path::new("A.DOCX")), FileKind::Docx);
        assert_eq!(classify(Path::new("a.doc")), FileKind::Doc);
        assert_eq!(classify(Path::new("A.Doc")), FileKind::Doc);
        assert_eq!(classify(Path::new("a.txt")), FileKind::Text);
        assert_eq!(classify(Path::new("a.md")), FileKind::Text);
        assert_eq!(classify(Path::new("noext")), FileKind::Text);
        assert_eq!(classify(Path::new("archive.docx.bak")), FileKind::Text);
    }

    #[test]
    fn output_path_builds_names() {
        assert_eq!(
            output_path(Path::new("dir/sample.txt"), None),
            PathBuf::from("dir/sample_conv.txt")
        );
        assert_eq!(
            output_path(Path::new("sample.md"), Some(Path::new("out"))),
            PathBuf::from("out/sample_conv.md")
        );
        assert_eq!(
            output_path(Path::new("C:/x/y.v1.docx"), None),
            PathBuf::from("C:/x/y.v1_conv.docx")
        );
        assert_eq!(
            output_path(Path::new("dir/noext"), None),
            PathBuf::from("dir/noext_conv")
        );
    }

    #[test]
    fn parse_args_flags_both_forms() {
        let parsed = parse_args(strings(&[
            "a.txt",
            "--font",
            "Arial",
            "--map=my.txt",
            "--out-dir",
            "out",
            "--recursive",
            "b.md",
        ]))
        .unwrap();
        assert_eq!(
            parsed,
            ParseOutcome::Run(Args {
                inputs: vec![PathBuf::from("a.txt"), PathBuf::from("b.md")],
                font: "Arial".to_string(),
                map: Some(PathBuf::from("my.txt")),
                out_dir: Some(PathBuf::from("out")),
                recursive: true,
            })
        );
    }

    #[test]
    fn parse_args_defaults_and_help() {
        let parsed = parse_args(strings(&["a.txt"])).unwrap();
        assert_eq!(
            parsed,
            ParseOutcome::Run(Args {
                inputs: vec![PathBuf::from("a.txt")],
                font: "Times New Roman".to_string(),
                map: None,
                out_dir: None,
                recursive: false,
            })
        );
        assert_eq!(parse_args(strings(&["--help"])).unwrap(), ParseOutcome::Help);
        assert_eq!(parse_args(strings(&["-h"])).unwrap(), ParseOutcome::Help);
    }

    #[test]
    fn parse_args_rejects_bad_flags() {
        assert!(parse_args(strings(&["--bogus"])).is_err());
        assert!(parse_args(strings(&["-x"])).is_err());
        assert!(parse_args(strings(&["--font"])).is_err());
        assert!(parse_args(strings(&["--map="])).is_err());
        assert!(parse_args(strings(&["--out-dir"])).is_err());
        assert!(parse_args(strings(&["--recursive=yes"])).is_err());
    }
}
