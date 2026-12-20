//! Преобразование устаревшего бинарного формата `.doc` (Word 97-2003) в `.docx`
//! с помощью внешних офисных приложений: MS Word (COM) или LibreOffice (headless).
//! Модуль не компилируется под wasm32.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
fn hide_console(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn hide_console(_cmd: &mut std::process::Command) {}

/// Преобразует несколько файлов `.doc` в `.docx` за ОДИН запуск Word/LibreOffice.
/// Возвращает карту: исходный путь `.doc` -> Result<Vec<u8> (байты .docx), String (ошибка)>.
pub fn doc_to_docx_batch(srcs: &[PathBuf]) -> HashMap<PathBuf, Result<Vec<u8>, String>> {
    let mut results: HashMap<PathBuf, Result<Vec<u8>, String>> = HashMap::new();
    if srcs.is_empty() {
        return results;
    }

    let unique = unique_suffix();
    let tmp_dir = std::env::temp_dir().join(format!("abkh_doc_{unique}"));
    if std::fs::create_dir_all(&tmp_dir).is_err() {
        for s in srcs {
            results.insert(s.clone(), Err("не удалось создать временную папку".to_string()));
        }
        return results;
    }

    let cwd = std::env::current_dir().ok();
    let pairs: Vec<(PathBuf, PathBuf)> = srcs
        .iter()
        .map(|s| {
            let abs_src = if s.is_absolute() {
                s.clone()
            } else if let Some(ref cwd) = cwd {
                cwd.join(s)
            } else {
                s.clone()
            };
            let stem = s
                .file_stem()
                .map(|x| x.to_string_lossy().into_owned())
                .unwrap_or_default();
            let dst = tmp_dir.join(format!("{stem}.docx"));
            (abs_src, dst)
        })
        .collect();

    if !convert_with_word_batch(&pairs) {
        let abs_srcs: Vec<PathBuf> = pairs.iter().map(|(s, _)| s.clone()).collect();
        let _ = convert_with_libreoffice_batch(&abs_srcs, &tmp_dir);
    }

    for ((_, dst), src) in pairs.iter().zip(srcs.iter()) {
        match std::fs::read(dst) {
            Ok(bytes) => {
                results.insert(src.clone(), Ok(bytes));
            }
            Err(_) => {
                results.insert(
                    src.clone(),
                    Err("не удалось конвертировать .doc (нет MS Word или LibreOffice, либо ошибка конвертации)".to_string()),
                );
            }
        }
    }

    let _ = std::fs::remove_dir_all(&tmp_dir);
    results
}

fn word_batch_script(pairs: &[(PathBuf, PathBuf)]) -> String {
    let srcs_joined = pairs
        .iter()
        .map(|(s, _)| ps_quote(&s.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(",");
    let dsts_joined = pairs
        .iter()
        .map(|(_, d)| ps_quote(&d.to_string_lossy()))
        .collect::<Vec<_>>()
        .join(",");

    format!(
        "$ErrorActionPreference = 'Stop'\n\
         $srcs = @({srcs_joined})\n\
         $dsts = @({dsts_joined})\n\
         try {{\n\
             $word = New-Object -ComObject Word.Application\n\
             $word.Visible = $false\n\
             $word.DisplayAlerts = 0\n\
             $word.AutomationSecurity = 3\n\
             try {{\n\
                 for ($i = 0; $i -lt $srcs.Count; $i++) {{\n\
                     try {{\n\
                         $doc = $word.Documents.Open($srcs[$i], $false, $true, $false)\n\
                         $doc.SaveAs2($dsts[$i], 16)\n\
                         $doc.Close($false)\n\
                     }} catch {{}}\n\
                 }}\n\
             }} finally {{\n\
                 $word.Quit()\n\
             }}\n\
             exit 0\n\
         }} catch {{\n\
             exit 1\n\
         }}"
    )
}

#[cfg(target_os = "windows")]
fn convert_with_word_batch(pairs: &[(PathBuf, PathBuf)]) -> bool {
    let script = word_batch_script(pairs);

    let script_path = std::env::temp_dir().join(format!("abkh_word_{}.ps1", unique_suffix()));
    if write_utf8_bom(&script_path, &script).is_err() {
        return false;
    }

    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args([
        "-NoProfile",
        "-ExecutionPolicy",
        "Bypass",
        "-WindowStyle",
        "Hidden",
        "-File",
    ])
    .arg(&script_path);
    hide_console(&mut cmd);
    let result = cmd.status();

    let _ = std::fs::remove_file(&script_path);
    matches!(result, Ok(status) if status.success())
}

#[cfg(not(target_os = "windows"))]
fn convert_with_word_batch(_pairs: &[(PathBuf, PathBuf)]) -> bool {
    false
}

fn convert_with_libreoffice_batch(srcs: &[PathBuf], dst_dir: &Path) -> bool {
    let soffice = match find_soffice() {
        Some(s) => s,
        None => return false,
    };
    let mut cmd = std::process::Command::new(&soffice);
    cmd.args(["--headless", "--convert-to", "docx", "--outdir"])
        .arg(dst_dir);
    for s in srcs {
        cmd.arg(s);
    }
    hide_console(&mut cmd);
    matches!(cmd.status(), Ok(status) if status.success())
}

fn find_soffice() -> Option<PathBuf> {
    if std::process::Command::new("soffice")
        .arg("--version")
        .output()
        .is_ok()
    {
        return Some(PathBuf::from("soffice"));
    }
    #[cfg(target_os = "windows")]
    {
        for candidate in [
            r"C:\Program Files\LibreOffice\program\soffice.exe",
            r"C:\Program Files (x86)\LibreOffice\program\soffice.exe",
        ] {
            let p = Path::new(candidate);
            if p.exists() {
                return Some(p.to_path_buf());
            }
        }
    }
    None
}

/// Оборачивает строку в одинарные кавычки для PowerShell (экранируя внутренние `'` как `''`).
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn write_utf8_bom(path: &Path, content: &str) -> Result<(), String> {
    let mut bytes = Vec::with_capacity(content.len() + 3);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
    bytes.extend_from_slice(content.as_bytes());
    std::fs::write(path, &bytes).map_err(|e| format!("не удалось записать временный скрипт: {e}"))
}

fn unique_suffix() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{}_{}", std::process::id(), nanos)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ps_quote_wraps_and_escapes() {
        assert_eq!(ps_quote("abc"), "'abc'");
        assert_eq!(ps_quote("a'b"), "'a''b'");
        assert_eq!(ps_quote("Джон Смыр.doc"), "'Джон Смыр.doc'");
    }

    #[test]
    fn word_batch_script_uses_flat_arrays() {
        let pairs = vec![
            (PathBuf::from("C:\\docs\\a.doc"), PathBuf::from("C:\\tmp\\a.docx")),
            (PathBuf::from("C:\\docs\\b.doc"), PathBuf::from("C:\\tmp\\b.docx")),
        ];
        let script = word_batch_script(&pairs);
        assert!(script.contains("$srcs = @("), "script: {script}");
        assert!(script.contains("$dsts = @("), "script: {script}");
        assert!(script.contains("for ($i = 0; $i -lt $srcs.Count; $i++)"), "script: {script}");
        assert!(script.contains("'C:\\docs\\a.doc'"), "script: {script}");
        assert!(script.contains("'C:\\tmp\\b.docx'"), "script: {script}");
        assert!(!script.contains(",\n)"), "script: {script}");
        assert!(!script.contains("@(\n"), "script: {script}");
    }
}