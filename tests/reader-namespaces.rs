use pretty_assertions::assert_eq;
use quick_xml::errors::{Error, IllFormedError};
use quick_xml::events::Event::*;
use quick_xml::events::attributes::Attribute;
use quick_xml::events::{
    BytesCData, BytesComment, BytesDecl, BytesEnd, BytesPI, BytesRef, BytesStart, BytesText,
};
use quick_xml::name::ResolveResult::*;
use quick_xml::name::{Namespace, NamespaceError, PrefixDeclaration, QName};
use quick_xml::reader::NsReader;
use std::borrow::Cow;

#[test]
fn namespace() {
    let mut r = NsReader::from_str("<a xmlns:myns='www1'><myns:b>in namespace!</myns:b></a>");

    // <a>
    match r.read_resolved_event() {
        Ok((ns, Start(_))) => assert_eq!(ns, Unbound),
        e => panic!(
            "expecting outer start element with no namespace, got {:?}",
            e
        ),
    }
    let it1 = r.resolver().bindings();
    let it2 = it1.clone();
    assert_eq!(it1.size_hint(), (0, Some(1)));
    assert_eq!(
        it1.collect::<Vec<_>>(),
        vec![(PrefixDeclaration::Named("myns"), Namespace("www1"))]
    );

    assert_eq!(it2.size_hint(), (0, Some(1)));
    assert_eq!(
        it2.collect::<Vec<_>>(),
        vec![(PrefixDeclaration::Named("myns"), Namespace("www1"))]
    );

    // <b>
    match r.read_resolved_event() {
        Ok((ns, Start(_))) => assert_eq!(ns, Bound(Namespace("www1"))),
        e => panic!(
            "expecting inner start element with to resolve to 'www1', got {:?}",
            e
        ),
    }
    let it = r.resolver().bindings();
    assert_eq!(it.size_hint(), (0, Some(1)));
    assert_eq!(
        it.collect::<Vec<_>>(),
        vec![(PrefixDeclaration::Named("myns"), Namespace("www1"))]
    );

    // "in namespace!"
    match r.read_resolved_event() {
        Ok((ns, Text(_))) => assert_eq!(ns, Unbound),
        e => panic!("expecting text content with no namespace, got {:?}", e),
    }
    let it = r.resolver().bindings();
    assert_eq!(it.size_hint(), (0, Some(1)));
    assert_eq!(
        it.collect::<Vec<_>>(),
        vec![(PrefixDeclaration::Named("myns"), Namespace("www1"))]
    );

    // </b>
    match r.read_resolved_event() {
        Ok((ns, End(_))) => assert_eq!(ns, Bound(Namespace("www1"))),
        e => panic!(
            "expecting inner end element with to resolve to 'www1', got {:?}",
            e
        ),
    }
    let it = r.resolver().bindings();
    assert_eq!(it.size_hint(), (0, Some(1)));
    assert_eq!(
        it.collect::<Vec<_>>(),
        vec![(PrefixDeclaration::Named("myns"), Namespace("www1"))]
    );

    // </a>
    match r.read_resolved_event() {
        Ok((ns, End(_))) => assert_eq!(ns, Unbound),
        e => panic!("expecting outer end element with no namespace, got {:?}", e),
    }
    let it = r.resolver().bindings();
    assert_eq!(it.size_hint(), (0, Some(1)));
    assert_eq!(
        it.collect::<Vec<_>>(),
        vec![(PrefixDeclaration::Named("myns"), Namespace("www1"))]
    );
}

mod default_namespace {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn event_empty() {
        let mut r = NsReader::from_str("<a attr='val' xmlns='ns' />");

        let e = match r.read_resolved_event() {
            Ok((ns, Empty(e))) => {
                assert_eq!(ns, Bound(Namespace("ns")));
                e
            }
            e => panic!("Expecting Empty event, got {:?}", e),
        };

        let mut attrs = e
            .attributes()
            .map(|ar| ar.expect("Expecting attribute parsing to succeed."))
            // we don't care about xmlns attributes for this test
            .filter(|kv| kv.key.as_namespace_binding().is_none())
            .map(|Attribute { key: name, value }| {
                let (opt_ns, local_name) = r.resolver().resolve_attribute(name);
                (opt_ns, local_name.into_inner(), value)
            });
        assert_eq!(attrs.next(), Some((Unbound, "attr", Cow::Borrowed("val"))));
        assert_eq!(attrs.next(), None);

        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(1)));
        assert_eq!(
            it.collect::<Vec<_>>(),
            vec![(PrefixDeclaration::Default, Namespace("ns"))]
        );
    }

    #[test]
    fn event_start_end() {
        let mut r = NsReader::from_str(r#"<a ><b xmlns="www1"></b></a>"#);

        // <a>
        match r.read_resolved_event() {
            Ok((ns, Start(_))) => assert_eq!(ns, Unbound),
            e => panic!(
                "expecting outer start element with no namespace, got {:?}",
                e
            ),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(0)));
        assert_eq!(it.collect::<Vec<_>>(), vec![]);

        // <b>
        match r.read_resolved_event() {
            Ok((ns, Start(_))) => assert_eq!(ns, Bound(Namespace("www1"))),
            e => panic!(
                "expecting inner start element with to resolve to 'www1', got {:?}",
                e
            ),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(1)));
        assert_eq!(
            it.collect::<Vec<_>>(),
            vec![(PrefixDeclaration::Default, Namespace("www1"))]
        );

        // </b>
        match r.read_resolved_event() {
            Ok((ns, End(_))) => assert_eq!(ns, Bound(Namespace("www1"))),
            e => panic!(
                "expecting inner end element with to resolve to 'www1', got {:?}",
                e
            ),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(1)));
        assert_eq!(
            it.collect::<Vec<_>>(),
            vec![(PrefixDeclaration::Default, Namespace("www1"))]
        );

        // </a> very important: a should not be in any namespace. The default namespace only applies to
        // the sub-document it is defined on.
        match r.read_resolved_event() {
            Ok((ns, End(_))) => assert_eq!(ns, Unbound),
            e => panic!("expecting outer end element with no namespace, got {:?}", e),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(0)));
        assert_eq!(it.collect::<Vec<_>>(), vec![]);
    }

    #[test]
    fn reset() {
        let mut r = NsReader::from_str(r#"<a xmlns="www1"><b xmlns=""></b></a>"#);

        // <a>
        match r.read_resolved_event() {
            Ok((ns, Start(_))) => assert_eq!(ns, Bound(Namespace("www1"))),
            e => panic!(
                "expecting outer start element with to resolve to 'www1', got {:?}",
                e
            ),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(1)));
        assert_eq!(
            it.collect::<Vec<_>>(),
            vec![(PrefixDeclaration::Default, Namespace("www1"))]
        );

        // <b>
        match r.read_resolved_event() {
            Ok((ns, Start(_))) => assert_eq!(ns, Unbound),
            e => panic!(
                "expecting inner start element with no namespace, got {:?}",
                e
            ),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(2)));
        assert_eq!(it.collect::<Vec<_>>(), vec![]);

        // </b>
        match r.read_resolved_event() {
            Ok((ns, End(_))) => assert_eq!(ns, Unbound),
            e => panic!("expecting inner end element with no namespace, got {:?}", e),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(2)));
        assert_eq!(it.collect::<Vec<_>>(), vec![]);

        // </a>
        match r.read_resolved_event() {
            Ok((ns, End(_))) => assert_eq!(ns, Bound(Namespace("www1"))),
            e => panic!(
                "expecting outer end element with to resolve to 'www1', got {:?}",
                e
            ),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(1)));
        assert_eq!(
            it.collect::<Vec<_>>(),
            vec![(PrefixDeclaration::Default, Namespace("www1"))]
        );
    }

    #[test]
    fn shadowing_empty() {
        let src = "<e xmlns='urn:example:o'><e att1='a' xmlns='urn:example:i' /></e>";

        let mut r = NsReader::from_str(src);

        // <outer xmlns='urn:example:o'>
        {
            match r.read_resolved_event() {
                Ok((ns, Start(e))) => {
                    assert_eq!(ns, Bound(Namespace("urn:example:o")));
                    assert_eq!(e.name(), QName("e"));
                }
                e => panic!("Expected Start event (<outer>), got {:?}", e),
            }

            let it = r.resolver().bindings();
            assert_eq!(it.size_hint(), (0, Some(1)));
            assert_eq!(
                it.collect::<Vec<_>>(),
                vec![(PrefixDeclaration::Default, Namespace("urn:example:o"))]
            );
        }

        // <inner att1='a' xmlns='urn:example:i' />
        {
            let e = match r.read_resolved_event() {
                Ok((ns, Empty(e))) => {
                    assert_eq!(ns, Bound(Namespace("urn:example:i")));
                    assert_eq!(e.name(), QName("e"));
                    e
                }
                e => panic!("Expecting Empty event, got {:?}", e),
            };

            let mut attrs = e
                .attributes()
                .map(|ar| ar.expect("Expecting attribute parsing to succeed."))
                // we don't care about xmlns attributes for this test
                .filter(|kv| kv.key.as_namespace_binding().is_none())
                .map(|Attribute { key: name, value }| {
                    let (opt_ns, local_name) = r.resolver().resolve_attribute(name);
                    (opt_ns, local_name.into_inner(), value)
                });
            // the attribute should _not_ have a namespace name. The default namespace does not
            // apply to attributes.
            assert_eq!(attrs.next(), Some((Unbound, "att1", Cow::Borrowed("a"))));
            assert_eq!(attrs.next(), None);

            let it = r.resolver().bindings();
            assert_eq!(it.size_hint(), (0, Some(2)));
            assert_eq!(
                it.collect::<Vec<_>>(),
                vec![(PrefixDeclaration::Default, Namespace("urn:example:i")),]
            );
        }

        // </outer>
        match r.read_resolved_event() {
            Ok((ns, End(e))) => {
                assert_eq!(ns, Bound(Namespace("urn:example:o")));
                assert_eq!(e.name(), QName("e"));
            }
            e => panic!("Expected End event (<outer>), got {:?}", e),
        }
        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(1)));
        assert_eq!(
            it.collect::<Vec<_>>(),
            vec![(PrefixDeclaration::Default, Namespace("urn:example:o"))]
        );
    }

    #[test]
    fn shadowing_expanded() {
        let src = "<e xmlns='urn:example:o'><e att1='a' xmlns='urn:example:i' /></e>";

        let mut r = NsReader::from_str(src);
        r.config_mut().expand_empty_elements = true;

        // <outer xmlns='urn:example:o'>
        {
            match r.read_resolved_event() {
                Ok((ns, Start(e))) => {
                    assert_eq!(ns, Bound(Namespace("urn:example:o")));
                    assert_eq!(e.name(), QName("e"));
                }
                e => panic!("Expected Start event (<outer>), got {:?}", e),
            }
        }

        // <inner att1='a' xmlns='urn:example:i' />
        {
            let e = match r.read_resolved_event() {
                Ok((ns, Start(e))) => {
                    assert_eq!(ns, Bound(Namespace("urn:example:i")));
                    assert_eq!(e.name(), QName("e"));
                    e
                }
                e => panic!("Expecting Start event (<inner>), got {:?}", e),
            };
            let mut attrs = e
                .attributes()
                .map(|ar| ar.expect("Expecting attribute parsing to succeed."))
                // we don't care about xmlns attributes for this test
                .filter(|kv| kv.key.as_namespace_binding().is_none())
                .map(|Attribute { key: name, value }| {
                    let (opt_ns, local_name) = r.resolver().resolve_attribute(name);
                    (opt_ns, local_name.into_inner(), value)
                });
            // the attribute should _not_ have a namespace name. The default namespace does not
            // apply to attributes.
            assert_eq!(attrs.next(), Some((Unbound, "att1", Cow::Borrowed("a"))));
            assert_eq!(attrs.next(), None);
        }

        // virtual </inner>
        match r.read_resolved_event() {
            Ok((ns, End(e))) => {
                assert_eq!(ns, Bound(Namespace("urn:example:i")));
                assert_eq!(e.name(), QName("e"));
            }
            e => panic!("Expected End event (</inner>), got {:?}", e),
        }
        // </outer>
        match r.read_resolved_event() {
            Ok((ns, End(e))) => {
                assert_eq!(ns, Bound(Namespace("urn:example:o")));
                assert_eq!(e.name(), QName("e"));
            }
            e => panic!("Expected End event (</outer>), got {:?}", e),
        }
    }
}

/// Single empty element with qualified attributes.
/// Empty element expansion: disabled
/// The code path for namespace handling is slightly different for `Empty` vs. `Start+End`.
#[test]
fn attributes_empty_ns() {
    let src = "<a att1='a' r:att2='b' xmlns:r='urn:example:r' />";

    let mut r = NsReader::from_str(src);

    let e = match r.read_resolved_event() {
        Ok((Unbound, Empty(e))) => e,
        e => panic!("Expecting Empty event, got {:?}", e),
    };

    let mut attrs = e
        .attributes()
        .map(|ar| ar.expect("Expecting attribute parsing to succeed."))
        // we don't care about xmlns attributes for this test
        .filter(|kv| kv.key.as_namespace_binding().is_none())
        .map(|Attribute { key: name, value }| {
            let (opt_ns, local_name) = r.resolver().resolve_attribute(name);
            (opt_ns, local_name.into_inner(), value)
        });
    assert_eq!(attrs.next(), Some((Unbound, "att1", Cow::Borrowed("a"))));
    assert_eq!(
        attrs.next(),
        Some((
            Bound(Namespace("urn:example:r")),
            "att2",
            Cow::Borrowed("b")
        ))
    );
    assert_eq!(attrs.next(), None);

    let it = r.resolver().bindings();
    assert_eq!(it.size_hint(), (0, Some(1)));
    assert_eq!(
        it.collect::<Vec<_>>(),
        vec![(PrefixDeclaration::Named("r"), Namespace("urn:example:r"))]
    );
}

/// Single empty element with qualified attributes.
/// Empty element expansion: enabled
/// The code path for namespace handling is slightly different for `Empty` vs. `Start+End`.
#[test]
fn attributes_empty_ns_expanded() {
    let src = "<a att1='a' r:att2='b' xmlns:r='urn:example:r' />";

    let mut r = NsReader::from_str(src);
    r.config_mut().expand_empty_elements = true;
    {
        let e = match r.read_resolved_event() {
            Ok((Unbound, Start(e))) => e,
            e => panic!("Expecting Start event, got {:?}", e),
        };

        let mut attrs = e
            .attributes()
            .map(|ar| ar.expect("Expecting attribute parsing to succeed."))
            // we don't care about xmlns attributes for this test
            .filter(|kv| kv.key.as_namespace_binding().is_none())
            .map(|Attribute { key: name, value }| {
                let (opt_ns, local_name) = r.resolver().resolve_attribute(name);
                (opt_ns, local_name.into_inner(), value)
            });
        assert_eq!(attrs.next(), Some((Unbound, "att1", Cow::Borrowed("a"))));
        assert_eq!(
            attrs.next(),
            Some((
                Bound(Namespace("urn:example:r")),
                "att2",
                Cow::Borrowed("b")
            ))
        );
        assert_eq!(attrs.next(), None);

        let it = r.resolver().bindings();
        assert_eq!(it.size_hint(), (0, Some(1)));
        assert_eq!(
            it.collect::<Vec<_>>(),
            vec![(PrefixDeclaration::Named("r"), Namespace("urn:example:r"))]
        );
    }

    match r.read_resolved_event() {
        Ok((Unbound, End(e))) => assert_eq!(e.name(), QName("a")),
        e => panic!("Expecting End event, got {:?}", e),
    }
}

/// Although the XML specification [recommends against] the use of names where
/// the local name portion begins with the letters "xml" (case insensitive),
/// it also specifies, that processors *MUST NOT* treat them as fatal errors.
/// That means, that processing should continue -- in our case we should read
/// an XML event and user should be able to check constraints later if he/she wish.
///
/// [recommends against]: https://www.w3.org/TR/xml-names11/#xmlReserved
#[test]
fn reserved_name() {
    // Name "xmlns-something" is reserved according to spec, because started with "xml"
    let mut r =
        NsReader::from_str(r#"<a xmlns-something="reserved attribute name" xmlns="www1"/>"#);

    // <a />
    match r.read_resolved_event() {
        Ok((ns, Empty(_))) => assert_eq!(ns, Bound(Namespace("www1"))),
        e => panic!(
            "Expected empty element bound to namespace 'www1', got {:?}",
            e
        ),
    }
}

/// A namespace error is not fatal, reading can be continued after it. An empty element
/// has no content, so the namespace declarations of a rejected one should not be visible
/// to the elements that follow it.
#[test]
fn rejected_empty_element_does_not_leak_its_namespaces() {
    let mut r = NsReader::from_str(r#"<root><a xmlns:p="urn:a" xmlns:p="urn:b"/><p:b/></root>"#);

    // <root>
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Unbound, Start(BytesStart::new("root")))
    );

    // <a/> declares the prefix `p` twice, which is not well-formed
    match r.read_resolved_event() {
        Err(Error::Namespace(cause)) => {
            assert_eq!(cause, NamespaceError::DuplicateBinding("p".to_string()))
        }
        e => panic!("Expected a duplicated binding of 'p', got {:?}", e),
    }

    // <p:b/> is a sibling of <a/>, so `p` is not declared for it
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Unknown("p".to_string()), Empty(BytesStart::new("p:b")))
    );

    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Unbound, End(BytesEnd::new("root")))
    );
    assert_eq!(r.read_resolved_event().unwrap(), (Unbound, Eof));
}

/// A start tag keeps the scope that its end tag closes even when its declarations were
/// rejected, otherwise the end tag would close the scope of the parent element.
#[test]
fn rejected_start_element_keeps_the_scope_of_its_parent() {
    let mut r = NsReader::from_str(
        r#"<root xmlns:q="urn:q"><a xmlns:p="urn:a" xmlns:p="urn:b"></a><q:c/></root>"#,
    );

    // <root>
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (
            Unbound,
            Start(BytesStart::from_content("root xmlns:q=\"urn:q\"", 4))
        )
    );

    // <a> declares the prefix `p` twice, which is not well-formed
    match r.read_resolved_event() {
        Err(Error::Namespace(cause)) => {
            assert_eq!(cause, NamespaceError::DuplicateBinding("p".to_string()))
        }
        e => panic!("Expected a duplicated binding of 'p', got {:?}", e),
    }

    // </a>
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Unbound, End(BytesEnd::new("a")))
    );

    // `q` is declared on <root>, so it is still in scope here
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Bound(Namespace("urn:q")), Empty(BytesStart::new("q:c")))
    );

    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Unbound, End(BytesEnd::new("root")))
    );
    assert_eq!(r.read_resolved_event().unwrap(), (Unbound, Eof));
}

/// A mismatched end tag closes the innermost open element, so the namespace declarations
/// of that element should not be visible to the elements that follow it.
#[test]
fn mismatched_end_tag_closes_the_scope() {
    let mut r = NsReader::from_str(r#"<root xmlns="urn:root"><a xmlns="urn:a"></b><c/></root>"#);

    // <root>
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (
            Bound(Namespace("urn:root")),
            Start(BytesStart::from_content(r#"root xmlns="urn:root""#, 4))
        )
    );

    // <a>
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (
            Bound(Namespace("urn:a")),
            Start(BytesStart::from_content(r#"a xmlns="urn:a""#, 1))
        )
    );

    // </b>
    match r.read_resolved_event() {
        Err(Error::IllFormed(cause)) => assert_eq!(
            cause,
            IllFormedError::MismatchedEndTag {
                expected: "a".to_string(),
                found: "b".to_string(),
            }
        ),
        e => panic!("Expected a mismatched end tag, got {:?}", e),
    }

    // <c/> is a sibling of <a>
    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Bound(Namespace("urn:root")), Empty(BytesStart::new("c")))
    );

    assert_eq!(
        r.read_resolved_event().unwrap(),
        (Bound(Namespace("urn:root")), End(BytesEnd::new("root")))
    );
    assert_eq!(r.read_resolved_event().unwrap(), (Unbound, Eof));
}

mod read_to_end {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn decl() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?xml version=\"1.0\"?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Decl(BytesDecl::new("1.0", None, None))
        );
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            45..65 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn doctype() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!DOCTYPE dtd>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(reader.read_event().unwrap(), DocType(BytesText::new("dtd")));
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            38..58 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn pi() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?pi?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(reader.read_event().unwrap(), PI(BytesPI::new("pi")));
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            30..50 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn comment() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!--comment-->\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Comment(BytesComment::new("comment").unwrap())
        );
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            38..58 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn start() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Bound(Namespace("namespace")), Start(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            29..49 // <root/><root></root>
        );
        // NOTE: due to unbalanced XML namespace still not closed
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Empty(BytesStart::new("element"))
            )
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn end() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                </tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Bound(Namespace("namespace")), End(BytesEnd::new("tag")),)
        );
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            30..50 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn empty() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag/>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Bound(Namespace("namespace")), Empty(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            30..50 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn text() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                text\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(reader.read_event().unwrap(), Text(BytesText::new("text")));
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            28..48 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn cdata() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <![CDATA[cdata]]>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            CData(BytesCData::new("cdata"))
        );
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            41..61 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn general_ref() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                &entity;\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            GeneralRef(BytesRef::new("entity"))
        );
        assert_eq!(
            reader.read_to_end(QName("root")).unwrap(),
            32..52 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }
}

mod read_to_end_into {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn decl() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?xml version=\"1.0\"?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(buf).unwrap(),
            Decl(BytesDecl::new("1.0", None, None))
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            45..65 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn doctype() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!DOCTYPE dtd>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(buf).unwrap(),
            DocType(BytesText::new("dtd"))
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            38..58 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn pi() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?pi?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), PI(BytesPI::new("pi")));
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            30..50 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn comment() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!--comment-->\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(buf).unwrap(),
            Comment(BytesComment::new("comment").unwrap())
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            38..58 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn start() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        reader.config_mut().check_end_names = false;
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Bound(Namespace("namespace")), Start(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            29..49 // <root/><root></root><root></root>
        );
        // NOTE: due to unbalanced XML namespace still not closed
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Empty(BytesStart::new("element"))
            )
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn end() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                </tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Bound(Namespace("namespace")), End(BytesEnd::new("tag")),)
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            30..50 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn empty() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag/>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Bound(Namespace("namespace")), Empty(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            30..50 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn text() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                text\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(buf).unwrap(),
            Text(BytesText::new("text"))
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            28..48 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn cdata() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <![CDATA[cdata]]>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(buf).unwrap(),
            CData(BytesCData::new("cdata"))
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            41..61 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }

    #[test]
    fn general_ref() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                &entity;\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let buf = &mut Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(buf).unwrap(),
            GeneralRef(BytesRef::new("entity"))
        );
        assert_eq!(
            reader.read_to_end_into(QName("root"), buf).unwrap(),
            32..52 // <root/><root></root>
        );
        assert_eq!(
            reader.read_resolved_event_into(buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(buf).unwrap(), Eof);
    }
}

mod read_text {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn decl() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?xml version=\"1.0\"?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Decl(BytesDecl::new("1.0", None, None))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn doctype() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!DOCTYPE dtd>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(reader.read_event().unwrap(), DocType(BytesText::new("dtd")));
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn pi() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?pi?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(reader.read_event().unwrap(), PI(BytesPI::new("pi")));
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn comment() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!--comment-->\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            Comment(BytesComment::new("comment").unwrap())
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn start() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Bound(Namespace("namespace")), Start(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        // NOTE: due to unbalanced XML namespace still not closed
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Empty(BytesStart::new("element"))
            )
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn end() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                </tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        reader.config_mut().allow_unmatched_ends = true;
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Bound(Namespace("namespace")), End(BytesEnd::new("tag")),)
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn empty() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag/>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Bound(Namespace("namespace")), Empty(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn text() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                text\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(reader.read_event().unwrap(), Text(BytesText::new("text")));
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn cdata() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <![CDATA[cdata]]>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            CData(BytesCData::new("cdata"))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }

    #[test]
    fn general_ref() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                &entity;\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event().unwrap(),
            GeneralRef(BytesRef::new("entity"))
        );
        assert_eq!(
            reader.read_text(QName("root")).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event().unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event().unwrap(), Eof);
    }
}

mod read_text_into {
    use super::*;
    use pretty_assertions::assert_eq;

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn decl() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?xml version=\"1.0\"?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Decl(BytesDecl::new("1.0", None, None))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    /// Yes, this test contains invalid XML but since we can parse it, we check
    /// that it does not break our parser
    #[test]
    fn doctype() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!DOCTYPE dtd>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            DocType(BytesText::new("dtd"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn pi() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <?pi?>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            PI(BytesPI::new("pi"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn comment() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <!--comment-->\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Comment(BytesComment::new("comment").unwrap())
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn start() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        reader.config_mut().check_end_names = false;
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Bound(Namespace("namespace")), Start(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        // NOTE: due to unbalanced XML namespace still not closed
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Empty(BytesStart::new("element"))
            )
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn end() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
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
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Bound(Namespace("namespace")), End(BytesEnd::new("tag")),)
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn empty() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <tag/>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Bound(Namespace("namespace")), Empty(BytesStart::new("tag")),)
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn text() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                text\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            Text(BytesText::new("text"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn cdata() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                <![CDATA[cdata]]>\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            CData(BytesCData::new("cdata"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }

    #[test]
    fn general_ref() {
        let mut reader = NsReader::from_str(
            "\
            <root xmlns='namespace'>\
                &entity;\
                <root/>\
                <root></root>\
            </root>\
            <element/>",
        );
        let mut buf = Vec::new();
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (
                Bound(Namespace("namespace")),
                Start(BytesStart::from_content("root xmlns='namespace'", 4)),
            )
        );
        assert_eq!(
            reader.read_event_into(&mut buf).unwrap(),
            GeneralRef(BytesRef::new("entity"))
        );
        assert_eq!(
            reader.read_text_into(QName("root"), &mut buf).unwrap(),
            BytesText::from_escaped("<root/><root></root>")
        );
        assert_eq!(
            reader.read_resolved_event_into(&mut buf).unwrap(),
            (Unbound, Empty(BytesStart::new("element")))
        );
        assert_eq!(reader.read_event_into(&mut buf).unwrap(), Eof);
    }
}

mod namespace_handling_version_dependent {
    use pretty_assertions::assert_eq;
    use quick_xml::events::Event;
    use quick_xml::name::{Namespace, NamespaceError, NamespaceResolver, QName, ResolveResult};
    use quick_xml::{Error, NsReader};

    const IMPLICIT_10: &str = "<root xmlns:p='urn:p'><child xmlns:p=''/></root>";
    const EXPLICIT_10: &str =
        "<?xml version='1.0'?><root xmlns:p='urn:p'><child xmlns:p=''/></root>";
    const XML_11: &str =
        "<?xml version='1.1'?><root xmlns:p='urn:p'><child xmlns:p=''/><p:child/></root>";

    fn assert_xml_10_error(error: Error, resolver: &NamespaceResolver) {
        match error {
            Error::Namespace(error) => assert_eq!(
                error,
                NamespaceError::EmptyNamespaceForPrefix("p".to_string())
            ),
            error => panic!("Expected a namespace error, got {error:?}"),
        }
        assert_eq!(
            resolver.resolve_element(QName("p:element")).0,
            ResolveResult::Bound(Namespace("urn:p"))
        );
    }

    fn assert_prefix_removed(resolver: &NamespaceResolver) {
        assert_eq!(
            resolver.resolve_element(QName("p:x")).0,
            ResolveResult::Unknown("p".to_string())
        );
    }

    fn assert_prefix_restored(resolver: &NamespaceResolver) {
        assert_eq!(
            resolver.resolve_element(QName("p:child")).0,
            ResolveResult::Bound(Namespace("urn:p"))
        );
    }

    #[test]
    fn borrowed() {
        // With no declaration, XML 1.0 rejects the prefix undeclaration.
        let mut reader = NsReader::from_str(IMPLICIT_10);
        assert!(matches!(reader.read_event().unwrap(), Event::Start(_)));
        let error = reader.read_event().unwrap_err();
        assert_xml_10_error(error, reader.resolver());

        // An explicit XML 1.0 declaration applies the same rule.
        let mut reader = NsReader::from_str(EXPLICIT_10);
        assert!(matches!(reader.read_event().unwrap(), Event::Decl(_)));
        assert!(matches!(reader.read_event().unwrap(), Event::Start(_)));
        let error = reader.read_event().unwrap_err();
        assert_xml_10_error(error, reader.resolver());

        // XML 1.1 removes the prefix in the child scope and restores it afterward.
        let mut reader = NsReader::from_str(XML_11);
        assert!(matches!(reader.read_event().unwrap(), Event::Decl(_)));
        assert!(matches!(reader.read_event().unwrap(), Event::Start(_)));
        assert!(matches!(reader.read_event().unwrap(), Event::Empty(_)));
        assert_prefix_removed(reader.resolver());
        assert!(matches!(reader.read_event().unwrap(), Event::Empty(_)));
        assert_prefix_restored(reader.resolver());
    }

    #[test]
    fn buffered() {
        // With no declaration, XML 1.0 rejects the prefix undeclaration.
        let mut reader = NsReader::from_reader(std::io::BufReader::new(IMPLICIT_10.as_bytes()));
        assert!(matches!(
            reader.read_event_into(&mut Vec::new()).unwrap(),
            Event::Start(_)
        ));
        let error = reader.read_event_into(&mut Vec::new()).unwrap_err();
        assert_xml_10_error(error, reader.resolver());

        // An explicit XML 1.0 declaration applies the same rule.
        let mut reader = NsReader::from_reader(std::io::BufReader::new(EXPLICIT_10.as_bytes()));
        assert!(matches!(
            reader.read_event_into(&mut Vec::new()).unwrap(),
            Event::Decl(_)
        ));
        assert!(matches!(
            reader.read_event_into(&mut Vec::new()).unwrap(),
            Event::Start(_)
        ));
        let error = reader.read_event_into(&mut Vec::new()).unwrap_err();
        assert_xml_10_error(error, reader.resolver());

        // XML 1.1 removes the prefix in the child scope and restores it afterward.
        let mut reader = NsReader::from_reader(std::io::BufReader::new(XML_11.as_bytes()));
        assert!(matches!(
            reader.read_event_into(&mut Vec::new()).unwrap(),
            Event::Decl(_)
        ));
        assert!(matches!(
            reader.read_event_into(&mut Vec::new()).unwrap(),
            Event::Start(_)
        ));
        assert!(matches!(
            reader.read_event_into(&mut Vec::new()).unwrap(),
            Event::Empty(_)
        ));
        assert_prefix_removed(reader.resolver());
        assert!(matches!(
            reader.read_event_into(&mut Vec::new()).unwrap(),
            Event::Empty(_)
        ));
        assert_prefix_restored(reader.resolver());
    }

    #[cfg(feature = "async-tokio")]
    #[tokio::test]
    async fn asynchronous() {
        // With no declaration, XML 1.0 rejects the prefix undeclaration.
        let mut reader = NsReader::from_reader(tokio::io::BufReader::new(IMPLICIT_10.as_bytes()));
        assert!(matches!(
            reader.read_event_into_async(&mut Vec::new()).await.unwrap(),
            Event::Start(_)
        ));
        let error = reader
            .read_event_into_async(&mut Vec::new())
            .await
            .unwrap_err();
        assert_xml_10_error(error, reader.resolver());

        // An explicit XML 1.0 declaration applies the same rule.
        let mut reader = NsReader::from_reader(tokio::io::BufReader::new(EXPLICIT_10.as_bytes()));
        assert!(matches!(
            reader.read_event_into_async(&mut Vec::new()).await.unwrap(),
            Event::Decl(_)
        ));
        assert!(matches!(
            reader.read_event_into_async(&mut Vec::new()).await.unwrap(),
            Event::Start(_)
        ));
        let error = reader
            .read_event_into_async(&mut Vec::new())
            .await
            .unwrap_err();
        assert_xml_10_error(error, reader.resolver());

        // XML 1.1 removes the prefix in the child scope and restores it afterward.
        let mut reader = NsReader::from_reader(tokio::io::BufReader::new(XML_11.as_bytes()));
        assert!(matches!(
            reader.read_event_into_async(&mut Vec::new()).await.unwrap(),
            Event::Decl(_)
        ));
        assert!(matches!(
            reader.read_event_into_async(&mut Vec::new()).await.unwrap(),
            Event::Start(_)
        ));
        assert!(matches!(
            reader.read_event_into_async(&mut Vec::new()).await.unwrap(),
            Event::Empty(_)
        ));
        assert_prefix_removed(reader.resolver());
        assert!(matches!(
            reader.read_event_into_async(&mut Vec::new()).await.unwrap(),
            Event::Empty(_)
        ));
        assert_prefix_restored(reader.resolver());
    }
}

#[test]
fn duplicated_expanded_attribute_name_is_rejected() {
    let expected = |error: Error| {
        matches!(
            error,
            Error::Namespace(NamespaceError::DuplicateExpandedAttribute(name))
                if name == "{urn:x}id"
        )
    };
    for xml in [
        r#"<e xmlns:a="urn:x" xmlns:b="urn:x" a:id="1" b:id="2"/>"#,
        r#"<e a:id="1" b:id="2" xmlns:a="urn:x" xmlns:b="urn:x"/>"#,
        // Namespace names are compared after normalization
        r#"<e xmlns:a="urn:x" xmlns:b="urn&#58;x" a:id="1" b:id="2"/>"#,
    ] {
        let mut reader = NsReader::from_str(xml);
        assert!(expected(reader.read_resolved_event().unwrap_err()));
    }

    let mut reader = NsReader::from_str(
        r#"<root xmlns:a="urn:x" xmlns:b="urn:x"><e a:id="1" b:id="2"/></root>"#,
    );
    assert!(matches!(reader.read_resolved_event().unwrap().1, Start(_)));
    assert!(expected(reader.read_resolved_event().unwrap_err()));

    let mut reader = NsReader::from_str(
        r#"<e xmlns:a="urn:x" xmlns:b="urn:y" a:id="1" b:id="2" a:name="n" id="3"/>"#,
    );
    assert!(matches!(reader.read_resolved_event().unwrap().1, Empty(_)));
    assert!(matches!(reader.read_resolved_event().unwrap().1, Eof));
}
