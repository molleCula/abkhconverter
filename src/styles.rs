use std::collections::{HashMap, HashSet};

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::error::ConvertError;
use crate::mapping::is_abkh_font;

const MAX_BASED_ON_DEPTH: usize = 32;

#[derive(Debug, Clone, Default)]
pub struct StyleMap {
    fonts: HashMap<String, String>,
    default_font: Option<String>,
}

#[derive(Debug, Clone, Default)]
struct StyleRecord {
    direct_font: Option<String>,
    based_on: Option<String>,
}

struct StyleBuilder {
    id: String,
    record: StyleRecord,
}

impl StyleMap {
    pub fn parse(xml: &str) -> Result<StyleMap, ConvertError> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(false);

        let mut default_font: Option<String> = None;
        let mut records: HashMap<String, StyleRecord> = HashMap::new();
        let mut doc_defaults_depth = 0usize;
        let mut ppr_depth = 0usize;
        let mut rpr_depth = 0usize;
        let mut current_style: Option<StyleBuilder> = None;

        loop {
            let event = reader.read_event()?;
            match event {
                Event::Start(e) => {
                    let local = local_name(e.name().as_ref()).to_vec();
                    match local.as_slice() {
                        b"docDefaults" => doc_defaults_depth += 1,
                        b"pPr" => ppr_depth += 1,
                        b"rPr" => rpr_depth += 1,
                        b"style" => {
                            if let Some(id) = attr_value(&e, b"styleId")? {
                                if !id.is_empty() {
                                    current_style = Some(StyleBuilder {
                                        id,
                                        record: StyleRecord::default(),
                                    });
                                }
                            }
                        }
                        b"basedOn" => {
                            if let Some(cur) = current_style.as_mut() {
                                if let Some(val) = attr_value(&e, b"val")? {
                                    if !val.is_empty() {
                                        cur.record.based_on = Some(val);
                                    }
                                }
                            }
                        }
                        b"rFonts" => {
                            if let Some(font) = read_rfonts_font(&e)? {
                                apply_font(
                                    font,
                                    doc_defaults_depth,
                                    ppr_depth,
                                    rpr_depth,
                                    &mut default_font,
                                    &mut current_style,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                Event::Empty(e) => {
                    let local = local_name(e.name().as_ref()).to_vec();
                    match local.as_slice() {
                        b"style" => {
                            if let Some(id) = attr_value(&e, b"styleId")? {
                                if !id.is_empty() {
                                    records.entry(id).or_default();
                                }
                            }
                        }
                        b"basedOn" => {
                            if let Some(cur) = current_style.as_mut() {
                                if let Some(val) = attr_value(&e, b"val")? {
                                    if !val.is_empty() {
                                        cur.record.based_on = Some(val);
                                    }
                                }
                            }
                        }
                        b"rFonts" => {
                            if let Some(font) = read_rfonts_font(&e)? {
                                apply_font(
                                    font,
                                    doc_defaults_depth,
                                    ppr_depth,
                                    rpr_depth,
                                    &mut default_font,
                                    &mut current_style,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                Event::End(e) => {
                    let local = local_name(e.name().as_ref()).to_vec();
                    match local.as_slice() {
                        b"docDefaults" => doc_defaults_depth = doc_defaults_depth.saturating_sub(1),
                        b"pPr" => ppr_depth = ppr_depth.saturating_sub(1),
                        b"rPr" => rpr_depth = rpr_depth.saturating_sub(1),
                        b"style" => {
                            if let Some(builder) = current_style.take() {
                                records.insert(builder.id, builder.record);
                            }
                        }
                        _ => {}
                    }
                }
                Event::Eof => break,
                _ => {}
            }
        }

        let mut fonts = HashMap::new();
        for id in records.keys() {
            if let Some(font) = resolve_font(id, &records, &default_font) {
                fonts.insert(id.clone(), font);
            }
        }

        Ok(StyleMap {
            fonts,
            default_font,
        })
    }

    pub fn font_for(&self, style_id: &str) -> Option<&str> {
        self.fonts.get(style_id).map(String::as_str)
    }

    pub fn default_font(&self) -> Option<&str> {
        self.default_font.as_deref()
    }
}

fn apply_font(
    font: String,
    doc_defaults_depth: usize,
    ppr_depth: usize,
    rpr_depth: usize,
    default_font: &mut Option<String>,
    current_style: &mut Option<StyleBuilder>,
) {
    if doc_defaults_depth > 0 {
        if rpr_depth > 0 && ppr_depth == 0 && default_font.is_none() {
            *default_font = Some(font);
        }
    } else if let Some(cur) = current_style.as_mut() {
        if rpr_depth > 0 && ppr_depth == 0 && cur.record.direct_font.is_none() {
            cur.record.direct_font = Some(font);
        }
    }
}

fn resolve_font(
    style_id: &str,
    records: &HashMap<String, StyleRecord>,
    default_font: &Option<String>,
) -> Option<String> {
    let mut current = style_id.to_string();
    let mut visited: HashSet<String> = HashSet::new();
    let mut depth = 0usize;

    while depth < MAX_BASED_ON_DEPTH {
        if !visited.insert(current.clone()) {
            break;
        }
        let Some(record) = records.get(&current) else {
            break;
        };
        if let Some(font) = record.direct_font.as_ref() {
            if !font.is_empty() {
                return Some(font.clone());
            }
        }
        match record.based_on.as_ref() {
            Some(parent) if !parent.is_empty() => current = parent.clone(),
            _ => break,
        }
        depth += 1;
    }

    default_font.clone()
}

pub fn rewrite_fonts(xml: &str, target_font: &str) -> Result<(String, usize), ConvertError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());
    let mut replacements = 0usize;

    loop {
        let event = reader.read_event()?;
        match event {
            Event::Start(e) => {
                if local_name(e.name().as_ref()) == b"rFonts" {
                    let (modified, count) = rewrite_rfonts_start(&e, target_font)?;
                    replacements += count;
                    match modified {
                        Some(new_start) => write_event(&mut writer, Event::Start(new_start))?,
                        None => write_event(&mut writer, Event::Start(e))?,
                    }
                } else {
                    write_event(&mut writer, Event::Start(e))?;
                }
            }
            Event::Empty(e) => {
                if local_name(e.name().as_ref()) == b"rFonts" {
                    let (modified, count) = rewrite_rfonts_start(&e, target_font)?;
                    replacements += count;
                    match modified {
                        Some(new_start) => write_event(&mut writer, Event::Empty(new_start))?,
                        None => write_event(&mut writer, Event::Empty(e))?,
                    }
                } else {
                    write_event(&mut writer, Event::Empty(e))?;
                }
            }
            Event::Eof => break,
            other => write_event(&mut writer, other)?,
        }
    }

    let bytes = writer.into_inner();
    let output = String::from_utf8(bytes).map_err(|e| ConvertError::Xml(e.to_string()))?;
    Ok((output, replacements))
}

fn read_rfonts_font(start: &BytesStart<'_>) -> Result<Option<String>, ConvertError> {
    if let Some(value) = attr_value(start, b"ascii")? {
        if !value.is_empty() {
            return Ok(Some(value));
        }
    }
    if let Some(value) = attr_value(start, b"hAnsi")? {
        if !value.is_empty() {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

fn rewrite_rfonts_start(
    start: &BytesStart<'_>,
    target_font: &str,
) -> Result<(Option<BytesStart<'static>>, usize), ConvertError> {
    let mut attrs: Vec<(Vec<u8>, Vec<u8>, bool)> = Vec::new();
    let mut count = 0usize;

    for attr in start.attributes() {
        let attr = attr.map_err(|e| ConvertError::Xml(e.to_string()))?;
        let key = attr.key.as_ref().to_vec();
        let local = local_name(&key);
        let is_font_attr = matches!(local, b"ascii" | b"hAnsi" | b"cs" | b"eastAsia");
        if is_font_attr {
            let value = attr
                .unescape_value()
                .map_err(|e| ConvertError::Xml(e.to_string()))?;
            if is_abkh_font(&value) {
                attrs.push((key, target_font.as_bytes().to_vec(), true));
                count += 1;
                continue;
            }
        }
        attrs.push((key, attr.value.as_ref().to_vec(), false));
    }

    if count == 0 {
        return Ok((None, 0));
    }

    let name = String::from_utf8_lossy(start.name().as_ref()).into_owned();
    let mut new_start = BytesStart::new(name);
    for (key, value, replaced) in attrs {
        if replaced {
            let key_str = String::from_utf8_lossy(&key).into_owned();
            let value_str = String::from_utf8_lossy(&value).into_owned();
            new_start.push_attribute((key_str.as_str(), value_str.as_str()));
        } else {
            new_start.push_attribute((key.as_slice(), value.as_slice()));
        }
    }

    Ok((Some(new_start), count))
}

fn attr_value(start: &BytesStart<'_>, wanted: &[u8]) -> Result<Option<String>, ConvertError> {
    for attr in start.attributes() {
        let attr = attr.map_err(|e| ConvertError::Xml(e.to_string()))?;
        if local_name(attr.key.as_ref()) == wanted {
            let value = attr
                .unescape_value()
                .map_err(|e| ConvertError::Xml(e.to_string()))?;
            return Ok(Some(value.into_owned()));
        }
    }
    Ok(None)
}

fn local_name(name: &[u8]) -> &[u8] {
    match name.iter().rposition(|&b| b == b':') {
        Some(pos) => &name[pos + 1..],
        None => name,
    }
}

fn write_event<'a, W: std::io::Write>(
    writer: &mut Writer<W>,
    event: Event<'a>,
) -> Result<(), ConvertError> {
    writer
        .write_event(event)
        .map_err(|e| ConvertError::Xml(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_styles() -> &'static str {
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Calibri" w:hAnsi="Calibri" w:cs="Times New Roman"/>
      </w:rPr>
    </w:rPrDefault>
    <w:pPrDefault/>
  </w:docDefaults>
  <w:style w:type="paragraph" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:rPr>
      <w:rFonts w:ascii="Times New Roman Abkh" w:hAnsi="Times New Roman Abkh"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Child">
    <w:basedOn w:val="Normal"/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="GrandChild">
    <w:basedOn w:val="Child"/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="InheritsDefault"/>
</w:styles>"#
    }

    #[test]
    fn parse_resolves_doc_defaults_and_based_on_chain() {
        let styles = StyleMap::parse(sample_styles()).unwrap();
        assert_eq!(styles.default_font(), Some("Calibri"));
        assert_eq!(styles.font_for("Normal"), Some("Times New Roman Abkh"));
        assert_eq!(styles.font_for("Child"), Some("Times New Roman Abkh"));
        assert_eq!(styles.font_for("GrandChild"), Some("Times New Roman Abkh"));
        assert_eq!(styles.font_for("InheritsDefault"), Some("Calibri"));
        assert_eq!(styles.font_for("Unknown"), None);
    }

    #[test]
    fn parse_handles_based_on_cycles() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr><w:rFonts w:ascii="Calibri"/></w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:styleId="B"><w:basedOn w:val="A"/></w:style>
  <w:style w:styleId="A"><w:basedOn w:val="B"/><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr></w:style>
  <w:style w:styleId="C"><w:basedOn w:val="D"/></w:style>
  <w:style w:styleId="D"><w:basedOn w:val="C"/></w:style>
</w:styles>"#;
        let styles = StyleMap::parse(xml).unwrap();
        assert_eq!(styles.font_for("A"), Some("Arial Abkh"));
        assert_eq!(styles.font_for("B"), Some("Arial Abkh"));
        assert_eq!(styles.font_for("C"), Some("Calibri"));
        assert_eq!(styles.font_for("D"), Some("Calibri"));
    }

    #[test]
    fn parse_ignores_whitespace_only_styles_and_uses_hnsi_fallback() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:styleId="Fallback"><w:rPr><w:rFonts w:hAnsi="Arial Abkh"/></w:rPr></w:style>
  <w:style w:styleId="Empty"/>
</w:styles>"#;
        let styles = StyleMap::parse(xml).unwrap();
        assert_eq!(styles.default_font(), None);
        assert_eq!(styles.font_for("Fallback"), Some("Arial Abkh"));
        assert_eq!(styles.font_for("Empty"), None);
    }

    #[test]
    fn rewrite_fonts_replaces_only_abkh_fonts() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:styleId="OldStyle">
    <w:rPr>
      <w:rFonts w:ascii="Arial Abkh" w:hAnsi="Times New Roman Abkh" w:cs="Calibri" w:eastAsia="Arial"/>
    </w:rPr>
  </w:style>
  <w:style w:styleId="NormalStyle">
    <w:rPr>
      <w:rFonts w:ascii="Calibri" w:hAnsi="Arial"/>
    </w:rPr>
  </w:style>
</w:styles>"#;
        let (out, count) = rewrite_fonts(xml, "Arial Unicode MS").unwrap();
        assert_eq!(count, 2);
        assert!(!out.contains("Abkh"));
        assert!(out.contains("w:ascii=\"Arial Unicode MS\""));
        assert!(out.contains("w:hAnsi=\"Arial Unicode MS\""));
        assert!(out.contains("w:cs=\"Calibri\""));
        assert!(out.contains("w:eastAsia=\"Arial\""));
        assert!(out.contains("w:ascii=\"Calibri\" w:hAnsi=\"Arial\""));
        assert!(out.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"));
    }

    #[test]
    fn rewrite_fonts_returns_unchanged_when_no_abkh_fonts() {
        let xml = r#"<w:styles><w:style w:styleId="A"><w:rPr><w:rFonts w:ascii="Calibri"/></w:rPr></w:style></w:styles>"#;
        let (out, count) = rewrite_fonts(xml, "Arial").unwrap();
        assert_eq!(count, 0);
        assert!(out.contains("w:ascii=\"Calibri\""));
    }
}