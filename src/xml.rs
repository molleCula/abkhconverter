use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use crate::error::ConvertError;
use crate::mapping::{convert_text, SymbolMap};
use crate::styles::{is_abkh_font, FontSpec, StylesMap};

pub struct XmlConvertOptions<'a> {
    pub mapping: &'a SymbolMap,
    pub styles: &'a StylesMap,
    pub target_font: &'a str,
}

pub struct XmlConvertResult {
    pub bytes: Vec<u8>,
    pub replacements: usize,
}

struct ParagraphState {
    p_style: Option<String>,
}

struct RunState {
    r_style: Option<String>,
    rfonts: Option<FontSpec>,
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

fn rewrite_rfonts(e: &BytesStart<'_>, target_font: &str) -> Result<BytesStart<'static>, ConvertError> {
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
    Ok(out)
}

/// Streams a WordprocessingML part (document.xml, header*.xml, footer*.xml,
/// footnotes.xml, endnotes.xml, comments.xml) and converts legacy-Abkhaz-font
/// text runs in place, returning the new bytes and the number of substitutions.
pub fn convert_wordprocessingml(
    input: &[u8],
    opts: &XmlConvertOptions,
) -> Result<XmlConvertResult, ConvertError> {
    let mut reader = Reader::from_reader(input);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::<u8>::new());

    let mut elem_stack: Vec<Vec<u8>> = Vec::new();
    let mut para_stack: Vec<ParagraphState> = Vec::new();
    let mut run: Option<RunState> = None;
    let mut replacements = 0usize;

    loop {
        match reader.read_event()? {
            Event::Start(e) => {
                let name = e.name().as_ref().to_vec();
                let mut replacement: Option<BytesStart<'static>> = None;
                match name.as_slice() {
                    b"w:p" => {
                        para_stack.push(ParagraphState { p_style: None });
                    }
                    b"w:pStyle" => {
                        if let Some(val) = attr_value(&e, b"w:val")? {
                            if let Some(p) = para_stack.last_mut() {
                                p.p_style = Some(val);
                            }
                        }
                    }
                    b"w:r" => {
                        run = Some(RunState {
                            r_style: None,
                            rfonts: None,
                        });
                    }
                    b"w:rStyle" => {
                        if let Some(val) = attr_value(&e, b"w:val")? {
                            if let Some(r) = run.as_mut() {
                                r.r_style = Some(val);
                            }
                        }
                    }
                    b"w:rFonts" => {
                        let spec = font_spec_from_rfonts(&e)?;
                        if let Some(r) = run.as_mut() {
                            if r.rfonts.is_none() {
                                r.rfonts = Some(spec);
                            }
                        }
                        replacement = Some(rewrite_rfonts(&e, opts.target_font)?);
                    }
                    _ => {}
                }

                elem_stack.push(name);

                if let Some(out) = replacement {
                    writer.write_event(Event::Start(out))?;
                } else {
                    writer.write_event(Event::Start(e))?;
                }
            }
            Event::Empty(e) => {
                let name = e.name().as_ref().to_vec();
                let mut replacement: Option<BytesStart<'static>> = None;
                match name.as_slice() {
                    b"w:pStyle" => {
                        if let Some(val) = attr_value(&e, b"w:val")? {
                            if let Some(p) = para_stack.last_mut() {
                                p.p_style = Some(val);
                            }
                        }
                    }
                    b"w:rStyle" => {
                        if let Some(val) = attr_value(&e, b"w:val")? {
                            if let Some(r) = run.as_mut() {
                                r.r_style = Some(val);
                            }
                        }
                    }
                    b"w:rFonts" => {
                        let spec = font_spec_from_rfonts(&e)?;
                        if let Some(r) = run.as_mut() {
                            if r.rfonts.is_none() {
                                r.rfonts = Some(spec);
                            }
                        }
                        replacement = Some(rewrite_rfonts(&e, opts.target_font)?);
                    }
                    _ => {}
                }

                if let Some(out) = replacement {
                    writer.write_event(Event::Empty(out))?;
                } else {
                    writer.write_event(Event::Empty(e))?;
                }
            }
            Event::End(e) => {
                let name = e.name().as_ref().to_vec();
                match name.as_slice() {
                    b"w:p" => {
                        para_stack.pop();
                    }
                    b"w:r" => {
                        run = None;
                    }
                    _ => {}
                }
                writer.write_event(Event::End(e))?;
                elem_stack.pop();
            }
            Event::Text(t) => {
                let in_text_elem = elem_stack
                    .last()
                    .map(|n| n.as_slice() == b"w:t" || n.as_slice() == b"w:delText")
                    .unwrap_or(false);

                let mut converted_text: Option<String> = None;

                if in_text_elem {
                    if let Some(r) = run.as_ref() {
                        let direct = r.rfonts.clone().unwrap_or_default();
                        let rstyle = r
                            .r_style
                            .as_deref()
                            .and_then(|id| opts.styles.effective_font(id))
                            .cloned()
                            .unwrap_or_default();
                        let pstyle = para_stack
                            .last()
                            .and_then(|p| p.p_style.as_deref())
                            .and_then(|id| opts.styles.effective_font(id))
                            .cloned()
                            .unwrap_or_default();
                        let has_font = |spec: &FontSpec| {
                            spec.ascii.is_some() || spec.h_ansi.is_some() || spec.cs.is_some()
                        };
                        let effective = if has_font(&direct) {
                            direct
                        } else if has_font(&rstyle) {
                            rstyle
                        } else if has_font(&pstyle) {
                            pstyle
                        } else {
                            opts.styles.doc_defaults().clone()
                        };

                        if effective.is_abkh() {
                            let text = t.unescape()?;
                            let (converted, n) = convert_text(&text, opts.mapping);
                            replacements += n;
                            converted_text = Some(converted);
                        }
                    }
                }

                match converted_text {
                    Some(text) => {
                        writer.write_event(Event::Text(BytesText::new(&text)))?;
                    }
                    None => {
                        writer.write_event(Event::Text(t))?;
                    }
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
    Ok(XmlConvertResult {
        bytes,
        replacements,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const STYLES_XML: &str = r#"<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Arial Abkh"/>
      </w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:rPr>
      <w:rFonts w:ascii="Times New Roman Abkh"/>
    </w:rPr>
  </w:style>
  <w:style w:type="paragraph" w:styleId="NormalPlain">
    <w:name w:val="Normal Plain"/>
    <w:rPr>
      <w:rFonts w:ascii="Calibri"/>
    </w:rPr>
  </w:style>
  <w:style w:type="character" w:styleId="Emph">
    <w:name w:val="Emphasis"/>
    <w:basedOn w:val="Normal"/>
  </w:style>
</w:styles>"#;

    fn convert(xml: &str, styles: &StylesMap) -> String {
        let mapping = SymbolMap::parse(include_str!("../mapping.txt")).unwrap();
        let opts = XmlConvertOptions {
            mapping: &mapping,
            styles,
            target_font: "Times New Roman",
        };
        let result = convert_wordprocessingml(xml.as_bytes(), &opts).unwrap();
        String::from_utf8(result.bytes).unwrap()
    }

    #[test]
    fn direct_font_converts_text_and_rewrites_rfonts() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh"/></w:rPr><w:t>0</w:t></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert!(out.contains('ҭ'), "output: {}", out);
        assert!(out.contains(r#"w:ascii="Times New Roman""#), "output: {}", out);
        assert!(out.contains(r#"w:hAnsi="Times New Roman""#), "output: {}", out);
        assert!(!out.contains("Arial Abkh"), "output: {}", out);
    }

    #[test]
    fn pstyle_font_converts_text() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:t>8</w:t></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert!(out.contains('ҧ'), "output: {}", out);
    }

    #[test]
    fn direct_non_abkh_font_overrides_abkh_pstyle() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Arial"/></w:rPr><w:t>8</w:t></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert!(out.contains('8'), "output: {}", out);
        assert!(!out.contains('ҧ'), "output: {}", out);
        assert!(out.contains(r#"w:ascii="Arial""#), "output: {}", out);
    }

    #[test]
    fn standard_font_digits_are_preserved() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Calibri"/></w:rPr><w:t>2026</w:t></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert!(out.contains("2026"), "output: {}", out);
        assert!(!out.contains('ҭ'), "output: {}", out);
    }

    #[test]
    fn instr_text_is_left_untouched() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr><w:instrText>0</w:instrText></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert!(out.contains("<w:instrText>0</w:instrText>"), "output: {}", out);
        assert!(!out.contains('ҭ'), "output: {}", out);
    }

    #[test]
    fn xml_space_preserve_is_kept_and_text_converted() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr><w:t xml:space="preserve">0 </w:t></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert!(out.contains(r#"xml:space="preserve""#), "output: {}", out);
        assert!(out.contains("ҭ "), "output: {}", out);
    }

    #[test]
    fn paragraph_style_does_not_leak_to_next_paragraph() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:pPr><w:pStyle w:val="Normal"/></w:pPr><w:r><w:t>8</w:t></w:r></w:p><w:p><w:r><w:rPr><w:rFonts w:ascii="Calibri"/></w:rPr><w:t>8</w:t></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert_eq!(out.matches('ҧ').count(), 1, "output: {}", out);
        assert!(out.contains("<w:t>ҧ</w:t>"), "output: {}", out);
        assert!(out.contains("<w:t>8</w:t>"), "output: {}", out);
    }

    #[test]
    fn already_unicode_text_in_abkh_font_is_unchanged() {
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let xml = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr><w:t>привет</w:t></w:r></w:p>"#;
        let out = convert(xml, &styles);
        assert!(out.contains("<w:t>привет</w:t>"), "output: {}", out);
    }

    #[test]
    fn replacements_count_reflects_substitutions() {
        let mapping = SymbolMap::parse(include_str!("../mapping.txt")).unwrap();
        let styles = StylesMap::parse(STYLES_XML).unwrap();
        let opts = XmlConvertOptions {
            mapping: &mapping,
            styles: &styles,
            target_font: "Times New Roman",
        };
        let xml = r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr><w:t>08</w:t></w:r><w:r><w:rPr><w:rFonts w:ascii="Arial"/></w:rPr><w:t>08</w:t></w:r></w:p>"#;
        let result = convert_wordprocessingml(xml.as_bytes(), &opts).unwrap();
        let out = String::from_utf8(result.bytes).unwrap();
        assert_eq!(result.replacements, 2, "output: {}", out);
    }
}
