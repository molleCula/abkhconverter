pub mod error;
pub mod mapping;
pub mod styles;
pub mod xml;

#[cfg(not(target_arch = "wasm32"))]
pub mod office;

pub use crate::error::ConvertError;
pub use crate::mapping::{convert_text, SymbolMap};
pub use crate::styles::{is_abkh_font, map_font_name, rewrite_styles_fonts, FontSpec, StylesMap};
pub use crate::xml::{convert_wordprocessingml, XmlConvertOptions, XmlConvertResult};

use std::io::{Cursor, Read, Write};

pub const DEFAULT_TARGET_FONT: &str = "Times New Roman";
pub const EMBEDDED_MAPPING: &str = include_str!("../mapping.txt");

#[derive(Debug, Clone)]
pub struct ConvertOptions {
    pub target_font: String,
}

impl Default for ConvertOptions {
    fn default() -> Self {
        Self {
            target_font: DEFAULT_TARGET_FONT.to_string(),
        }
    }
}

#[derive(Debug)]
pub struct ConvertOutput {
    pub bytes: Vec<u8>,
    pub replacements: usize,
}

fn is_convertible_part(name: &str) -> bool {
    name == "word/document.xml"
        || name == "word/footnotes.xml"
        || name == "word/endnotes.xml"
        || name == "word/comments.xml"
        || (name.starts_with("word/header") && name.ends_with(".xml"))
        || (name.starts_with("word/footer") && name.ends_with(".xml"))
}

pub fn convert_docx(
    input: &[u8],
    mapping: &SymbolMap,
    options: &ConvertOptions,
) -> Result<ConvertOutput, ConvertError> {
    let mut archive = zip::ZipArchive::new(Cursor::new(input))?;

    let styles_xml: Option<String> = match archive.by_name("word/styles.xml") {
        Ok(mut f) => {
            let mut s = String::new();
            f.read_to_string(&mut s)?;
            Some(s)
        }
        Err(zip::result::ZipError::FileNotFound) => None,
        Err(e) => return Err(e.into()),
    };

    let styles = match &styles_xml {
        Some(x) => StylesMap::parse(x)?,
        None => StylesMap::parse("")?,
    };

    let styles_rewritten: Option<String> = match &styles_xml {
        Some(x) => Some(rewrite_styles_fonts(x, &options.target_font)?),
        None => None,
    };

    let mut out = zip::write::ZipWriter::new(Cursor::new(Vec::new()));
    let file_opts = zip::write::SimpleFileOptions::default();
    let xml_opts = XmlConvertOptions {
        mapping,
        styles: &styles,
        target_font: &options.target_font,
    };

    let mut total = 0usize;
    for i in 0..archive.len() {
        let mut file = archive.by_index(i)?;
        let name = file.name().to_string();
        let is_dir = file.is_dir();
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;

        let out_bytes: Vec<u8> = if name == "word/styles.xml" {
            styles_rewritten.clone().unwrap_or_default().into_bytes()
        } else if is_convertible_part(&name) {
            let res = convert_wordprocessingml(&data, &xml_opts)?;
            total += res.replacements;
            res.bytes
        } else {
            data
        };

        if is_dir {
            out.add_directory(name, file_opts)?;
        } else {
            out.start_file(name, file_opts)?;
            out.write_all(&out_bytes)?;
        }
    }

    let cursor = out.finish()?;
    Ok(ConvertOutput {
        bytes: cursor.into_inner(),
        replacements: total,
    })
}
