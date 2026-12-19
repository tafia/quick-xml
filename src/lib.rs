//! High performance XML reader/writer.
//!
//! # Description
//!
//! quick-xml contains two modes of operation:
//!
//! A streaming API based on the [StAX] model. This is suited for larger XML documents which
//! cannot completely read into memory at once.
//!
//! The user has to explicitly _ask_ for the next XML event, similar to a database cursor.
//! This is achieved by the following two structs:
//!
//! - [`Reader`]: A low level XML pull-reader where buffer allocation/clearing is left to user.
//! - [`Writer`]: A XML writer. Can be nested with readers if you want to transform XMLs.
//!
//! Especially for nested XML elements, the user must keep track _where_ (how deep)
//! in the XML document the current event is located.
//!
//! quick-xml contains optional support of asynchronous reading and writing using [tokio].
//! To get it enable the [`async-tokio`](#async-tokio) feature.
//!
//! Furthermore, quick-xml also contains optional [Serde] support to directly
//! serialize and deserialize from structs, without having to deal with the XML events.
//! To get it enable the [`serialize`](#serialize) feature. Read more about mapping Rust types
//! to XML in the documentation of [`de`] module. Also check [`serde_helpers`]
//! module.
//!
//! # Examples
//!
//! - For a reading example see [`Reader`]
//! - For a writing example see [`Writer`]
//!
//! # Features
//!
//! `quick-xml` supports the following features:
//!
//! [StAX]: https://en.wikipedia.org/wiki/StAX
//! [tokio]: https://tokio.rs/
//! [Serde]: https://serde.rs/
//! [`de`]: ./de/index.html
#![cfg_attr(
    feature = "document-features",
    cfg_attr(doc, doc = ::document_features::document_features!(
        feature_label = "<a id=\"{feature}\" href=\"#{feature}\"><strong><code>{feature}</code></strong></a>"
    ))
)]
#![forbid(unsafe_code)]
#![deny(missing_docs)]
#![recursion_limit = "1024"]
// Enable feature requirements in the docs from 1.57
// See https://stackoverflow.com/questions/61417452
// docs.rs defines `docsrs` when building documentation
// Since 1.92 `doc_auto_cfg` was merged into `doc_cfg`
#![cfg_attr(docsrs, feature(doc_cfg))]
#![warn(clippy::missing_const_for_fn)]

#[cfg(feature = "serialize")]
pub mod de;
pub mod encoding;
pub mod errors;
pub mod escape;
pub mod events;
pub mod name;
pub mod parser;
pub mod reader;
#[cfg(feature = "serialize")]
pub mod se;
#[cfg(feature = "serde-types")]
pub mod serde_helpers;
/// Not an official API, public for integration tests
#[doc(hidden)]
pub mod utils;
pub mod writer;

use std::borrow::Cow;

// reexports
pub use crate::encoding::Decoder;
#[cfg(feature = "serialize")]
pub use crate::errors::serialize::{DeError, SeError};
pub use crate::errors::{Error, Result};
pub use crate::reader::{NsReader, Reader};
pub use crate::writer::{ElementWriter, Writer};

/// Version of XML standard
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum XmlVersion {
    /// XML declaration was missed in the entity (root document or referenced
    /// external DTD), so according to the specification, [version 1.0] is assumed.
    /// Most documents in the world are still XML 1.0 documents.
    ///
    /// [version 1.0]: https://www.w3.org/TR/xml/
    Implicit1_0,
    /// XML version was specified as [`1.0`] in the entity (root document or referenced
    /// external DTD).
    ///
    /// [`1.0`]: https://www.w3.org/TR/xml/
    Explicit1_0,
    /// XML version was specified as [`1.1`] in the entity (root document or referenced
    /// external DTD).
    ///
    /// [`1.1`]: https://www.w3.org/TR/xml11/
    Explicit1_1,
}

impl XmlVersion {
    /// Returns `true` if a document of this version is allowed to contain `ch`
    /// at all, either written literally or as a character reference.
    ///
    /// A character for which this returns `false` has no representation in XML:
    /// it cannot be written literally and a character reference to it is not
    /// allowed either.
    ///
    /// See the [`Char`] production of XML 1.0 and [the one][Char11] of XML 1.1.
    /// The difference is that XML 1.1 also allows the C0 controls except `#x0`.
    ///
    /// [`Char`]: https://www.w3.org/TR/xml/#NT-Char
    /// [Char11]: https://www.w3.org/TR/xml11/#NT-Char
    #[inline]
    pub const fn is_xml_char(self, ch: char) -> bool {
        // Surrogates cannot be represented by `char`, so the ranges are contiguous
        match self {
            Self::Explicit1_1 => matches!(ch, '\u{1}'..='\u{FFFD}' | '\u{10000}'..='\u{10FFFF}'),
            _ => matches!(ch,
                '\t' | '\n' | '\r'
                | '\u{20}'..='\u{FFFD}'
                | '\u{10000}'..='\u{10FFFF}'
            ),
        }
    }

    /// Returns `true` if a document of this version is allowed to contain `ch`
    /// written literally, that is, without using a character reference.
    ///
    /// In XML 1.0 this is the same as [`Self::is_xml_char()`]. XML 1.1 allows the
    /// C0 and C1 controls, but all of them except `#x9`, `#xA`, `#xD` and `#x85`
    /// only as a character reference ([`RestrictedChar`]), so those cannot appear
    /// in a CDATA section at all.
    ///
    /// [`RestrictedChar`]: https://www.w3.org/TR/xml11/#NT-RestrictedChar
    #[inline]
    pub const fn is_literal_xml_char(self, ch: char) -> bool {
        match self {
            Self::Explicit1_1 => matches!(ch,
                '\t' | '\n' | '\r'
                | '\u{20}'..='\u{7E}'
                // #x7F-#x84 and #x86-#x9F are restricted, #x85 is not
                | '\u{85}'
                | '\u{A0}'..='\u{FFFD}'
                | '\u{10000}'..='\u{10FFFF}'
            ),
            _ => self.is_xml_char(ch),
        }
    }

    /// Checks that every character of `value` can be written literally into a
    /// document of this version, returning the first one that cannot.
    ///
    /// The version is matched once and the loop is monomorphic in it, so the
    /// check does not pay for a branch per character.
    #[cfg(feature = "serialize")]
    pub(crate) fn validate_literal(self, value: &str) -> std::result::Result<(), char> {
        let not_allowed = match self {
            Self::Explicit1_1 => value
                .chars()
                .find(|ch| !Self::Explicit1_1.is_literal_xml_char(*ch)),
            _ => value
                .chars()
                .find(|ch| !Self::Implicit1_0.is_literal_xml_char(*ch)),
        };
        match not_allowed {
            Some(ch) => Err(ch),
            None => Ok(()),
        }
    }

    pub(crate) fn normalize_attribute_value<'input, 'entity, F>(
        &self,
        value: &'input str,
        depth: usize,
        resolve_entity: F,
    ) -> std::result::Result<Cow<'input, str>, escape::EscapeError>
    where
        // the lifetime of the output comes from a capture or is `'static`
        F: FnMut(&str) -> Option<&'entity str>,
    {
        match self {
            Self::Explicit1_1 => {
                escape::normalize_xml11_attribute_value(value, depth, resolve_entity)
            }
            _ => escape::normalize_xml10_attribute_value(value, depth, resolve_entity),
        }
    }
}

impl Default for XmlVersion {
    #[inline]
    fn default() -> Self {
        Self::Implicit1_0
    }
}
