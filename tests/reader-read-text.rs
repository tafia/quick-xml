use quick_xml::errors::{Error, IllFormedError};
use quick_xml::events::{
    BytesCData, BytesComment, BytesDecl, BytesEnd, BytesPI, BytesStart, BytesText, Event,
};
use quick_xml::name::QName;
use quick_xml::reader::Reader;

mod borrowed {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn decl() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <?xml version=\"1.0\"?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Decl(BytesDecl::new("1.0", None, None))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn doctype() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <!DOCTYPE dtd>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::DocType(BytesText::new("dtd"))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn pi() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <?pi?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(reader.read_event().unwrap(), Event::PI(BytesPI::new("pi")));
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn comment() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <!--comment-->\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Comment(BytesComment::new("comment").unwrap())
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn start() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::new("tag")),
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn end() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                </tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::End(BytesEnd::new("tag")),
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn empty() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <tag/>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("tag")),
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn text() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                text\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Text(BytesText::new("text"))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn cdata() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <![CDATA[cdata]]>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::CData(BytesCData::new("cdata"))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    #[test]
    fn dangling_amp() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                &\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().allow_dangling_amp = true;
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Text(BytesText::from_escaped("&"))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event().unwrap(), Event::Eof);
    }

    mod expand_empty_elements {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn nested_empty() {
            let mut reader = Reader::from_str("<root><a/>hello</root><element/>");
            reader.config_mut().expand_empty_elements = true;

            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text(QName("root")).unwrap(),
                BytesText::from_escaped("<a/>hello")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event().unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event().unwrap(), Event::Eof);
        }

        #[test]
        fn nested_same_name_empty() {
            let mut reader = Reader::from_str("<root><root/>hello<root></root></root><element/>");
            reader.config_mut().expand_empty_elements = true;

            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text(QName("root")).unwrap(),
                BytesText::from_escaped("<root/>hello<root></root>")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event().unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event().unwrap(), Event::Eof);
        }

        #[test]
        fn multibyte_empty_name() {
            let mut reader = Reader::from_str("<root><é/>a</root>");
            reader.config_mut().expand_empty_elements = true;

            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text(QName("root")).unwrap(),
                BytesText::from_escaped("<é/>a")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(reader.read_event().unwrap(), Event::Eof);
        }

        #[test]
        fn self_closed_root() {
            let mut reader = Reader::from_str("<root/><element/>");
            reader.config_mut().expand_empty_elements = true;

            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text(QName("root")).unwrap(),
                BytesText::from_escaped("")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event().unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event().unwrap(), Event::Eof);
        }

        #[test]
        fn after_expanded_empty() {
            let mut reader = Reader::from_str("<root><tag/>  <a/>hello</root><element/>");
            reader.config_mut().expand_empty_elements = true;
            reader.config_mut().trim_text_start = true;

            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("tag")),
            );
            assert_eq!(
                reader.read_text(QName("root")).unwrap(),
                BytesText::from_escaped("  <a/>hello")
            );
            assert!(reader.config().expand_empty_elements);
            assert!(reader.config().trim_text_start);
            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event().unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event().unwrap(), Event::Eof);
        }

        #[test]
        fn restores_config_on_error() {
            let mut reader = Reader::from_str("<root><a/>hello");
            reader.config_mut().expand_empty_elements = true;

            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            match reader.read_text(QName("root")) {
                Err(Error::IllFormed(e)) => {
                    assert_eq!(e, IllFormedError::MissingEndTag("root".into()))
                }
                other => panic!("Expected MissingEndTag, got {other:?}"),
            }
            assert!(reader.config().expand_empty_elements);

            let mut reader = Reader::from_str("<root><a/></wrong></root>");
            reader.config_mut().expand_empty_elements = true;

            assert_eq!(
                reader.read_event().unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            match reader.read_text(QName("root")) {
                Err(Error::IllFormed(e)) => assert_eq!(
                    e,
                    IllFormedError::MismatchedEndTag {
                        expected: "root".into(),
                        found: "wrong".into(),
                    }
                ),
                other => panic!("Expected MismatchedEndTag, got {other:?}"),
            }
            assert!(reader.config().expand_empty_elements);
        }
    }
}

mod buffered {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn decl() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <?xml version=\"1.0\"?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Decl(BytesDecl::new("1.0", None, None))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn doctype() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <!DOCTYPE dtd>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::DocType(BytesText::new("dtd"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn pi() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <?pi?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::PI(BytesPI::new("pi"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn comment() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <!--comment-->\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Comment(BytesComment::new("comment").unwrap())
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn start() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::new("tag")),
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn end() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                </tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::End(BytesEnd::new("tag")),
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn empty() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <tag/>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("tag")),
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn text() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                text\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Text(BytesText::new("text"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn cdata() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                <![CDATA[cdata]]>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::CData(BytesCData::new("cdata"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    #[test]
    fn dangling_amp() {
        let mut reader = Reader::from_str(
            "\
            <root>\
                &\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().allow_dangling_amp = true;
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Start(BytesStart::from_content("root", 4)),
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Text(BytesText::from_escaped("&"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Event::Empty(BytesStart::new("element"))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
    }

    mod expand_empty_elements {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn nested_empty() {
            let mut reader = Reader::from_str("<root><a/>hello</root><element/>");
            reader.config_mut().expand_empty_elements = true;
            let mut buf = Vec::new();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text_into(QName("root"), &mut buf).unwrap(),
                BytesText::from_escaped("<a/>hello")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
        }

        #[test]
        fn nested_same_name_empty() {
            let mut reader = Reader::from_str("<root><root/>hello<root></root></root><element/>");
            reader.config_mut().expand_empty_elements = true;
            let mut buf = Vec::new();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text_into(QName("root"), &mut buf).unwrap(),
                BytesText::from_escaped("<root/>hello<root></root>")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
        }

        #[test]
        fn multibyte_empty_name() {
            let mut reader = Reader::from_str("<root><é/>a</root>");
            reader.config_mut().expand_empty_elements = true;
            let mut buf = Vec::new();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text_into(QName("root"), &mut buf).unwrap(),
                BytesText::from_escaped("<é/>a")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
        }

        #[test]
        fn small_buffer() {
            let xml = "<root><a/>hello<é/>b</root><element/>";
            let br = std::io::BufReader::with_capacity(2, xml.as_bytes());
            let mut reader = Reader::from_reader(br);
            reader.config_mut().expand_empty_elements = true;
            let mut buf = Vec::new();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text_into(QName("root"), &mut buf).unwrap(),
                BytesText::from_escaped("<a/>hello<é/>b")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
        }

        #[test]
        fn self_closed_root() {
            let mut reader = Reader::from_str("<root/><element/>");
            reader.config_mut().expand_empty_elements = true;
            let mut buf = Vec::new();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_text_into(QName("root"), &mut buf).unwrap(),
                BytesText::from_escaped("")
            );
            assert!(reader.config().expand_empty_elements);
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
        }

        #[test]
        fn after_expanded_empty() {
            let mut reader = Reader::from_str("<root><tag/>  <a/>hello</root><element/>");
            reader.config_mut().expand_empty_elements = true;
            reader.config_mut().trim_text_start = true;
            let mut buf = Vec::new();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("tag")),
            );
            assert_eq!(
                reader.read_text_into(QName("root"), &mut buf).unwrap(),
                BytesText::from_escaped("  <a/>hello")
            );
            assert!(reader.config().expand_empty_elements);
            assert!(reader.config().trim_text_start);
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("element"))
            );
            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::End(BytesEnd::new("element"))
            );
            assert_eq!(reader.read_event_into(&mut buf).unwrap(), Event::Eof);
        }

        #[test]
        fn restores_config_on_error() {
            let mut reader = Reader::from_str("<root><a/>hello");
            reader.config_mut().expand_empty_elements = true;
            let mut buf = Vec::new();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            match reader.read_text_into(QName("root"), &mut buf) {
                Err(Error::IllFormed(e)) => {
                    assert_eq!(e, IllFormedError::MissingEndTag("root".into()))
                }
                other => panic!("Expected MissingEndTag, got {other:?}"),
            }
            assert!(reader.config().expand_empty_elements);

            let mut reader = Reader::from_str("<root><a/></wrong></root>");
            reader.config_mut().expand_empty_elements = true;
            buf.clear();

            assert_eq!(
                reader.read_event_into(&mut buf).unwrap(),
                Event::Start(BytesStart::new("root")),
            );
            match reader.read_text_into(QName("root"), &mut buf) {
                Err(Error::IllFormed(e)) => assert_eq!(
                    e,
                    IllFormedError::MismatchedEndTag {
                        expected: "root".into(),
                        found: "wrong".into(),
                    }
                ),
                other => panic!("Expected MismatchedEndTag, got {other:?}"),
            }
            assert!(reader.config().expand_empty_elements);
        }
    }
}
