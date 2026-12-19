use std::io::{Read, Write};

use crate::styles::{rewrite_fonts, StyleMap};
use crate::xml::process_document;

pub mod error;
pub mod mapping;
pub mod styles;
pub mod xml;

pub use error::ConvertError;
pub use mapping::{convert_text, default_mapping, is_abkh_font, SymbolMap};

#[derive(Debug, Clone)]
pub struct ConvertOptions {
    pub target_font: String,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            target_font: "Times New Roman".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConvertOutput {
    pub bytes: Vec<u8>,
    pub replacements: usize,
}

pub fn convert_docx(
    input: &[u8],
    mapping: &SymbolMap,
    options: &ConvertOptions,
) -> Result<ConvertOutput, ConvertError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(input))
        .map_err(|e| ConvertError::Zip(e.to_string()))?;

    let mut styles = StyleMap::default();
    let mut rewritten_styles: Option<Vec<u8>> = None;

    for i in 0..zip.len() {
        let mut file = zip
            .by_index(i)
            .map_err(|e| ConvertError::Zip(e.to_string()))?;
        if file.name() == "word/styles.xml" {
            let mut buf = Vec::new();
            file.read_to_end(&mut buf)
                .map_err(|e| ConvertError::Zip(e.to_string()))?;
            let xml = std::str::from_utf8(&buf)?;
            styles = StyleMap::parse(xml)?;
            let (rewritten, _) = rewrite_fonts(xml, &options.target_font)?;
            rewritten_styles = Some(rewritten.into_bytes());
        }
    }

    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);
    let mut total = 0usize;

    for i in 0..zip.len() {
        let mut file = zip
            .by_index(i)
            .map_err(|e| ConvertError::Zip(e.to_string()))?;
        let name = file.name().to_string();
        let mut buf = Vec::new();
        file.read_to_end(&mut buf)
            .map_err(|e| ConvertError::Zip(e.to_string()))?;
        drop(file);

        let out_bytes: Vec<u8> = if name == "word/styles.xml" {
            match rewritten_styles.as_ref() {
                Some(bytes) => bytes.clone(),
                None => buf,
            }
        } else if is_document_part(&name) {
            let xml = std::str::from_utf8(&buf)?;
            let (out, count) = process_document(xml, mapping, &styles, &options.target_font)?;
            total += count;
            out.into_bytes()
        } else {
            buf
        };

        writer
            .start_file(name, opts)
            .map_err(|e| ConvertError::Zip(e.to_string()))?;
        writer
            .write_all(&out_bytes)
            .map_err(|e| ConvertError::Zip(e.to_string()))?;
    }

    let cursor = writer
        .finish()
        .map_err(|e| ConvertError::Zip(e.to_string()))?;

    Ok(ConvertOutput {
        bytes: cursor.into_inner(),
        replacements: total,
    })
}

fn is_document_part(name: &str) -> bool {
    matches!(
        name,
        "word/document.xml"
            | "word/footnotes.xml"
            | "word/endnotes.xml"
            | "word/comments.xml"
    ) || ((name.starts_with("word/header") || name.starts_with("word/footer"))
        && name.ends_with(".xml"))
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
use wasm_bindgen::prelude::*;

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
fn resolve_map(custom_map: Option<String>) -> Result<SymbolMap, ConvertError> {
    match custom_map {
        Some(s) if !s.trim().is_empty() => SymbolMap::from_str(&s),
        _ => Ok(default_mapping()),
    }
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
#[wasm_bindgen]
pub fn convert_text_wasm(
    text: &str,
    custom_map: Option<String>,
) -> Result<String, wasm_bindgen::JsValue> {
    let map = resolve_map(custom_map)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))?;
    Ok(convert_text(text, &map).0)
}

#[cfg(all(feature = "wasm", target_arch = "wasm32"))]
#[wasm_bindgen]
pub fn convert_docx_wasm(
    bytes: &[u8],
    target_font: &str,
    custom_map: Option<String>,
) -> Result<Vec<u8>, wasm_bindgen::JsValue> {
    let map = resolve_map(custom_map)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))?;
    let options = ConvertOptions {
        target_font: target_font.to_string(),
    };
    let output = convert_docx(bytes, &map, &options)
        .map_err(|e| wasm_bindgen::JsValue::from_str(&e.to_string()))?;
    Ok(output.bytes)
}