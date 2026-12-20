use std::io::{Cursor, Read, Write};

use abkh_converter::{convert_docx, convert_text, ConvertOptions, SymbolMap};

const STYLES_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh"/></w:rPr></w:rPrDefault></w:docDefaults>
</w:styles>"#;

const DOCUMENT_XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p><w:r><w:rPr><w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh"/></w:rPr><w:t>0</w:t></w:r></w:p>
    <w:p><w:r><w:rPr><w:rFonts w:ascii="Calibri"/></w:rPr><w:t>2026</w:t></w:r></w:p>
  </w:body>
</w:document>"#;

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
</Types>"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

fn build_docx(parts: &[(&str, &[u8])]) -> Vec<u8> {
    let mut w = zip::write::ZipWriter::new(Cursor::new(Vec::new()));
    let opts = zip::write::SimpleFileOptions::default();
    for (name, data) in parts {
        w.start_file(*name, opts).unwrap();
        w.write_all(data).unwrap();
    }
    w.finish().unwrap().into_inner()
}

fn read_entry(bytes: &[u8], name: &str) -> String {
    let mut a = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut s = String::new();
    a.by_name(name).unwrap().read_to_string(&mut s).unwrap();
    s
}

#[test]
fn converts_docx_in_memory() {
    let docx = build_docx(&[
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
        ("_rels/.rels", RELS.as_bytes()),
        ("word/document.xml", DOCUMENT_XML.as_bytes()),
        ("word/styles.xml", STYLES_XML.as_bytes()),
    ]);

    let mapping = SymbolMap::parse(include_str!("../mapping.txt")).unwrap();
    let out = convert_docx(&docx, &mapping, &ConvertOptions::default()).unwrap();
    assert_eq!(out.replacements, 1, "output: {:?}", read_entry(&out.bytes, "word/document.xml"));

    let doc = read_entry(&out.bytes, "word/document.xml");
    assert!(doc.contains('ҭ'), "document: {}", doc);
    assert!(doc.contains("2026"), "document: {}", doc);
    assert!(doc.contains(r#"w:ascii="Times New Roman""#), "document: {}", doc);
    assert!(!doc.contains("Arial Abkh"), "document: {}", doc);

    let styles = read_entry(&out.bytes, "word/styles.xml");
    assert!(!styles.contains("Arial Abkh"), "styles: {}", styles);
    assert!(styles.contains(r#"w:ascii="Times New Roman""#), "styles: {}", styles);

    let mut a = zip::ZipArchive::new(Cursor::new(&out.bytes)).unwrap();
    let mut raw = Vec::new();
    a.by_name("[Content_Types].xml")
        .unwrap()
        .read_to_end(&mut raw)
        .unwrap();
    assert_eq!(raw.as_slice(), CONTENT_TYPES.as_bytes());
}

#[test]
fn docx_without_styles_still_converts_direct_font() {
    let docx = build_docx(&[
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
        ("word/document.xml", DOCUMENT_XML.as_bytes()),
    ]);

    let mapping = SymbolMap::parse(include_str!("../mapping.txt")).unwrap();
    let out = convert_docx(&docx, &mapping, &ConvertOptions::default()).unwrap();
    assert_eq!(out.replacements, 1, "output: {:?}", read_entry(&out.bytes, "word/document.xml"));

    let doc = read_entry(&out.bytes, "word/document.xml");
    assert!(doc.contains('ҭ'), "document: {}", doc);
}

#[test]
fn convert_text_public_api() {
    let m = SymbolMap::parse(include_str!("../mapping.txt")).unwrap();
    let (s, n) = convert_text("08", &m);
    assert_eq!(s, "ҭҧ");
    assert_eq!(n, 2);
}
