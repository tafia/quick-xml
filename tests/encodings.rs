use encoding_rs::{UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1251, WINDOWS_1252};
use pretty_assertions::assert_eq;
use quick_xml::events::BytesDecl;
use quick_xml::events::Event::*;
use quick_xml::reader::Reader;

static RSS_DOC: &[u8] = include_bytes!("documents/opennews_all.rss");
static UTF16BE_TEXT_WITH_BOM: &[u8] = include_bytes!("documents/encoding/utf16be-bom.xml");
static UTF16LE_TEXT_WITH_BOM: &[u8] = include_bytes!("documents/encoding/utf16le-bom.xml");
static UTF8_TEXT_WITH_BOM: &[u8] = include_bytes!("documents/encoding/utf8-bom.xml");
static UTF8_TEXT: &[u8] = include_bytes!("documents/encoding/utf8.xml");

mod xml_decoding_reader {
    use super::*;
    use quick_xml::encoding::{DecodingReader, EncodingError};
    use quick_xml::errors::Error;

    /// Read events until an error occurs, panicking if EOF is reached first.
    fn read_until_error(data: &[u8]) -> Error {
        let mut buf = Vec::new();
        let mut r = Reader::from_reader(DecodingReader::new(data));
        r.config_mut().trim_text(true);
        loop {
            match r.read_event_into(&mut buf) {
                Ok(Eof) => panic!("Expected encoding error, got EOF"),
                Ok(_) => continue,
                Err(e) => break e,
            }
        }
    }

    /// Invalid UTF-8 (no BOM, so treated as UTF-8) must produce an error.
    #[test]
    fn invalid_utf8_is_rejected() {
        // "<a>" followed by invalid byte 0xFF
        let result = read_until_error(&[0x3C, 0x61, 0x3E, 0xFF]);
        assert!(
            matches!(result, Error::Encoding(EncodingError::Other(_))),
            "Expected EncodingError::Other, got: {:?}",
            result,
        );
    }

    /// UTF-16 LE with valid XML followed by an unpaired low surrogate (0xDC00).
    #[test]
    fn invalid_utf16le_is_rejected() {
        let result = read_until_error(&[
            0xFF, 0xFE, // UTF-16 LE BOM
            0x3C, 0x00, // '<'
            0x61, 0x00, // 'a'
            0x3E, 0x00, // '>'
            0x00, 0xDC, // unpaired low surrogate
        ]);
        assert!(
            matches!(result, Error::Encoding(EncodingError::Other(_))),
            "Expected EncodingError::Other, got: {:?}",
            result,
        );
    }

    /// UTF-16 BE with valid XML followed by an unpaired low surrogate (0xDC00).
    #[test]
    fn invalid_utf16be_is_rejected() {
        let result = read_until_error(&[
            0xFE, 0xFF, // UTF-16 BE BOM
            0x00, 0x3C, // '<'
            0x00, 0x61, // 'a'
            0x00, 0x3E, // '>'
            0xDC, 0x00, // unpaired low surrogate
        ]);
        assert!(
            matches!(result, Error::Encoding(EncodingError::Other(_))),
            "Expected EncodingError::Other, got: {:?}",
            result,
        );
    }

    /// An odd trailing byte in UTF-16 is malformed and must produce an error.
    #[test]
    fn truncated_utf16_at_eof() {
        let result = read_until_error(&[
            0xFF, 0xFE, // UTF-16 LE BOM
            0x3C, 0x00, // '<'
            0x61, 0x00, // 'a'
            0x3E, 0x00, // '>'
            0x48, 0x00, // 'H'
            0x65, // truncated code unit
        ]);
        assert!(
            matches!(result, Error::Encoding(EncodingError::Other(_))),
            "Expected EncodingError::Other, got: {:?}",
            result,
        );
    }

    // UTF-8 / 16 "happy paths" already well-tested in encoding.rs

    #[test]
    fn test_koi8_r_encoding() {
        let mut buf = vec![];
        let mut r = Reader::from_reader(DecodingReader::new(RSS_DOC));
        r.config_mut().trim_text(true);
        loop {
            match r.read_event_into(&mut buf) {
                Ok(Text(e)) => {
                    e.xml10_content();
                }
                Ok(Eof) => break,
                _ => (),
            }
        }
    }

    macro_rules! check_decoding_reader {
        ($test:ident, $enc:ident, $file:literal) => {
            #[test]
            fn $test() {
                let mut r = Reader::from_reader(DecodingReader::new(
                    include_bytes!(concat!("documents/encoding/", $file, ".xml")).as_ref(),
                ));

                let mut buf = Vec::new();
                loop {
                    match r.read_event_into(&mut buf).unwrap() {
                        Eof => break,
                        Decl(e) => {
                            if let Some(encoding) = e.encoder() {
                                r.get_mut().set_encoding(encoding);
                            }
                        }
                        _ => {}
                    }
                    assert_eq!(r.get_ref().encoding(), $enc);
                    buf.clear();
                }
            }
        };
    }

    mod decode_using_declaration {
        use super::*;
        use encoding_rs::*;
        use pretty_assertions::assert_eq;

        // Without BOM
        check_decoding_reader!(utf8, UTF_8, "utf8");
        check_decoding_reader!(utf16be, UTF_16BE, "utf16be");
        check_decoding_reader!(utf16le, UTF_16LE, "utf16le");

        // With BOM
        check_decoding_reader!(utf8_bom, UTF_8, "utf8-bom");
        check_decoding_reader!(utf16be_bom, UTF_16BE, "utf16be-bom");
        check_decoding_reader!(utf16le_bom, UTF_16LE, "utf16le-bom");

        // A UTF-16 document declares just `encoding="UTF-16"` for both byte orders
        // and the byte order is given by the BOM or by the first bytes. That label
        // resolves to UTF-16LE, which must not replace the detected UTF-16BE: the
        // document files above do not have an encoding declaration, so they never
        // exercise this.
        check_decoding_reader!(utf16be_with_label, UTF_16BE, "utf16be-with-label");
        check_decoding_reader!(utf16be_with_label_bom, UTF_16BE, "utf16be-with-label-bom");

        // legacy multi-byte encodings
        check_decoding_reader!(big5, BIG5, "Big5");
        check_decoding_reader!(euc_jp, EUC_JP, "EUC-JP");
        check_decoding_reader!(iso_2022_jp, ISO_2022_JP, "ISO-2022-JP");
        check_decoding_reader!(euc_kr, EUC_KR, "EUC-KR");
        check_decoding_reader!(gb18030, GB18030, "gb18030");
        check_decoding_reader!(gbk, GBK, "GBK");
        check_decoding_reader!(shift_jis, SHIFT_JIS, "Shift_JIS");

        // legacy single-byte encodings
        check_decoding_reader!(ibm866, IBM866, "IBM866");
        check_decoding_reader!(iso_8859_2, ISO_8859_2, "ISO-8859-2");
        check_decoding_reader!(iso_8859_3, ISO_8859_3, "ISO-8859-3");
        check_decoding_reader!(iso_8859_4, ISO_8859_4, "ISO-8859-4");
        check_decoding_reader!(iso_8859_5, ISO_8859_5, "ISO-8859-5");
        check_decoding_reader!(iso_8859_6, ISO_8859_6, "ISO-8859-6");
        check_decoding_reader!(iso_8859_7, ISO_8859_7, "ISO-8859-7");
        check_decoding_reader!(iso_8859_8, ISO_8859_8, "ISO-8859-8");
        check_decoding_reader!(iso_8859_8_i, ISO_8859_8_I, "ISO-8859-8-I");
        check_decoding_reader!(iso_8859_10, ISO_8859_10, "ISO-8859-10");
        check_decoding_reader!(iso_8859_13, ISO_8859_13, "ISO-8859-13");
        check_decoding_reader!(iso_8859_14, ISO_8859_14, "ISO-8859-14");
        check_decoding_reader!(iso_8859_15, ISO_8859_15, "ISO-8859-15");
        check_decoding_reader!(iso_8859_16, ISO_8859_16, "ISO-8859-16");
        check_decoding_reader!(koi8_r, KOI8_R, "KOI8-R");
        check_decoding_reader!(koi8_u, KOI8_U, "KOI8-U");
        check_decoding_reader!(macintosh, MACINTOSH, "macintosh");
        check_decoding_reader!(windows_874, WINDOWS_874, "windows-874");
        check_decoding_reader!(windows_1250, WINDOWS_1250, "windows-1250");
        check_decoding_reader!(windows_1251, WINDOWS_1251, "windows-1251");
        check_decoding_reader!(windows_1252, WINDOWS_1252, "windows-1252");
        check_decoding_reader!(windows_1253, WINDOWS_1253, "windows-1253");
        check_decoding_reader!(windows_1254, WINDOWS_1254, "windows-1254");
        check_decoding_reader!(windows_1255, WINDOWS_1255, "windows-1255");
        check_decoding_reader!(windows_1256, WINDOWS_1256, "windows-1256");
        check_decoding_reader!(windows_1257, WINDOWS_1257, "windows-1257");
        check_decoding_reader!(windows_1258, WINDOWS_1258, "windows-1258");
        check_decoding_reader!(x_mac_cyrillic, X_MAC_CYRILLIC, "x-mac-cyrillic");
        check_decoding_reader!(x_user_defined, X_USER_DEFINED, "x-user-defined");

        /// Non-ASCII content that falls within the first 128 bytes (the prefix used
        /// for encoding detection) must still be decoded with the encoding named in
        /// the declaration, not with the default UTF-8 decoder. The document files
        /// above all have a long ASCII header, so they never exercise this.
        ///
        /// `Shift_JIS` is multi-byte: `あい` is `82 A0 82 A2`. Before the fix these
        /// bytes were decoded as UTF-8 while still in the prefix (before
        /// `set_encoding()` took effect), silently yielding the wrong characters.
        #[test]
        fn non_ascii_within_prefix() {
            let mut bytes = b"<?xml version='1.0' encoding='Shift_JIS'?><d>".to_vec();
            bytes.extend_from_slice(&[0x82, 0xA0, 0x82, 0xA2]);
            bytes.extend_from_slice(b"</d>");

            let mut r = Reader::from_reader(DecodingReader::new(bytes.as_ref()));
            let mut buf = Vec::new();
            let mut text = String::new();
            loop {
                buf.clear();
                match r.read_event_into(&mut buf).unwrap() {
                    Decl(e) => {
                        if let Some(encoding) = e.encoder() {
                            r.get_mut().set_encoding(encoding);
                        }
                    }
                    Text(e) => text.push_str(&e),
                    Eof => break,
                    _ => {}
                }
            }
            assert_eq!(r.get_ref().encoding(), SHIFT_JIS);
            assert_eq!(text, "\u{3042}\u{3044}");
        }

        /// A declaration split over several lines does not fit in the 128-byte prefix.
        /// `set_encoding()` must still apply to everything after it.
        /// `é` is `E9` in windows-1252 and invalid UTF-8.
        #[test]
        fn declaration_longer_than_prefix() {
            let mut bytes =
                b"<?xml version=\"1.0\"\r\n      encoding=\"windows-1252\"\r\n".to_vec();
            bytes.extend_from_slice(&[b' '; 128]);
            bytes.extend_from_slice(b"standalone=\"yes\"?><d>\xE9</d>");

            let mut r = Reader::from_reader(DecodingReader::new(bytes.as_ref()));
            let mut buf = Vec::new();
            let mut text = String::new();
            loop {
                buf.clear();
                match r.read_event_into(&mut buf).unwrap() {
                    Decl(e) => {
                        if let Some(encoding) = e.encoder() {
                            r.get_mut().set_encoding(encoding);
                        }
                    }
                    Text(e) => text.push_str(&e),
                    Eof => break,
                    _ => {}
                }
            }
            assert_eq!(r.get_ref().encoding(), WINDOWS_1252);
            assert_eq!(text, "\u{e9}");
        }

        /// Labels naming `ISO-8859-1` must not resolve to `windows-1252`,
        /// even though the WHATWG Encoding Standard maps them there:
        /// `encoding_rs` has no distinct decoder for that encoding, and
        /// `windows-1252` would silently mis-decode bytes `0x80..=0x9F`.
        /// Labels that actually name `windows-1252` still do. The
        /// `US-ASCII` labels, which are simple aliases of each other,
        /// resolve to `UTF-8` instead, whose decoder is byte-identical
        /// for the ASCII range (but also accepts well-formed multi-byte
        /// sequences that are not ASCII).
        #[test]
        fn iso_8859_1_labels_are_unsupported_and_us_ascii_labels_use_utf8() {
            for label in [
                "ISO-8859-1",
                "iso-8859-1",
                "iso8859-1",
                "iso_8859-1",
                "latin1",
                "csisolatin1",
                "  ISO-8859-1\t",
            ] {
                let decl = BytesDecl::new("1.0", Some(label), None);
                assert_eq!(decl.encoder(), None, "label {label:?}");
            }
            for label in ["windows-1252", "cp1252", "Windows-1252"] {
                let decl = BytesDecl::new("1.0", Some(label), None);
                assert_eq!(decl.encoder(), Some(WINDOWS_1252), "label {label:?}");
            }
            for label in ["US-ASCII", "ascii", "ansi_x3.4-1968", "  us-ascii\t"] {
                let decl = BytesDecl::new("1.0", Some(label), None);
                assert_eq!(decl.encoder(), Some(UTF_8), "label {label:?}");
            }
        }

        /// A document declared as `US-ASCII` is decoded with the UTF-8
        /// decoder: pure-ASCII content reads normally, while a lone
        /// high byte (invalid UTF-8) is an encoding error rather than
        /// being silently decoded as a `windows-1252` character.
        #[test]
        fn us_ascii_document_with_high_byte_is_an_encoding_error() {
            let mut bytes = b"<?xml version=\"1.0\" encoding=\"US-ASCII\"?><a>ok".to_vec();
            bytes.push(0xE9);
            bytes.extend_from_slice(b"</a>");

            let err = read_until_error(&bytes);
            assert!(
                matches!(err, Error::Encoding(EncodingError::Other(_))),
                "Expected EncodingError::Other, got: {err:?}",
            );
        }

        /// A document declared as `ISO-8859-1` must not be silently decoded
        /// as `windows-1252`: byte `0x80` is U+0080 in `ISO-8859-1` but `€`
        /// in `windows-1252`. With no supported decoder, reading the content
        /// surfaces an encoding error instead of wrong text.
        #[test]
        fn iso_8859_1_document_is_not_decoded_as_windows_1252() {
            let mut bytes = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>".to_vec();
            bytes.push(0x80);
            bytes.extend_from_slice(b"</a>");

            let mut r = Reader::from_reader(DecodingReader::new(bytes.as_ref()));
            let mut buf = Vec::new();
            loop {
                buf.clear();
                match r.read_event_into(&mut buf) {
                    Ok(Decl(e)) => assert_eq!(e.encoder(), None),
                    Ok(Text(_)) => {
                        panic!("ISO-8859-1 content must not be decoded as windows-1252")
                    }
                    Ok(Eof) => panic!("expected an encoding error, got EOF"),
                    Ok(_) => {}
                    Err(e) => {
                        assert!(
                            matches!(e, Error::Encoding(EncodingError::Other(_))),
                            "Expected EncodingError::Other, got: {e:?}",
                        );
                        break;
                    }
                }
            }
        }

        /// A file re-saved as UTF-16 can keep its `encoding="UTF-8"` declaration.
        /// The declaration was readable only because the document is UTF-16, so the
        /// detected encoding must be kept. A complete declaration is longer than the
        /// 128-byte prefix, which made `set_encoding()` panic.
        #[test]
        fn utf16_declared_as_utf8() {
            let mut bytes = vec![0xFF, 0xFE];
            for unit in "<?xml version=\"1.0\"                                        encoding=\"UTF-8\"?><d>x</d>".encode_utf16() {
                bytes.extend_from_slice(&unit.to_le_bytes());
            }

            let mut r = Reader::from_reader(DecodingReader::new(bytes.as_ref()));
            let mut buf = Vec::new();
            let mut text = String::new();
            loop {
                buf.clear();
                match r.read_event_into(&mut buf).unwrap() {
                    Decl(e) => {
                        if let Some(encoding) = e.encoder() {
                            r.get_mut().set_encoding(encoding);
                        }
                    }
                    Text(e) => text.push_str(&e),
                    Eof => break,
                    _ => {}
                }
            }
            assert_eq!(r.get_ref().encoding(), UTF_16LE);
            assert_eq!(text, "x");
        }
    }
}

/// Tests for the post-parse decoding approach
mod legacy_decoding {
    use super::*;

    #[test]
    fn koi8_r() {
        let mut buf = Vec::new();
        let mut r = Reader::from_reader(RSS_DOC);
        r.config_mut().trim_text(true);
        loop {
            match r.read_event_into(&mut buf) {
                Ok(Text(e)) => {
                    e.xml10_content();
                }
                Ok(Eof) => break,
                _ => (),
            }
        }
    }
}

#[test]
fn test_detect_encoding() {
    use quick_xml::encoding::detect_encoding;

    // No BOM
    let detected = detect_encoding(UTF8_TEXT).unwrap();
    assert_eq!(detected.encoding(), UTF_8);
    assert_eq!(detected.bom_len(), 0);

    // BOM
    let detected = detect_encoding(UTF8_TEXT_WITH_BOM).unwrap();
    assert_eq!(detected.encoding(), UTF_8);
    assert_eq!(detected.bom_len(), 3);

    let detected = detect_encoding(UTF16BE_TEXT_WITH_BOM).unwrap();
    assert_eq!(detected.encoding(), UTF_16BE);
    assert_eq!(detected.bom_len(), 2);

    let detected = detect_encoding(UTF16LE_TEXT_WITH_BOM).unwrap();
    assert_eq!(detected.encoding(), UTF_16LE);
    assert_eq!(detected.bom_len(), 2);
}

/// Test data generated by helper project `test-gen`, which requires checkout of
/// an `encoding` submodule
mod detect {
    use super::*;
    use encoding_rs::*;
    use pretty_assertions::assert_eq;

    macro_rules! assert_matches {
        ($number:literal : $left:expr, $pattern:pat_param) => {{
            let event = $left;
            if !matches!(event, $pattern) {
                assert_eq!(
                    format!("{:#?}", event),
                    stringify!($pattern),
                    concat!("Message ", stringify!($number), " is incorrect")
                );
            }
        }};
    }
    macro_rules! check_detection {
        ($test:ident, $enc:ident, $file:literal) => {
            #[test]
            fn $test() {
                use quick_xml::errors::Error;

                let mut r = Reader::from_reader(
                    include_bytes!(concat!("documents/encoding/", $file, ".xml")).as_ref(),
                );
                assert_eq!(r.encoding(), UTF_8);

                let mut buf = Vec::new();
                // XML declaration with encoding (pure ASCII)
                assert_matches!(1: r.read_event_into(&mut buf).unwrap(), Decl(_));
                assert_eq!(r.encoding(), $enc);
                assert_matches!(2: r.read_event_into(&mut buf).unwrap(), Text(_)); // spaces
                buf.clear();

                // Comment with information that this is generated file (pure ASCII)
                assert_matches!(3: r.read_event_into(&mut buf).unwrap(), Comment(_));
                assert_eq!(r.encoding(), $enc);
                assert_matches!(4: r.read_event_into(&mut buf).unwrap(), Text(_)); // spaces
                buf.clear();

                // The start tag contains non-UTF-8 attribute values.
                // Without DecodingReader, reading non-UTF-8 content must produce an encoding error.
                let err = r.read_event_into(&mut buf).unwrap_err();
                assert!(
                    matches!(err, Error::Encoding(_)),
                    "Expected Error::Encoding, got: {:?}",
                    err,
                );
            }
        };
    }
    macro_rules! detect_test {
        ($test:ident, $enc:ident, $file:literal $($break:stmt)?) => {
            #[test]
            fn $test() {
                let mut r = Reader::from_reader(
                    include_bytes!(concat!("documents/encoding/", $file, ".xml")).as_ref(),
                );
                assert_eq!(r.encoding(), UTF_8);

                let mut buf = Vec::new();
                loop {
                    match dbg!(r.read_event_into(&mut buf).unwrap()) {
                        Eof => break,
                        _ => {}
                    }
                    assert_eq!(r.encoding(), $enc);
                    buf.clear();
                    $($break)?
                }
            }
        };
    }

    // Without BOM
    detect_test!(utf8, UTF_8, "utf8");
    detect_test!(utf16be, UTF_16BE, "utf16be" break);
    detect_test!(utf16le, UTF_16LE, "utf16le" break);

    // With BOM
    detect_test!(utf8_bom, UTF_8, "utf8-bom");
    detect_test!(utf16be_bom, UTF_16BE, "utf16be-bom" break);
    detect_test!(utf16le_bom, UTF_16LE, "utf16le-bom" break);

    // legacy multi-byte encodings (7)
    check_detection!(big5, BIG5, "Big5");
    check_detection!(euc_jp, EUC_JP, "EUC-JP");
    check_detection!(euc_kr, EUC_KR, "EUC-KR");
    check_detection!(gb18030, GB18030, "gb18030");
    check_detection!(gbk, GBK, "GBK");
    // XML in this encoding cannot be parsed successfully without DecodingReader,
    // because encoding is stateful and the same byte may have different meaning
    // depending on the previous bytes in the stream.
    // We only read the first event to ensure, that encoding detected correctly
    detect_test!(iso_2022_jp, ISO_2022_JP, "ISO-2022-JP" break);
    check_detection!(shift_jis, SHIFT_JIS, "Shift_JIS");

    // legacy single-byte encodings (19)
    check_detection!(ibm866, IBM866, "IBM866");
    check_detection!(iso_8859_2, ISO_8859_2, "ISO-8859-2");
    check_detection!(iso_8859_3, ISO_8859_3, "ISO-8859-3");
    check_detection!(iso_8859_4, ISO_8859_4, "ISO-8859-4");
    check_detection!(iso_8859_5, ISO_8859_5, "ISO-8859-5");
    check_detection!(iso_8859_6, ISO_8859_6, "ISO-8859-6");
    check_detection!(iso_8859_7, ISO_8859_7, "ISO-8859-7");
    check_detection!(iso_8859_8, ISO_8859_8, "ISO-8859-8");
    check_detection!(iso_8859_8_i, ISO_8859_8_I, "ISO-8859-8-I");
    check_detection!(iso_8859_10, ISO_8859_10, "ISO-8859-10");
    check_detection!(iso_8859_13, ISO_8859_13, "ISO-8859-13");
    check_detection!(iso_8859_14, ISO_8859_14, "ISO-8859-14");
    check_detection!(iso_8859_15, ISO_8859_15, "ISO-8859-15");
    check_detection!(iso_8859_16, ISO_8859_16, "ISO-8859-16");
    check_detection!(koi8_r, KOI8_R, "KOI8-R");
    check_detection!(koi8_u, KOI8_U, "KOI8-U");
    check_detection!(macintosh, MACINTOSH, "macintosh");
    check_detection!(windows_874, WINDOWS_874, "windows-874");
    check_detection!(windows_1250, WINDOWS_1250, "windows-1250");
    check_detection!(windows_1251, WINDOWS_1251, "windows-1251");
    check_detection!(windows_1252, WINDOWS_1252, "windows-1252");
    check_detection!(windows_1253, WINDOWS_1253, "windows-1253");
    check_detection!(windows_1254, WINDOWS_1254, "windows-1254");
    check_detection!(windows_1255, WINDOWS_1255, "windows-1255");
    check_detection!(windows_1256, WINDOWS_1256, "windows-1256");
    check_detection!(windows_1257, WINDOWS_1257, "windows-1257");
    check_detection!(windows_1258, WINDOWS_1258, "windows-1258");
    check_detection!(x_mac_cyrillic, X_MAC_CYRILLIC, "x-mac-cyrillic");
    check_detection!(x_user_defined, X_USER_DEFINED, "x-user-defined");
}

/// Checks that encoding is detected by BOM and changed after XML declaration
/// BOM indicates UTF-16LE, but XML declares windows-1251
#[test]
fn bom_overridden_by_declaration() {
    let mut reader = Reader::from_reader(b"\xFF\xFE<?xml encoding='windows-1251'?>".as_ref());
    let mut buf = Vec::new();

    assert_eq!(reader.encoding(), UTF_8);
    assert!(matches!(reader.read_event_into(&mut buf).unwrap(), Decl(_)));
    assert_eq!(reader.encoding(), WINDOWS_1251);

    assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
}

/// Checks that encoding is changed by XML declaration, but only once
#[test]
fn only_one_declaration_changes_encoding() {
    let mut reader =
        Reader::from_reader(b"<?xml encoding='UTF-16'?><?xml encoding='windows-1251'?>".as_ref());
    let mut buf = Vec::new();

    assert_eq!(reader.encoding(), UTF_8);
    assert!(matches!(reader.read_event_into(&mut buf).unwrap(), Decl(_)));
    assert_eq!(reader.encoding(), UTF_16LE);

    assert!(matches!(reader.read_event_into(&mut buf).unwrap(), Decl(_)));
    assert_eq!(reader.encoding(), UTF_16LE);

    assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
}

/// Checks that XML declaration cannot change the encoding from UTF-8 if
/// a `Reader` was created using `from_str` method
#[test]
fn str_always_has_utf8() {
    let mut reader = Reader::from_str("<?xml encoding='UTF-16'?>");

    assert_eq!(reader.encoding(), UTF_8);
    reader.read_event().unwrap();
    assert_eq!(reader.encoding(), UTF_8);

    assert_eq!(reader.read_event().unwrap(), Eof);
}
