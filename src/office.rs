//! Преобразование устаревшего бинарного формата `.doc` (Word 97-2003) в `.docx`
//! с помощью внешних офисных приложений: MS Word (COM) или LibreOffice (headless).
//! Модуль не компилируется под wasm32.

use std::path::{Path, PathBuf};

#[cfg(target_os = "windows")]
fn hide_console(cmd: &mut std::process::Command) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x08000000;
    cmd.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(target_os = "windows"))]
fn hide_console(_cmd: &mut std::process::Command) {}

/// Преобразует файл `.doc` в `.docx` и возвращает байты результата.
/// Сначала пробует MS Word (Windows), затем LibreOffice.
/// Возвращает сообщение об ошибке, если ничего не удалось.
pub fn doc_to_docx_bytes(src: &Path) -> Result<Vec<u8>, String> {
    let unique = unique_suffix();
    let tmp_dir = std::env::temp_dir().join(format!("abkh_doc_{unique}"));
    std::fs::create_dir_all(&tmp_dir)
        .map_err(|e| format!("не удалось создать временную папку: {e}"))?;

    let stem = src
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dst = tmp_dir.join(format!("{stem}.docx"));

    let word_result = convert_with_word(src, &dst);
    if word_result.is_err() {
        if let Err(lo_err) = convert_with_libreoffice(src, &tmp_dir) {
            let _ = std::fs::remove_dir_all(&tmp_dir);
            return Err(format!(
                "не удалось конвертировать .doc (Word: {}; LibreOffice: {})",
                word_result.unwrap_err(),
                lo_err
            ));
        }
    }

    let bytes = std::fs::read(&dst)
        .map_err(|e| format!("не удалось прочитать результат конвертации .doc: {e}"))?;
    let _ = std::fs::remove_dir_all(&tmp_dir);
    Ok(bytes)
}

#[cfg(target_os = "windows")]
fn convert_with_word(src: &Path, dst: &Path) -> Result<(), String> {
    let script = format!(
        "$ErrorActionPreference = 'Stop'\n\
         $src = {}\n\
         $dst = {}\n\
         try {{\n\
             $word = New-Object -ComObject Word.Application\n\
             $word.Visible = $false\n\
             $word.DisplayAlerts = 0\n\
             $word.AutomationSecurity = 3\n\
             try {{\n\
                 $doc = $word.Documents.Open($src, $false, $true, $false)\n\
                 $doc.SaveAs2($dst, 16)\n\
                 $doc.Close($false)\n\
             }} finally {{\n\
                 $word.Quit()\n\
             }}\n\
             exit 0\n\
         }} catch {{\n\
             exit 1\n\
         }}",
        ps_quote(&src.to_string_lossy()),
        ps_quote(&dst.to_string_lossy()),
    );

    let script_path = std::env::temp_dir().join(format!("abkh_word_{}.ps1", unique_suffix()));
    write_utf8_bom(&script_path, &script)?;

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

    match result {
        Ok(status) if status.success() => Ok(()),
        Ok(_) => Err("MS Word не смог конвертировать файл".to_string()),
        Err(e) => Err(format!("не удалось запустить PowerShell/Word: {e}")),
    }
}

#[cfg(not(target_os = "windows"))]
fn convert_with_word(_src: &Path, _dst: &Path) -> Result<(), String> {
    Err("MS Word доступен только на Windows".to_string())
}

fn convert_with_libreoffice(src: &Path, dst_dir: &Path) -> Result<(), String> {
    let soffice = find_soffice().ok_or_else(|| "LibreOffice не найден".to_string())?;
    let mut cmd = std::process::Command::new(&soffice);
    cmd.args(["--headless", "--convert-to", "docx", "--outdir"])
        .arg(dst_dir)
        .arg(src);
    hide_console(&mut cmd);
    let status = cmd
        .status()
        .map_err(|e| format!("не удалось запустить LibreOffice: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("LibreOffice не смог конвертировать файл".to_string())
    }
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