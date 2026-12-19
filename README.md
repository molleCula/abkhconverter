# abkh-converter

Конвертер абхазских текстов из старой не-юникодной кодировки в современный Unicode.

Старые шрифты `Arial Abkh` и `Times New Roman Abkh` кодируют абхазские буквы цифрами и знаками препинания. Утилита заменяет их на корректные Unicode-символы, а в `.docx` дополнительно меняет название шрифта на обычный (`Times New Roman` / `Arial`).

Работает без Microsoft Word, написана на Rust (edition 2021).

## Два режима

**Умный (`.docx`)** — читает `word/styles.xml`, строит карту наследования шрифтов (`docDefaults` → `pStyle`/`rStyle` → `basedOn`, с защитой от циклов до глубины 32), заменяет символы **только** внутри `<w:t>`/`<w:delText>` и **только** там, где эффективный шрифт — старый абхазский (содержит `abkh` без учёта регистра), после чего переименовывает шрифт (`w:ascii`, `w:hAnsi`, `w:cs`) на целевой. `<w:instrText>` и обычные цифры, даты (2026), номера и телефоны не трогаются; `xml:space="preserve"` и форматирование сохраняются.

**Прямой (текст)** — `.txt`, `.md`, `.csv`, `.tsv`, `.srt`, `.log`, `.xml`, `.html` и т.д.: весь текст прогоняется по таблице замены 1:1.

## Сборка

```bash
cargo build --release --bins
```

Требуется Rust (stable, edition 2021). Результат в `target/release/`:
- `abkh-converter(.exe)` — консольная утилита;
- `abkh-converter-gui(.exe)` — графический интерфейс.

## CLI

```
abkh-converter <путь1> [путь2 ...] [--font "Times New Roman"] [--map mapping.txt] [--out-dir ./converted] [--recursive]
```

- Можно передать сколько угодно файлов и/или папок.
- Папки сканируются (с `--recursive` — рекурсивно).
- Тип определяется по расширению: `.docx` → умный режим, текст → прямой режим.
- Старые `.doc` пропускаются: `формат .doc не поддерживается, пересохраните в .docx`.
- Оригиналы не перезаписываются: результат — `<имя>_conv.<ext>` рядом с исходником или в `--out-dir`.
- В конце выводится сводка: обработано / пропущено / заменено символов.

Примеры:

```bash
abkh-converter ./docs/ file1.docx file2.txt
abkh-converter ./docs/ --recursive --font Arial --out-dir ./converted
abkh-converter report.txt --map my_mapping.txt
```

## GUI

`abkh-converter-gui` — drag&drop пачки файлов и папок, выпадающий список целевого шрифта (`Times New Roman`, `Arial`, `Calibri`), кнопка «Своя таблица…», список файлов со статусами и прогрессом. Конвертация выполняется в фоновом потоке — окно не зависает.

## WASM

Ядро (`lib.rs`) работает только с `&str`/`&[u8]` в памяти и собирается в WebAssembly:

```bash
wasm-pack build --target web --features wasm
```

Экспортируются `convert_text_wasm(text, custom_map?)` и `convert_docx_wasm(bytes, target_font, custom_map?)` — можно вставлять текст в поле или перетаскивать `.docx`/`.txt` прямо в браузер без сервера.

## Таблица символов

32 пары извлечены из оригинального `.exe` (`Converter.getSymbolsTable()`, одна таблица для обоих шрифтов) и встроены в `default_mapping()`. Замена — **1:1, одиночный проход** (без каскадных замен оригинального Word Find/Replace).

| Источник | Код | Результат | Код |
|---|---|---|---|
| ё | U+0451 | ӡ | U+04E1 |
| й | U+0439 | ҟ | U+049F |
| щ | U+0449 | ҳ | U+04B3 |
| Щ | U+0429 | Ҳ | U+04B2 |
| ъ | U+044A | ә | U+04D9 |
| э | U+044D | ҽ | U+04BD |
| ю | U+044E | ҩ | U+04A9 |
| я | U+044F | ӷ | U+04F7 |
| Я | U+042F | Ӷ | U+04F6 |
| 0 | U+0030 | ҭ | U+04AD |
| 1 | U+0031 | ? | U+003F |
| 2 | U+0032 | № | U+2116 |
| 3 | U+0033 | ҷ | U+04B7 |
| 4 | U+0034 | : | U+003A |
| 5 | U+0035 | џ | U+045F |
| 6 | U+0036 | қ | U+049B |
| 7 | U+0037 | ҵ | U+04B5 |
| 8 | U+0038 | ҧ | U+04A7 |
| 9 | U+0039 | ) | U+0029 |
| * | U+002A | Ԥ | U+0524 |
| = | U+003D | ҿ | U+04BF |
| ) | U+0029 | Ҭ | U+04AC |
| № | U+2116 | Ҷ | U+04B6 |
| % | U+0025 | Џ | U+040F |
| Э | U+042D | Ҽ | U+04BC |
| + | U+002B | Ҿ | U+04BE |
| Ё | U+0401 | Ӡ | U+04E0 |
| : | U+003A | Қ | U+049A |
| Й | U+0419 | Ҟ | U+049E |
| Ю | U+042E | Ҩ | U+04A8 |
| ? | U+003F | Ҵ | U+04B4 |
| Ъ | U+042A | Ә | U+04D8 |

Внешняя таблица (`--map mapping.txt`) поддерживает форматы `a => ӡ`, `a=ӡ`, `U+0031 => U+003F` и комментарии `#`. Пример: [`mapping.example.txt`](mapping.example.txt). Эталонная извлечённая таблица: [`mapping_extracted.txt`](mapping_extracted.txt).

## Структура проекта

```
src/
├── lib.rs       # публичное API: convert_text, convert_docx + WASM-экспорт
├── error.rs     # ConvertError
├── mapping.rs   # SymbolMap (парсер mapping.txt + встроенная таблица)
├── styles.rs    # разбор word/styles.xml, наследование, переименование шрифтов
├── xml.rs       # потоковая обработка WordprocessingML
├── main.rs      # пакетный CLI
└── bin/
    └── gui.rs   # графический интерфейс (eframe + rfd)
tests/
└── e2e.rs       # интеграционный тест convert_docx
```

Ядро (`lib.rs`, `error.rs`, `mapping.rs`, `styles.rs`, `xml.rs`) не использует `std::fs`/`std::env`/`std::path` — вся работа с диском только в `main.rs` и `bin/gui.rs`.

## Зависимости

- `zip = "2.2"` (default-features = false, features = ["deflate"])
- `quick-xml = "0.37"`
- `thiserror = "2"`
- `wasm-bindgen = "0.2"` (опционально, feature `wasm`)
- `eframe = "0.29"`, `rfd = "0.15"` (только GUI, native)

## Тесты

```bash
cargo test
```