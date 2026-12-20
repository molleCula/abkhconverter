use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConvertError {
    #[error("invalid mapping: {0}")]
    InvalidMapping(String),
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("xml error: {0}")]
    Xml(#[from] quick_xml::Error),
    #[error("xml attribute error: {0}")]
    XmlAttr(#[from] quick_xml::events::attributes::AttrError),
    #[error("utf-8 error: {0}")]
    Utf8(#[from] std::str::Utf8Error),
    #[error("missing zip entry: {0}")]
    MissingEntry(String),
}
