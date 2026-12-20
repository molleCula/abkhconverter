use std::collections::HashMap;

use crate::error::ConvertError;

pub struct SymbolMap {
    map: HashMap<String, String>,
    max_len: usize,
}

impl SymbolMap {
    pub fn parse(text: &str) -> Result<Self, ConvertError> {
        let mut map = HashMap::new();
        let mut max_len = 0usize;

        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }

            let (left, right) = if let Some(pair) = line.split_once("=>") {
                pair
            } else if let Some(pair) = line.split_once('=') {
                pair
            } else {
                return Err(ConvertError::InvalidMapping(format!(
                    "missing delimiter in line: {}",
                    line
                )));
            };

            let source = parse_side(left.trim(), line)?;
            let target = parse_side(right.trim(), line)?;

            if source.is_empty() || target.is_empty() {
                return Err(ConvertError::InvalidMapping(format!(
                    "empty mapping side in line: {}",
                    line
                )));
            }

            let len = source.chars().count();
            if len > max_len {
                max_len = len;
            }
            map.insert(source, target);
        }

        Ok(Self { map, max_len })
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(|s| s.as_str())
    }

    pub fn max_len(&self) -> usize {
        self.max_len
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

fn parse_side(raw: &str, line: &str) -> Result<String, ConvertError> {
    let starts_with_u_plus = raw
        .get(..2)
        .map(|prefix| prefix.eq_ignore_ascii_case("u+"))
        .unwrap_or(false);

    if !starts_with_u_plus {
        return Ok(raw.to_string());
    }

    let mut out = String::new();
    for token in raw.split_whitespace() {
        let hex = if let Some(rest) = token.strip_prefix("U+").or_else(|| token.strip_prefix("u+")) {
            rest
        } else {
            return Err(ConvertError::InvalidMapping(format!(
                "invalid codepoint token '{}' in line: {}",
                token, line
            )));
        };

        if hex.is_empty() {
            return Err(ConvertError::InvalidMapping(format!(
                "empty codepoint in line: {}",
                line
            )));
        }

        let value = u32::from_str_radix(hex, 16).map_err(|_| {
            ConvertError::InvalidMapping(format!(
                "invalid hex '{}' in line: {}",
                token, line
            ))
        })?;

        let ch = char::from_u32(value).ok_or_else(|| {
            ConvertError::InvalidMapping(format!(
                "invalid codepoint '{}' in line: {}",
                token, line
            ))
        })?;

        out.push(ch);
    }

    Ok(out)
}

pub fn convert_text(input: &str, mapping: &SymbolMap) -> (String, usize) {
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::with_capacity(input.len());
    let mut count = 0usize;
    let max_len = mapping.max_len();
    let mut i = 0usize;

    while i < chars.len() {
        let remaining = chars.len() - i;
        let max_try = max_len.min(remaining);
        let mut matched = false;
        let mut len = max_try;

        while len >= 1 {
            if let Some(candidate) = chars.get(i..i + len) {
                let source: String = candidate.iter().collect();
                if let Some(replacement) = mapping.get(&source) {
                    out.push_str(replacement);
                    count += 1;
                    i += len;
                    matched = true;
                    break;
                }
            }
            len -= 1;
        }

        if !matched {
            out.push(chars[i]);
            i += 1;
        }
    }

    (out, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_arrow_separator() {
        let map = SymbolMap::parse("a => b\nc => d").unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("a"), Some("b"));
        assert_eq!(map.get("c"), Some("d"));
        assert_eq!(map.max_len(), 1);
    }

    #[test]
    fn parse_equals_separator() {
        let map = SymbolMap::parse("a = b").unwrap();
        assert_eq!(map.get("a"), Some("b"));
    }

    #[test]
    fn parse_codepoint_form() {
        let map = SymbolMap::parse("U+0031 => U+04A7").unwrap();
        assert_eq!(map.get("1"), Some("\u{04A7}"));
        assert_eq!(convert_text("1", &map), ("\u{04A7}".to_string(), 1));
    }

    #[test]
    fn parse_ignores_comments_and_blank_lines() {
        let map = SymbolMap::parse("\n  # comment\n\na => b\n   # another\nc = d\n").unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(map.get("a"), Some("b"));
        assert_eq!(map.get("c"), Some("d"));
    }

    #[test]
    fn parse_rejects_missing_delimiter() {
        assert!(matches!(
            SymbolMap::parse("a b"),
            Err(ConvertError::InvalidMapping(_))
        ));
    }

    #[test]
    fn parse_rejects_empty_side() {
        assert!(matches!(
            SymbolMap::parse("a => "),
            Err(ConvertError::InvalidMapping(_))
        ));
        assert!(matches!(
            SymbolMap::parse(" => b"),
            Err(ConvertError::InvalidMapping(_))
        ));
    }

    #[test]
    fn convert_single_pass_is_not_resubstituted() {
        let map = SymbolMap::parse("1 => ?\n? => Ҵ").unwrap();
        assert_eq!(convert_text("1", &map), ("?".to_string(), 1));
        assert_eq!(convert_text("?", &map), ("Ҵ".to_string(), 1));
    }

    #[test]
    fn convert_passthrough_when_unmapped() {
        let map = SymbolMap::parse("x => y").unwrap();
        assert_eq!(convert_text("abc", &map), ("abc".to_string(), 0));
    }

    #[test]
    fn convert_multi_char_and_longest_match() {
        let map = SymbolMap::parse("ab => X").unwrap();
        assert_eq!(convert_text("abab", &map), ("XX".to_string(), 2));

        let map = SymbolMap::parse("a => Y\nab => X").unwrap();
        assert_eq!(convert_text("ab", &map), ("X".to_string(), 1));
        assert_eq!(convert_text("aa", &map), ("YY".to_string(), 2));
    }

    #[test]
    fn convert_with_real_mapping_file() {
        let map = SymbolMap::parse(include_str!("../mapping.txt")).unwrap();
        assert_eq!(convert_text("0", &map), ("ҭ".to_string(), 1));
        assert_eq!(convert_text("ё", &map), ("ӡ".to_string(), 1));
        assert_eq!(convert_text("1", &map), ("?".to_string(), 1));
        let (converted, _) = convert_text("hello 2026", &map);
        assert!(converted.starts_with("hello "));
    }
}
