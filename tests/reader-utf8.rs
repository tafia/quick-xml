//! Regression and soundness tests for UTF-8 validation fast paths across
//! `Reader::from_str`, `&[u8]` slice reader, `BufReader`, `NsReader`,
//! `BinaryStream`, custom `BufRead`, and optional features (`encoding`,
//! `async-tokio`).

use std::io::{self, BufRead, BufReader, Read};

use pretty_assertions::assert_eq;
use quick_xml::encoding::EncodingError;
use quick_xml::errors::Error;
use quick_xml::events::{
    BytesCData, BytesComment, BytesEnd, BytesPI, BytesRef, BytesStart, BytesText, Event,
};
use quick_xml::name::QName;
use quick_xml::reader::{NsReader, Reader};

fn collect_from_str(xml: &str) -> Vec<Event<'static>> {
    let mut reader = Reader::from_str(xml);
    let mut events = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
    }
    events
}

fn collect_from_slice(xml: &[u8]) -> Vec<Event<'static>> {
    let mut reader = Reader::from_reader(xml);
    let mut events = Vec::new();
    loop {
        match reader.read_event().unwrap() {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
    }
    events
}

fn collect_from_bufreader(xml: &[u8], capacity: usize) -> Vec<Event<'static>> {
    let mut reader = Reader::from_reader(BufReader::with_capacity(capacity, xml));
    let mut buf = Vec::new();
    let mut events = Vec::new();
    loop {
        buf.clear();
        match reader.read_event_into(&mut buf).unwrap() {
            Event::Eof => break,
            ev => events.push(ev.into_owned()),
        }
    }
    events
}

#[test]
fn valid_utf8_across_all_readers_and_small_buf_capacities() {
    // Mix of ASCII, 2-byte (é, Я), 3-byte (日本語, €), 4-byte (🦀, 𝄞),
    // comments, CDATA, PIs, entity refs, and empty tags.
    let xml = concat!(
        r#"<?xml version="1.0" encoding="UTF-8"?>"#,
        r#"<?pi-日本語 attr="🦀"?>"#,
        r#"<!-- comment café 日本語 🦀 -->"#,
        r#"<root attr1="ascii" attr2="café-日本語-🦀">"#,
        r#"<empty-日本語 k="€"/>"#,
        r#"<text>Hello café &amp; 日本語 &lt; 🦀 𝄞!</text>"#,
        r#"<![CDATA[raw café 日本語 🦀 <>&]]>"#,
        r#"</root>"#,
    );

    let expected = collect_from_str(xml);
    assert_eq!(collect_from_slice(xml.as_bytes()), expected);

    // Every small capacity splits 2-, 3-, and 4-byte UTF-8 sequences across
    // BufReader::fill_buf() boundaries inside tags, text, comments, and CDATA.
    for cap in [1, 2, 3, 4, 5, 7, 8, 13, 16, 32, 64] {
        assert_eq!(
            collect_from_bufreader(xml.as_bytes(), cap),
            expected,
            "mismatch for BufReader capacity={cap}"
        );
    }
}

#[test]
fn valid_utf8_with_bom_across_all_readers() {
    let xml = "\u{FEFF}<root k=\"café\">日本語🦀</root>";
    let expected = collect_from_str(xml);
    assert_eq!(collect_from_slice(xml.as_bytes()), expected);

    // BOM detection inspects the first fill_buf() slice, which needs >= 3 bytes.
    for cap in [3, 4, 5, 8, 16, 64] {
        assert_eq!(
            collect_from_bufreader(xml.as_bytes(), cap),
            expected,
            "BOM mismatch for BufReader capacity={cap}"
        );
    }
}

#[test]
fn valid_utf8_multibyte_straddling_64k_chunk_boundary() {
    // Exceed the 64 KiB validation chunk size with multi-byte characters
    // landing right across 65536 and 131072 byte boundaries.
    for offset in [65533usize, 65534, 65535, 65536] {
        let mut xml = String::with_capacity(offset + 256);
        xml.push_str("<root>");
        let pad_len = offset - xml.len();
        xml.extend(std::iter::repeat_n('a', pad_len));
        xml.push_str("世界🦀é<child k=\"日本語\">€𝄞</child></root>");

        let expected = collect_from_str(&xml);
        assert_eq!(
            collect_from_slice(xml.as_bytes()),
            expected,
            "slice mismatch for offset={offset}"
        );
        assert_eq!(
            collect_from_bufreader(xml.as_bytes(), 17),
            expected,
            "BufReader mismatch for offset={offset}"
        );
    }
}

#[test]
fn invalid_utf8_in_all_xml_constructs_reports_exact_errors() {
    struct Case {
        name: &'static str,
        input: &'static [u8],
        valid_events_before_err: usize,
        expected_valid_up_to: usize,
    }

    let cases = [
        Case {
            name: "text",
            input: b"<a>hello\xFFworld</a>",
            valid_events_before_err: 1,
            expected_valid_up_to: 5, // "hello"
        },
        Case {
            name: "start_tag_name",
            input: b"<root><tag\xFF></root>",
            valid_events_before_err: 1,
            expected_valid_up_to: 4, // "<tag"
        },
        Case {
            name: "attribute_value",
            input: b"<root><tag k=\"ok\xFF\"/></root>",
            valid_events_before_err: 1,
            expected_valid_up_to: 10, // "<tag k=\"ok"
        },
        Case {
            name: "end_tag",
            input: b"<a></a\xFF>",
            valid_events_before_err: 1,
            expected_valid_up_to: 3, // "</a"
        },
        Case {
            name: "comment",
            input: b"<a><!--bad\xFFcomment--></a>",
            valid_events_before_err: 1,
            expected_valid_up_to: 7, // "<!--bad"
        },
        Case {
            name: "cdata",
            input: b"<a><![CDATA[bad\xFF]]></a>",
            valid_events_before_err: 1,
            expected_valid_up_to: 12, // "<![CDATA[bad"
        },
        Case {
            name: "processing_instruction",
            input: b"<a><?pi ok\xFF?></a>",
            valid_events_before_err: 1,
            expected_valid_up_to: 7, // "<?pi ok"
        },
        Case {
            name: "general_ref",
            input: b"<a>&ab\xFF;</a>",
            valid_events_before_err: 1,
            expected_valid_up_to: 3, // "&ab"
        },
        Case {
            name: "truncated_multibyte_eof",
            input: b"<a>\xE4\xB8",
            valid_events_before_err: 1,
            expected_valid_up_to: 0,
        },
    ];

    for case in &cases {
        // 1. SliceReader (`&[u8]` -> `read_event`)
        let mut slice_reader = Reader::from_reader(case.input);
        for _ in 0..case.valid_events_before_err {
            slice_reader.read_event().unwrap();
        }
        let slice_err = slice_reader.read_event().unwrap_err();
        let slice_pos = slice_reader.buffer_position();
        let slice_err_pos = slice_reader.error_position();
        match &slice_err {
            Error::Encoding(EncodingError::Utf8(e)) => {
                assert_eq!(
                    e.valid_up_to(),
                    case.expected_valid_up_to,
                    "slice valid_up_to for {}",
                    case.name
                );
            }
            other => panic!("expected Utf8 error for {}, got {other:?}", case.name),
        }

        // 2. BufReader with default and tiny capacities must match SliceReader identically.
        for cap in [1, 3, 7, 64] {
            let mut buf_reader = Reader::from_reader(BufReader::with_capacity(cap, case.input));
            let mut buf = Vec::new();
            for _ in 0..case.valid_events_before_err {
                buf.clear();
                buf_reader.read_event_into(&mut buf).unwrap();
            }
            buf.clear();
            let buf_err = buf_reader.read_event_into(&mut buf).unwrap_err();
            match &buf_err {
                Error::Encoding(EncodingError::Utf8(e)) => {
                    assert_eq!(
                        e.valid_up_to(),
                        case.expected_valid_up_to,
                        "bufreader (cap={cap}) valid_up_to for {}",
                        case.name
                    );
                }
                other => panic!(
                    "expected Utf8 error for {} (cap={cap}), got {other:?}",
                    case.name
                ),
            }
            assert_eq!(
                buf_reader.buffer_position(),
                slice_pos,
                "buffer_position mismatch for {} (cap={cap})",
                case.name
            );
            assert_eq!(
                buf_reader.error_position(),
                slice_err_pos,
                "error_position mismatch for {} (cap={cap})",
                case.name
            );
        }
    }
}

#[test]
fn invalid_utf8_after_64k_valid_prefix() {
    let mut data = Vec::with_capacity(70_000);
    data.extend_from_slice(b"<root>");
    for _ in 0..7_000 {
        data.extend_from_slice(b"<a>123</a>"); // 70,000 bytes (> 64 KiB)
    }
    data.extend_from_slice(b"<bad>ok\xFF</bad></root>");

    let mut slice_reader = Reader::from_reader(data.as_slice());
    let mut slice_events = 0;
    let slice_err = loop {
        match slice_reader.read_event() {
            Ok(Event::Eof) => panic!("expected UTF-8 error"),
            Ok(_) => slice_events += 1,
            Err(e) => break e,
        }
    };
    assert!(matches!(slice_err, Error::Encoding(EncodingError::Utf8(e)) if e.valid_up_to() == 2));

    let mut buf_reader = Reader::from_reader(BufReader::new(data.as_slice()));
    let mut buf = Vec::new();
    let mut buf_events = 0;
    let buf_err = loop {
        buf.clear();
        match buf_reader.read_event_into(&mut buf) {
            Ok(Event::Eof) => panic!("expected UTF-8 error"),
            Ok(_) => buf_events += 1,
            Err(e) => break e,
        }
    };
    assert!(matches!(buf_err, Error::Encoding(EncodingError::Utf8(e)) if e.valid_up_to() == 2));
    assert_eq!(slice_events, buf_events);
    assert_eq!(slice_reader.buffer_position(), buf_reader.buffer_position());
}

#[test]
fn from_str_get_mut_invalidates_utf8_prefix() {
    // Replacing the underlying slice via `get_mut()` must invalidate the
    // pre-validated UTF-8 invariant from `Reader::from_str`.
    let mut reader = Reader::from_str("<a>hello</a>");
    assert_eq!(
        reader.read_event().unwrap(),
        Event::Start(BytesStart::new("a"))
    );

    *reader.get_mut() = b"bad\xFF</a>";
    let err = reader.read_event().unwrap_err();
    assert!(
        matches!(err, Error::Encoding(EncodingError::Utf8(e)) if e.valid_up_to() == 3),
        "expected Utf8 error after get_mut replacement, got {err:?}"
    );
}

#[test]
fn interleaved_read_event_and_read_event_into_is_sound() {
    let input = b"<a/><b>\xFF</b>";

    // Reader<&[u8]>
    let mut reader = Reader::from_reader(input.as_slice());
    assert_eq!(
        reader.read_event().unwrap(),
        Event::Empty(BytesStart::new("a"))
    );
    let mut buf = Vec::new();
    assert_eq!(
        reader.read_event_into(&mut buf).unwrap(),
        Event::Start(BytesStart::new("b"))
    );
    let err = reader.read_event().unwrap_err();
    assert!(matches!(err, Error::Encoding(EncodingError::Utf8(e)) if e.valid_up_to() == 0));

    // NsReader<&[u8]> with read_resolved_event_into
    let mut ns_reader = NsReader::from_reader(input.as_slice());
    assert_eq!(
        ns_reader.read_event().unwrap(),
        Event::Empty(BytesStart::new("a"))
    );
    buf.clear();
    let (_, ev) = ns_reader.read_resolved_event_into(&mut buf).unwrap();
    assert_eq!(ev, Event::Start(BytesStart::new("b")));
    let err = ns_reader.read_event().unwrap_err();
    assert!(matches!(err, Error::Encoding(EncodingError::Utf8(e)) if e.valid_up_to() == 0));
}

#[test]
fn embedded_invalid_utf8_binary_data_via_stream() {
    // XML-like format with raw non-UTF-8 binary payload read via `reader.stream()`.
    let mut doc = Vec::new();
    doc.extend_from_slice(b"<root><meta>ok</meta><bin>");
    let binary_payload: &[u8] = &[0xFF, 0xFE, 0x80, 0xC0, b'<', b'>', 0xED, 0xA0, 0x80];
    doc.extend_from_slice(binary_payload);
    doc.extend_from_slice("</bin><after>日本語🦀</after></root>".as_bytes());

    // 1. SliceReader
    {
        let mut r = Reader::from_reader(doc.as_slice());
        assert_eq!(
            r.read_event().unwrap(),
            Event::Start(BytesStart::new("root"))
        );
        assert_eq!(
            r.read_event().unwrap(),
            Event::Start(BytesStart::new("meta"))
        );
        assert_eq!(r.read_event().unwrap(), Event::Text(BytesText::new("ok")));
        assert_eq!(r.read_event().unwrap(), Event::End(BytesEnd::new("meta")));
        assert_eq!(
            r.read_event().unwrap(),
            Event::Start(BytesStart::new("bin"))
        );

        let mut got = vec![0u8; binary_payload.len()];
        r.stream().read_exact(&mut got).unwrap();
        assert_eq!(got, binary_payload);

        assert_eq!(r.read_event().unwrap(), Event::End(BytesEnd::new("bin")));
        assert_eq!(
            r.read_event().unwrap(),
            Event::Start(BytesStart::new("after"))
        );
        assert_eq!(
            r.read_event().unwrap(),
            Event::Text(BytesText::new("日本語🦀"))
        );
        assert_eq!(r.read_event().unwrap(), Event::End(BytesEnd::new("after")));
        assert_eq!(r.read_event().unwrap(), Event::End(BytesEnd::new("root")));
        assert_eq!(r.read_event().unwrap(), Event::Eof);
    }

    // 2. BufReader
    {
        let mut r = Reader::from_reader(BufReader::with_capacity(16, doc.as_slice()));
        let mut buf = Vec::new();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("root"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("meta"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Text(BytesText::new("ok"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::End(BytesEnd::new("meta"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("bin"))
        );

        let mut got = vec![0u8; binary_payload.len()];
        r.stream().read_exact(&mut got).unwrap();
        assert_eq!(got, binary_payload);

        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::End(BytesEnd::new("bin"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("after"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Text(BytesText::new("日本語🦀"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::End(BytesEnd::new("after"))
        );
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::End(BytesEnd::new("root"))
        );
        buf.clear();
        assert_eq!(r.read_event_into(&mut buf).unwrap(), Event::Eof);
    }
}

#[test]
fn hostile_bufread_mutating_buffer_between_fill_buf_calls_is_sound() {
    /// A safe `BufRead` implementation that returns valid UTF-8 on its initial
    /// `fill_buf` calls and then swaps in invalid UTF-8 without having reached
    /// EOF. A reader must NEVER trust previous `fill_buf()` validation across
    /// calls for arbitrary `R: BufRead`.
    struct HostileBufRead {
        calls: usize,
        pos: usize,
    }

    impl Read for HostileBufRead {
        fn read(&mut self, _buf: &mut [u8]) -> io::Result<usize> {
            Ok(0)
        }
    }

    impl BufRead for HostileBufRead {
        fn fill_buf(&mut self) -> io::Result<&[u8]> {
            self.calls += 1;
            if self.calls <= 4 {
                let s = b"<a>hello</a>";
                Ok(&s[self.pos.min(s.len())..])
            } else {
                Ok(b"\xFF\xFE</a>")
            }
        }

        fn consume(&mut self, amt: usize) {
            self.pos += amt;
        }
    }

    let mut reader = Reader::from_reader(HostileBufRead { calls: 0, pos: 0 });
    let mut buf = Vec::new();
    assert_eq!(
        reader.read_event_into(&mut buf).unwrap(),
        Event::Start(BytesStart::new("a"))
    );
    buf.clear();
    let err = reader.read_event_into(&mut buf).unwrap_err();
    assert!(matches!(err, Error::Encoding(EncodingError::Utf8(_))));
}

#[test]
fn expand_empty_elements_and_read_text_utf8() {
    let xml = "<root><空/>café日本語🦀</root>";

    // SliceReader
    {
        let mut r = Reader::from_str(xml);
        r.config_mut().expand_empty_elements = true;
        assert_eq!(
            r.read_event().unwrap(),
            Event::Start(BytesStart::new("root"))
        );
        assert_eq!(r.read_event().unwrap(), Event::Start(BytesStart::new("空")));
        assert_eq!(r.read_event().unwrap(), Event::End(BytesEnd::new("空")));
        assert_eq!(
            r.read_event().unwrap(),
            Event::Text(BytesText::new("café日本語🦀"))
        );
        assert_eq!(r.read_event().unwrap(), Event::End(BytesEnd::new("root")));
        assert_eq!(r.read_event().unwrap(), Event::Eof);
    }

    // BufReader with expand_empty_elements + non-empty prefix in `buf`
    {
        let mut r = Reader::from_reader(BufReader::with_capacity(3, xml.as_bytes()));
        r.config_mut().expand_empty_elements = true;
        let mut buf = b"\xFF\xFE".to_vec(); // non-UTF-8 prefix before `start`!
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("root"))
        );
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("空"))
        );
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::End(BytesEnd::new("空"))
        );
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Text(BytesText::new("café日本語🦀"))
        );
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::End(BytesEnd::new("root"))
        );
        assert_eq!(r.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    // read_text & read_text_into with multi-byte UTF-8 and non-UTF-8 prefix in buf
    {
        let mut r = Reader::from_reader(xml.as_bytes());
        assert_eq!(
            r.read_event().unwrap(),
            Event::Start(BytesStart::new("root"))
        );
        assert_eq!(
            r.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<空/>café日本語🦀")
        );

        let mut r = Reader::from_reader(BufReader::with_capacity(3, xml.as_bytes()));
        let mut buf = b"\xFF".to_vec();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("root"))
        );
        assert_eq!(
            r.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<空/>café日本語🦀")
        );
    }
}

#[test]
fn clone_preserves_utf8_validation_behavior() {
    let input = b"<a>ok</a><b>\xFF</b>";
    let mut r1 = Reader::from_reader(input.as_slice());
    assert_eq!(r1.read_event().unwrap(), Event::Start(BytesStart::new("a")));
    let mut r2 = r1.clone();

    assert_eq!(r1.read_event().unwrap(), Event::Text(BytesText::new("ok")));
    assert_eq!(r1.read_event().unwrap(), Event::End(BytesEnd::new("a")));
    assert_eq!(r1.read_event().unwrap(), Event::Start(BytesStart::new("b")));
    assert!(matches!(
        r1.read_event().unwrap_err(),
        Error::Encoding(EncodingError::Utf8(_))
    ));

    assert_eq!(r2.read_event().unwrap(), Event::Text(BytesText::new("ok")));
    assert_eq!(r2.read_event().unwrap(), Event::End(BytesEnd::new("a")));
    assert_eq!(r2.read_event().unwrap(), Event::Start(BytesStart::new("b")));
    assert!(matches!(
        r2.read_event().unwrap_err(),
        Error::Encoding(EncodingError::Utf8(_))
    ));
}

#[test]
fn events_exact_content_for_comments_cdata_pi_refs() {
    let xml = "<?pi v?><!--c--><![CDATA[d]]>&amp;text";
    let expected = vec![
        Event::PI(BytesPI::new("pi v")),
        Event::Comment(BytesComment::new("c").unwrap()),
        Event::CData(BytesCData::new("d")),
        Event::GeneralRef(BytesRef::new("amp")),
        Event::Text(BytesText::new("text")),
    ];
    assert_eq!(collect_from_str(xml), expected);
    assert_eq!(collect_from_slice(xml.as_bytes()), expected);
    for cap in [1, 2, 4, 8, 64] {
        assert_eq!(collect_from_bufreader(xml.as_bytes(), cap), expected);
    }
}

#[cfg(feature = "encoding")]
mod encoding_feature {
    use super::*;
    use encoding_rs::{SHIFT_JIS, UTF_8, WINDOWS_1251};
    use pretty_assertions::assert_eq;
    use quick_xml::encoding::DecodingReader;

    #[test]
    fn non_utf8_declaration_then_invalid_utf8_bytes_slice_and_bufreader() {
        let doc = b"<?xml version=\"1.0\" encoding=\"windows-1251\"?><d>\xE9</d>";

        // SliceReader
        let mut r = Reader::from_reader(doc.as_slice());
        assert!(matches!(r.read_event().unwrap(), Event::Decl(_)));
        assert_eq!(r.encoding(), WINDOWS_1251);
        assert_eq!(r.read_event().unwrap(), Event::Start(BytesStart::new("d")));
        assert!(matches!(
            r.read_event().unwrap_err(),
            Error::Encoding(EncodingError::Utf8(_))
        ));

        // BufReader
        let mut r = Reader::from_reader(BufReader::with_capacity(4, doc.as_slice()));
        let mut buf = Vec::new();
        assert!(matches!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Decl(_)
        ));
        assert_eq!(r.encoding(), WINDOWS_1251);
        buf.clear();
        assert_eq!(
            r.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("d"))
        );
        buf.clear();
        assert!(matches!(
            r.read_event_into(&mut buf).unwrap_err(),
            Error::Encoding(EncodingError::Utf8(_))
        ));
    }

    #[test]
    fn decoding_reader_shift_jis_and_utf8() {
        let mut bytes = b"<?xml version='1.0' encoding='Shift_JIS'?><d>".to_vec();
        bytes.extend_from_slice(&[0x82, 0xA0, 0x82, 0xA2]); // あい
        bytes.extend_from_slice(b"</d>");

        let mut r = Reader::from_reader(DecodingReader::new(BufReader::with_capacity(
            5,
            bytes.as_slice(),
        )));
        let mut buf = Vec::new();
        let mut text = String::new();
        loop {
            buf.clear();
            match r.read_event_into(&mut buf).unwrap() {
                Event::Decl(e) => {
                    if let Some(enc) = e.encoder() {
                        r.get_mut().set_encoding(enc);
                    }
                }
                Event::Text(e) => text.push_str(&e),
                Event::Eof => break,
                _ => {}
            }
        }
        assert_eq!(r.get_ref().encoding(), SHIFT_JIS);
        assert_eq!(text, "あい");

        // Reader::from_str locks UTF-8 even if XML declaration says UTF-16.
        let mut r = Reader::from_str("<?xml encoding='UTF-16'?><a>日本語</a>");
        assert!(matches!(r.read_event().unwrap(), Event::Decl(_)));
        assert_eq!(r.encoding(), UTF_8);
        assert_eq!(r.read_event().unwrap(), Event::Start(BytesStart::new("a")));
        assert_eq!(
            r.read_event().unwrap(),
            Event::Text(BytesText::new("日本語"))
        );
    }
}

#[cfg(feature = "async-tokio")]
mod async_tokio_feature {
    use super::*;
    use pretty_assertions::assert_eq;
    use tokio::io::BufReader as TokioBufReader;

    #[tokio::test]
    async fn async_multibyte_utf8_split_across_buffers_and_invalid_utf8() {
        let xml = "<root k=\"café\">日本語🦀</root>";
        let expected = collect_from_str(xml);

        for cap in [1, 2, 3, 5, 16] {
            let mut reader =
                Reader::from_reader(TokioBufReader::with_capacity(cap, xml.as_bytes()));
            let mut buf = Vec::new();
            let mut events = Vec::new();
            loop {
                buf.clear();
                match reader.read_event_into_async(&mut buf).await.unwrap() {
                    Event::Eof => break,
                    ev => events.push(ev.into_owned()),
                }
            }
            assert_eq!(events, expected, "async mismatch for capacity={cap}");
        }

        let invalid = b"<a>ok\xFF</a>";
        let mut reader = Reader::from_reader(TokioBufReader::with_capacity(2, invalid.as_slice()));
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into_async(&mut buf).await.unwrap(),
            Event::Start(BytesStart::new("a"))
        );
        buf.clear();
        let err = reader.read_event_into_async(&mut buf).await.unwrap_err();
        assert!(matches!(err, Error::Encoding(EncodingError::Utf8(e)) if e.valid_up_to() == 2));
    }
}
