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

    let pairs: Vec<(PathBuf, PathBuf)> = srcs
        .iter()
        .map(|s| {
            let stem = s
                .file_stem()
                .map(|x| x.to_string_lossy().into_owned())
                .unwrap_or_default();
            let dst = tmp_dir.join(format!("{stem}.docx"));
            (s.clone(), dst)
        })
        .collect();

    if !convert_with_word_batch(&pairs) {
        let _ = convert_with_libreoffice_batch(srcs, &tmp_dir);
    }

    for (src, dst) in &pairs {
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

#[cfg(target_os = "windows")]
fn convert_with_word_batch(pairs: &[(PathBuf, PathBuf)]) -> bool {
    let mut file_lines = String::new();
    for (src, dst) in pairs {
        file_lines.push_str(&format!(
            "  @({}, {}),\n",
            ps_quote(&src.to_string_lossy()),
            ps_quote(&dst.to_string_lossy()),
        ));
    }

    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $files = @(\n{file_lines})\n\
         try {{\n\
             $word = New-Object -ComObject Word.Application\n\
             $word.Visible = $false\n\
             $word.DisplayAlerts = 0\n\
             $word.AutomationSecurity = 3\n\
             try {{\n\
                 foreach ($f in $files) {{\n\
                     try {{\n\
                         $doc = $word.Documents.Open($f[0], $false, $true, $false)\n\
                         $doc.SaveAs2($f[1], 16)\n\
                         $doc.Close($false)\n\
                     }} catch {{}}\n\
                 }}\n\
             }} finally {{\n\
                 $word.Quit()\n\
             }}\n\
             exit 0\n\
         }} catch {{\n\
             exit 1\n\
         }}",
    );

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
}