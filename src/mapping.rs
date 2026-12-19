use std::collections::HashMap;

use crate::error::ConvertError;

#[derive(Debug, Clone, Default)]
pub struct SymbolMap {
    map: HashMap<char, char>,
}

impl SymbolMap {
    pub fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    pub fn from_str(s: &str) -> Result<Self, ConvertError> {
        let mut map = Self::new();
        for (line_idx, raw_line) in s.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (from, to) = parse_mapping_line(line).ok_or_else(|| {
                ConvertError::InvalidMapping(format!(
                    "invalid mapping on line {}: {}",
                    line_idx + 1,
                    line
                ))
            })?;
            map.add(from, to);
        }
        Ok(map)
    }

    pub fn add(&mut self, from: char, to: char) {
        self.map.insert(from, to);
    }

    pub fn get(&self, c: char) -> Option<char> {
        self.map.get(&c).copied()
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

fn parse_mapping_line(line: &str) -> Option<(char, char)> {
    let (left, right) = if let Some(pair) = line.split_once("=>") {
        pair
    } else if let Some(pair) = line.split_once('=') {
        pair
    } else {
        return None;
    };
    let from = parse_side(left)?;
    let to = parse_side(right)?;
    Some((from, to))
}

fn parse_side(raw: &str) -> Option<char> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(hex) = s.strip_prefix("U+").or_else(|| s.strip_prefix("u+")) {
        let code = u32::from_str_radix(hex.trim(), 16).ok()?;
        return char::from_u32(code);
    }
    let mut chars = s.chars();
    let first = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    Some(first)
}

pub fn default_mapping() -> SymbolMap {
    // Real mapping extracted from Конвертер_шрифтов_Если_цифры_вместо_букв.exe
    // (Converter.getSymbolsTable()); a single shared table for the legacy
    // fonts "Arial Abkh" and "Times New Roman Abkh".
    // This is a 1:1 single-pass mapping: some targets ('?', '№', ':', ')')
    // are also sources, which is intentional and must not cascade.
    let mut map = SymbolMap::new();
    map.add('ё', 'ӡ'); // U+0451 => U+04E1
    map.add('й', 'ҟ'); // U+0439 => U+049F
    map.add('щ', 'ҳ'); // U+0449 => U+04B3
    map.add('Щ', 'Ҳ'); // U+0429 => U+04B2
    map.add('ъ', 'ә'); // U+044A => U+04D9
    map.add('э', 'ҽ'); // U+044D => U+04BD
    map.add('ю', 'ҩ'); // U+044E => U+04A9
    map.add('я', 'ӷ'); // U+044F => U+04F7
    map.add('Я', 'Ӷ'); // U+042F => U+04F6
    map.add('0', 'ҭ'); // U+0030 => U+04AD
    map.add('1', '?'); // U+0031 => U+003F
    map.add('2', '№'); // U+0032 => U+2116
    map.add('3', 'ҷ'); // U+0033 => U+04B7
    map.add('4', ':'); // U+0034 => U+003A
    map.add('5', 'џ'); // U+0035 => U+045F
    map.add('6', 'қ'); // U+0036 => U+049B
    map.add('7', 'ҵ'); // U+0037 => U+04B5
    map.add('8', 'ҧ'); // U+0038 => U+04A7
    map.add('9', ')'); // U+0039 => U+0029
    map.add('*', 'Ԥ'); // U+002A => U+0524
    map.add('=', 'ҿ'); // U+003D => U+04BF
    map.add(')', 'Ҭ'); // U+0029 => U+04AC
    map.add('№', 'Ҷ'); // U+2116 => U+04B6
    map.add('%', 'Џ'); // U+0025 => U+040F
    map.add('Э', 'Ҽ'); // U+042D => U+04BC
    map.add('+', 'Ҿ'); // U+002B => U+04BE
    map.add('Ё', 'Ӡ'); // U+0401 => U+04E0
    map.add(':', 'Қ'); // U+003A => U+049A
    map.add('Й', 'Ҟ'); // U+0419 => U+049E
    map.add('Ю', 'Ҩ'); // U+042E => U+04A8
    map.add('?', 'Ҵ'); // U+003F => U+04B4
    map.add('Ъ', 'Ә'); // U+042A => U+04D8
    map
}

pub fn convert_text(input: &str, mapping: &SymbolMap) -> (String, usize) {
    let mut out = String::with_capacity(input.len());
    let mut replacements = 0usize;
    for ch in input.chars() {
        match mapping.get(ch) {
            Some(mapped) => {
                out.push(mapped);
                replacements += 1;
            }
            None => out.push(ch),
        }
    }
    (out, replacements)
}

pub fn is_abkh_font(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower == "arial abkh" || lower == "times new roman abkh" || lower.contains("abkh")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_str_parses_all_formats() {
        let src = "\
# comment line
a => ԥ

b=ҧ
U+0031 => U+04A7
  U+0063  =  U+04A5
";
        let map = SymbolMap::from_str(src).unwrap();
        assert_eq!(map.get('a'), Some('ԥ'));
        assert_eq!(map.get('b'), Some('ҧ'));
        assert_eq!(map.get('1'), Some('ҧ'));
        assert_eq!(map.get('c'), Some('ҥ'));
        assert_eq!(map.len(), 4);
    }

    #[test]
    fn from_str_rejects_invalid_lines() {
        assert!(matches!(
            SymbolMap::from_str("this is not valid"),
            Err(ConvertError::InvalidMapping(_))
        ));
        assert!(matches!(
            SymbolMap::from_str("a => "),
            Err(ConvertError::InvalidMapping(_))
        ));
        assert!(matches!(
            SymbolMap::from_str("U+ZZZZ => a"),
            Err(ConvertError::InvalidMapping(_))
        ));
        assert!(matches!(
            SymbolMap::from_str("ab => c"),
            Err(ConvertError::InvalidMapping(_))
        ));
    }

    #[test]
    fn add_get_len_is_empty() {
        let mut map = SymbolMap::new();
        assert!(map.is_empty());
        assert_eq!(map.len(), 0);
        assert_eq!(map.get('x'), None);
        map.add('x', 'ԥ');
        assert!(!map.is_empty());
        assert_eq!(map.len(), 1);
        assert_eq!(map.get('x'), Some('ԥ'));
        map.add('x', 'ҧ');
        assert_eq!(map.len(), 1);
        assert_eq!(map.get('x'), Some('ҧ'));
    }

    #[test]
    fn convert_text_counts_and_preserves() {
        let mut map = SymbolMap::new();
        map.add('1', 'ԥ');
        map.add('2', 'ҧ');
        let (out, count) = convert_text("12 x 12!", &map);
        assert_eq!(out, "ԥҧ x ԥҧ!");
        assert_eq!(count, 4);
    }

    #[test]
    fn convert_text_no_matches_and_empty() {
        let map = default_mapping();
        let (out, count) = convert_text("hello", &map);
        assert_eq!(out, "hello");
        assert_eq!(count, 0);
        let (empty, empty_count) = convert_text("", &map);
        assert!(empty.is_empty());
        assert_eq!(empty_count, 0);
    }

    #[test]
    fn default_mapping_has_all_32_pairs() {
        let map = default_mapping();
        assert_eq!(map.len(), 32);
        assert_eq!(map.get('ё'), Some('ӡ'));
        assert_eq!(map.get('й'), Some('ҟ'));
        assert_eq!(map.get('8'), Some('ҧ'));
        assert_eq!(map.get('1'), Some('?'));
        assert_eq!(map.get('№'), Some('Ҷ'));
        assert_eq!(map.get('Ъ'), Some('Ә'));
    }

    #[test]
    fn default_mapping_is_single_pass() {
        let map = default_mapping();
        let (out, count) = convert_text("1)", &map);
        assert_eq!(out, "?Ҭ");
        assert_eq!(count, 2);
        let (one, one_count) = convert_text("1", &map);
        assert_eq!(one, "?");
        assert_eq!(one_count, 1);
    }

    #[test]
    fn abkh_font_detection() {
        assert!(is_abkh_font("Arial Abkh"));
        assert!(is_abkh_font("Times New Roman Abkh"));
        assert!(is_abkh_font("ARIAL ABKH"));
        assert!(is_abkh_font("Some AbkhFont"));
        assert!(!is_abkh_font("Arial"));
        assert!(!is_abkh_font("Times New Roman"));
    }
}