use thiserror::Error;

#[derive(Debug, Error)]
pub enum ConvertError {
    #[error("zip error: {0}")]
    Zip(String),
    #[error("xml error: {0}")]
    Xml(String),
    #[error("missing file: {0}")]
    MissingFile(String),
    #[error("invalid mapping: {0}")]
    InvalidMapping(String),
}

impl From<zip::result::ZipError> for ConvertError {
    fn from(err: zip::result::ZipError) -> Self {
        ConvertError::Zip(err.to_string())
    }
}

impl From<quick_xml::Error> for ConvertError {
    fn from(err: quick_xml::Error) -> Self {
        ConvertError::Xml(err.to_string())
    }
}

impl From<std::str::Utf8Error> for ConvertError {
    fn from(err: std::str::Utf8Error) -> Self {
        ConvertError::Xml(err.to_string())
    }
}