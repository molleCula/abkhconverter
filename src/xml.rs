use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

use crate::error::ConvertError;
use crate::mapping::{convert_text, is_abkh_font, SymbolMap};
use crate::styles::StyleMap;

#[derive(Debug, Default)]
struct ParagraphState {
    p_style: Option<String>,
}

#[derive(Debug, Default)]
struct RunState {
    active: bool,
    direct_font: Option<String>,
    r_style: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TextKind {
    T,
    DelText,
    InstrText,
}

pub fn process_document(
    xml: &str,
    mapping: &SymbolMap,
    styles: &StyleMap,
    target_font: &str,
) -> Result<(String, usize), ConvertError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut writer = Writer::new(Vec::new());

    let mut paragraphs: Vec<ParagraphState> = Vec::new();
    let mut p_pr_depth = 0usize;
    let mut r_pr_depth = 0usize;
    let mut run = RunState::default();
    let mut text_kind: Option<TextKind> = None;
    let mut char_replacements = 0usize;
    let mut font_replacements = 0usize;

    loop {
        let event = reader.read_event()?;
        match event {
            Event::Start(e) => {
                let local = local_name(e.name().as_ref()).to_vec();
                if local.as_slice() == b"rFonts" {
                    font_replacements += handle_rfonts(
                        &e,
                        true,
                        &mut run,
                        r_pr_depth,
                        p_pr_depth,
                        target_font,
                        &mut writer,
                    )?;
                    continue;
                }
                match local.as_slice() {
                    b"p" => paragraphs.push(ParagraphState::default()),
                    b"pPr" => p_pr_depth += 1,
                    b"rPr" => r_pr_depth += 1,
                    b"r" => {
                        run = RunState {
                            active: true,
                            direct_font: None,
                            r_style: None,
                        };
                    }
                    b"pStyle" if p_pr_depth > 0 => {
                        if let Some(val) = attr_value(&e, b"val")? {
                            if !val.is_empty() {
                                if let Some(paragraph) = paragraphs.last_mut() {
                                    paragraph.p_style = Some(val);
                                }
                            }
                        }
                    }
                    b"rStyle" if r_pr_depth > 0 && p_pr_depth == 0 && run.active => {
                        if let Some(val) = attr_value(&e, b"val")? {
                            if !val.is_empty() {
                                run.r_style = Some(val);
                            }
                        }
                    }
                    b"t" => text_kind = Some(TextKind::T),
                    b"delText" => text_kind = Some(TextKind::DelText),
                    b"instrText" => text_kind = Some(TextKind::InstrText),
                    _ => {}
                }
                write_event(&mut writer, Event::Start(e))?;
            }
            Event::End(e) => {
                let local = local_name(e.name().as_ref()).to_vec();
                match local.as_slice() {
                    b"p" => {
                        paragraphs.pop();
                    }
                    b"pPr" => p_pr_depth = p_pr_depth.saturating_sub(1),
                    b"rPr" => r_pr_depth = r_pr_depth.saturating_sub(1),
                    b"r" => run = RunState::default(),
                    b"t" | b"delText" | b"instrText" => text_kind = None,
                    _ => {}
                }
                write_event(&mut writer, Event::End(e))?;
            }
            Event::Empty(e) => {
                let local = local_name(e.name().as_ref()).to_vec();
                if local.as_slice() == b"rFonts" {
                    font_replacements += handle_rfonts(
                        &e,
                        false,
                        &mut run,
                        r_pr_depth,
                        p_pr_depth,
                        target_font,
                        &mut writer,
                    )?;
                    continue;
                }
                match local.as_slice() {
                    b"pStyle" if p_pr_depth > 0 => {
                        if let Some(val) = attr_value(&e, b"val")? {
                            if !val.is_empty() {
                                if let Some(paragraph) = paragraphs.last_mut() {
                                    paragraph.p_style = Some(val);
                                }
                            }
                        }
                    }
                    b"rStyle" if r_pr_depth > 0 && p_pr_depth == 0 && run.active => {
                        if let Some(val) = attr_value(&e, b"val")? {
                            if !val.is_empty() {
                                run.r_style = Some(val);
                            }
                        }
                    }
                    _ => {}
                }
                write_event(&mut writer, Event::Empty(e))?;
            }
            Event::Text(e) => {
                let should_convert =
                    matches!(text_kind, Some(TextKind::T) | Some(TextKind::DelText))
                        && effective_font(&run, &paragraphs, styles)
                            .map(is_abkh_font)
                            .unwrap_or(false);
                if should_convert {
                    let unescaped = e.unescape()?;
                    let (converted, count) = convert_text(&unescaped, mapping);
                    if count > 0 {
                        char_replacements += count;
                        write_event(&mut writer, Event::Text(BytesText::new(&converted)))?;
                    } else {
                        write_event(&mut writer, Event::Text(e))?;
                    }
                } else {
                    write_event(&mut writer, Event::Text(e))?;
                }
            }
            Event::Eof => break,
            other => write_event(&mut writer, other)?,
        }
    }

    let _ = font_replacements;
    let bytes = writer.into_inner();
    let output = String::from_utf8(bytes).map_err(|e| ConvertError::Xml(e.to_string()))?;
    Ok((output, char_replacements))
}

fn handle_rfonts<W: std::io::Write>(
    start: &BytesStart<'_>,
    is_start: bool,
    run: &mut RunState,
    r_pr_depth: usize,
    p_pr_depth: usize,
    target_font: &str,
    writer: &mut Writer<W>,
) -> Result<usize, ConvertError> {
    if run.active && r_pr_depth > 0 && p_pr_depth == 0 {
        if let Some(font) = read_rfonts_font(start)? {
            run.direct_font = Some(font);
        }
    }

    let (modified, count) = rewrite_rfonts_start(start, target_font)?;
    match (is_start, modified) {
        (true, Some(new_start)) => write_event(writer, Event::Start(new_start))?,
        (true, None) => write_event(writer, Event::Start(start.clone()))?,
        (false, Some(new_start)) => write_event(writer, Event::Empty(new_start))?,
        (false, None) => write_event(writer, Event::Empty(start.clone()))?,
    }
    Ok(count)
}

fn effective_font<'a>(
    run: &'a RunState,
    paragraphs: &'a [ParagraphState],
    styles: &'a StyleMap,
) -> Option<&'a str> {
    if let Some(font) = run.direct_font.as_deref() {
        if !font.is_empty() {
            return Some(font);
        }
    }
    if let Some(style_id) = run.r_style.as_deref() {
        if !style_id.is_empty() {
            if let Some(font) = styles.font_for(style_id) {
                if !font.is_empty() {
                    return Some(font);
                }
            }
        }
    }
    if let Some(paragraph) = paragraphs.last() {
        if let Some(style_id) = paragraph.p_style.as_deref() {
            if !style_id.is_empty() {
                if let Some(font) = styles.font_for(style_id) {
                    if !font.is_empty() {
                        return Some(font);
                    }
                }
            }
        }
    }
    styles.default_font().filter(|font| !font.is_empty())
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
    use crate::mapping::default_mapping;

    fn wrap(body: &str) -> String {
        format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{}</w:body></w:document>"#,
            body
        )
    }

    fn abkh_styles() -> StyleMap {
        let xml = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="Calibri"/></w:rPr>
    </w:rPrDefault>
  </w:docDefaults>
  <w:style w:type="paragraph" w:styleId="AbkhPara">
    <w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr>
  </w:style>
  <w:style w:type="character" w:styleId="AbkhChar">
    <w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr>
  </w:style>
</w:styles>"#;
        StyleMap::parse(xml).unwrap()
    }

    fn expected_digits() -> &'static str {
        "\u{2116}\u{04AD}\u{2116}\u{049B}"
    }

    #[test]
    fn direct_abkh_font_converts_digits() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr><w:t>2026</w:t></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 4);
        assert!(out.contains(&format!("<w:t>{}</w:t>", expected_digits())));
        assert!(out.contains("w:ascii=\"Arial\""));
        assert!(!out.contains("Abkh"));
    }

    #[test]
    fn rstyle_inheritance_converts() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:r><w:rPr><w:rStyle w:val="AbkhChar"/></w:rPr><w:t>2</w:t></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 1);
        assert!(out.contains("<w:t>\u{2116}</w:t>"));
    }

    #[test]
    fn direct_font_overrides_paragraph_style() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:pPr><w:pStyle w:val="AbkhPara"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Arial"/></w:rPr><w:t>2026</w:t></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 0);
        assert!(out.contains("<w:t>2026</w:t>"));
    }

    #[test]
    fn paragraph_style_inheritance_converts() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:pPr><w:pStyle w:val="AbkhPara"/></w:pPr><w:r><w:t>2026</w:t></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 4);
        assert!(out.contains(&format!("<w:t>{}</w:t>", expected_digits())));
    }

    #[test]
    fn normal_font_digits_are_preserved_verbatim() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(r#"<w:p><w:r><w:t>2026</w:t></w:r></w:p>"#);
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 0);
        assert!(out.contains("<w:t>2026</w:t>"));
    }

    #[test]
    fn instr_text_is_never_converted() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr><w:instrText>2026</w:instrText><w:t>2026</w:t></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 4);
        assert!(out.contains("<w:instrText>2026</w:instrText>"));
        assert!(out.contains(&format!("<w:t>{}</w:t>", expected_digits())));
    }

    #[test]
    fn xml_space_preserve_is_kept() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr><w:t xml:space="preserve"> 2 </w:t></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 1);
        assert!(out.contains("xml:space=\"preserve\""));
        assert!(out.contains("<w:t xml:space=\"preserve\"> \u{2116} </w:t>"));
    }

    #[test]
    fn del_text_is_converted_with_abkh_font() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Times New Roman Abkh"/></w:rPr><w:delText>2</w:delText></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial").unwrap();
        assert_eq!(count, 1);
        assert!(out.contains("<w:delText>\u{2116}</w:delText>"));
    }

    #[test]
    fn declaration_and_xml_space_attributes_survive_rewrite() {
        let styles = abkh_styles();
        let mapping = default_mapping();
        let xml = wrap(
            r#"<w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh" w:hAnsi="Times New Roman Abkh" xml:space="preserve"/></w:rPr><w:t xml:space="preserve">2</w:t></w:r></w:p>"#,
        );
        let (out, count) = process_document(&xml, &mapping, &styles, "Arial Unicode MS").unwrap();
        assert_eq!(count, 1);
        assert!(out.starts_with("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>"));
        assert!(out.contains("w:ascii=\"Arial Unicode MS\""));
        assert!(out.contains("w:hAnsi=\"Arial Unicode MS\""));
        assert!(out.contains("xml:space=\"preserve\""));
        assert!(!out.contains("Abkh"));
    }
}