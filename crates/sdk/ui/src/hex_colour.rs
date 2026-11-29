//! The backend's `#RRGGBB` colours (an embed's rule, a role's colour) read as sRGB bytes.
//! Owns only the reading; contrast and drawing are the client's.

/// `value` as sRGB when it is `#RRGGBB` (surrounding whitespace allowed), else none.
pub(crate) fn hex_colour(value: &str) -> Option<[u8; 3]> {
    let hex = value.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize| u8::from_str_radix(&hex[at..at + 2], 16).ok();
    Some([channel(0)?, channel(2)?, channel(4)?])
}

#[cfg(test)]
mod tests {
    use super::hex_colour;

    #[test]
    fn only_a_six_digit_hex_colour_is_read() {
        for value in [
            "",
            "#",
            "4ade80",
            "#4ade8",
            "#4ade800",
            "#4adeg0",
            "#fff",
            "#4ADE80FF",
            "red",
            "rgb(0,0,0)",
        ] {
            assert_eq!(hex_colour(value), None, "{value}");
        }
        assert_eq!(hex_colour(" #00ff7f "), Some([0, 255, 127]));
        assert_eq!(hex_colour("#4ADE80"), Some([0x4a, 0xde, 0x80]));
    }
}
