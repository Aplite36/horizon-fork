//! UUIDs as vanilla's four-int form, to and from their text form.

pub fn uuid_text(u: [i32; 4]) -> String {
    // One allocation: name tags and team lookups ask this of each entity every frame.
    uuid_chars(u).iter().map(|&b| char::from(b)).collect()
}
/// [`uuid_text`] as ASCII, without an allocation.
pub fn uuid_chars(u: [i32; 4]) -> [u8; 36] {
    let mut out = [b'-'; 36];
    let mut at = 0;
    for (i, byte) in u.into_iter().flat_map(i32::to_be_bytes).enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            at += 1;
        }
        for digit in [byte >> 4, byte & 15] {
            out[at] = b"0123456789abcdef"[usize::from(digit)];
            at += 1;
        }
    }
    out
}
pub use horizon_core::text::uuid_from_text;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uuid_from_text_rejects_multibyte_and_non_hex() {
        assert_eq!(uuid_from_text("€€€€€€€€€€aa"), None);
        assert_eq!(uuid_from_text("€€€€€€€€€€aa----"), None);
        assert_eq!(uuid_from_text("+0000001-0000-0000-0000-000000000000"), None);
        assert_eq!(uuid_from_text("00000000-0000-0000-0000-00000000000g"), None);
        assert_eq!(uuid_from_text(""), None);
    }

    #[test]
    fn uuid_from_text_parses_hex_and_dashes() {
        let u = [0x01234567, -0x76543211, 0x01234567, -0x76543211];
        let text = uuid_text(u);
        assert_eq!(text, "01234567-89ab-cdef-0123-456789abcdef");
        assert_eq!(uuid_from_text(&text), Some(u));
        let undashed: String = text.chars().filter(|c| *c != '-').collect();
        assert_eq!(uuid_from_text(&undashed), Some(u));
    }
}
