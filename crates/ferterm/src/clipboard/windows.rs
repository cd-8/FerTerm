//! The Windows clipboard.
//!
//! Text is on the clipboard as a block of UTF-16 that ends with a NUL.

const NUL: u16 = 0;
const CR: u16 = b'\r' as u16;
const LF: u16 = b'\n' as u16;

/// `text` as a block for the clipboard: UTF-16 with a `\r` put before every
/// `\n` that lacks one, with its NULs left out and a single NUL to end it.
fn encode(text: &str) -> Vec<u16> {
    // UTF-16 never takes more units than UTF-8 takes bytes, so only the added
    // `\r`s can make the block outgrow this.
    let mut block = Vec::with_capacity(text.len() + 1);
    for unit in text.encode_utf16() {
        match unit {
            NUL => continue,
            LF if block.last() != Some(&CR) => block.push(CR),
            _ => {}
        }
        block.push(unit);
    }
    block.push(NUL);
    block
}

/// The text in a block from the clipboard: what precedes the first NUL, or the
/// whole block if whoever filled it left the NUL out. Half a surrogate pair,
/// which is not valid UTF-16, becomes U+FFFD.
fn decode(block: &[u16]) -> String {
    let end = block
        .iter()
        .position(|&unit| unit == NUL)
        .unwrap_or(block.len());
    String::from_utf16_lossy(&block[..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` in UTF-16 as the standard library encodes it, without a NUL.
    fn utf16(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    /// The block for `text`, checked to end with its NUL and returned without.
    fn encoded(text: &str) -> Vec<u16> {
        let mut block = encode(text);
        assert_eq!(block.pop(), Some(NUL), "the block does not end with a NUL");
        block
    }

    #[test]
    fn text_is_encoded_as_utf16_ending_with_a_nul() {
        assert_eq!(encode("hi"), [0x68, 0x69, 0]);
        assert_eq!(encode(""), [0]);
        assert_eq!(encoded("é ü 中 文"), utf16("é ü 中 文"));
    }

    #[test]
    fn characters_outside_the_bmp_are_encoded_as_surrogate_pairs() {
        // U+1F600 and U+1D11E
        assert_eq!(
            encode("a😀𝄞b"),
            [0x61, 0xD83D, 0xDE00, 0xD834, 0xDD1E, 0x62, 0]
        );
    }

    #[test]
    fn a_line_feed_without_a_carriage_return_is_given_one() {
        assert_eq!(encoded("one\ntwo\n"), utf16("one\r\ntwo\r\n"));
        assert_eq!(encoded("\n"), utf16("\r\n"));
        assert_eq!(encoded("\n\n"), utf16("\r\n\r\n"));
    }

    #[test]
    fn other_line_breaks_are_left_alone() {
        assert_eq!(encoded("one\r\ntwo\r\n"), utf16("one\r\ntwo\r\n"));
        assert_eq!(encoded("one\rtwo\r"), utf16("one\rtwo\r"));
        assert_eq!(encoded("\r\r\n"), utf16("\r\r\n"));
        assert_eq!(encoded("mixed\r\nbreaks\n"), utf16("mixed\r\nbreaks\r\n"));
    }

    #[test]
    fn nuls_are_left_out() {
        assert_eq!(encoded("a\0b\0"), utf16("ab"));
        assert_eq!(encode("\0"), [0]);
        // What is left decides about the line break, not what was there.
        assert_eq!(encoded("\r\0\n"), utf16("\r\n"));
        assert_eq!(encoded("\0\n"), utf16("\r\n"));
    }

    #[test]
    fn the_text_of_a_block_ends_at_the_first_nul() {
        let mut block = utf16("text");
        block.extend([0, 0x67, 0x68, 0]);
        assert_eq!(decode(&block), "text");
        assert_eq!(decode(&[0]), "");
        assert_eq!(decode(&[0, 0x61]), "");
    }

    #[test]
    fn a_block_without_a_nul_is_text_to_its_end() {
        assert_eq!(decode(&utf16("no end")), "no end");
        assert_eq!(decode(&[]), "");
    }

    #[test]
    fn surrogate_pairs_are_decoded() {
        assert_eq!(decode(&[0x61, 0xD83D, 0xDE00, 0xD834, 0xDD1E, 0]), "a😀𝄞");
    }

    #[test]
    fn half_a_surrogate_pair_is_replaced() {
        // A high half alone, a low half alone, and the two the wrong way round.
        assert_eq!(decode(&[0x61, 0xD83D, 0x62, 0]), "a\u{FFFD}b");
        assert_eq!(decode(&[0xDE00, 0x62, 0]), "\u{FFFD}b");
        assert_eq!(decode(&[0xDE00, 0xD83D, 0]), "\u{FFFD}\u{FFFD}");
        assert_eq!(decode(&[0x61, 0xD83D]), "a\u{FFFD}");
    }

    #[test]
    fn decoding_keeps_every_kind_of_line_break() {
        assert_eq!(decode(&utf16("a\r\nb\nc\rd\0")), "a\r\nb\nc\rd");
    }

    #[test]
    fn text_with_windows_line_breaks_survives_both_conversions() {
        for text in ["", "one line", "two\r\nlines\r\n", "é 中 😀 𝄞 🦀"] {
            assert_eq!(decode(&encode(text)), text);
        }
    }
}
