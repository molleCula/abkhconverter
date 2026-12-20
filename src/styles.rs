use std::collections::HashMap;

use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::error::ConvertError;

pub fn is_abkh_font(name: &str) -> bool {
    name.trim().to_lowercase().contains("abkh")
}

pub fn map_font_name<'a>(value: &'a str, target: &'a str) -> &'a str {
    if is_abkh_font(value) {
        target
    } else {
        value
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FontSpec {
    pub ascii: Option<String>,
    pub h_ansi: Option<String>,
    pub cs: Option<String>,
}

impl FontSpec {
    pub fn is_abkh(&self) -> bool {
        [&self.ascii, &self.h_ansi, &self.cs]
            .into_iter()
            .flatten()
            .any(|name| is_abkh_font(name))
    }

    pub fn or(&self, other: &FontSpec) -> FontSpec {
        FontSpec {
            ascii: self.ascii.clone().or_else(|| other.ascii.clone()),
            h_ansi: self.h_ansi.clone().or_else(|| other.h_ansi.clone()),
            cs: self.cs.clone().or_else(|| other.cs.clone()),
        }
    }
}

#[derive(Debug, Clone, Default)]
struct RawStyle {
    based_on: Option<String>,
    own: FontSpec,
}

pub struct StylesMap {
    doc_defaults: FontSpec,
    resolved: HashMap<String, FontSpec>,
}

fn attr_value(e: &BytesStart<'_>, name: &[u8]) -> Result<Option<String>, ConvertError> {
    for attr in e.attributes() {
        let attr = attr?;
        if attr.key.as_ref() == name {
            return Ok(Some(attr.unescape_value()?.to_string()));
        }
    }
    Ok(None)
}

fn font_spec_from_rfonts(e: &BytesStart<'_>) -> Result<FontSpec, ConvertError> {
    Ok(FontSpec {
        ascii: attr_value(e, b"w:ascii")?,
        h_ansi: attr_value(e, b"w:hAnsi")?,
        cs: attr_value(e, b"w:cs")?,
    })
}

#[derive(Clone, Copy)]
enum Field {
    Ascii,
    HAnsi,
    Cs,
}

impl Field {
    fn get(self, spec: &FontSpec) -> &Option<String> {
        match self {
            Field::Ascii => &spec.ascii,
            Field::HAnsi => &spec.h_ansi,
            Field::Cs => &spec.cs,
        }
    }
}

fn resolve_field(
    styles: &HashMap<String, RawStyle>,
    id: &str,
    field: Field,
    depth: u32,
) -> Option<String> {
    if depth > 32 {
        return None;
    }
    let style = styles.get(id)?;
    if let Some(value) = field.get(&style.own) {
        return Some(value.clone());
    }
    let parent = style.based_on.as_deref()?;
    if !styles.contains_key(parent) {
        return None;
    }
    resolve_field(styles, parent, field, depth + 1)
}

impl StylesMap {
    pub fn parse(xml: &str) -> Result<Self, ConvertError> {
        let mut reader = Reader::from_str(xml);
        reader.config_mut().trim_text(false);

        let mut stack: Vec<Vec<u8>> = Vec::new();
        let mut doc_defaults = FontSpec::default();
        let mut doc_defaults_found = false;
        let mut raw_styles: HashMap<String, RawStyle> = HashMap::new();
        let mut current: Option<(String, Option<String>, Option<FontSpec>)> = None;

        loop {
            let event = reader.read_event()?;
            match event {
                Event::Start(ref e) => {
                    let name = e.name().as_ref().to_vec();
                    stack.push(name.clone());

                    if name.as_slice() == &b"w:rFonts"[..] {
                        if !doc_defaults_found
                            && stack.iter().any(|n| n.as_slice() == b"w:docDefaults")
                        {
                            doc_defaults = font_spec_from_rfonts(e)?;
                            doc_defaults_found = true;
                        }
                        if let Some((_, _, own)) = current.as_mut() {
                            if own.is_none() {
                                *own = Some(font_spec_from_rfonts(e)?);
                            }
                        }
                    } else if name.as_slice() == &b"w:style"[..] {
                        let id = attr_value(e, b"w:styleId")?.unwrap_or_default();
                        current = Some((id, None, None));
                    } else if name.as_slice() == &b"w:basedOn"[..] {
                        if let Some((_, based_on, _)) = current.as_mut() {
                            if let Some(val) = attr_value(e, b"w:val")? {
                                *based_on = Some(val);
                            }
                        }
                    }
                }
                Event::Empty(ref e) => {
                    let name = e.name().as_ref().to_vec();
                    if name.as_slice() == &b"w:rFonts"[..] {
                        if !doc_defaults_found
                            && stack.iter().any(|n| n.as_slice() == b"w:docDefaults")
                        {
                            doc_defaults = font_spec_from_rfonts(e)?;
                            doc_defaults_found = true;
                        }
                        if let Some((_, _, own)) = current.as_mut() {
                            if own.is_none() {
                                *own = Some(font_spec_from_rfonts(e)?);
                            }
                        }
                    } else if name.as_slice() == &b"w:basedOn"[..] {
                        if let Some((_, based_on, _)) = current.as_mut() {
                            if let Some(val) = attr_value(e, b"w:val")? {
                                *based_on = Some(val);
                            }
                        }
                    }
                }
                Event::End(ref e) => {
                    let name = e.name().as_ref().to_vec();
                    if name.as_slice() == &b"w:style"[..] {
                        if let Some((id, based_on, own)) = current.take() {
                            raw_styles.insert(
                                id,
                                RawStyle {
                                    based_on,
                                    own: own.unwrap_or_default(),
                                },
                            );
                        }
                    }
                    stack.pop();
                }
                Event::Eof => break,
                _ => {}
            }
        }

        let mut resolved: HashMap<String, FontSpec> = HashMap::new();
        for id in raw_styles.keys() {
            let spec = FontSpec {
                ascii: resolve_field(&raw_styles, id, Field::Ascii, 0),
                h_ansi: resolve_field(&raw_styles, id, Field::HAnsi, 0),
                cs: resolve_field(&raw_styles, id, Field::Cs, 0),
            };
            resolved.insert(id.clone(), spec);
        }

        Ok(StylesMap {
            doc_defaults,
            resolved,
        })
    }

    pub fn doc_defaults(&self) -> &FontSpec {
        &self.doc_defaults
    }

    pub fn effective_font(&self, style_id: &str) -> Option<&FontSpec> {
        self.resolved.get(style_id)
    }
}

fn rewrite_rfonts(
    writer: &mut Writer<Vec<u8>>,
    e: &BytesStart<'_>,
    target_font: &str,
    empty: bool,
) -> Result<(), ConvertError> {
    let name = String::from_utf8_lossy(e.name().as_ref()).into_owned();
    let mut attrs: Vec<(String, String)> = Vec::new();
    for attr in e.attributes() {
        let attr = attr?;
        let key = String::from_utf8_lossy(attr.key.as_ref()).into_owned();
        let value = attr.unescape_value()?.to_string();
        let value = if matches!(key.as_str(), "w:ascii" | "w:hAnsi" | "w:cs")
            && is_abkh_font(&value)
        {
            target_font.to_string()
        } else {
            value
        };
        attrs.push((key, value));
    }

    let mut out = BytesStart::new(name);
    for (key, value) in &attrs {
        out.push_attribute((key.as_str(), value.as_str()));
    }

    if empty {
        writer.write_event(Event::Empty(out))?;
    } else {
        writer.write_event(Event::Start(out))?;
    }
    Ok(())
}

pub fn rewrite_styles_fonts(xml: &str, target_font: &str) -> Result<String, ConvertError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::<u8>::new());

    loop {
        let event = reader.read_event()?;
        match event {
            Event::Start(e) => {
                if e.name().as_ref() == b"w:rFonts" {
                    rewrite_rfonts(&mut writer, &e, target_font, false)?;
                } else {
                    writer.write_event(Event::Start(e))?;
                }
            }
            Event::Empty(e) => {
                if e.name().as_ref() == b"w:rFonts" {
                    rewrite_rfonts(&mut writer, &e, target_font, true)?;
                } else {
                    writer.write_event(Event::Empty(e))?;
                }
            }
            Event::Eof => {
                writer.write_event(Event::Eof)?;
                break;
            }
            other => {
                writer.write_event(other)?;
            }
        }
    }

    let bytes = writer.into_inner();
    String::from_utf8(bytes).map_err(|e| ConvertError::Utf8(e.utf8_error()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_abkh_font_detects_legacy_names() {
        assert!(is_abkh_font("Arial Abkh"));
        assert!(is_abkh_font("Times New Roman Abkh"));
        assert!(is_abkh_font("Abkh"));
        assert!(is_abkh_font("arial abkh"));
        assert!(is_abkh_font("ARIAL ABKH"));
        assert!(is_abkh_font("  Arial Abkh  "));
        assert!(is_abkh_font("Arial Abkhazia"));
        assert!(!is_abkh_font("Arial"));
        assert!(!is_abkh_font("Calibri"));
        assert!(!is_abkh_font("Times New Roman"));
    }

    #[test]
    fn map_font_name_replaces_only_abkh() {
        assert_eq!(map_font_name("Arial Abkh", "Times New Roman"), "Times New Roman");
        assert_eq!(map_font_name("Calibri", "Times New Roman"), "Calibri");
    }

    #[test]
    fn font_spec_or_is_fieldwise_fallback() {
        let a = FontSpec {
            ascii: Some("A".into()),
            h_ansi: None,
            cs: Some("C".into()),
        };
        let b = FontSpec {
            ascii: Some("B".into()),
            h_ansi: Some("H".into()),
            cs: None,
        };
        let merged = a.or(&b);
        assert_eq!(merged.ascii.as_deref(), Some("A"));
        assert_eq!(merged.h_ansi.as_deref(), Some("H"));
        assert_eq!(merged.cs.as_deref(), Some("C"));
    }

    #[test]
    fn font_spec_is_abkh_checks_any_field() {
        let spec = FontSpec {
            ascii: Some("Arial".into()),
            h_ansi: Some("Arial Abkh".into()),
            cs: None,
        };
        assert!(spec.is_abkh());
        let plain = FontSpec {
            ascii: Some("Arial".into()),
            h_ansi: Some("Calibri".into()),
            cs: None,
        };
        assert!(!plain.is_abkh());
    }

    #[test]
    fn parse_doc_defaults_only() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh"/></w:rPr></w:rPrDefault></w:docDefaults></w:styles>"#;
        let map = StylesMap::parse(xml).unwrap();
        assert_eq!(map.doc_defaults().ascii.as_deref(), Some("Arial Abkh"));
        assert_eq!(map.doc_defaults().h_ansi.as_deref(), Some("Arial Abkh"));
        assert_eq!(map.doc_defaults().cs, None);
        assert!(map.doc_defaults().is_abkh());
    }

    #[test]
    fn parse_based_on_chain_resolves_font() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:basedOn w:val="Normal"/>
  </w:style>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:rPr><w:rFonts w:ascii="Times New Roman Abkh"/></w:rPr>
  </w:style>
</w:styles>"#;
        let map = StylesMap::parse(xml).unwrap();
        let font = map.effective_font("Heading1").unwrap();
        assert_eq!(font.ascii.as_deref(), Some("Times New Roman Abkh"));
        assert!(font.is_abkh());
        assert_eq!(map.effective_font("Normal").unwrap().ascii.as_deref(), Some("Times New Roman Abkh"));
    }

    #[test]
    fn parse_cycle_does_not_hang() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:styleId="A"><w:basedOn w:val="B"/></w:style>
  <w:style w:type="paragraph" w:styleId="B"><w:basedOn w:val="A"/></w:style>
</w:styles>"#;
        let map = StylesMap::parse(xml).unwrap();
        let font = map.effective_font("A").unwrap();
        assert_eq!(font, &FontSpec::default());
    }

    #[test]
    fn parse_unknown_style_returns_none() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"></w:styles>"#;
        let map = StylesMap::parse(xml).unwrap();
        assert!(map.effective_font("Nonexistent").is_none());
    }

    #[test]
    fn rewrite_replaces_abkh_attributes_and_preserves_structure() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:style w:styleId="Normal"><w:rPr><w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh" w:cs="Arial Abkh"/></w:rPr></w:style></w:styles>"#;
        let out = rewrite_styles_fonts(xml, "Times New Roman").unwrap();
        assert!(out.contains(r#"w:ascii="Times New Roman""#));
        assert!(out.contains(r#"w:hAnsi="Times New Roman""#));
        assert!(out.contains(r#"w:cs="Times New Roman""#));
        assert!(!out.contains("Arial Abkh"));
        assert!(out.contains(r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#));
        assert!(out.contains(r#"<w:style w:styleId="Normal">"#));
        assert!(out.contains(r#"<w:rPr>"#));
        assert!(out.ends_with("</w:styles>"));
    }

    #[test]
    fn rewrite_leaves_non_abkh_fonts_unchanged() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:rPr><w:rFonts w:ascii="Calibri"/></w:rPr></w:styles>"#;
        let out = rewrite_styles_fonts(xml, "Times New Roman").unwrap();
        assert!(out.contains(r#"w:ascii="Calibri""#));
        assert!(!out.contains("Times New Roman"));
        assert!(out.contains(r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#));
    }

    #[test]
    fn parse_realistic_styles_snippet() {
        let xml = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh" w:cs="Arial Abkh"/>
      </w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:rPr>
      <w:rFonts w:ascii="Times New Roman Abkh" w:hAnsi="Times New Roman Abkh"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="BodyText">
    <w:name w:val="Body Text"/>
    <w:basedOn w:val="Normal"/>
    <w:pPr><w:spacing w:after="120"/></w:pPr>
    <w:rPr>
      <w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh"/>
    </w:rPr>
  </w:style>
</w:styles>"#;
        let map = StylesMap::parse(xml).unwrap();
        assert_eq!(map.doc_defaults().ascii.as_deref(), Some("Arial Abkh"));
        let body = map.effective_font("BodyText").unwrap();
        assert_eq!(body.ascii.as_deref(), Some("Arial Abkh"));
        assert_eq!(body.h_ansi.as_deref(), Some("Arial Abkh"));
        assert_eq!(body.cs, None);
        assert!(body.is_abkh());
        let normal = map.effective_font("Normal").unwrap();
        assert_eq!(normal.ascii.as_deref(), Some("Times New Roman Abkh"));
    }
}