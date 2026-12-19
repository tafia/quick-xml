//! Tests for ensure behavior of `xsi:nil` handling.
//!
//! We want to threat element with `xsi:nil="true"` as `None` in optional contexts.
use quick_xml::DeError;
use quick_xml::se::to_string;

use serde::{Deserialize, Serialize};

mod serde_helpers;
use serde_helpers::from_str;

#[derive(Debug, Deserialize, PartialEq, Serialize)]
struct Foo {
    elem: String,
}

macro_rules! assert_error_matches {
    ($res: expr, $err: pat) => {
        assert!(
            matches!($res, Err($err)),
            concat!("Expected `", stringify!($err), "`, but got `{:?}`"),
            $res
        );
    };
}

mod top_level_option {
    use super::*;

    mod empty {
        use super::*;

        /// Without `xsi:nil="true"` tags in optional contexts are always considered as having
        /// `Some` value, but because we do not have `tag` element, deserialization failed
        #[test]
        fn none() {
            let xml = r#"<foo/>"#;
            assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
        }

        /// When prefix is not defined, attributes not bound to any namespace (unlike elements),
        /// so just `nil="true"` does not mean that `xsi:nil` is set
        mod no_prefix {
            use super::*;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="true"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="false"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }
        }

        /// Check canonical prefix
        mod xsi {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="true"/>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="false"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }

            /// References in the value of `xsi:nil` are expanded before comparison
            #[test]
            fn true_char_ref() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="&#116;rue"/>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);

                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="&#x31;"/>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            /// `xs:boolean` collapses whitespaces
            #[test]
            fn true_spaces() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil=" true "/>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            /// Normalization of the value follows the declared XML version: `\u{85}`
            /// is turned into a space only in XML 1.1
            #[test]
            fn true_xml11_whitespace() {
                let xml = "<?xml version='1.1'?>\
                    <foo xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance' xsi:nil='\u{85}true'/>";
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);

                let xml = "<?xml version='1.0'?>\
                    <foo xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance' xsi:nil='\u{85}true'/>";
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }
        }

        /// Check other prefix to be sure that we not process only canonical prefixes
        mod ns0 {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="true"/>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="false"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }
        }
    }

    /// We have no place to store attribute of the element, so the behavior must be the same
    /// as without attributes.
    mod with_attr {
        use super::*;

        #[test]
        fn none() {
            let xml = r#"<foo attr="value"/>"#;
            assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
        }

        /// When prefix is not defined, attributes not bound to any namespace (unlike elements),
        /// so just `nil="true"` does not mean that `xsi:nil` is set
        mod no_prefix {
            use super::*;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="true" attr="value"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="false" attr="value"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }
        }

        /// Check canonical prefix
        mod xsi {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="true" attr="value"/>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="false" attr="value"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }
        }

        /// Check other prefix to be sure that we not process only canonical prefixes
        mod ns0 {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="true" attr="value"/>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="false" attr="value"/>"#;
                assert_error_matches!(from_str::<Option<Foo>>(xml), DeError::MissingField("elem"));
            }
        }
    }

    mod with_element {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn none() {
            let xml = r#"<foo><elem>Foo</elem></foo>"#;
            assert_eq!(
                from_str::<Option<Foo>>(xml).unwrap(),
                Some(Foo { elem: "Foo".into() })
            );
        }

        /// When prefix is not defined, attributes not bound to any namespace (unlike elements),
        /// so just `nil="true"` does not mean that `xsi:nil` is set
        mod no_prefix {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="true"><elem>Foo</elem></foo>"#;
                assert_eq!(
                    from_str::<Option<Foo>>(xml).unwrap(),
                    Some(Foo { elem: "Foo".into() })
                );
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="false"><elem>Foo</elem></foo>"#;
                assert_eq!(
                    from_str::<Option<Foo>>(xml).unwrap(),
                    Some(Foo { elem: "Foo".into() })
                );
            }
        }

        /// Check canonical prefix
        mod xsi {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="true"><elem>Foo</elem></foo>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="false"><elem>Foo</elem></foo>"#;
                assert_eq!(
                    from_str::<Option<Foo>>(xml).unwrap(),
                    Some(Foo { elem: "Foo".into() })
                );
            }
        }

        /// Check other prefix to be sure that we not process only canonical prefixes
        mod ns0 {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let xml = r#"<foo xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="true"><elem>Foo</elem></foo>"#;
                assert_eq!(from_str::<Option<Foo>>(xml).unwrap(), None);
            }

            #[test]
            fn false_() {
                let xml = r#"<foo xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="false"><elem>Foo</elem></foo>"#;
                assert_eq!(
                    from_str::<Option<Foo>>(xml).unwrap(),
                    Some(Foo { elem: "Foo".into() })
                );
            }
        }
    }

    /// Namespace binding from nested element must not leak into the parent element
    mod nested_nil {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn unit() {
            assert_eq!(
                from_str::<Option<()>>(
                    "\
                    <value xsi:nil='true'>\
                        <any xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                    </value>\
                    "
                )
                .unwrap(),
                Some(())
            );
        }

        #[test]
        fn string() {
            assert!(matches!(
                from_str::<Option<String>>(
                    "\
                    <value xsi:nil='true'>\
                        <any xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                        text\
                    </value>\
                    "
                )
                .unwrap_err(),
                DeError::MixedContent(x) if x == "any"
            ));
        }
    }
}

mod as_field {
    use super::*;

    /// According to the [specification], `xsi:nil` controls only ability to (not) have nested
    /// elements, but it does not applied to attributes. Due to that we ensure, that attributes
    /// are still can be accessed.
    ///
    /// [specification]: https://www.w3.org/TR/xmlschema11-1/#Instance_Document_Constructions
    #[derive(Debug, Deserialize, PartialEq, Serialize)]
    struct AnyName {
        #[serde(rename = "@attr")]
        attr: Option<String>,

        elem: Option<String>,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Root {
        foo: AnyName,
    }

    #[derive(Debug, Deserialize, PartialEq)]
    struct Bar {
        foo: Option<Foo>,
    }

    macro_rules! check {
        (
            $name:ident,
            $true_xml:literal,
            $false_xml:literal,
            $se_xml:literal,
            $attr:expr,
        ) => {
            mod $name {
                use super::*;
                use pretty_assertions::assert_eq;

                #[test]
                fn true_() {
                    let value = AnyName {
                        attr: $attr,
                        elem: None,
                    };

                    assert_eq!(to_string(&value).unwrap(), $se_xml);
                    assert_eq!(from_str::<AnyName>($true_xml).unwrap(), value);
                }

                #[test]
                fn false_() {
                    let value = AnyName {
                        attr: $attr,
                        elem: None,
                    };

                    assert_eq!(to_string(&value).unwrap(), $se_xml);
                    assert_eq!(from_str::<AnyName>($false_xml).unwrap(), value);
                }
            }
        };
    }

    mod empty {
        use super::*;
        use pretty_assertions::assert_eq;

        /// Without `xsi:nil="true"` tags in optional contexts are always considered as having
        /// `Some` value, but because we do not have `tag` element, deserialization failed
        #[test]
        fn none() {
            let value = AnyName {
                attr: None,
                elem: None,
            };

            assert_eq!(
                to_string(&value).unwrap(),
                r#"<AnyName attr=""><elem/></AnyName>"#
            );
            assert_eq!(
                from_str::<AnyName>("<AnyName/>").unwrap(),
                AnyName {
                    attr: None,
                    elem: None,
                }
            );
        }

        // When prefix is not defined, attributes not bound to any namespace (unlike elements),
        // so just `nil="true"` does not mean that `xsi:nil` is set. But because `AnyName` is empty
        // there anyway nothing inside, so all fields will be set to `None`
        check!(
            no_prefix,
            r#"<AnyName xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="true"/>"#,
            r#"<AnyName xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="false"/>"#,
            r#"<AnyName attr=""><elem/></AnyName>"#,
            None,
        );

        // Check canonical prefix
        check!(
            xsi,
            r#"<AnyName xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="true"/>"#,
            r#"<AnyName xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="false"/>"#,
            r#"<AnyName attr=""><elem/></AnyName>"#,
            None,
        );

        // Check other prefix to be sure that we do not process only canonical prefixes
        check!(
            ns0,
            r#"<AnyName xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="true"/>"#,
            r#"<AnyName xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="false"/>"#,
            r#"<AnyName attr=""><elem/></AnyName>"#,
            None,
        );

        mod nested {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn none() {
                let xml =
                    r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo/></bar>"#;

                assert_error_matches!(from_str::<Bar>(xml), DeError::MissingField("elem"));
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: None,
                            elem: None,
                        },
                    }
                );
            }

            #[test]
            fn true_() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo xsi:nil="true"/></bar>"#;

                assert_eq!(from_str::<Bar>(xml).unwrap(), Bar { foo: None });
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: None,
                            elem: None,
                        },
                    }
                );
            }

            #[test]
            fn false_() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo xsi:nil="false"/></bar>"#;

                assert_error_matches!(from_str::<Bar>(xml), DeError::MissingField("elem"));
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: None,
                            elem: None,
                        },
                    }
                );
            }
        }
    }

    /// We have no place to store attribute of the element, so the behavior must be the same
    /// as without attributes.
    mod with_attr {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn none() {
            let value = AnyName {
                attr: Some("value".into()),
                elem: None,
            };

            assert_eq!(
                to_string(&value).unwrap(),
                r#"<AnyName attr="value"><elem/></AnyName>"#
            );
            assert_eq!(
                from_str::<AnyName>(r#"<AnyName attr="value"/>"#).unwrap(),
                value
            );
        }

        // When prefix is not defined, attributes not bound to any namespace (unlike elements),
        // so just `nil="true"` does not mean that `xsi:nil` is set. But because `AnyName` is empty
        // there anyway nothing inside, so all element fields will be set to `None`
        check!(
            no_prefix,
            r#"<AnyName xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="true" attr="value"/>"#,
            r#"<AnyName xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="false" attr="value"/>"#,
            r#"<AnyName attr="value"><elem/></AnyName>"#,
            Some("value".into()),
        );

        // Check canonical prefix
        check!(
            xsi,
            r#"<AnyName xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="true" attr="value"/>"#,
            r#"<AnyName xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="false" attr="value"/>"#,
            r#"<AnyName attr="value"><elem/></AnyName>"#,
            Some("value".into()),
        );

        // Check other prefix to be sure that we do not process only canonical prefixes
        check!(
            ns0,
            r#"<AnyName xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="true" attr="value"/>"#,
            r#"<AnyName xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="false" attr="value"/>"#,
            r#"<AnyName attr="value"><elem/></AnyName>"#,
            Some("value".into()),
        );

        mod nested {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn none() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo attr="value"/></bar>"#;

                // Without `xsi:nil="true"` <foo> is mapped to `foo` field,
                // but failed to deserialize because of missing required <elem> tag
                assert_error_matches!(from_str::<Bar>(xml), DeError::MissingField("elem"));
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: Some("value".into()),
                            elem: None,
                        },
                    }
                );
            }

            #[test]
            fn true_() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo xsi:nil="true" attr="value"/></bar>"#;

                assert_eq!(from_str::<Bar>(xml).unwrap(), Bar { foo: None });
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: Some("value".into()),
                            elem: None,
                        },
                    }
                );
            }

            #[test]
            fn false_() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo xsi:nil="false" attr="value"/></bar>"#;

                // With `xsi:nil="false"` <foo> is mapped to `foo` field,
                // but failed to deserialize because of missing required <elem> tag
                assert_error_matches!(from_str::<Bar>(xml), DeError::MissingField("elem"));
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: Some("value".into()),
                            elem: None,
                        },
                    }
                );
            }
        }
    }

    mod with_element {
        use super::*;
        use pretty_assertions::assert_eq;

        macro_rules! check {
            (
                $name:ident,

                $de_true_xml:literal,
                $se_true_xml:literal,

                $de_false_xml:literal,
                $se_false_xml:literal,
            ) => {
                mod $name {
                    use super::*;
                    use pretty_assertions::assert_eq;

                    #[test]
                    fn true_() {
                        let value = AnyName {
                            attr: None,
                            // Because `nil=true`, element deserialized as `None`
                            elem: None,
                        };

                        assert_eq!(to_string(&value).unwrap(), $se_true_xml);
                        assert_eq!(from_str::<AnyName>($de_true_xml).unwrap(), value);
                    }

                    #[test]
                    fn false_() {
                        let value = AnyName {
                            attr: None,
                            elem: Some("Foo".into()),
                        };

                        assert_eq!(to_string(&value).unwrap(), $se_false_xml);
                        assert_eq!(from_str::<AnyName>($de_false_xml).unwrap(), value);
                    }
                }
            };
        }

        #[test]
        fn none() {
            let value = AnyName {
                attr: None,
                elem: Some("Foo".into()),
            };

            assert_eq!(
                to_string(&value).unwrap(),
                r#"<AnyName attr=""><elem>Foo</elem></AnyName>"#
            );
            assert_eq!(
                from_str::<AnyName>(r#"<AnyName><elem>Foo</elem></AnyName>"#).unwrap(),
                value
            );
        }

        /// When prefix is not defined, attributes not bound to any namespace (unlike elements),
        /// so just `nil="true"` does not mean that `xsi:nil` is set
        mod no_prefix {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn true_() {
                let se_xml = r#"<AnyName attr=""><elem>Foo</elem></AnyName>"#;
                let de_xml = r#"<AnyName xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="true"><elem>Foo</elem></AnyName>"#;

                let value = AnyName {
                    attr: None,
                    elem: Some("Foo".into()),
                };

                assert_eq!(to_string(&value).unwrap(), se_xml);
                assert_eq!(from_str::<AnyName>(de_xml).unwrap(), value);
            }

            #[test]
            fn false_() {
                let se_xml = r#"<AnyName attr=""><elem>Foo</elem></AnyName>"#;
                let de_xml = r#"<AnyName xmlns="http://www.w3.org/2001/XMLSchema-instance" nil="false"><elem>Foo</elem></AnyName>"#;

                let value = AnyName {
                    attr: None,
                    elem: Some("Foo".into()),
                };

                assert_eq!(to_string(&value).unwrap(), se_xml);
                assert_eq!(from_str::<AnyName>(de_xml).unwrap(), value);
            }
        }

        /// References in the value of `xsi:nil` are expanded and the value is normalized
        /// using the rules of the declared XML version before comparison
        #[test]
        fn true_normalized() {
            let value = AnyName {
                attr: None,
                elem: None,
            };

            let xml = r#"<AnyName xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil=" &#116;rue "><elem>Foo</elem></AnyName>"#;
            assert_eq!(from_str::<AnyName>(xml).unwrap(), value);

            // `\u{85}` is turned into a space only in XML 1.1
            let xml = "<?xml version='1.1'?>\
                <AnyName xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance' xsi:nil='\u{85}true'><elem>Foo</elem></AnyName>";
            assert_eq!(from_str::<AnyName>(xml).unwrap(), value);
        }

        // Check canonical prefix
        check!(
            xsi,
            r#"<AnyName xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="true"><elem>Foo</elem></AnyName>"#,
            r#"<AnyName attr=""><elem/></AnyName>"#,
            r#"<AnyName xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance" xsi:nil="false"><elem>Foo</elem></AnyName>"#,
            r#"<AnyName attr=""><elem>Foo</elem></AnyName>"#,
        );

        // Check other prefix to be sure that we do not process only canonical prefixes
        check!(
            ns0,
            r#"<AnyName xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="true"><elem>Foo</elem></AnyName>"#,
            r#"<AnyName attr=""><elem/></AnyName>"#,
            r#"<AnyName xmlns:ns0="http://www.w3.org/2001/XMLSchema-instance" ns0:nil="false"><elem>Foo</elem></AnyName>"#,
            r#"<AnyName attr=""><elem>Foo</elem></AnyName>"#,
        );

        mod nested {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn none() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo><elem>Foo</elem></foo></bar>"#;

                assert_eq!(
                    from_str::<Bar>(xml).unwrap(),
                    Bar {
                        foo: Some(Foo { elem: "Foo".into() }),
                    }
                );
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: None,
                            elem: Some("Foo".into()),
                        },
                    }
                );
            }

            #[test]
            fn true_() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo xsi:nil="true"><elem>Foo</elem></foo></bar>"#;

                assert_eq!(from_str::<Bar>(xml).unwrap(), Bar { foo: None });
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: None,
                            elem: None,
                        },
                    }
                );
            }

            #[test]
            fn false_() {
                let xml = r#"<bar xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><foo xsi:nil="false"><elem>Foo</elem></foo></bar>"#;

                assert_eq!(
                    from_str::<Bar>(xml).unwrap(),
                    Bar {
                        foo: Some(Foo { elem: "Foo".into() }),
                    }
                );
                assert_eq!(
                    from_str::<Root>(xml).unwrap(),
                    Root {
                        foo: AnyName {
                            attr: None,
                            elem: Some("Foo".into()),
                        },
                    }
                );
            }
        }
    }

    /// Namespace binding from nested element must not leak into the parent element
    mod nested_nil {
        use super::*;
        use pretty_assertions::assert_eq;

        mod field {
            use super::*;
            use pretty_assertions::assert_eq;

            #[derive(Debug, Deserialize, PartialEq)]
            struct Xml {
                value: Option<()>,
            }

            #[test]
            fn nil_on_parent() {
                assert_eq!(
                    from_str::<Xml>(
                        "\
                        <AnyName xsi:nil='true'>\
                            <value xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                        </AnyName>\
                        "
                    )
                    .unwrap(),
                    Xml { value: Some(()) }
                );
            }

            #[test]
            fn nil_on_self() {
                assert_eq!(
                    from_str::<Xml>(
                        "\
                        <AnyName>\
                            <value xsi:nil='true'>\
                                <any xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                            </value>\
                        </AnyName>\
                        "
                    )
                    .unwrap(),
                    Xml { value: Some(()) }
                );
            }
        }

        #[test]
        fn text() {
            #[derive(Debug, Deserialize, PartialEq)]
            struct Xml {
                #[serde(rename = "$text")]
                value: Option<&'static str>,
            }
            assert_eq!(
                from_str::<Xml>(
                    "\
                    <AnyName xsi:nil='true'>\
                        <any xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                        text\
                    </AnyName>\
                    "
                )
                .unwrap(),
                Xml {
                    value: Some("text"),
                }
            );
        }

        mod value {
            use super::*;
            use pretty_assertions::assert_eq;

            #[derive(Debug, Deserialize, PartialEq)]
            struct Xml {
                #[serde(rename = "$value")]
                value: Option<()>,
            }

            #[test]
            fn nil_on_parent() {
                assert_eq!(
                    from_str::<Xml>(
                        "\
                        <AnyName xsi:nil='true'>\
                            <value xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                        </AnyName>\
                        "
                    )
                    .unwrap(),
                    Xml { value: Some(()) }
                );
            }

            #[test]
            fn nil_on_self() {
                assert_eq!(
                    from_str::<Xml>(
                        "\
                        <AnyName>\
                            <value xsi:nil='true'>\
                                <any xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                            </value>\
                        </AnyName>\
                        "
                    )
                    .unwrap(),
                    Xml { value: Some(()) }
                );
            }
        }

        /// Namespace binding from the previous element or its child must not leak into the next element
        ///
        /// Reaches `Deserializer::read_to_end`, because it is used to skip subtree that was mapped
        /// to unit struct.
        mod unit {
            use super::*;
            use pretty_assertions::assert_eq;

            #[derive(Debug, Deserialize, PartialEq)]
            struct Xml {
                unit: (),
                some: Option<()>,
            }

            #[test]
            fn nil_on_parent() {
                assert_eq!(
                    from_str::<Xml>(
                        "\
                        <AnyName xsi:nil='true'>\
                            <unit xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                            <some xsi:nil='true'/>\
                        </AnyName>\
                        "
                    )
                    .unwrap(),
                    Xml {
                        unit: (),
                        some: Some(()),
                    }
                );
            }

            #[test]
            fn nil_on_self() {
                assert_eq!(
                    from_str::<Xml>(
                        "\
                        <AnyName>\
                            <unit xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'>\
                                <unit/>\
                                <any xmlns:xsi='http://www.w3.org/2001/XMLSchema-instance'/>\
                            </unit>\
                            <some xsi:nil='true'/>\
                        </AnyName>\
                        "
                    )
                    .unwrap(),
                    Xml {
                        unit: (),
                        some: Some(()),
                    }
                );
            }
        }
    }
}
