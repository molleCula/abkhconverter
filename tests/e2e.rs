use std::io::{Cursor, Read, Write};

use abkh_converter::{
    convert_docx, default_mapping, ConvertOptions,
};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

const RELS: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/>
</Relationships>"#;

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:docDefaults>
    <w:rPrDefault>
      <w:rPr>
        <w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh"/>
      </w:rPr>
    </w:rPrDefault>
    <w:pPrDefault/>
  </w:docDefaults>
  <w:style w:type="paragraph" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:rPr>
      <w:rFonts w:ascii="Arial Abkh" w:hAnsi="Arial Abkh"/>
    </w:rPr>
  </w:style>
</w:styles>"#;

const DOCUMENT: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:body>
    <w:p>
      <w:r>
        <w:rPr><w:rFonts w:ascii="Arial Abkh"/></w:rPr>
        <w:t>81</w:t>
      </w:r>
      <w:r>
        <w:rPr><w:rFonts w:ascii="Arial"/></w:rPr>
        <w:t>2026</w:t>
      </w:r>
      <w:r>
        <w:instrText>PAGE 2026 81</w:instrText>
      </w:r>
    </w:p>
  </w:body>
</w:document>"#;

fn build_docx(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    for (name, bytes) in entries {
        writer.start_file(*name, opts).unwrap();
        writer.write_all(bytes).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn read_entry(archive: &mut ZipArchive<Cursor<&[u8]>>, name: &str) -> Vec<u8> {
    let mut file = archive.by_name(name).unwrap();
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).unwrap();
    buf
}

#[test]
fn convert_docx_end_to_end() {
    let input = build_docx(&[
        ("[Content_Types].xml", CONTENT_TYPES.as_bytes()),
        ("_rels/.rels", RELS.as_bytes()),
        ("word/document.xml", DOCUMENT.as_bytes()),
        ("word/styles.xml", STYLES.as_bytes()),
    ]);

    let mapping = default_mapping();
    let options = ConvertOptions::default();
    assert_eq!(options.target_font, "Times New Roman");

    let output = convert_docx(&input, &mapping, &options).unwrap();
    assert_eq!(output.replacements, 2);

    let mut in_zip = ZipArchive::new(Cursor::new(input.as_slice())).unwrap();
    let mut out_zip = ZipArchive::new(Cursor::new(output.bytes.as_slice())).unwrap();

    let doc_bytes = read_entry(&mut out_zip, "word/document.xml");
    let doc = String::from_utf8(doc_bytes).unwrap();
    assert!(
        doc.contains("<w:t>\u{04A7}?</w:t>"),
        "expected converted run text in document: {}",
        doc
    );
    assert!(!doc.contains("<w:t>81</w:t>"));
    assert!(doc.contains("<w:t>2026</w:t>"));
    assert!(doc.contains("<w:instrText>PAGE 2026 81</w:instrText>"));
    assert!(!doc.contains("Arial Abkh"));
    assert!(doc.contains("Times New Roman"));

    let styles_bytes = read_entry(&mut out_zip, "word/styles.xml");
    let styles = String::from_utf8(styles_bytes).unwrap();
    assert!(!styles.contains("Arial Abkh"));
    assert!(styles.contains("Times New Roman"));

    let in_ct = read_entry(&mut in_zip, "[Content_Types].xml");
    let out_ct = read_entry(&mut out_zip, "[Content_Types].xml");
    assert_eq!(in_ct, out_ct);

    let in_rels = read_entry(&mut in_zip, "_rels/.rels");
    let out_rels = read_entry(&mut out_zip, "_rels/.rels");
    assert_eq!(in_rels, out_rels);

    assert!(out_zip.by_name("word/document.xml").is_ok());
    assert!(out_zip.by_name("word/styles.xml").is_ok());
}