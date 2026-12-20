# Конвертер Абхазских шрифтов · Abkhaz Font Converter

Переписанный на Rust конвертер документов: переводит текст из старых не-юникодных абхазских шрифтов (Arial Abkh, Times New Roman Abkh, Abkh) в современный Unicode — без использования Microsoft Word.

A Rust rewrite of the document converter: translates text from legacy non-Unicode Abkhaz fonts (Arial Abkh, Times New Roman Abkh, Abkh) into modern Unicode — without Microsoft Word.

---

## Русский

### Возможности
- `.docx` — замена символов старых шрифтов на Unicode и переназначение шрифтов на целевой (Times New Roman, Arial, Calibri).
- `.doc` — конвертируется автоматически через MS Word (COM) или LibreOffice (headless), затем обрабатывается как `.docx`.
- Текстовые файлы (`.txt`, `.md`, `.csv`, `.tsv`, `.srt`, `.log`, `.xml`, `.html`) — замена символов по таблице.

### Скачивание
Готовые сборки — на странице [Releases](https://github.com/molleCula/abkhconverter/releases):

| Платформа | GUI | Консоль (CLI) |
|---|---|---|
| Windows | `ConverterABH-windows.exe` | `ConverterABH-console-windows.exe` |
| Linux | `ConverterABH-linux` | `ConverterABH-console-linux` |

### Сборка
```
cargo build --release --bins
```
Результат в `target/release/`. Сборки для релизов собираются автоматически в GitHub Actions (`.github/workflows/release.yml`).

### Использование — CLI
```
ConverterABH-console-windows.exe "папка" --recursive --no-pause
ConverterABH-console-windows.exe file.docx --font "Arial" --out-dir ./out
```
Параметры: пути к файлам/папкам, `--font`, `--map`, `--out-dir`, `--recursive`, `--no-pause`.

### Использование — GUI
- Перетащите файлы и/или папки в окно или добавьте кнопками «Добавить файлы» / «Добавить папку».
- Выберите целевой шрифт и папку сохранения.
- Нажмите «Конвертировать всё»; статус каждого файла виден в списке (зелёный «Готово (N замен)»).
- Кнопка «?» вверху открывает справку.

### Таблица замен
Встроена в бинарник. Свою таблицу положите как `mapping.txt` рядом с `.exe` (GUI подхватит автоматически; CLI — флаг `--map`). Формат: `ИСТОЧНИК => НАЗНАЧЕНИЕ`, комментарии `#`, пустые строки, символы вида `U+XXXX`.

### Ограничения
- `.doc` требует MS Word или LibreOffice; если нет ни того, ни другого — файл помечается ошибкой.
- Бинарные и не-UTF-8 файлы пропускаются.
- Исходные файлы не изменяются; результат пишется рядом с суффиксом `_conv`.

---

## English

### Features
- `.docx` — replaces legacy-font symbols with Unicode and remaps fonts to a target font (Times New Roman, Arial, Calibri).
- `.doc` — converted automatically via MS Word (COM) or LibreOffice (headless), then processed as `.docx`.
- Text files (`.txt`, `.md`, `.csv`, `.tsv`, `.srt`, `.log`, `.xml`, `.html`) — symbol replacement by table.

### Download
Prebuilt binaries on the [Releases](https://github.com/molleCula/abkhconverter/releases) page:

| Platform | GUI | Console (CLI) |
|---|---|---|
| Windows | `ConverterABH-windows.exe` | `ConverterABH-console-windows.exe` |
| Linux | `ConverterABH-linux` | `ConverterABH-console-linux` |

### Build
```
cargo build --release --bins
```
Output in `target/release/`. Release binaries are built automatically by GitHub Actions (`.github/workflows/release.yml`).

### Usage — CLI
```
ConverterABH-console-windows.exe "folder" --recursive --no-pause
ConverterABH-console-windows.exe file.docx --font "Arial" --out-dir ./out
```
Options: file/folder paths, `--font`, `--map`, `--out-dir`, `--recursive`, `--no-pause`.

### Usage — GUI
- Drag & drop files/folders, or add them with the "Add files" / "Add folder" buttons.
- Choose the target font and output folder.
- Click "Convert all"; per-file status is shown in the list (green "Done (N replacements)").
- The "?" button opens help.

### Mapping table
Embedded in the binary. Provide your own as `mapping.txt` next to the `.exe` (the GUI picks it up automatically; the CLI uses `--map`). Format: `SOURCE => TARGET`, `#` comments, blank lines, `U+XXXX` codepoints.

### Limitations
- `.doc` requires MS Word or LibreOffice; otherwise the file is reported as an error.
- Binary and non-UTF-8 files are skipped.
- Originals are never modified; output is written next to the source with a `_conv` suffix.
