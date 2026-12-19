//! Manage xml character escapes

use memchr::{memchr, memchr2_iter, memchr3};
use std::borrow::Cow;
use std::fmt::{self, Write};
use std::num::ParseIntError;
use std::ops::Range;
use std::slice::Iter;

/// Error of parsing character reference (`&#<dec-number>;` or `&#x<hex-number>;`).
#[derive(Clone, Debug, PartialEq)]
pub enum ParseCharRefError {
    /// Number contains sign character (`+` or `-`) which is not allowed.
    UnexpectedSign,
    /// Number cannot be parsed due to non-number characters or a numeric overflow.
    InvalidNumber(ParseIntError),
    /// Character reference represents not a valid unicode codepoint.
    InvalidCodepoint(u32),
    /// Character reference expanded to a not permitted character for an XML.
    ///
    /// Currently, only `0x0`, `0xFFFE` and `0xFFFF` characters produce this error.
    /// They are excluded from the [`Char`] production in both XML 1.0 and XML 1.1.
    ///
    /// [`Char`]: https://www.w3.org/TR/xml11/#NT-Char
    IllegalCharacter(u32),
}

impl std::fmt::Display for ParseCharRefError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::UnexpectedSign => f.write_str("unexpected number sign"),
            Self::InvalidNumber(e) => e.fmt(f),
            Self::InvalidCodepoint(n) => write!(f, "0x{:X} is not a valid codepoint", n),
            Self::IllegalCharacter(n) => write!(f, "0x{:X} character is not permitted in XML", n),
        }
    }
}

impl std::error::Error for ParseCharRefError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidNumber(e) => e.source(),
            _ => None,
        }
    }
}

/// Error for XML escape / unescape.
#[derive(Clone, Debug, PartialEq)]
pub enum EscapeError {
    /// Referenced entity in unknown to the parser.
    UnrecognizedEntity(Range<usize>, String),
    /// Cannot find `;` after `&`
    UnterminatedEntity(Range<usize>),
    /// Attempt to parse character reference (`&#<dec-number>;` or `&#x<hex-number>;`)
    /// was unsuccessful, not all characters are decimal or hexadecimal numbers.
    InvalidCharRef(ParseCharRefError),
    /// Expanded more than maximum possible entities during attribute normalization.
    ///
    /// Attribute normalization includes expanding of general entities (`&entity;`)
    /// which replacement text also could contain entities, which is also must be expanded.
    /// If more than 128 entities would be expanded, this error is returned.
    TooManyNestedEntities,
    /// Expanding an entity reference during attribute normalization would make the
    /// attribute value longer than the allowed maximum or exceed the cumulative work
    /// allowance for entity expansion. Unless another limit was passed to
    /// [`normalize_attribute_value`], the default limit is [`DEFAULT_MAX_ENTITY_EXPANSION`].
    ///
    /// This bounds both the peak size and the cumulative expansion work when entities
    /// reference each other many times (a so-called "billion laughs" attack), including
    /// when leaf entities expand to empty or short replacement texts.
    TooLargeEntityExpansion,
    /// The replacement text of an entity references that entity again, directly or
    /// through other entities, during attribute normalization. Such a reference
    /// [is not allowed] by the XML specification. Contains the name of the entity
    /// that was referenced recursively.
    ///
    /// This error is returned as soon as the loop is found, without expanding
    /// entities until the nesting limit is reached.
    ///
    /// [is not allowed]: https://www.w3.org/TR/xml11/#norecursion
    RecursiveEntity(String),
}

impl std::fmt::Display for EscapeError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Self::UnrecognizedEntity(rge, res) => {
                write!(f, "at {:?}: unrecognized entity `{}`", rge, res)
            }
            Self::UnterminatedEntity(e) => write!(
                f,
                "at {:?}: entity or character reference not closed: `;` not found after `&`",
                e
            ),
            Self::InvalidCharRef(_) => f.write_str("invalid character reference"),
            Self::TooManyNestedEntities => {
                f.write_str("too many nested entities in an attribute value")
            }
            Self::TooLargeEntityExpansion => {
                f.write_str("too large entity expansion in an attribute value")
            }
            Self::RecursiveEntity(name) => {
                write!(
                    f,
                    "entity `{}` references itself in an attribute value",
                    name
                )
            }
        }
    }
}

impl std::error::Error for EscapeError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidCharRef(e) => Some(e),
            _ => None,
        }
    }
}

/// Escapes an `&str` and replaces all xml special characters (`<`, `>`, `&`, `'`, `"`)
/// with their corresponding xml escaped value. Also escapes `\r` which would
/// otherwise be converted to `\n` by XML end-of-line normalization.
///
/// This function performs following replacements:
///
/// | Character | Replacement
/// |-----------|------------
/// | `<`       | `&lt;`
/// | `>`       | `&gt;`
/// | `&`       | `&amp;`
/// | `'`       | `&apos;`
/// | `"`       | `&quot;`
/// | `\r`      | `&#13;`
pub fn escape<'a>(raw: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    _escape(raw, |ch, _| {
        matches!(ch, b'<' | b'>' | b'&' | b'\'' | b'\"' | b'\r')
    })
}

/// Escapes an `&str` and replaces xml special characters (`<`, `>`, `&`)
/// with their corresponding xml escaped value. Also escapes `\r` which would
/// otherwise be converted to `\n` by XML end-of-line normalization.
///
/// Should only be used for escaping text content. In XML text content, it is allowed
/// (though not recommended) to leave the quote special characters `"` and `'` unescaped.
///
/// This function performs following replacements:
///
/// | Character | Replacement
/// |-----------|------------
/// | `<`       | `&lt;`
/// | `>`       | `&gt;`
/// | `&`       | `&amp;`
/// | `\r`      | `&#13;`
pub fn partial_escape<'a>(raw: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    _escape(raw, |ch, _| matches!(ch, b'<' | b'>' | b'&' | b'\r'))
}

/// XML standard [requires] that only `<` and `&` was escaped in text content or
/// attribute value, and that `>` was escaped when it appears in the string `]]>`
/// in text content. All other characters not necessary to be escaped, although
/// for compatibility with SGML they also should be escaped. Practically, escaping
/// only those characters is enough. Also escapes `\r` which would otherwise be
/// converted to `\n` by XML end-of-line normalization.
///
/// This function performs following replacements:
///
/// | Character        | Replacement
/// |------------------|------------
/// | `<`              | `&lt;`
/// | `>` after `]]`   | `&gt;`
/// | `&`              | `&amp;`
/// | `\r`             | `&#13;`
///
/// [requires]: https://www.w3.org/TR/xml11/#syntax
pub fn minimal_escape<'a>(raw: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    _escape(raw, |ch, before| match ch {
        b'<' | b'&' | b'\r' => true,
        // `]]>` is not allowed in text content
        b'>' => before.ends_with(b"]]"),
        _ => false,
    })
}

/// Escapes a `&str` for use in an XML attribute value. In addition to the
/// characters escaped by [`escape`], this also escapes `\n` and `\t` which
/// would otherwise be normalized to spaces by XML attribute-value normalization.
///
/// This function performs following replacements:
///
/// | Character | Replacement
/// |-----------|------------
/// | `<`       | `&lt;`
/// | `>`       | `&gt;`
/// | `&`       | `&amp;`
/// | `'`       | `&apos;`
/// | `"`       | `&quot;`
/// | `\r`      | `&#13;`
/// | `\n`      | `&#10;`
/// | `\t`      | `&#9;`
pub(crate) fn escape_attribute<'a>(raw: impl Into<Cow<'a, str>>) -> Cow<'a, str> {
    _escape(raw, |ch, _| {
        matches!(
            ch,
            b'<' | b'>' | b'&' | b'\'' | b'\"' | b'\r' | b'\n' | b'\t'
        )
    })
}

pub(crate) fn escape_char<W>(writer: &mut W, value: &str, from: usize, to: usize) -> fmt::Result
where
    W: fmt::Write,
{
    writer.write_str(&value[from..to])?;
    match value.as_bytes()[to] {
        b'<' => writer.write_str("&lt;")?,
        b'>' => writer.write_str("&gt;")?,
        b'\'' => writer.write_str("&apos;")?,
        b'&' => writer.write_str("&amp;")?,
        b'"' => writer.write_str("&quot;")?,

        // Whitespace characters: used as delimiters in xs:list elements,
        // and subject to XML EOL / attribute-value normalization
        b'\t' => writer.write_str("&#9;")?,
        b'\n' => writer.write_str("&#10;")?,
        b'\r' => writer.write_str("&#13;")?,
        b' ' => writer.write_str("&#32;")?,
        _ => unreachable!("Only '<', '>','\', '&', '\"', '\\t', '\\r', '\\n', and ' ' are escaped"),
    }
    Ok(())
}

/// Escapes an `&str` and replaces a subset of xml special characters (`<`, `>`,
/// `&`, `'`, `"`) with their corresponding xml escaped value.
///
/// `escape_chars` is called with each byte and the part of `raw` that precedes it.
fn _escape<'a, F: Fn(u8, &[u8]) -> bool>(
    raw: impl Into<Cow<'a, str>>,
    escape_chars: F,
) -> Cow<'a, str> {
    let raw = raw.into();
    let bytes = raw.as_bytes();
    let mut escaped = None;
    let mut iter = bytes.iter().enumerate();
    let mut pos = 0;
    while let Some((new_pos, _)) = iter.find(|&(i, &b)| escape_chars(b, &bytes[..i])) {
        if escaped.is_none() {
            escaped = Some(String::with_capacity(raw.len()));
        }
        let escaped = escaped.as_mut().expect("initialized");
        // SAFETY: It should fail only on OOM
        escape_char(escaped, &raw, pos, new_pos).unwrap();
        pos = new_pos + 1;
    }

    if let Some(mut escaped) = escaped {
        if let Some(raw) = raw.get(pos..) {
            // SAFETY: It should fail only on OOM
            escaped.write_str(raw).unwrap();
        }
        Cow::Owned(escaped)
    } else {
        raw
    }
}

/// Unescape an `&str` and replaces all xml escaped characters (`&...;`) into
/// their corresponding value.
///
/// If feature [`escape-html`] is enabled, then recognizes all [HTML5 escapes].
///
/// [`escape-html`]: ../index.html#escape-html
/// [HTML5 escapes]: https://dev.w3.org/html5/html-author/charref
pub fn unescape(raw: &str) -> Result<Cow<'_, str>, EscapeError> {
    unescape_with(raw, resolve_predefined_entity)
}

/// Unescape an `&str` and replaces all xml escaped characters (`&...;`) into
/// their corresponding value, using a resolver function for custom entities.
///
/// If feature [`escape-html`] is enabled, then recognizes all [HTML5 escapes].
///
/// Predefined entities will be resolved _after_ trying to resolve with `resolve_entity`,
/// which allows you to override default behavior which required in some XML dialects.
///
/// Character references (`&#hh;`) cannot be overridden, they are resolved before
/// calling `resolve_entity`.
///
/// Note, that entities will not be resolved recursively. In order to satisfy the
/// XML [requirements] you should unescape nested entities by yourself.
///
/// # Example
///
/// ```
/// use quick_xml::escape::resolve_xml_entity;
/// # use quick_xml::escape::unescape_with;
/// # use pretty_assertions::assert_eq;
/// let override_named_entities = |entity: &str| match entity {
///     // Override standard entities
///     "lt" => Some("FOO"),
///     "gt" => Some("BAR"),
///     // Resolve custom entities
///     "baz" => Some("&lt;"),
///     // Delegate other entities to the default implementation
///     _ => resolve_xml_entity(entity),
/// };
///
/// assert_eq!(
///     unescape_with("&amp;&lt;test&gt;&baz;", override_named_entities).unwrap(),
///     "&FOOtestBAR&lt;"
/// );
/// ```
///
/// [`escape-html`]: ../index.html#escape-html
/// [HTML5 escapes]: https://dev.w3.org/html5/html-author/charref
/// [requirements]: https://www.w3.org/TR/xml11/#intern-replacement
pub fn unescape_with<'input, 'entity, F>(
    raw: &'input str,
    mut resolve_entity: F,
) -> Result<Cow<'input, str>, EscapeError>
where
    // the lifetime of the output comes from a capture or is `'static`
    F: FnMut(&str) -> Option<&'entity str>,
{
    let bytes = raw.as_bytes();
    let mut unescaped = None;
    let mut last_end = 0;
    let mut iter = memchr2_iter(b'&', b';', bytes);
    while let Some(start) = iter.by_ref().find(|p| bytes[*p] == b'&') {
        match iter.next() {
            Some(end) if bytes[end] == b';' => {
                // append valid data
                if unescaped.is_none() {
                    unescaped = Some(String::with_capacity(raw.len()));
                }
                let unescaped = unescaped.as_mut().expect("initialized");
                unescaped.push_str(&raw[last_end..start]);

                // search for character correctness
                let pat = &raw[start + 1..end];
                if let Some(entity) = pat.strip_prefix('#') {
                    let codepoint = parse_number(entity).map_err(EscapeError::InvalidCharRef)?;
                    unescaped.push_str(codepoint.encode_utf8(&mut [0u8; 4]));
                } else if let Some(value) = resolve_entity(pat) {
                    unescaped.push_str(value);
                } else {
                    return Err(EscapeError::UnrecognizedEntity(
                        start + 1..end,
                        pat.to_string(),
                    ));
                }

                last_end = end + 1;
            }
            _ => return Err(EscapeError::UnterminatedEntity(start..raw.len())),
        }
    }

    if let Some(mut unescaped) = unescaped {
        if let Some(raw) = raw.get(last_end..) {
            unescaped.push_str(raw);
        }
        Ok(Cow::Owned(unescaped))
    } else {
        Ok(Cow::Borrowed(raw))
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////

// TODO: It would be better to reuse buffer after decoding if possible
pub(crate) fn normalize_xml11_eols<'input>(text: &'input str) -> Cow<'input, str> {
    let bytes = text.as_bytes();

    // The following sequences of UTF-8 encoded input should be translated into
    // a single `\n` (U+000a) character to normalize EOLs:
    //
    // |UTF-8   |String|
    // |--------|------|
    // |0d 0a   |\r\n  |
    // |0d c2 85|\r\x85|
    // |0d      |\r    |
    // |c2 85   |\x85  |
    // |e2 80 a8|\u2028|
    if let Some(i) = memchr3(b'\r', 0xC2, 0xE2, bytes) {
        // We found a character that requires normalization, so create new normalized
        // string, put the prefix as is and then put normalized character
        let mut normalized = String::with_capacity(text.len());
        // NOTE: unsafe { text.get_unchecked(0..i) } could be used because
        // we are sure that index within string
        normalized.push_str(&text[0..i]);

        let mut pos = normalize_xml11_eol_step(&mut normalized, text, i, '\n');
        while let Some(i) = memchr3(b'\r', 0xC2, 0xE2, &bytes[pos..]) {
            let index = pos + i;
            // NOTE: unsafe { text.get_unchecked(pos..index) } could be used because
            // we are sure that index within string
            normalized.push_str(&text[pos..index]);
            pos = normalize_xml11_eol_step(&mut normalized, text, index, '\n');
        }
        if let Some(rest) = text.get(pos..) {
            normalized.push_str(rest);
        }
        return normalized.into();
    }
    Cow::Borrowed(text)
}

/// All line breaks MUST have been normalized on input to #xA as described
/// in [2.11 End-of-Line Handling][eof], so the rest of this algorithm operates
/// on text normalized in this way.
///
/// To simplify the tasks of applications, the XML processor MUST behave
/// as if it normalized all line breaks in external parsed entities
/// (including the document entity) on input, before parsing, by translating
/// all of the following to a single #xA character (_which attribute normalization
/// routine will replace by #x20 character_):
///
/// 1. the two-character sequence #xD #xA
/// 2. the two-character sequence #xD #x85
/// 3. the single character #x85
/// 4. the single character #x2028
/// 5. any #xD character that is not immediately followed by #xA or #x85.
///
/// The characters #x85 and #x2028 cannot be reliably recognized and translated
/// until an entity's encoding declaration (if present) has been read.
/// Therefore, it is a fatal error to use them within the XML declaration or text declaration.
///
/// Note, that this function cannot be used to normalize HTML values. The text in HTML
/// normally is not normalized in any way; normalization is performed only in limited
/// contexts and [only for] `\r\n` and `\r`.
///
/// # Parameters
///
/// - `normalized`: the string with the result of normalization
/// - `input`: UTF-8 bytes of the string to be normalized
/// - `index`: a byte index into `input` of character which is processed right now.
///   It always points to the first byte of character in UTF-8 encoding
/// - `ch`: a character that should be put to the string instead of newline sequence
///
/// Returns the index of next unprocessed byte in the `input`.
///
/// [eof]: https://www.w3.org/TR/xml11/#sec-line-ends
/// [only for]: https://html.spec.whatwg.org/#normalize-newlines
fn normalize_xml11_eol_step(normalized: &mut String, text: &str, index: usize, ch: char) -> usize {
    let input = text.as_bytes();
    match input[index] {
        b'\r' => {
            if index + 1 < input.len() {
                let next = input[index + 1];
                if next == b'\n' {
                    normalized.push(ch);
                    return index + 2; // skip \r\n
                }
                if next == 0xC2 {
                    // UTF-8 encoding of #x85 character is [c2 85]
                    if index + 2 < input.len() && input[index + 2] == 0x85 {
                        normalized.push(ch);
                    } else {
                        normalized.push(ch);
                        // NOTE: unsafe { text.get_unchecked(index..index + 3) } could be used because
                        // we are sure that index within string
                        normalized.push_str(&text[index + 1..index + 3]);
                    }
                    return index + 3; // skip \r + UTF-8 encoding of character (c2 xx)
                }
            }
            normalized.push(ch);
            index + 1 // skip \r
        }
        b'\n' => {
            normalized.push(ch);
            index + 1 // skip \n
        }
        // Start of UTF-8 encoding of #x85 character (c2 85)
        0xC2 => {
            if index + 1 < input.len() && input[index + 1] == 0x85 {
                normalized.push(ch);
            } else {
                // NOTE: unsafe { text.get_unchecked(index..index + 2) } could be used because
                // we are sure that index within string
                normalized.push_str(&text[index..index + 2]);
            }
            index + 2 // skip UTF-8 encoding of character (c2 xx)
        }
        // Start of UTF-8 encoding of #x2028 character (e2 80 a8)
        0xE2 => {
            if index + 2 < input.len() && input[index + 1] == 0x80 && input[index + 2] == 0xA8 {
                normalized.push(ch);
            } else {
                // NOTE: unsafe { text.get_unchecked(index..index + 3) } could be used because
                // we are sure that index within string
                normalized.push_str(&text[index..index + 3]);
            }
            index + 3 // skip UTF-8 encoding of character (e2 xx xx)
        }

        x => unreachable!(
            "at {}: expected ''\\n', '\\r', '\\xC2', or '\\xE2', found '{}' / {} / `0x{:X}`",
            index, x as char, x, x
        ),
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////

// TODO: It would be better to reuse buffer after decoding if possible
pub(crate) fn normalize_xml10_eols<'input>(text: &'input str) -> Cow<'input, str> {
    let bytes = text.as_bytes();

    // The following sequences of UTF-8 encoded input should be translated into
    // a single `\n` (U+000a) character to normalize EOLs:
    //
    // |UTF-8   |String|
    // |--------|------|
    // |0d 0a   |\r\n  |
    // |0d      |\r    |
    if let Some(i) = memchr(b'\r', bytes) {
        // We found a character that requires normalization, so create new normalized
        // string, put the prefix as is and then put normalized character
        let mut normalized = String::with_capacity(text.len());
        // NOTE: unsafe { text.get_unchecked(0..i) } could be used because
        // we are sure that index within string
        normalized.push_str(&text[0..i]);

        let mut pos = normalize_xml10_eol_step(&mut normalized, text, i, '\n');
        while let Some(i) = memchr(b'\r', &bytes[pos..]) {
            let index = pos + i;
            // NOTE: unsafe { text.get_unchecked(pos..index) } could be used because
            // we are sure that index within string
            normalized.push_str(&text[pos..index]);
            pos = normalize_xml10_eol_step(&mut normalized, text, index, '\n');
        }
        if let Some(rest) = text.get(pos..) {
            normalized.push_str(rest);
        }
        return normalized.into();
    }
    Cow::Borrowed(text)
}

/// The text in HTML normally is not normalized in any way; normalization is
/// performed only in limited contexts and [only for] `\r\n` and `\r`.
///
/// # Parameters
///
/// - `normalized`: the string with the result of normalization
/// - `input`: UTF-8 bytes of the string to be normalized
/// - `index`: a byte index into `input` of character which is processed right now.
///   It always points to the first byte of character in UTF-8 encoding
/// - `ch`: a character that should be put to the string instead of newline sequence
///
/// [only for]: https://html.spec.whatwg.org/#normalize-newlines
fn normalize_xml10_eol_step(normalized: &mut String, text: &str, index: usize, ch: char) -> usize {
    let input = text.as_bytes();
    match input[index] {
        b'\r' => {
            normalized.push(ch);
            if index + 1 < input.len() && input[index + 1] == b'\n' {
                return index + 2; // skip \r\n
            }
            index + 1 // skip \r
        }
        b'\n' => {
            normalized.push(ch);
            index + 1 // skip \n
        }

        x => unreachable!(
            "at {}: expected ''\\n' or '\\r', found '{}' / {} / `0x{:X}`",
            index, x as char, x, x
        ),
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////

pub(crate) fn normalize_xml10_attribute_value<'input, 'entity, F>(
    value: &'input str,
    depth: usize,
    resolve_entity: F,
) -> Result<Cow<'input, str>, EscapeError>
where
    // the lifetime of the output comes from a capture or is `'static`
    F: FnMut(&str) -> Option<&'entity str>,
{
    normalize_attribute_value(
        value,
        depth,
        DEFAULT_MAX_ENTITY_EXPANSION,
        is_xml10_normalization_char,
        normalize_xml10_eol_step,
        resolve_entity,
    )
}

const fn is_xml10_normalization_char(b: &u8) -> bool {
    // The following sequences should be translated into a single `\n` (U+000a) character
    // to normalize EOLs:
    //
    // |UTF-8   |String|
    // |--------|------|
    // |0d 0a   |\r\n  |
    // |0d      |\r    |
    matches!(*b, b'\t' | b'\r' | b'\n' | b'&')
}

////////////////////////////////////////////////////////////////////////////////////////////////////

pub(crate) fn normalize_xml11_attribute_value<'input, 'entity, F>(
    value: &'input str,
    depth: usize,
    resolve_entity: F,
) -> Result<Cow<'input, str>, EscapeError>
where
    // the lifetime of the output comes from a capture or is `'static`
    F: FnMut(&str) -> Option<&'entity str>,
{
    normalize_attribute_value(
        value,
        depth,
        DEFAULT_MAX_ENTITY_EXPANSION,
        is_xml11_normalization_char,
        normalize_xml11_eol_step,
        resolve_entity,
    )
}

const fn is_xml11_normalization_char(b: &u8) -> bool {
    // The following sequences should be translated into a single `\n` (U+000a) character
    // to normalize EOLs:
    //
    // |UTF-8   |String|
    // |--------|------|
    // |0d 0a   |\r\n  |
    // |0d c2 85|\r\x85|
    // |0d      |\r    |
    // |c2 85   |\x85  |
    // |e2 80 a8|\x2028|
    matches!(*b, b'\t' | b'\r' | b'\n' | 0xC2 | 0xE2 | b'&')
}

////////////////////////////////////////////////////////////////////////////////////////////////////

/// Default maximum length in bytes that an attribute value can reach while its
/// entities are expanded. The same byte limit is used by libxml2 (`XML_MAX_TEXT_LENGTH`)
/// when `XML_PARSE_HUGE` is not set.
///
/// This value is also used as the default limit on cumulative entity expansion work.
pub const DEFAULT_MAX_ENTITY_EXPANSION: usize = 10_000_000;

/// Minimum cumulative work allowance for expanding entity references so that small
/// explicit `max_expansion` byte limits still permit normal shallow or unary chains.
/// For example, a 128-level unary chain of 8-byte references costs
/// `128 + 8 * (127 * 128 / 2) = 65_152`.
const MIN_ENTITY_EXPANSION_WORK: usize = 64 * 1024;

/// Returns the attribute value normalized as per [the XML specification],
/// using a custom entity resolver.
///
/// Do not use this method with HTML attributes.
///
/// Escape sequences such as `&gt;` are replaced with their unescaped equivalents such as `>`
/// and the characters `\t`, `\r`, `\n` are replaced with whitespace characters. A function
/// for resolving entities can be provided as `resolve_entity`. Builtin entities will still
/// take precedence.
///
/// This will allocate unless the raw attribute value does not require normalization.
///
/// If the replacement text of an entity references that entity again, directly or
/// through other entities, [`EscapeError::RecursiveEntity`] is returned.
///
/// # Parameters
///
/// - `value`: unnormalized attribute value
/// - `depth`: maximum number of nested entities that can be expanded. If expansion
///   chain will be more that this value, the function will return [`EscapeError::TooManyNestedEntities`]
/// - `max_expansion`: maximum length in bytes that the value can reach while entities
///   are expanded into it. That length is the normalized part of the value, plus the
///   replacement text that is being expanded, plus everything that is not processed yet.
///   Cumulative general-entity expansion work is also bounded by
///   `max_expansion.max(65_536)`, charging one unit per resolved general entity plus its
///   reference width in bytes for each active ancestor entity, so nested entities cannot
///   exhaust CPU even when leaf replacements are empty or short. Setting `max_expansion`
///   to `usize::MAX` effectively disables both limits because saturating arithmetic
///   cannot exceed it. If expanding an entity would exceed either limit, the function
///   returns [`EscapeError::TooLargeEntityExpansion`]. Note, that a value without entity
///   references is never rejected, because nothing is expanded into it.
///   [`DEFAULT_MAX_ENTITY_EXPANSION`] is used where this limit cannot be specified
/// - `is_normalization_char`: a function to check if byte is the start byte of character
///   that should be normalized (UTF-8 encoding is assumed)
/// - `normalize_eol_step`: a function that performs EOL normalization of a character
/// - `resolve_entity`: a function to resolve entity. This function could be called
///   multiple times on the same input and can return different values in each case
///   for the same input, although it is not recommended
///
/// # Lifetimes
///
/// - `'input`: lifetime of the unnormalized attribute. If normalization is not required,
///   the input returned unchanged with the same lifetime
/// - `'entity`: lifetime of all entities that is returned by the entity resolution routine
///
/// [the XML specification]: https://www.w3.org/TR/xml11/#AVNormalize
pub fn normalize_attribute_value<'input, 'entity, C, E, F>(
    value: &'input str,
    depth: usize,
    max_expansion: usize,
    is_normalization_char: C,
    normalize_eol_step: E,
    resolve_entity: F,
) -> Result<Cow<'input, str>, EscapeError>
where
    C: Fn(&u8) -> bool,
    E: Fn(&mut String, &str, usize, char) -> usize,
    // the lifetime of the output comes from a capture or is `'static`
    F: FnMut(&str) -> Option<&'entity str>,
{
    let mut iter = value.as_bytes().iter();

    // If we found the character that requires normalization, create a normalized
    // version of the attribute, otherwise return the value unchanged
    if let Some(i) = iter.position(&is_normalization_char) {
        let mut normalizer = AttributeNormalizer {
            normalized: String::with_capacity(value.len()),
            max_expansion,
            work_limit: max_expansion.max(MIN_ENTITY_EXPANSION_WORK),
            work: 0,
            is_normalization_char,
            normalize_eol_step,
            resolve_entity,
        };
        let pos = normalizer.normalize_attr_step(&mut iter, value, 0..i, depth, 0, None)?;
        normalizer.normalize_attr_steps(&mut iter, value, pos, depth, 0, None)?;
        return Ok(normalizer.normalized.into());
    }
    Ok(Cow::Borrowed(value))
}

/// An entity for which replacement text is currently being expanded during attribute
/// normalization. Expansions form a singly-linked list on the call stack, from the
/// innermost entity to the outermost, which is used to detect recursive entities
/// without allocations.
struct EntityExpansion<'a> {
    /// Name of the entity
    name: &'a str,
    /// The entity in which replacement text this entity is referenced,
    /// or `None` if it is referenced directly from the attribute value
    parent: Option<&'a EntityExpansion<'a>>,
}

/// Shared state for normalizing a single attribute value across nested entity expansions.
struct AttributeNormalizer<C, E, F> {
    /// Normalized output built so far
    normalized: String,
    /// Maximum byte length that the intermediate value can reach while entities are expanded
    max_expansion: usize,
    /// Maximum cumulative expansion work allowed across this attribute, initialized to
    /// `max_expansion.max(MIN_ENTITY_EXPANSION_WORK)`.
    ///
    /// Compared against [`Self::work`] before expanding each resolved entity reference.
    /// When `max_expansion == usize::MAX`, saturating updates to [`Self::work`] cannot
    /// exceed this limit, effectively disabling the work cap.
    work_limit: usize,
    /// Cumulative CPU-work accounting across all entity references resolved via
    /// [`Self::resolve_entity`] in this attribute.
    ///
    /// # When it increases
    ///
    /// Increased once for each entity reference `&name;` resolved via
    /// [`Self::resolve_entity`] that passes cycle detection and both expansion limits
    /// ([`Self::max_expansion`] and [`Self::work_limit`]), immediately before
    /// recursively normalizing its replacement text. It is never reset or decremented
    /// when returning from nested expansions, so work accumulates across both nested
    /// and sibling references.
    ///
    /// Character references (`&#...;`) and the special-cased `&amp;` bypass
    /// [`Self::resolve_entity`] and do not increase this counter.
    ///
    /// # By how much
    ///
    /// Each resolved reference of byte length `reference_len` (including `&` and `;`)
    /// adds `1 + active_ancestors * reference_len` using saturating arithmetic:
    /// - `1` for resolving the entity itself, plus
    /// - `reference_len` for each enclosing [`EntityExpansion`] frame inspected during
    ///   cycle detection.
    ///
    /// If the updated total would exceed [`Self::work_limit`], normalization fails with
    /// [`EscapeError::TooLargeEntityExpansion`].
    work: usize,
    /// Predicate checking whether a byte starts a character that requires normalization
    is_normalization_char: C,
    /// Callback that normalizes an EOL sequence into a single character
    normalize_eol_step: E,
    /// Resolver for general entity names
    resolve_entity: F,
}

impl<'entity, C, E, F> AttributeNormalizer<C, E, F>
where
    C: Fn(&u8) -> bool,
    E: Fn(&mut String, &str, usize, char) -> usize,
    // the lifetime of the output comes from a capture or is `'static`
    F: FnMut(&str) -> Option<&'entity str>,
{
    fn normalize_attr_steps(
        &mut self,
        iter: &mut Iter<'_, u8>,
        input: &str,
        mut pos: usize,
        depth: usize,
        not_processed: usize,
        expanding: Option<&EntityExpansion<'_>>,
    ) -> Result<(), EscapeError> {
        while let Some(i) = iter.position(&self.is_normalization_char) {
            pos = self.normalize_attr_step(
                iter,
                input,
                pos..pos + i,
                depth,
                not_processed,
                expanding,
            )?;
        }
        if let Some(rest) = input.get(pos..) {
            self.normalized.push_str(rest);
        }
        Ok(())
    }

    /// Performs one step of the [normalization algorithm] (but with recursive part):
    ///
    /// 1. For a character reference, append the referenced character
    ///    to the normalized value.
    /// 2. For an entity reference, recursively apply this algorithm
    ///    to the replacement text of the entity.
    /// 3. For a white space character (#x20, #xD, #xA, #x9), append
    ///    a space character (#x20) to the normalized value.
    /// 4. For another character, append the character to the normalized value.
    ///
    /// Because [according to the specification], XML parser should parse line-of-end
    /// normalized input, but quick-xml does not do that, this function also performs
    /// normalization of EOL characters. That should be done before expanding entities
    /// and character references, so cannot be processed later.
    ///
    /// This function could be used also just to normalize line ends if the iterator
    /// does not stop on `&` characters.
    ///
    /// # Parameters
    ///
    /// - `iter`: Iterator over bytes of `input`
    /// - `input`: Original non-normalized value
    /// - `literal`: Byte range of the unprocessed literal prefix ending at the byte to process now
    /// - `depth`: Current recursion depth. Too deep recursion will interrupt the algorithm
    /// - `not_processed`: Number of bytes of the enclosing inputs that are not processed yet.
    ///   Together with `self.normalized` and the rest of `input` they form the current length of
    ///   the value, which is checked against `self.max_expansion` before expanding an entity
    /// - `expanding`: The innermost entity for which replacement text is currently being
    ///   expanded, linked to the entities it is nested in, or `None` at the top level.
    ///   A reference to any of them will interrupt the algorithm
    ///
    /// [normalization algorithm]: https://www.w3.org/TR/xml11/#AVNormalize
    /// [according to the specification]: https://www.w3.org/TR/xml11/#sec-line-ends
    fn normalize_attr_step(
        &mut self,
        iter: &mut Iter<'_, u8>,
        input: &str,
        literal: Range<usize>,
        depth: usize,
        not_processed: usize,
        expanding: Option<&EntityExpansion<'_>>,
    ) -> Result<usize, EscapeError> {
        if depth == 0 {
            return Err(EscapeError::TooManyNestedEntities);
        }
        let index = literal.end;
        // 4. For another character, append the character to the normalized value.
        self.normalized.push_str(&input[literal]);

        match input.as_bytes()[index] {
            b'&' => {
                let start = index + 1; // +1 - skip `&`
                let end = start
                    + match iter.position(|&b| b == b';') {
                        Some(end) => end,
                        None => return Err(EscapeError::UnterminatedEntity(index..input.len())),
                    };

                // Content between & and ; - &pat;
                // Note, that this content have non-normalized EOLs as required by the specification,
                // but because numbers in any case cannot have spaces inside, this is not the problem.
                // Normalization of spaces in entity references and checking that they corresponds to
                // [`Name`] production on conscience `resolve_entity`.
                //
                // [`Name`]: https://www.w3.org/TR/xml11/#NT-Name
                let pat = &input[start..end];
                // 1. For a character reference, append the referenced character
                //    to the normalized value.
                if let Some(entity) = pat.strip_prefix('#') {
                    let codepoint = parse_number(entity).map_err(EscapeError::InvalidCharRef)?;
                    self.normalized
                        .push_str(codepoint.encode_utf8(&mut [0u8; 4]));
                } else
                // Special case: '&amp;' resolves to '&' and if follow this algorithm
                // without special handling, we got unterminated entity error
                if pat == "amp" {
                    self.normalized.push('&');
                } else
                // 2. For an entity reference, recursively apply this algorithm
                //    to the replacement text of the entity.
                if let Some(value) = (self.resolve_entity)(pat) {
                    // An entity that is referenced from its own replacement text, directly
                    // or through other entities, would be expanded endlessly. Charge each
                    // resolution plus each ancestor comparison weighted by the reference width
                    // so empty-leaf fan-out and deep unary chains cannot exhaust CPU while
                    // keeping peak value length small.
                    let reference_len = end + 1 - index;
                    let mut work = self.work.saturating_add(1);
                    let mut ancestor = expanding;
                    while let Some(frame) = ancestor {
                        if frame.name == pat {
                            return Err(EscapeError::RecursiveEntity(pat.to_string()));
                        }
                        work = work.saturating_add(reference_len);
                        ancestor = frame.parent;
                    }
                    // Everything that is still waiting to be processed after the entity
                    // reference that is replaced now: the rest of `input` and the rest
                    // of all inputs that we are nested in. `end + 1` skips `;`
                    let not_processed = not_processed.saturating_add(input.len() - (end + 1));
                    // Length of the value with the replacement text substituted in place
                    // of the entity reference. It can only grow by another expansion,
                    // which is checked in the same way, so the normalized value never
                    // gets longer than `max_expansion`
                    let expanded = self
                        .normalized
                        .len()
                        .saturating_add(not_processed)
                        .saturating_add(value.len());
                    if expanded > self.max_expansion || work > self.work_limit {
                        return Err(EscapeError::TooLargeEntityExpansion);
                    }
                    self.work = work;
                    let expansion = EntityExpansion {
                        name: pat,
                        parent: expanding,
                    };
                    self.normalize_attr_steps(
                        &mut value.as_bytes().iter(),
                        value,
                        0,
                        depth.saturating_sub(1),
                        not_processed,
                        Some(&expansion),
                    )?;
                } else {
                    return Err(EscapeError::UnrecognizedEntity(start..end, pat.to_string()));
                }
                Ok(end + 1) // +1 - skip `;`
            }
            // 3. For a white space character (#x20, #xD, #xA, #x9), append
            //    a space character (#x20) to the normalized value.
            // Space character (#x20) has no special meaning, so it is handled on step 4
            b'\t' => {
                self.normalized.push(' ');
                Ok(index + 1) // +1 - skip \t
            }
            _ => {
                let pos = (self.normalize_eol_step)(&mut self.normalized, input, index, ' ');
                // We should advance iterator because we may skip several characters
                for _ in 0..pos - index - 1 {
                    iter.next();
                }
                Ok(pos)
            }
        }
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////

/// Resolves predefined XML entities or all HTML5 entities depending on the feature
/// [`escape-html`](https://docs.rs/quick-xml/latest/quick_xml/#escape-html).
///
/// Behaves like [`resolve_xml_entity`] if feature is not enabled and as
/// [`resolve_html5_entity`] if enabled.
#[inline]
pub const fn resolve_predefined_entity(entity: &str) -> Option<&'static str> {
    #[cfg(not(feature = "escape-html"))]
    {
        resolve_xml_entity(entity)
    }

    #[cfg(feature = "escape-html")]
    {
        resolve_html5_entity(entity)
    }
}

/// Resolves predefined XML entities. If specified entity is not a predefined XML
/// entity, `None` is returned.
///
/// The complete list of predefined entities are defined in the [specification].
///
/// ```
/// # use quick_xml::escape::resolve_xml_entity;
/// # use pretty_assertions::assert_eq;
/// assert_eq!(resolve_xml_entity("lt"), Some("<"));
/// assert_eq!(resolve_xml_entity("gt"), Some(">"));
/// assert_eq!(resolve_xml_entity("amp"), Some("&"));
/// assert_eq!(resolve_xml_entity("apos"), Some("'"));
/// assert_eq!(resolve_xml_entity("quot"), Some("\""));
///
/// assert_eq!(resolve_xml_entity("foo"), None);
/// ```
///
/// [specification]: https://www.w3.org/TR/xml11/#sec-predefined-ent
pub const fn resolve_xml_entity(entity: &str) -> Option<&'static str> {
    // match over strings are not allowed in const functions
    let s = match entity.as_bytes() {
        b"lt" => "<",
        b"gt" => ">",
        b"amp" => "&",
        b"apos" => "'",
        b"quot" => "\"",
        _ => return None,
    };
    Some(s)
}

/// Resolves all HTML5 entities. For complete list see <https://dev.w3.org/html5/html-author/charref>.
#[cfg(feature = "escape-html")]
pub const fn resolve_html5_entity(entity: &str) -> Option<&'static str> {
    // values match https://html.spec.whatwg.org/entities.json
    // match over strings are not allowed in const functions
    //TODO: automate up-to-dating using https://html.spec.whatwg.org/entities.json
    //TODO: building this function increases compilation time by 10+ seconds (or 5x times)
    // Maybe this is because of very long match
    // See https://github.com/tafia/quick-xml/issues/763
    let s = match entity.as_bytes() {
        b"Tab" => "\u{09}",
        b"NewLine" => "\u{0A}",
        b"excl" => "\u{21}",
        b"quot" | b"QUOT" => "\u{22}",
        b"num" => "\u{23}",
        b"dollar" => "\u{24}",
        b"percnt" => "\u{25}",
        b"amp" | b"AMP" => "\u{26}",
        b"apos" => "\u{27}",
        b"lpar" => "\u{28}",
        b"rpar" => "\u{29}",
        b"ast" | b"midast" => "\u{2A}",
        b"plus" => "\u{2B}",
        b"comma" => "\u{2C}",
        b"period" => "\u{2E}",
        b"sol" => "\u{2F}",
        b"colon" => "\u{3A}",
        b"semi" => "\u{3B}",
        b"lt" | b"LT" => "\u{3C}",
        b"equals" => "\u{3D}",
        b"gt" | b"GT" => "\u{3E}",
        b"quest" => "\u{3F}",
        b"commat" => "\u{40}",
        b"lsqb" | b"lbrack" => "\u{5B}",
        b"bsol" => "\u{5C}",
        b"rsqb" | b"rbrack" => "\u{5D}",
        b"Hat" => "\u{5E}",
        b"lowbar" => "\u{5F}",
        b"grave" | b"DiacriticalGrave" => "\u{60}",
        b"lcub" | b"lbrace" => "\u{7B}",
        b"verbar" | b"vert" | b"VerticalLine" => "\u{7C}",
        b"rcub" | b"rbrace" => "\u{7D}",
        b"nbsp" | b"NonBreakingSpace" => "\u{A0}",
        b"iexcl" => "\u{A1}",
        b"cent" => "\u{A2}",
        b"pound" => "\u{A3}",
        b"curren" => "\u{A4}",
        b"yen" => "\u{A5}",
        b"brvbar" => "\u{A6}",
        b"sect" => "\u{A7}",
        b"Dot" | b"die" | b"DoubleDot" | b"uml" => "\u{A8}",
        b"copy" | b"COPY" => "\u{A9}",
        b"ordf" => "\u{AA}",
        b"laquo" => "\u{AB}",
        b"not" => "\u{AC}",
        b"shy" => "\u{AD}",
        b"reg" | b"circledR" | b"REG" => "\u{AE}",
        b"macr" | b"strns" => "\u{AF}",
        b"OverBar" => "\u{203E}",
        b"deg" => "\u{B0}",
        b"plusmn" | b"pm" | b"PlusMinus" => "\u{B1}",
        b"sup2" => "\u{B2}",
        b"sup3" => "\u{B3}",
        b"acute" | b"DiacriticalAcute" => "\u{B4}",
        b"micro" => "\u{B5}",
        b"para" => "\u{B6}",
        b"middot" | b"centerdot" | b"CenterDot" => "\u{B7}",
        b"cedil" | b"Cedilla" => "\u{B8}",
        b"sup1" => "\u{B9}",
        b"ordm" => "\u{BA}",
        b"raquo" => "\u{BB}",
        b"frac14" => "\u{BC}",
        b"frac12" | b"half" => "\u{BD}",
        b"frac34" => "\u{BE}",
        b"iquest" => "\u{BF}",
        b"Agrave" => "\u{C0}",
        b"Aacute" => "\u{C1}",
        b"Acirc" => "\u{C2}",
        b"Atilde" => "\u{C3}",
        b"Auml" => "\u{C4}",
        b"Aring" => "\u{C5}",
        b"AElig" => "\u{C6}",
        b"Ccedil" => "\u{C7}",
        b"Egrave" => "\u{C8}",
        b"Eacute" => "\u{C9}",
        b"Ecirc" => "\u{CA}",
        b"Euml" => "\u{CB}",
        b"Igrave" => "\u{CC}",
        b"Iacute" => "\u{CD}",
        b"Icirc" => "\u{CE}",
        b"Iuml" => "\u{CF}",
        b"ETH" => "\u{D0}",
        b"Ntilde" => "\u{D1}",
        b"Ograve" => "\u{D2}",
        b"Oacute" => "\u{D3}",
        b"Ocirc" => "\u{D4}",
        b"Otilde" => "\u{D5}",
        b"Ouml" => "\u{D6}",
        b"times" => "\u{D7}",
        b"Oslash" => "\u{D8}",
        b"Ugrave" => "\u{D9}",
        b"Uacute" => "\u{DA}",
        b"Ucirc" => "\u{DB}",
        b"Uuml" => "\u{DC}",
        b"Yacute" => "\u{DD}",
        b"THORN" => "\u{DE}",
        b"szlig" => "\u{DF}",
        b"agrave" => "\u{E0}",
        b"aacute" => "\u{E1}",
        b"acirc" => "\u{E2}",
        b"atilde" => "\u{E3}",
        b"auml" => "\u{E4}",
        b"aring" => "\u{E5}",
        b"aelig" => "\u{E6}",
        b"ccedil" => "\u{E7}",
        b"egrave" => "\u{E8}",
        b"eacute" => "\u{E9}",
        b"ecirc" => "\u{EA}",
        b"euml" => "\u{EB}",
        b"igrave" => "\u{EC}",
        b"iacute" => "\u{ED}",
        b"icirc" => "\u{EE}",
        b"iuml" => "\u{EF}",
        b"eth" => "\u{F0}",
        b"ntilde" => "\u{F1}",
        b"ograve" => "\u{F2}",
        b"oacute" => "\u{F3}",
        b"ocirc" => "\u{F4}",
        b"otilde" => "\u{F5}",
        b"ouml" => "\u{F6}",
        b"divide" | b"div" => "\u{F7}",
        b"oslash" => "\u{F8}",
        b"ugrave" => "\u{F9}",
        b"uacute" => "\u{FA}",
        b"ucirc" => "\u{FB}",
        b"uuml" => "\u{FC}",
        b"yacute" => "\u{FD}",
        b"thorn" => "\u{FE}",
        b"yuml" => "\u{FF}",
        b"Amacr" => "\u{100}",
        b"amacr" => "\u{101}",
        b"Abreve" => "\u{102}",
        b"abreve" => "\u{103}",
        b"Aogon" => "\u{104}",
        b"aogon" => "\u{105}",
        b"Cacute" => "\u{106}",
        b"cacute" => "\u{107}",
        b"Ccirc" => "\u{108}",
        b"ccirc" => "\u{109}",
        b"Cdot" => "\u{10A}",
        b"cdot" => "\u{10B}",
        b"Ccaron" => "\u{10C}",
        b"ccaron" => "\u{10D}",
        b"Dcaron" => "\u{10E}",
        b"dcaron" => "\u{10F}",
        b"Dstrok" => "\u{110}",
        b"dstrok" => "\u{111}",
        b"Emacr" => "\u{112}",
        b"emacr" => "\u{113}",
        b"Edot" => "\u{116}",
        b"edot" => "\u{117}",
        b"Eogon" => "\u{118}",
        b"eogon" => "\u{119}",
        b"Ecaron" => "\u{11A}",
        b"ecaron" => "\u{11B}",
        b"Gcirc" => "\u{11C}",
        b"gcirc" => "\u{11D}",
        b"Gbreve" => "\u{11E}",
        b"gbreve" => "\u{11F}",
        b"Gdot" => "\u{120}",
        b"gdot" => "\u{121}",
        b"Gcedil" => "\u{122}",
        b"Hcirc" => "\u{124}",
        b"hcirc" => "\u{125}",
        b"Hstrok" => "\u{126}",
        b"hstrok" => "\u{127}",
        b"Itilde" => "\u{128}",
        b"itilde" => "\u{129}",
        b"Imacr" => "\u{12A}",
        b"imacr" => "\u{12B}",
        b"Iogon" => "\u{12E}",
        b"iogon" => "\u{12F}",
        b"Idot" => "\u{130}",
        b"imath" | b"inodot" => "\u{131}",
        b"IJlig" => "\u{132}",
        b"ijlig" => "\u{133}",
        b"Jcirc" => "\u{134}",
        b"jcirc" => "\u{135}",
        b"Kcedil" => "\u{136}",
        b"kcedil" => "\u{137}",
        b"kgreen" => "\u{138}",
        b"Lacute" => "\u{139}",
        b"lacute" => "\u{13A}",
        b"Lcedil" => "\u{13B}",
        b"lcedil" => "\u{13C}",
        b"Lcaron" => "\u{13D}",
        b"lcaron" => "\u{13E}",
        b"Lmidot" => "\u{13F}",
        b"lmidot" => "\u{140}",
        b"Lstrok" => "\u{141}",
        b"lstrok" => "\u{142}",
        b"Nacute" => "\u{143}",
        b"nacute" => "\u{144}",
        b"Ncedil" => "\u{145}",
        b"ncedil" => "\u{146}",
        b"Ncaron" => "\u{147}",
        b"ncaron" => "\u{148}",
        b"napos" => "\u{149}",
        b"ENG" => "\u{14A}",
        b"eng" => "\u{14B}",
        b"Omacr" => "\u{14C}",
        b"omacr" => "\u{14D}",
        b"Odblac" => "\u{150}",
        b"odblac" => "\u{151}",
        b"OElig" => "\u{152}",
        b"oelig" => "\u{153}",
        b"Racute" => "\u{154}",
        b"racute" => "\u{155}",
        b"Rcedil" => "\u{156}",
        b"rcedil" => "\u{157}",
        b"Rcaron" => "\u{158}",
        b"rcaron" => "\u{159}",
        b"Sacute" => "\u{15A}",
        b"sacute" => "\u{15B}",
        b"Scirc" => "\u{15C}",
        b"scirc" => "\u{15D}",
        b"Scedil" => "\u{15E}",
        b"scedil" => "\u{15F}",
        b"Scaron" => "\u{160}",
        b"scaron" => "\u{161}",
        b"Tcedil" => "\u{162}",
        b"tcedil" => "\u{163}",
        b"Tcaron" => "\u{164}",
        b"tcaron" => "\u{165}",
        b"Tstrok" => "\u{166}",
        b"tstrok" => "\u{167}",
        b"Utilde" => "\u{168}",
        b"utilde" => "\u{169}",
        b"Umacr" => "\u{16A}",
        b"umacr" => "\u{16B}",
        b"Ubreve" => "\u{16C}",
        b"ubreve" => "\u{16D}",
        b"Uring" => "\u{16E}",
        b"uring" => "\u{16F}",
        b"Udblac" => "\u{170}",
        b"udblac" => "\u{171}",
        b"Uogon" => "\u{172}",
        b"uogon" => "\u{173}",
        b"Wcirc" => "\u{174}",
        b"wcirc" => "\u{175}",
        b"Ycirc" => "\u{176}",
        b"ycirc" => "\u{177}",
        b"Yuml" => "\u{178}",
        b"Zacute" => "\u{179}",
        b"zacute" => "\u{17A}",
        b"Zdot" => "\u{17B}",
        b"zdot" => "\u{17C}",
        b"Zcaron" => "\u{17D}",
        b"zcaron" => "\u{17E}",
        b"fnof" => "\u{192}",
        b"imped" => "\u{1B5}",
        b"gacute" => "\u{1F5}",
        b"jmath" => "\u{237}",
        b"circ" => "\u{2C6}",
        b"caron" | b"Hacek" => "\u{2C7}",
        b"breve" | b"Breve" => "\u{2D8}",
        b"dot" | b"DiacriticalDot" => "\u{2D9}",
        b"ring" => "\u{2DA}",
        b"ogon" => "\u{2DB}",
        b"tilde" | b"DiacriticalTilde" => "\u{2DC}",
        b"dblac" | b"DiacriticalDoubleAcute" => "\u{2DD}",
        b"DownBreve" => "\u{311}",
        b"UnderBar" => "\u{5F}",
        b"Alpha" => "\u{391}",
        b"Beta" => "\u{392}",
        b"Gamma" => "\u{393}",
        b"Delta" => "\u{394}",
        b"Epsilon" => "\u{395}",
        b"Zeta" => "\u{396}",
        b"Eta" => "\u{397}",
        b"Theta" => "\u{398}",
        b"Iota" => "\u{399}",
        b"Kappa" => "\u{39A}",
        b"Lambda" => "\u{39B}",
        b"Mu" => "\u{39C}",
        b"Nu" => "\u{39D}",
        b"Xi" => "\u{39E}",
        b"Omicron" => "\u{39F}",
        b"Pi" => "\u{3A0}",
        b"Rho" => "\u{3A1}",
        b"Sigma" => "\u{3A3}",
        b"Tau" => "\u{3A4}",
        b"Upsilon" => "\u{3A5}",
        b"Phi" => "\u{3A6}",
        b"Chi" => "\u{3A7}",
        b"Psi" => "\u{3A8}",
        b"Omega" => "\u{3A9}",
        b"alpha" => "\u{3B1}",
        b"beta" => "\u{3B2}",
        b"gamma" => "\u{3B3}",
        b"delta" => "\u{3B4}",
        b"epsiv" | b"varepsilon" => "\u{3F5}",
        b"epsilon" => "\u{3B5}",
        b"zeta" => "\u{3B6}",
        b"eta" => "\u{3B7}",
        b"theta" => "\u{3B8}",
        b"iota" => "\u{3B9}",
        b"kappa" => "\u{3BA}",
        b"lambda" => "\u{3BB}",
        b"mu" => "\u{3BC}",
        b"nu" => "\u{3BD}",
        b"xi" => "\u{3BE}",
        b"omicron" => "\u{3BF}",
        b"pi" => "\u{3C0}",
        b"rho" => "\u{3C1}",
        b"sigmav" | b"varsigma" | b"sigmaf" => "\u{3C2}",
        b"sigma" => "\u{3C3}",
        b"tau" => "\u{3C4}",
        b"upsi" | b"upsilon" => "\u{3C5}",
        b"phi" => "\u{3C6}",
        b"phiv" | b"varphi" => "\u{3D5}",
        b"chi" => "\u{3C7}",
        b"psi" => "\u{3C8}",
        b"omega" => "\u{3C9}",
        b"thetav" | b"vartheta" | b"thetasym" => "\u{3D1}",
        b"Upsi" | b"upsih" => "\u{3D2}",
        b"straightphi" => "\u{3D5}",
        b"piv" | b"varpi" => "\u{3D6}",
        b"Gammad" => "\u{3DC}",
        b"gammad" | b"digamma" => "\u{3DD}",
        b"kappav" | b"varkappa" => "\u{3F0}",
        b"rhov" | b"varrho" => "\u{3F1}",
        b"epsi" => "\u{3B5}",
        b"straightepsilon" => "\u{3F5}",
        b"bepsi" | b"backepsilon" => "\u{3F6}",
        b"IOcy" => "\u{401}",
        b"DJcy" => "\u{402}",
        b"GJcy" => "\u{403}",
        b"Jukcy" => "\u{404}",
        b"DScy" => "\u{405}",
        b"Iukcy" => "\u{406}",
        b"YIcy" => "\u{407}",
        b"Jsercy" => "\u{408}",
        b"LJcy" => "\u{409}",
        b"NJcy" => "\u{40A}",
        b"TSHcy" => "\u{40B}",
        b"KJcy" => "\u{40C}",
        b"Ubrcy" => "\u{40E}",
        b"DZcy" => "\u{40F}",
        b"Acy" => "\u{410}",
        b"Bcy" => "\u{411}",
        b"Vcy" => "\u{412}",
        b"Gcy" => "\u{413}",
        b"Dcy" => "\u{414}",
        b"IEcy" => "\u{415}",
        b"ZHcy" => "\u{416}",
        b"Zcy" => "\u{417}",
        b"Icy" => "\u{418}",
        b"Jcy" => "\u{419}",
        b"Kcy" => "\u{41A}",
        b"Lcy" => "\u{41B}",
        b"Mcy" => "\u{41C}",
        b"Ncy" => "\u{41D}",
        b"Ocy" => "\u{41E}",
        b"Pcy" => "\u{41F}",
        b"Rcy" => "\u{420}",
        b"Scy" => "\u{421}",
        b"Tcy" => "\u{422}",
        b"Ucy" => "\u{423}",
        b"Fcy" => "\u{424}",
        b"KHcy" => "\u{425}",
        b"TScy" => "\u{426}",
        b"CHcy" => "\u{427}",
        b"SHcy" => "\u{428}",
        b"SHCHcy" => "\u{429}",
        b"HARDcy" => "\u{42A}",
        b"Ycy" => "\u{42B}",
        b"SOFTcy" => "\u{42C}",
        b"Ecy" => "\u{42D}",
        b"YUcy" => "\u{42E}",
        b"YAcy" => "\u{42F}",
        b"acy" => "\u{430}",
        b"bcy" => "\u{431}",
        b"vcy" => "\u{432}",
        b"gcy" => "\u{433}",
        b"dcy" => "\u{434}",
        b"iecy" => "\u{435}",
        b"zhcy" => "\u{436}",
        b"zcy" => "\u{437}",
        b"icy" => "\u{438}",
        b"jcy" => "\u{439}",
        b"kcy" => "\u{43A}",
        b"lcy" => "\u{43B}",
        b"mcy" => "\u{43C}",
        b"ncy" => "\u{43D}",
        b"ocy" => "\u{43E}",
        b"pcy" => "\u{43F}",
        b"rcy" => "\u{440}",
        b"scy" => "\u{441}",
        b"tcy" => "\u{442}",
        b"ucy" => "\u{443}",
        b"fcy" => "\u{444}",
        b"khcy" => "\u{445}",
        b"tscy" => "\u{446}",
        b"chcy" => "\u{447}",
        b"shcy" => "\u{448}",
        b"shchcy" => "\u{449}",
        b"hardcy" => "\u{44A}",
        b"ycy" => "\u{44B}",
        b"softcy" => "\u{44C}",
        b"ecy" => "\u{44D}",
        b"yucy" => "\u{44E}",
        b"yacy" => "\u{44F}",
        b"iocy" => "\u{451}",
        b"djcy" => "\u{452}",
        b"gjcy" => "\u{453}",
        b"jukcy" => "\u{454}",
        b"dscy" => "\u{455}",
        b"iukcy" => "\u{456}",
        b"yicy" => "\u{457}",
        b"jsercy" => "\u{458}",
        b"ljcy" => "\u{459}",
        b"njcy" => "\u{45A}",
        b"tshcy" => "\u{45B}",
        b"kjcy" => "\u{45C}",
        b"ubrcy" => "\u{45E}",
        b"dzcy" => "\u{45F}",
        b"ensp" => "\u{2002}",
        b"emsp" => "\u{2003}",
        b"emsp13" => "\u{2004}",
        b"emsp14" => "\u{2005}",
        b"numsp" => "\u{2007}",
        b"puncsp" => "\u{2008}",
        b"thinsp" | b"ThinSpace" => "\u{2009}",
        b"hairsp" | b"VeryThinSpace" => "\u{200A}",
        b"ZeroWidthSpace"
        | b"NegativeVeryThinSpace"
        | b"NegativeThinSpace"
        | b"NegativeMediumSpace"
        | b"NegativeThickSpace" => "\u{200B}",
        b"zwnj" => "\u{200C}",
        b"zwj" => "\u{200D}",
        b"lrm" => "\u{200E}",
        b"rlm" => "\u{200F}",
        b"hyphen" | b"dash" => "\u{2010}",
        b"ndash" => "\u{2013}",
        b"mdash" => "\u{2014}",
        b"horbar" => "\u{2015}",
        b"Verbar" | b"Vert" => "\u{2016}",
        b"lsquo" | b"OpenCurlyQuote" => "\u{2018}",
        b"rsquo" | b"rsquor" | b"CloseCurlyQuote" => "\u{2019}",
        b"lsquor" | b"sbquo" => "\u{201A}",
        b"ldquo" | b"OpenCurlyDoubleQuote" => "\u{201C}",
        b"rdquo" | b"rdquor" | b"CloseCurlyDoubleQuote" => "\u{201D}",
        b"ldquor" | b"bdquo" => "\u{201E}",
        b"dagger" => "\u{2020}",
        b"Dagger" | b"ddagger" => "\u{2021}",
        b"bull" | b"bullet" => "\u{2022}",
        b"nldr" => "\u{2025}",
        b"hellip" | b"mldr" => "\u{2026}",
        b"permil" => "\u{2030}",
        b"pertenk" => "\u{2031}",
        b"prime" => "\u{2032}",
        b"Prime" => "\u{2033}",
        b"tprime" => "\u{2034}",
        b"bprime" | b"backprime" => "\u{2035}",
        b"lsaquo" => "\u{2039}",
        b"rsaquo" => "\u{203A}",
        b"oline" => "\u{203E}",
        b"caret" => "\u{2041}",
        b"hybull" => "\u{2043}",
        b"frasl" => "\u{2044}",
        b"bsemi" => "\u{204F}",
        b"qprime" => "\u{2057}",
        b"MediumSpace" => "\u{205F}",
        b"NoBreak" => "\u{2060}",
        b"ApplyFunction" | b"af" => "\u{2061}",
        b"InvisibleTimes" | b"it" => "\u{2062}",
        b"InvisibleComma" | b"ic" => "\u{2063}",
        b"euro" => "\u{20AC}",
        b"tdot" | b"TripleDot" => "\u{20DB}",
        b"DotDot" => "\u{20DC}",
        b"Copf" | b"complexes" => "\u{2102}",
        b"incare" => "\u{2105}",
        b"gscr" => "\u{210A}",
        b"hamilt" | b"HilbertSpace" | b"Hscr" => "\u{210B}",
        b"Hfr" | b"Poincareplane" => "\u{210C}",
        b"quaternions" | b"Hopf" => "\u{210D}",
        b"planckh" => "\u{210E}",
        b"planck" | b"hbar" | b"plankv" | b"hslash" => "\u{210F}",
        b"Iscr" | b"imagline" => "\u{2110}",
        b"image" | b"Im" | b"imagpart" | b"Ifr" => "\u{2111}",
        b"Lscr" | b"lagran" | b"Laplacetrf" => "\u{2112}",
        b"ell" => "\u{2113}",
        b"Nopf" | b"naturals" => "\u{2115}",
        b"numero" => "\u{2116}",
        b"copysr" => "\u{2117}",
        b"weierp" | b"wp" => "\u{2118}",
        b"Popf" | b"primes" => "\u{2119}",
        b"rationals" | b"Qopf" => "\u{211A}",
        b"Rscr" | b"realine" => "\u{211B}",
        b"real" | b"Re" | b"realpart" | b"Rfr" => "\u{211C}",
        b"reals" | b"Ropf" => "\u{211D}",
        b"rx" => "\u{211E}",
        b"trade" | b"TRADE" => "\u{2122}",
        b"integers" | b"Zopf" => "\u{2124}",
        b"ohm" => "\u{3A9}",
        b"mho" => "\u{2127}",
        b"Zfr" | b"zeetrf" => "\u{2128}",
        b"iiota" => "\u{2129}",
        b"angst" => "\u{C5}",
        b"bernou" | b"Bernoullis" | b"Bscr" => "\u{212C}",
        b"Cfr" | b"Cayleys" => "\u{212D}",
        b"escr" => "\u{212F}",
        b"Escr" | b"expectation" => "\u{2130}",
        b"Fscr" | b"Fouriertrf" => "\u{2131}",
        b"phmmat" | b"Mellintrf" | b"Mscr" => "\u{2133}",
        b"order" | b"orderof" | b"oscr" => "\u{2134}",
        b"alefsym" | b"aleph" => "\u{2135}",
        b"beth" => "\u{2136}",
        b"gimel" => "\u{2137}",
        b"daleth" => "\u{2138}",
        b"CapitalDifferentialD" | b"DD" => "\u{2145}",
        b"DifferentialD" | b"dd" => "\u{2146}",
        b"ExponentialE" | b"exponentiale" | b"ee" => "\u{2147}",
        b"ImaginaryI" | b"ii" => "\u{2148}",
        b"frac13" => "\u{2153}",
        b"frac23" => "\u{2154}",
        b"frac15" => "\u{2155}",
        b"frac25" => "\u{2156}",
        b"frac35" => "\u{2157}",
        b"frac45" => "\u{2158}",
        b"frac16" => "\u{2159}",
        b"frac56" => "\u{215A}",
        b"frac18" => "\u{215B}",
        b"frac38" => "\u{215C}",
        b"frac58" => "\u{215D}",
        b"frac78" => "\u{215E}",
        b"larr" | b"leftarrow" | b"LeftArrow" | b"slarr" | b"ShortLeftArrow" => "\u{2190}",
        b"uarr" | b"uparrow" | b"UpArrow" | b"ShortUpArrow" => "\u{2191}",
        b"rarr" | b"rightarrow" | b"RightArrow" | b"srarr" | b"ShortRightArrow" => "\u{2192}",
        b"darr" | b"downarrow" | b"DownArrow" | b"ShortDownArrow" => "\u{2193}",
        b"harr" | b"leftrightarrow" | b"LeftRightArrow" => "\u{2194}",
        b"varr" | b"updownarrow" | b"UpDownArrow" => "\u{2195}",
        b"nwarr" | b"UpperLeftArrow" | b"nwarrow" => "\u{2196}",
        b"nearr" | b"UpperRightArrow" | b"nearrow" => "\u{2197}",
        b"searr" | b"searrow" | b"LowerRightArrow" => "\u{2198}",
        b"swarr" | b"swarrow" | b"LowerLeftArrow" => "\u{2199}",
        b"nlarr" | b"nleftarrow" => "\u{219A}",
        b"nrarr" | b"nrightarrow" => "\u{219B}",
        b"rarrw" | b"rightsquigarrow" => "\u{219D}",
        b"Larr" | b"twoheadleftarrow" => "\u{219E}",
        b"Uarr" => "\u{219F}",
        b"Rarr" | b"twoheadrightarrow" => "\u{21A0}",
        b"Darr" => "\u{21A1}",
        b"larrtl" | b"leftarrowtail" => "\u{21A2}",
        b"rarrtl" | b"rightarrowtail" => "\u{21A3}",
        b"LeftTeeArrow" | b"mapstoleft" => "\u{21A4}",
        b"UpTeeArrow" | b"mapstoup" => "\u{21A5}",
        b"map" | b"RightTeeArrow" | b"mapsto" => "\u{21A6}",
        b"DownTeeArrow" | b"mapstodown" => "\u{21A7}",
        b"larrhk" | b"hookleftarrow" => "\u{21A9}",
        b"rarrhk" | b"hookrightarrow" => "\u{21AA}",
        b"larrlp" | b"looparrowleft" => "\u{21AB}",
        b"rarrlp" | b"looparrowright" => "\u{21AC}",
        b"harrw" | b"leftrightsquigarrow" => "\u{21AD}",
        b"nharr" | b"nleftrightarrow" => "\u{21AE}",
        b"lsh" | b"Lsh" => "\u{21B0}",
        b"rsh" | b"Rsh" => "\u{21B1}",
        b"ldsh" => "\u{21B2}",
        b"rdsh" => "\u{21B3}",
        b"crarr" => "\u{21B5}",
        b"cularr" | b"curvearrowleft" => "\u{21B6}",
        b"curarr" | b"curvearrowright" => "\u{21B7}",
        b"olarr" | b"circlearrowleft" => "\u{21BA}",
        b"orarr" | b"circlearrowright" => "\u{21BB}",
        b"lharu" | b"LeftVector" | b"leftharpoonup" => "\u{21BC}",
        b"lhard" | b"leftharpoondown" | b"DownLeftVector" => "\u{21BD}",
        b"uharr" | b"upharpoonright" | b"RightUpVector" => "\u{21BE}",
        b"uharl" | b"upharpoonleft" | b"LeftUpVector" => "\u{21BF}",
        b"rharu" | b"RightVector" | b"rightharpoonup" => "\u{21C0}",
        b"rhard" | b"rightharpoondown" | b"DownRightVector" => "\u{21C1}",
        b"dharr" | b"RightDownVector" | b"downharpoonright" => "\u{21C2}",
        b"dharl" | b"LeftDownVector" | b"downharpoonleft" => "\u{21C3}",
        b"rlarr" | b"rightleftarrows" | b"RightArrowLeftArrow" => "\u{21C4}",
        b"udarr" | b"UpArrowDownArrow" => "\u{21C5}",
        b"lrarr" | b"leftrightarrows" | b"LeftArrowRightArrow" => "\u{21C6}",
        b"llarr" | b"leftleftarrows" => "\u{21C7}",
        b"uuarr" | b"upuparrows" => "\u{21C8}",
        b"rrarr" | b"rightrightarrows" => "\u{21C9}",
        b"ddarr" | b"downdownarrows" => "\u{21CA}",
        b"lrhar" | b"ReverseEquilibrium" | b"leftrightharpoons" => "\u{21CB}",
        b"rlhar" | b"rightleftharpoons" | b"Equilibrium" => "\u{21CC}",
        b"nlArr" | b"nLeftarrow" => "\u{21CD}",
        b"nhArr" | b"nLeftrightarrow" => "\u{21CE}",
        b"nrArr" | b"nRightarrow" => "\u{21CF}",
        b"lArr" | b"Leftarrow" | b"DoubleLeftArrow" => "\u{21D0}",
        b"uArr" | b"Uparrow" | b"DoubleUpArrow" => "\u{21D1}",
        b"rArr" | b"Rightarrow" | b"Implies" | b"DoubleRightArrow" => "\u{21D2}",
        b"dArr" | b"Downarrow" | b"DoubleDownArrow" => "\u{21D3}",
        b"hArr" | b"Leftrightarrow" | b"DoubleLeftRightArrow" | b"iff" => "\u{21D4}",
        b"vArr" | b"Updownarrow" | b"DoubleUpDownArrow" => "\u{21D5}",
        b"nwArr" => "\u{21D6}",
        b"neArr" => "\u{21D7}",
        b"seArr" => "\u{21D8}",
        b"swArr" => "\u{21D9}",
        b"lAarr" | b"Lleftarrow" => "\u{21DA}",
        b"rAarr" | b"Rrightarrow" => "\u{21DB}",
        b"zigrarr" => "\u{21DD}",
        b"larrb" | b"LeftArrowBar" => "\u{21E4}",
        b"rarrb" | b"RightArrowBar" => "\u{21E5}",
        b"duarr" | b"DownArrowUpArrow" => "\u{21F5}",
        b"loarr" => "\u{21FD}",
        b"roarr" => "\u{21FE}",
        b"hoarr" => "\u{21FF}",
        b"forall" | b"ForAll" => "\u{2200}",
        b"comp" | b"complement" => "\u{2201}",
        b"part" | b"PartialD" => "\u{2202}",
        b"exist" | b"Exists" => "\u{2203}",
        b"nexist" | b"NotExists" | b"nexists" => "\u{2204}",
        b"empty" | b"emptyset" | b"emptyv" | b"varnothing" => "\u{2205}",
        b"nabla" | b"Del" => "\u{2207}",
        b"isin" | b"isinv" | b"Element" | b"in" => "\u{2208}",
        b"notin" | b"NotElement" | b"notinva" => "\u{2209}",
        b"niv" | b"ReverseElement" | b"ni" | b"SuchThat" => "\u{220B}",
        b"notni" | b"notniva" | b"NotReverseElement" => "\u{220C}",
        b"prod" | b"Product" => "\u{220F}",
        b"coprod" | b"Coproduct" => "\u{2210}",
        b"sum" | b"Sum" => "\u{2211}",
        b"minus" => "\u{2212}",
        b"mnplus" | b"mp" | b"MinusPlus" => "\u{2213}",
        b"plusdo" | b"dotplus" => "\u{2214}",
        b"setmn" | b"setminus" | b"Backslash" | b"ssetmn" | b"smallsetminus" => "\u{2216}",
        b"lowast" => "\u{2217}",
        b"compfn" | b"SmallCircle" => "\u{2218}",
        b"radic" | b"Sqrt" => "\u{221A}",
        b"prop" | b"propto" | b"Proportional" | b"vprop" | b"varpropto" => "\u{221D}",
        b"infin" => "\u{221E}",
        b"angrt" => "\u{221F}",
        b"ang" | b"angle" => "\u{2220}",
        b"angmsd" | b"measuredangle" => "\u{2221}",
        b"angsph" => "\u{2222}",
        b"mid" | b"VerticalBar" | b"smid" | b"shortmid" => "\u{2223}",
        b"nmid" | b"NotVerticalBar" | b"nsmid" | b"nshortmid" => "\u{2224}",
        b"par" | b"parallel" | b"DoubleVerticalBar" | b"spar" | b"shortparallel" => "\u{2225}",
        b"npar" | b"nparallel" | b"NotDoubleVerticalBar" | b"nspar" | b"nshortparallel" => {
            "\u{2226}"
        }
        b"and" | b"wedge" => "\u{2227}",
        b"or" | b"vee" => "\u{2228}",
        b"cap" => "\u{2229}",
        b"cup" => "\u{222A}",
        b"int" | b"Integral" => "\u{222B}",
        b"Int" => "\u{222C}",
        b"tint" | b"iiint" => "\u{222D}",
        b"conint" | b"oint" | b"ContourIntegral" => "\u{222E}",
        b"Conint" | b"DoubleContourIntegral" => "\u{222F}",
        b"Cconint" => "\u{2230}",
        b"cwint" => "\u{2231}",
        b"cwconint" | b"ClockwiseContourIntegral" => "\u{2232}",
        b"awconint" | b"CounterClockwiseContourIntegral" => "\u{2233}",
        b"there4" | b"therefore" | b"Therefore" => "\u{2234}",
        b"becaus" | b"because" | b"Because" => "\u{2235}",
        b"ratio" => "\u{2236}",
        b"Colon" | b"Proportion" => "\u{2237}",
        b"minusd" | b"dotminus" => "\u{2238}",
        b"mDDot" => "\u{223A}",
        b"homtht" => "\u{223B}",
        b"sim" | b"Tilde" | b"thksim" | b"thicksim" => "\u{223C}",
        b"bsim" | b"backsim" => "\u{223D}",
        b"ac" | b"mstpos" => "\u{223E}",
        b"acd" => "\u{223F}",
        b"wreath" | b"VerticalTilde" | b"wr" => "\u{2240}",
        b"nsim" | b"NotTilde" => "\u{2241}",
        b"esim" | b"EqualTilde" | b"eqsim" => "\u{2242}",
        b"sime" | b"TildeEqual" | b"simeq" => "\u{2243}",
        b"nsime" | b"nsimeq" | b"NotTildeEqual" => "\u{2244}",
        b"cong" | b"TildeFullEqual" => "\u{2245}",
        b"simne" => "\u{2246}",
        b"ncong" | b"NotTildeFullEqual" => "\u{2247}",
        b"asymp" | b"ap" | b"TildeTilde" | b"approx" | b"thkap" | b"thickapprox" => "\u{2248}",
        b"nap" | b"NotTildeTilde" | b"napprox" => "\u{2249}",
        b"ape" | b"approxeq" => "\u{224A}",
        b"apid" => "\u{224B}",
        b"bcong" | b"backcong" => "\u{224C}",
        b"asympeq" | b"CupCap" => "\u{224D}",
        b"bump" | b"HumpDownHump" | b"Bumpeq" => "\u{224E}",
        b"bumpe" | b"HumpEqual" | b"bumpeq" => "\u{224F}",
        b"esdot" | b"DotEqual" | b"doteq" => "\u{2250}",
        b"eDot" | b"doteqdot" => "\u{2251}",
        b"efDot" | b"fallingdotseq" => "\u{2252}",
        b"erDot" | b"risingdotseq" => "\u{2253}",
        b"colone" | b"coloneq" | b"Assign" => "\u{2254}",
        b"ecolon" | b"eqcolon" => "\u{2255}",
        b"ecir" | b"eqcirc" => "\u{2256}",
        b"cire" | b"circeq" => "\u{2257}",
        b"wedgeq" => "\u{2259}",
        b"veeeq" => "\u{225A}",
        b"trie" | b"triangleq" => "\u{225C}",
        b"equest" | b"questeq" => "\u{225F}",
        b"ne" | b"NotEqual" => "\u{2260}",
        b"equiv" | b"Congruent" => "\u{2261}",
        b"nequiv" | b"NotCongruent" => "\u{2262}",
        b"le" | b"leq" => "\u{2264}",
        b"ge" | b"GreaterEqual" | b"geq" => "\u{2265}",
        b"lE" | b"LessFullEqual" | b"leqq" => "\u{2266}",
        b"gE" | b"GreaterFullEqual" | b"geqq" => "\u{2267}",
        b"lnE" | b"lneqq" => "\u{2268}",
        b"gnE" | b"gneqq" => "\u{2269}",
        b"Lt" | b"NestedLessLess" | b"ll" => "\u{226A}",
        b"Gt" | b"NestedGreaterGreater" | b"gg" => "\u{226B}",
        b"twixt" | b"between" => "\u{226C}",
        b"NotCupCap" => "\u{226D}",
        b"nlt" | b"NotLess" | b"nless" => "\u{226E}",
        b"ngt" | b"NotGreater" | b"ngtr" => "\u{226F}",
        b"nle" | b"NotLessEqual" | b"nleq" => "\u{2270}",
        b"nge" | b"NotGreaterEqual" | b"ngeq" => "\u{2271}",
        b"lsim" | b"LessTilde" | b"lesssim" => "\u{2272}",
        b"gsim" | b"gtrsim" | b"GreaterTilde" => "\u{2273}",
        b"nlsim" | b"NotLessTilde" => "\u{2274}",
        b"ngsim" | b"NotGreaterTilde" => "\u{2275}",
        b"lg" | b"lessgtr" | b"LessGreater" => "\u{2276}",
        b"gl" | b"gtrless" | b"GreaterLess" => "\u{2277}",
        b"ntlg" | b"NotLessGreater" => "\u{2278}",
        b"ntgl" | b"NotGreaterLess" => "\u{2279}",
        b"pr" | b"Precedes" | b"prec" => "\u{227A}",
        b"sc" | b"Succeeds" | b"succ" => "\u{227B}",
        b"prcue" | b"PrecedesSlantEqual" | b"preccurlyeq" => "\u{227C}",
        b"sccue" | b"SucceedsSlantEqual" | b"succcurlyeq" => "\u{227D}",
        b"prsim" | b"precsim" | b"PrecedesTilde" => "\u{227E}",
        b"scsim" | b"succsim" | b"SucceedsTilde" => "\u{227F}",
        b"npr" | b"nprec" | b"NotPrecedes" => "\u{2280}",
        b"nsc" | b"nsucc" | b"NotSucceeds" => "\u{2281}",
        b"sub" | b"subset" => "\u{2282}",
        b"sup" | b"supset" | b"Superset" => "\u{2283}",
        b"nsub" => "\u{2284}",
        b"nsup" => "\u{2285}",
        b"sube" | b"SubsetEqual" | b"subseteq" => "\u{2286}",
        b"supe" | b"supseteq" | b"SupersetEqual" => "\u{2287}",
        b"nsube" | b"nsubseteq" | b"NotSubsetEqual" => "\u{2288}",
        b"nsupe" | b"nsupseteq" | b"NotSupersetEqual" => "\u{2289}",
        b"subne" | b"subsetneq" => "\u{228A}",
        b"supne" | b"supsetneq" => "\u{228B}",
        b"cupdot" => "\u{228D}",
        b"uplus" | b"UnionPlus" => "\u{228E}",
        b"sqsub" | b"SquareSubset" | b"sqsubset" => "\u{228F}",
        b"sqsup" | b"SquareSuperset" | b"sqsupset" => "\u{2290}",
        b"sqsube" | b"SquareSubsetEqual" | b"sqsubseteq" => "\u{2291}",
        b"sqsupe" | b"SquareSupersetEqual" | b"sqsupseteq" => "\u{2292}",
        b"sqcap" | b"SquareIntersection" => "\u{2293}",
        b"sqcup" | b"SquareUnion" => "\u{2294}",
        b"oplus" | b"CirclePlus" => "\u{2295}",
        b"ominus" | b"CircleMinus" => "\u{2296}",
        b"otimes" | b"CircleTimes" => "\u{2297}",
        b"osol" => "\u{2298}",
        b"odot" | b"CircleDot" => "\u{2299}",
        b"ocir" | b"circledcirc" => "\u{229A}",
        b"oast" | b"circledast" => "\u{229B}",
        b"odash" | b"circleddash" => "\u{229D}",
        b"plusb" | b"boxplus" => "\u{229E}",
        b"minusb" | b"boxminus" => "\u{229F}",
        b"timesb" | b"boxtimes" => "\u{22A0}",
        b"sdotb" | b"dotsquare" => "\u{22A1}",
        b"vdash" | b"RightTee" => "\u{22A2}",
        b"dashv" | b"LeftTee" => "\u{22A3}",
        b"top" | b"DownTee" => "\u{22A4}",
        b"bottom" | b"bot" | b"perp" | b"UpTee" => "\u{22A5}",
        b"models" => "\u{22A7}",
        b"vDash" | b"DoubleRightTee" => "\u{22A8}",
        b"Vdash" => "\u{22A9}",
        b"Vvdash" => "\u{22AA}",
        b"VDash" => "\u{22AB}",
        b"nvdash" => "\u{22AC}",
        b"nvDash" => "\u{22AD}",
        b"nVdash" => "\u{22AE}",
        b"nVDash" => "\u{22AF}",
        b"prurel" => "\u{22B0}",
        b"vltri" | b"vartriangleleft" | b"LeftTriangle" => "\u{22B2}",
        b"vrtri" | b"vartriangleright" | b"RightTriangle" => "\u{22B3}",
        b"ltrie" | b"trianglelefteq" | b"LeftTriangleEqual" => "\u{22B4}",
        b"rtrie" | b"trianglerighteq" | b"RightTriangleEqual" => "\u{22B5}",
        b"origof" => "\u{22B6}",
        b"imof" => "\u{22B7}",
        b"mumap" | b"multimap" => "\u{22B8}",
        b"hercon" => "\u{22B9}",
        b"intcal" | b"intercal" => "\u{22BA}",
        b"veebar" => "\u{22BB}",
        b"barvee" => "\u{22BD}",
        b"angrtvb" => "\u{22BE}",
        b"lrtri" => "\u{22BF}",
        b"xwedge" | b"Wedge" | b"bigwedge" => "\u{22C0}",
        b"xvee" | b"Vee" | b"bigvee" => "\u{22C1}",
        b"xcap" | b"Intersection" | b"bigcap" => "\u{22C2}",
        b"xcup" | b"Union" | b"bigcup" => "\u{22C3}",
        b"diam" | b"diamond" | b"Diamond" => "\u{22C4}",
        b"sdot" => "\u{22C5}",
        b"sstarf" | b"Star" => "\u{22C6}",
        b"divonx" | b"divideontimes" => "\u{22C7}",
        b"bowtie" => "\u{22C8}",
        b"ltimes" => "\u{22C9}",
        b"rtimes" => "\u{22CA}",
        b"lthree" | b"leftthreetimes" => "\u{22CB}",
        b"rthree" | b"rightthreetimes" => "\u{22CC}",
        b"bsime" | b"backsimeq" => "\u{22CD}",
        b"cuvee" | b"curlyvee" => "\u{22CE}",
        b"cuwed" | b"curlywedge" => "\u{22CF}",
        b"Sub" | b"Subset" => "\u{22D0}",
        b"Sup" | b"Supset" => "\u{22D1}",
        b"Cap" => "\u{22D2}",
        b"Cup" => "\u{22D3}",
        b"fork" | b"pitchfork" => "\u{22D4}",
        b"epar" => "\u{22D5}",
        b"ltdot" | b"lessdot" => "\u{22D6}",
        b"gtdot" | b"gtrdot" => "\u{22D7}",
        b"Ll" => "\u{22D8}",
        b"Gg" | b"ggg" => "\u{22D9}",
        b"leg" | b"LessEqualGreater" | b"lesseqgtr" => "\u{22DA}",
        b"gel" | b"gtreqless" | b"GreaterEqualLess" => "\u{22DB}",
        b"cuepr" | b"curlyeqprec" => "\u{22DE}",
        b"cuesc" | b"curlyeqsucc" => "\u{22DF}",
        b"nprcue" | b"NotPrecedesSlantEqual" => "\u{22E0}",
        b"nsccue" | b"NotSucceedsSlantEqual" => "\u{22E1}",
        b"nsqsube" | b"NotSquareSubsetEqual" => "\u{22E2}",
        b"nsqsupe" | b"NotSquareSupersetEqual" => "\u{22E3}",
        b"lnsim" => "\u{22E6}",
        b"gnsim" => "\u{22E7}",
        b"prnsim" | b"precnsim" => "\u{22E8}",
        b"scnsim" | b"succnsim" => "\u{22E9}",
        b"nltri" | b"ntriangleleft" | b"NotLeftTriangle" => "\u{22EA}",
        b"nrtri" | b"ntriangleright" | b"NotRightTriangle" => "\u{22EB}",
        b"nltrie" | b"ntrianglelefteq" | b"NotLeftTriangleEqual" => "\u{22EC}",
        b"nrtrie" | b"ntrianglerighteq" | b"NotRightTriangleEqual" => "\u{22ED}",
        b"vellip" => "\u{22EE}",
        b"ctdot" => "\u{22EF}",
        b"utdot" => "\u{22F0}",
        b"dtdot" => "\u{22F1}",
        b"disin" => "\u{22F2}",
        b"isinsv" => "\u{22F3}",
        b"isins" => "\u{22F4}",
        b"isindot" => "\u{22F5}",
        b"notinvc" => "\u{22F6}",
        b"notinvb" => "\u{22F7}",
        b"isinE" => "\u{22F9}",
        b"nisd" => "\u{22FA}",
        b"xnis" => "\u{22FB}",
        b"nis" => "\u{22FC}",
        b"notnivc" => "\u{22FD}",
        b"notnivb" => "\u{22FE}",
        b"barwed" | b"barwedge" => "\u{2305}",
        b"Barwed" | b"doublebarwedge" => "\u{2306}",
        b"lceil" | b"LeftCeiling" => "\u{2308}",
        b"rceil" | b"RightCeiling" => "\u{2309}",
        b"lfloor" | b"LeftFloor" => "\u{230A}",
        b"rfloor" | b"RightFloor" => "\u{230B}",
        b"drcrop" => "\u{230C}",
        b"dlcrop" => "\u{230D}",
        b"urcrop" => "\u{230E}",
        b"ulcrop" => "\u{230F}",
        b"bnot" => "\u{2310}",
        b"profline" => "\u{2312}",
        b"profsurf" => "\u{2313}",
        b"telrec" => "\u{2315}",
        b"target" => "\u{2316}",
        b"ulcorn" | b"ulcorner" => "\u{231C}",
        b"urcorn" | b"urcorner" => "\u{231D}",
        b"dlcorn" | b"llcorner" => "\u{231E}",
        b"drcorn" | b"lrcorner" => "\u{231F}",
        b"frown" | b"sfrown" => "\u{2322}",
        b"smile" | b"ssmile" => "\u{2323}",
        b"cylcty" => "\u{232D}",
        b"profalar" => "\u{232E}",
        b"topbot" => "\u{2336}",
        b"ovbar" => "\u{233D}",
        b"solbar" => "\u{233F}",
        b"angzarr" => "\u{237C}",
        b"lmoust" | b"lmoustache" => "\u{23B0}",
        b"rmoust" | b"rmoustache" => "\u{23B1}",
        b"tbrk" | b"OverBracket" => "\u{23B4}",
        b"bbrk" | b"UnderBracket" => "\u{23B5}",
        b"bbrktbrk" => "\u{23B6}",
        b"OverParenthesis" => "\u{23DC}",
        b"UnderParenthesis" => "\u{23DD}",
        b"OverBrace" => "\u{23DE}",
        b"UnderBrace" => "\u{23DF}",
        b"trpezium" => "\u{23E2}",
        b"elinters" => "\u{23E7}",
        b"blank" => "\u{2423}",
        b"oS" | b"circledS" => "\u{24C8}",
        b"boxh" | b"HorizontalLine" => "\u{2500}",
        b"boxv" => "\u{2502}",
        b"boxdr" => "\u{250C}",
        b"boxdl" => "\u{2510}",
        b"boxur" => "\u{2514}",
        b"boxul" => "\u{2518}",
        b"boxvr" => "\u{251C}",
        b"boxvl" => "\u{2524}",
        b"boxhd" => "\u{252C}",
        b"boxhu" => "\u{2534}",
        b"boxvh" => "\u{253C}",
        b"boxH" => "\u{2550}",
        b"boxV" => "\u{2551}",
        b"boxdR" => "\u{2552}",
        b"boxDr" => "\u{2553}",
        b"boxDR" => "\u{2554}",
        b"boxdL" => "\u{2555}",
        b"boxDl" => "\u{2556}",
        b"boxDL" => "\u{2557}",
        b"boxuR" => "\u{2558}",
        b"boxUr" => "\u{2559}",
        b"boxUR" => "\u{255A}",
        b"boxuL" => "\u{255B}",
        b"boxUl" => "\u{255C}",
        b"boxUL" => "\u{255D}",
        b"boxvR" => "\u{255E}",
        b"boxVr" => "\u{255F}",
        b"boxVR" => "\u{2560}",
        b"boxvL" => "\u{2561}",
        b"boxVl" => "\u{2562}",
        b"boxVL" => "\u{2563}",
        b"boxHd" => "\u{2564}",
        b"boxhD" => "\u{2565}",
        b"boxHD" => "\u{2566}",
        b"boxHu" => "\u{2567}",
        b"boxhU" => "\u{2568}",
        b"boxHU" => "\u{2569}",
        b"boxvH" => "\u{256A}",
        b"boxVh" => "\u{256B}",
        b"boxVH" => "\u{256C}",
        b"uhblk" => "\u{2580}",
        b"lhblk" => "\u{2584}",
        b"block" => "\u{2588}",
        b"blk14" => "\u{2591}",
        b"blk12" => "\u{2592}",
        b"blk34" => "\u{2593}",
        b"squ" | b"square" | b"Square" => "\u{25A1}",
        b"squf" | b"squarf" | b"blacksquare" | b"FilledVerySmallSquare" => "\u{25AA}",
        b"EmptyVerySmallSquare" => "\u{25AB}",
        b"rect" => "\u{25AD}",
        b"marker" => "\u{25AE}",
        b"fltns" => "\u{25B1}",
        b"xutri" | b"bigtriangleup" => "\u{25B3}",
        b"utrif" | b"blacktriangle" => "\u{25B4}",
        b"utri" | b"triangle" => "\u{25B5}",
        b"rtrif" | b"blacktriangleright" => "\u{25B8}",
        b"rtri" | b"triangleright" => "\u{25B9}",
        b"xdtri" | b"bigtriangledown" => "\u{25BD}",
        b"dtrif" | b"blacktriangledown" => "\u{25BE}",
        b"dtri" | b"triangledown" => "\u{25BF}",
        b"ltrif" | b"blacktriangleleft" => "\u{25C2}",
        b"ltri" | b"triangleleft" => "\u{25C3}",
        b"loz" | b"lozenge" => "\u{25CA}",
        b"cir" => "\u{25CB}",
        b"tridot" => "\u{25EC}",
        b"xcirc" | b"bigcirc" => "\u{25EF}",
        b"ultri" => "\u{25F8}",
        b"urtri" => "\u{25F9}",
        b"lltri" => "\u{25FA}",
        b"EmptySmallSquare" => "\u{25FB}",
        b"FilledSmallSquare" => "\u{25FC}",
        b"starf" | b"bigstar" => "\u{2605}",
        b"star" => "\u{2606}",
        b"phone" => "\u{260E}",
        b"female" => "\u{2640}",
        b"male" => "\u{2642}",
        b"spades" | b"spadesuit" => "\u{2660}",
        b"clubs" | b"clubsuit" => "\u{2663}",
        b"hearts" | b"heartsuit" => "\u{2665}",
        b"diams" | b"diamondsuit" => "\u{2666}",
        b"sung" => "\u{266A}",
        b"flat" => "\u{266D}",
        b"natur" | b"natural" => "\u{266E}",
        b"sharp" => "\u{266F}",
        b"check" | b"checkmark" => "\u{2713}",
        b"cross" => "\u{2717}",
        b"malt" | b"maltese" => "\u{2720}",
        b"sext" => "\u{2736}",
        b"VerticalSeparator" => "\u{2758}",
        b"lbbrk" => "\u{2772}",
        b"rbbrk" => "\u{2773}",
        b"lobrk" | b"LeftDoubleBracket" => "\u{27E6}",
        b"robrk" | b"RightDoubleBracket" => "\u{27E7}",
        b"lang" | b"LeftAngleBracket" | b"langle" => "\u{27E8}",
        b"rang" | b"RightAngleBracket" | b"rangle" => "\u{27E9}",
        b"Lang" => "\u{27EA}",
        b"Rang" => "\u{27EB}",
        b"loang" => "\u{27EC}",
        b"roang" => "\u{27ED}",
        b"xlarr" | b"longleftarrow" | b"LongLeftArrow" => "\u{27F5}",
        b"xrarr" | b"longrightarrow" | b"LongRightArrow" => "\u{27F6}",
        b"xharr" | b"longleftrightarrow" | b"LongLeftRightArrow" => "\u{27F7}",
        b"xlArr" | b"Longleftarrow" | b"DoubleLongLeftArrow" => "\u{27F8}",
        b"xrArr" | b"Longrightarrow" | b"DoubleLongRightArrow" => "\u{27F9}",
        b"xhArr" | b"Longleftrightarrow" | b"DoubleLongLeftRightArrow" => "\u{27FA}",
        b"xmap" | b"longmapsto" => "\u{27FC}",
        b"dzigrarr" => "\u{27FF}",
        b"nvlArr" => "\u{2902}",
        b"nvrArr" => "\u{2903}",
        b"nvHarr" => "\u{2904}",
        b"Map" => "\u{2905}",
        b"lbarr" => "\u{290C}",
        b"rbarr" | b"bkarow" => "\u{290D}",
        b"lBarr" => "\u{290E}",
        b"rBarr" | b"dbkarow" => "\u{290F}",
        b"RBarr" | b"drbkarow" => "\u{2910}",
        b"DDotrahd" => "\u{2911}",
        b"UpArrowBar" => "\u{2912}",
        b"DownArrowBar" => "\u{2913}",
        b"Rarrtl" => "\u{2916}",
        b"latail" => "\u{2919}",
        b"ratail" => "\u{291A}",
        b"lAtail" => "\u{291B}",
        b"rAtail" => "\u{291C}",
        b"larrfs" => "\u{291D}",
        b"rarrfs" => "\u{291E}",
        b"larrbfs" => "\u{291F}",
        b"rarrbfs" => "\u{2920}",
        b"nwarhk" => "\u{2923}",
        b"nearhk" => "\u{2924}",
        b"searhk" | b"hksearow" => "\u{2925}",
        b"swarhk" | b"hkswarow" => "\u{2926}",
        b"nwnear" => "\u{2927}",
        b"nesear" | b"toea" => "\u{2928}",
        b"seswar" | b"tosa" => "\u{2929}",
        b"swnwar" => "\u{292A}",
        b"rarrc" => "\u{2933}",
        b"cudarrr" => "\u{2935}",
        b"ldca" => "\u{2936}",
        b"rdca" => "\u{2937}",
        b"cudarrl" => "\u{2938}",
        b"larrpl" => "\u{2939}",
        b"curarrm" => "\u{293C}",
        b"cularrp" => "\u{293D}",
        b"rarrpl" => "\u{2945}",
        b"harrcir" => "\u{2948}",
        b"Uarrocir" => "\u{2949}",
        b"lurdshar" => "\u{294A}",
        b"ldrushar" => "\u{294B}",
        b"LeftRightVector" => "\u{294E}",
        b"RightUpDownVector" => "\u{294F}",
        b"DownLeftRightVector" => "\u{2950}",
        b"LeftUpDownVector" => "\u{2951}",
        b"LeftVectorBar" => "\u{2952}",
        b"RightVectorBar" => "\u{2953}",
        b"RightUpVectorBar" => "\u{2954}",
        b"RightDownVectorBar" => "\u{2955}",
        b"DownLeftVectorBar" => "\u{2956}",
        b"DownRightVectorBar" => "\u{2957}",
        b"LeftUpVectorBar" => "\u{2958}",
        b"LeftDownVectorBar" => "\u{2959}",
        b"LeftTeeVector" => "\u{295A}",
        b"RightTeeVector" => "\u{295B}",
        b"RightUpTeeVector" => "\u{295C}",
        b"RightDownTeeVector" => "\u{295D}",
        b"DownLeftTeeVector" => "\u{295E}",
        b"DownRightTeeVector" => "\u{295F}",
        b"LeftUpTeeVector" => "\u{2960}",
        b"LeftDownTeeVector" => "\u{2961}",
        b"lHar" => "\u{2962}",
        b"uHar" => "\u{2963}",
        b"rHar" => "\u{2964}",
        b"dHar" => "\u{2965}",
        b"luruhar" => "\u{2966}",
        b"ldrdhar" => "\u{2967}",
        b"ruluhar" => "\u{2968}",
        b"rdldhar" => "\u{2969}",
        b"lharul" => "\u{296A}",
        b"llhard" => "\u{296B}",
        b"rharul" => "\u{296C}",
        b"lrhard" => "\u{296D}",
        b"udhar" | b"UpEquilibrium" => "\u{296E}",
        b"duhar" | b"ReverseUpEquilibrium" => "\u{296F}",
        b"RoundImplies" => "\u{2970}",
        b"erarr" => "\u{2971}",
        b"simrarr" => "\u{2972}",
        b"larrsim" => "\u{2973}",
        b"rarrsim" => "\u{2974}",
        b"rarrap" => "\u{2975}",
        b"ltlarr" => "\u{2976}",
        b"gtrarr" => "\u{2978}",
        b"subrarr" => "\u{2979}",
        b"suplarr" => "\u{297B}",
        b"lfisht" => "\u{297C}",
        b"rfisht" => "\u{297D}",
        b"ufisht" => "\u{297E}",
        b"dfisht" => "\u{297F}",
        b"lopar" => "\u{2985}",
        b"ropar" => "\u{2986}",
        b"lbrke" => "\u{298B}",
        b"rbrke" => "\u{298C}",
        b"lbrkslu" => "\u{298D}",
        b"rbrksld" => "\u{298E}",
        b"lbrksld" => "\u{298F}",
        b"rbrkslu" => "\u{2990}",
        b"langd" => "\u{2991}",
        b"rangd" => "\u{2992}",
        b"lparlt" => "\u{2993}",
        b"rpargt" => "\u{2994}",
        b"gtlPar" => "\u{2995}",
        b"ltrPar" => "\u{2996}",
        b"vzigzag" => "\u{299A}",
        b"vangrt" => "\u{299C}",
        b"angrtvbd" => "\u{299D}",
        b"ange" => "\u{29A4}",
        b"range" => "\u{29A5}",
        b"dwangle" => "\u{29A6}",
        b"uwangle" => "\u{29A7}",
        b"angmsdaa" => "\u{29A8}",
        b"angmsdab" => "\u{29A9}",
        b"angmsdac" => "\u{29AA}",
        b"angmsdad" => "\u{29AB}",
        b"angmsdae" => "\u{29AC}",
        b"angmsdaf" => "\u{29AD}",
        b"angmsdag" => "\u{29AE}",
        b"angmsdah" => "\u{29AF}",
        b"bemptyv" => "\u{29B0}",
        b"demptyv" => "\u{29B1}",
        b"cemptyv" => "\u{29B2}",
        b"raemptyv" => "\u{29B3}",
        b"laemptyv" => "\u{29B4}",
        b"ohbar" => "\u{29B5}",
        b"omid" => "\u{29B6}",
        b"opar" => "\u{29B7}",
        b"operp" => "\u{29B9}",
        b"olcross" => "\u{29BB}",
        b"odsold" => "\u{29BC}",
        b"olcir" => "\u{29BE}",
        b"ofcir" => "\u{29BF}",
        b"olt" => "\u{29C0}",
        b"ogt" => "\u{29C1}",
        b"cirscir" => "\u{29C2}",
        b"cirE" => "\u{29C3}",
        b"solb" => "\u{29C4}",
        b"bsolb" => "\u{29C5}",
        b"boxbox" => "\u{29C9}",
        b"trisb" => "\u{29CD}",
        b"rtriltri" => "\u{29CE}",
        b"LeftTriangleBar" => "\u{29CF}",
        b"RightTriangleBar" => "\u{29D0}",
        b"race" => "\u{223D}\u{331}",
        b"iinfin" => "\u{29DC}",
        b"infintie" => "\u{29DD}",
        b"nvinfin" => "\u{29DE}",
        b"eparsl" => "\u{29E3}",
        b"smeparsl" => "\u{29E4}",
        b"eqvparsl" => "\u{29E5}",
        b"lozf" | b"blacklozenge" => "\u{29EB}",
        b"RuleDelayed" => "\u{29F4}",
        b"dsol" => "\u{29F6}",
        b"xodot" | b"bigodot" => "\u{2A00}",
        b"xoplus" | b"bigoplus" => "\u{2A01}",
        b"xotime" | b"bigotimes" => "\u{2A02}",
        b"xuplus" | b"biguplus" => "\u{2A04}",
        b"xsqcup" | b"bigsqcup" => "\u{2A06}",
        b"qint" | b"iiiint" => "\u{2A0C}",
        b"fpartint" => "\u{2A0D}",
        b"cirfnint" => "\u{2A10}",
        b"awint" => "\u{2A11}",
        b"rppolint" => "\u{2A12}",
        b"scpolint" => "\u{2A13}",
        b"npolint" => "\u{2A14}",
        b"pointint" => "\u{2A15}",
        b"quatint" => "\u{2A16}",
        b"intlarhk" => "\u{2A17}",
        b"pluscir" => "\u{2A22}",
        b"plusacir" => "\u{2A23}",
        b"simplus" => "\u{2A24}",
        b"plusdu" => "\u{2A25}",
        b"plussim" => "\u{2A26}",
        b"plustwo" => "\u{2A27}",
        b"mcomma" => "\u{2A29}",
        b"minusdu" => "\u{2A2A}",
        b"loplus" => "\u{2A2D}",
        b"roplus" => "\u{2A2E}",
        b"Cross" => "\u{2A2F}",
        b"timesd" => "\u{2A30}",
        b"timesbar" => "\u{2A31}",
        b"smashp" => "\u{2A33}",
        b"lotimes" => "\u{2A34}",
        b"rotimes" => "\u{2A35}",
        b"otimesas" => "\u{2A36}",
        b"Otimes" => "\u{2A37}",
        b"odiv" => "\u{2A38}",
        b"triplus" => "\u{2A39}",
        b"triminus" => "\u{2A3A}",
        b"tritime" => "\u{2A3B}",
        b"iprod" | b"intprod" => "\u{2A3C}",
        b"amalg" => "\u{2A3F}",
        b"capdot" => "\u{2A40}",
        b"ncup" => "\u{2A42}",
        b"ncap" => "\u{2A43}",
        b"capand" => "\u{2A44}",
        b"cupor" => "\u{2A45}",
        b"cupcap" => "\u{2A46}",
        b"capcup" => "\u{2A47}",
        b"cupbrcap" => "\u{2A48}",
        b"capbrcup" => "\u{2A49}",
        b"cupcup" => "\u{2A4A}",
        b"capcap" => "\u{2A4B}",
        b"ccups" => "\u{2A4C}",
        b"ccaps" => "\u{2A4D}",
        b"ccupssm" => "\u{2A50}",
        b"And" => "\u{2A53}",
        b"Or" => "\u{2A54}",
        b"andand" => "\u{2A55}",
        b"oror" => "\u{2A56}",
        b"orslope" => "\u{2A57}",
        b"andslope" => "\u{2A58}",
        b"andv" => "\u{2A5A}",
        b"orv" => "\u{2A5B}",
        b"andd" => "\u{2A5C}",
        b"ord" => "\u{2A5D}",
        b"wedbar" => "\u{2A5F}",
        b"sdote" => "\u{2A66}",
        b"simdot" => "\u{2A6A}",
        b"congdot" => "\u{2A6D}",
        b"easter" => "\u{2A6E}",
        b"apacir" => "\u{2A6F}",
        b"apE" => "\u{2A70}",
        b"eplus" => "\u{2A71}",
        b"pluse" => "\u{2A72}",
        b"Esim" => "\u{2A73}",
        b"Colone" => "\u{2A74}",
        b"Equal" => "\u{2A75}",
        b"eDDot" | b"ddotseq" => "\u{2A77}",
        b"equivDD" => "\u{2A78}",
        b"ltcir" => "\u{2A79}",
        b"gtcir" => "\u{2A7A}",
        b"ltquest" => "\u{2A7B}",
        b"gtquest" => "\u{2A7C}",
        b"les" | b"LessSlantEqual" | b"leqslant" => "\u{2A7D}",
        b"ges" | b"GreaterSlantEqual" | b"geqslant" => "\u{2A7E}",
        b"lesdot" => "\u{2A7F}",
        b"gesdot" => "\u{2A80}",
        b"lesdoto" => "\u{2A81}",
        b"gesdoto" => "\u{2A82}",
        b"lesdotor" => "\u{2A83}",
        b"gesdotol" => "\u{2A84}",
        b"lap" | b"lessapprox" => "\u{2A85}",
        b"gap" | b"gtrapprox" => "\u{2A86}",
        b"lne" | b"lneq" => "\u{2A87}",
        b"gne" | b"gneq" => "\u{2A88}",
        b"lnap" | b"lnapprox" => "\u{2A89}",
        b"gnap" | b"gnapprox" => "\u{2A8A}",
        b"lEg" | b"lesseqqgtr" => "\u{2A8B}",
        b"gEl" | b"gtreqqless" => "\u{2A8C}",
        b"lsime" => "\u{2A8D}",
        b"gsime" => "\u{2A8E}",
        b"lsimg" => "\u{2A8F}",
        b"gsiml" => "\u{2A90}",
        b"lgE" => "\u{2A91}",
        b"glE" => "\u{2A92}",
        b"lesges" => "\u{2A93}",
        b"gesles" => "\u{2A94}",
        b"els" | b"eqslantless" => "\u{2A95}",
        b"egs" | b"eqslantgtr" => "\u{2A96}",
        b"elsdot" => "\u{2A97}",
        b"egsdot" => "\u{2A98}",
        b"el" => "\u{2A99}",
        b"eg" => "\u{2A9A}",
        b"siml" => "\u{2A9D}",
        b"simg" => "\u{2A9E}",
        b"simlE" => "\u{2A9F}",
        b"simgE" => "\u{2AA0}",
        b"LessLess" => "\u{2AA1}",
        b"GreaterGreater" => "\u{2AA2}",
        b"glj" => "\u{2AA4}",
        b"gla" => "\u{2AA5}",
        b"ltcc" => "\u{2AA6}",
        b"gtcc" => "\u{2AA7}",
        b"lescc" => "\u{2AA8}",
        b"gescc" => "\u{2AA9}",
        b"smt" => "\u{2AAA}",
        b"lat" => "\u{2AAB}",
        b"smte" => "\u{2AAC}",
        b"late" => "\u{2AAD}",
        b"bumpE" => "\u{2AAE}",
        b"pre" | b"preceq" | b"PrecedesEqual" => "\u{2AAF}",
        b"sce" | b"succeq" | b"SucceedsEqual" => "\u{2AB0}",
        b"prE" => "\u{2AB3}",
        b"scE" => "\u{2AB4}",
        b"prnE" | b"precneqq" => "\u{2AB5}",
        b"scnE" | b"succneqq" => "\u{2AB6}",
        b"prap" | b"precapprox" => "\u{2AB7}",
        b"scap" | b"succapprox" => "\u{2AB8}",
        b"prnap" | b"precnapprox" => "\u{2AB9}",
        b"scnap" | b"succnapprox" => "\u{2ABA}",
        b"Pr" => "\u{2ABB}",
        b"Sc" => "\u{2ABC}",
        b"subdot" => "\u{2ABD}",
        b"supdot" => "\u{2ABE}",
        b"subplus" => "\u{2ABF}",
        b"supplus" => "\u{2AC0}",
        b"submult" => "\u{2AC1}",
        b"supmult" => "\u{2AC2}",
        b"subedot" => "\u{2AC3}",
        b"supedot" => "\u{2AC4}",
        b"subE" | b"subseteqq" => "\u{2AC5}",
        b"supE" | b"supseteqq" => "\u{2AC6}",
        b"subsim" => "\u{2AC7}",
        b"supsim" => "\u{2AC8}",
        b"subnE" | b"subsetneqq" => "\u{2ACB}",
        b"supnE" | b"supsetneqq" => "\u{2ACC}",
        b"csub" => "\u{2ACF}",
        b"csup" => "\u{2AD0}",
        b"csube" => "\u{2AD1}",
        b"csupe" => "\u{2AD2}",
        b"subsup" => "\u{2AD3}",
        b"supsub" => "\u{2AD4}",
        b"subsub" => "\u{2AD5}",
        b"supsup" => "\u{2AD6}",
        b"suphsub" => "\u{2AD7}",
        b"supdsub" => "\u{2AD8}",
        b"forkv" => "\u{2AD9}",
        b"topfork" => "\u{2ADA}",
        b"mlcp" => "\u{2ADB}",
        b"Dashv" | b"DoubleLeftTee" => "\u{2AE4}",
        b"Vdashl" => "\u{2AE6}",
        b"Barv" => "\u{2AE7}",
        b"vBar" => "\u{2AE8}",
        b"vBarv" => "\u{2AE9}",
        b"Vbar" => "\u{2AEB}",
        b"Not" => "\u{2AEC}",
        b"bNot" => "\u{2AED}",
        b"rnmid" => "\u{2AEE}",
        b"cirmid" => "\u{2AEF}",
        b"midcir" => "\u{2AF0}",
        b"topcir" => "\u{2AF1}",
        b"nhpar" => "\u{2AF2}",
        b"parsim" => "\u{2AF3}",
        b"parsl" => "\u{2AFD}",
        b"fflig" => "\u{FB00}",
        b"filig" => "\u{FB01}",
        b"fllig" => "\u{FB02}",
        b"ffilig" => "\u{FB03}",
        b"ffllig" => "\u{FB04}",
        b"Ascr" => "\u{1D49C}",
        b"Cscr" => "\u{1D49E}",
        b"Dscr" => "\u{1D49F}",
        b"Gscr" => "\u{1D4A2}",
        b"Jscr" => "\u{1D4A5}",
        b"Kscr" => "\u{1D4A6}",
        b"Nscr" => "\u{1D4A9}",
        b"Oscr" => "\u{1D4AA}",
        b"Pscr" => "\u{1D4AB}",
        b"Qscr" => "\u{1D4AC}",
        b"Sscr" => "\u{1D4AE}",
        b"Tscr" => "\u{1D4AF}",
        b"Uscr" => "\u{1D4B0}",
        b"Vscr" => "\u{1D4B1}",
        b"Wscr" => "\u{1D4B2}",
        b"Xscr" => "\u{1D4B3}",
        b"Yscr" => "\u{1D4B4}",
        b"Zscr" => "\u{1D4B5}",
        b"ascr" => "\u{1D4B6}",
        b"bscr" => "\u{1D4B7}",
        b"cscr" => "\u{1D4B8}",
        b"dscr" => "\u{1D4B9}",
        b"fscr" => "\u{1D4BB}",
        b"hscr" => "\u{1D4BD}",
        b"iscr" => "\u{1D4BE}",
        b"jscr" => "\u{1D4BF}",
        b"kscr" => "\u{1D4C0}",
        b"lscr" => "\u{1D4C1}",
        b"mscr" => "\u{1D4C2}",
        b"nscr" => "\u{1D4C3}",
        b"pscr" => "\u{1D4C5}",
        b"qscr" => "\u{1D4C6}",
        b"rscr" => "\u{1D4C7}",
        b"sscr" => "\u{1D4C8}",
        b"tscr" => "\u{1D4C9}",
        b"uscr" => "\u{1D4CA}",
        b"vscr" => "\u{1D4CB}",
        b"wscr" => "\u{1D4CC}",
        b"xscr" => "\u{1D4CD}",
        b"yscr" => "\u{1D4CE}",
        b"zscr" => "\u{1D4CF}",
        b"Afr" => "\u{1D504}",
        b"Bfr" => "\u{1D505}",
        b"Dfr" => "\u{1D507}",
        b"Efr" => "\u{1D508}",
        b"Ffr" => "\u{1D509}",
        b"Gfr" => "\u{1D50A}",
        b"Jfr" => "\u{1D50D}",
        b"Kfr" => "\u{1D50E}",
        b"Lfr" => "\u{1D50F}",
        b"Mfr" => "\u{1D510}",
        b"Nfr" => "\u{1D511}",
        b"Ofr" => "\u{1D512}",
        b"Pfr" => "\u{1D513}",
        b"Qfr" => "\u{1D514}",
        b"Sfr" => "\u{1D516}",
        b"Tfr" => "\u{1D517}",
        b"Ufr" => "\u{1D518}",
        b"Vfr" => "\u{1D519}",
        b"Wfr" => "\u{1D51A}",
        b"Xfr" => "\u{1D51B}",
        b"Yfr" => "\u{1D51C}",
        b"afr" => "\u{1D51E}",
        b"bfr" => "\u{1D51F}",
        b"cfr" => "\u{1D520}",
        b"dfr" => "\u{1D521}",
        b"efr" => "\u{1D522}",
        b"ffr" => "\u{1D523}",
        b"gfr" => "\u{1D524}",
        b"hfr" => "\u{1D525}",
        b"ifr" => "\u{1D526}",
        b"jfr" => "\u{1D527}",
        b"kfr" => "\u{1D528}",
        b"lfr" => "\u{1D529}",
        b"mfr" => "\u{1D52A}",
        b"nfr" => "\u{1D52B}",
        b"ofr" => "\u{1D52C}",
        b"pfr" => "\u{1D52D}",
        b"qfr" => "\u{1D52E}",
        b"rfr" => "\u{1D52F}",
        b"sfr" => "\u{1D530}",
        b"tfr" => "\u{1D531}",
        b"ufr" => "\u{1D532}",
        b"vfr" => "\u{1D533}",
        b"wfr" => "\u{1D534}",
        b"xfr" => "\u{1D535}",
        b"yfr" => "\u{1D536}",
        b"zfr" => "\u{1D537}",
        b"Aopf" => "\u{1D538}",
        b"Bopf" => "\u{1D539}",
        b"Dopf" => "\u{1D53B}",
        b"Eopf" => "\u{1D53C}",
        b"Fopf" => "\u{1D53D}",
        b"Gopf" => "\u{1D53E}",
        b"Iopf" => "\u{1D540}",
        b"Jopf" => "\u{1D541}",
        b"Kopf" => "\u{1D542}",
        b"Lopf" => "\u{1D543}",
        b"Mopf" => "\u{1D544}",
        b"Oopf" => "\u{1D546}",
        b"Sopf" => "\u{1D54A}",
        b"Topf" => "\u{1D54B}",
        b"Uopf" => "\u{1D54C}",
        b"Vopf" => "\u{1D54D}",
        b"Wopf" => "\u{1D54E}",
        b"Xopf" => "\u{1D54F}",
        b"Yopf" => "\u{1D550}",
        b"aopf" => "\u{1D552}",
        b"bopf" => "\u{1D553}",
        b"copf" => "\u{1D554}",
        b"dopf" => "\u{1D555}",
        b"eopf" => "\u{1D556}",
        b"fopf" => "\u{1D557}",
        b"gopf" => "\u{1D558}",
        b"hopf" => "\u{1D559}",
        b"iopf" => "\u{1D55A}",
        b"jopf" => "\u{1D55B}",
        b"kopf" => "\u{1D55C}",
        b"lopf" => "\u{1D55D}",
        b"mopf" => "\u{1D55E}",
        b"nopf" => "\u{1D55F}",
        b"oopf" => "\u{1D560}",
        b"popf" => "\u{1D561}",
        b"qopf" => "\u{1D562}",
        b"ropf" => "\u{1D563}",
        b"sopf" => "\u{1D564}",
        b"topf" => "\u{1D565}",
        b"uopf" => "\u{1D566}",
        b"vopf" => "\u{1D567}",
        b"wopf" => "\u{1D568}",
        b"xopf" => "\u{1D569}",
        b"yopf" => "\u{1D56A}",
        b"zopf" => "\u{1D56B}",
        _ => return None,
    };
    Some(s)
}

pub(crate) fn parse_number(num: &str) -> Result<char, ParseCharRefError> {
    let code = if let Some(hex) = num.strip_prefix('x') {
        from_str_radix(hex, 16)?
    } else {
        from_str_radix(num, 10)?
    };
    if matches!(code, 0 | 0xFFFE | 0xFFFF) {
        return Err(ParseCharRefError::IllegalCharacter(code));
    }
    match std::char::from_u32(code) {
        Some(c) => Ok(c),
        None => Err(ParseCharRefError::InvalidCodepoint(code)),
    }
}

#[inline]
fn from_str_radix(src: &str, radix: u32) -> Result<u32, ParseCharRefError> {
    match src.as_bytes().first().copied() {
        // We should not allow sign numbers, but u32::from_str_radix will accept `+`.
        // We also handle `-` to be consistent in returned errors
        Some(b'+') | Some(b'-') => Err(ParseCharRefError::UnexpectedSign),
        _ => u32::from_str_radix(src, radix).map_err(ParseCharRefError::InvalidNumber),
    }
}

////////////////////////////////////////////////////////////////////////////////////////////////////

#[cfg(test)]
mod normalization {
    use super::*;

    mod eol {
        use super::*;

        mod xml11 {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn empty() {
                assert_eq!(normalize_xml11_eols(""), "");
            }

            #[test]
            fn already_normalized() {
                assert_eq!(
                    normalize_xml11_eols("\nalready \n\n normalized\n"),
                    "\nalready \n\n normalized\n",
                );
            }

            #[test]
            fn cr_lf() {
                assert_eq!(
                    normalize_xml11_eols("\r\nsome\r\n\r\ntext"),
                    "\nsome\n\ntext"
                );
            }

            #[test]
            fn cr_u0085() {
                assert_eq!(
                    normalize_xml11_eols("\r\u{0085}some\r\u{0085}\r\u{0085}text"),
                    "\nsome\n\ntext",
                );
            }

            #[test]
            fn u0085() {
                assert_eq!(
                    normalize_xml11_eols("\u{0085}some\u{0085}\u{0085}text"),
                    "\nsome\n\ntext",
                );
            }

            #[test]
            fn u2028() {
                assert_eq!(
                    normalize_xml11_eols("\u{2028}some\u{2028}\u{2028}text"),
                    "\nsome\n\ntext",
                );
            }

            #[test]
            fn mixed() {
                assert_eq!(
                    normalize_xml11_eols("\r\r\r\u{2028}\n\r\nsome\n\u{0085}\r\u{0085}text"),
                    "\n\n\n\n\n\nsome\n\n\ntext",
                );
            }

            #[test]
            fn utf8_0xc2() {
                // All possible characters encoded in 2 bytes in UTF-8 which first byte is 0xC2 (0b11000010)
                // Second byte follows the pattern 10xxxxxx
                let first = std::str::from_utf8(&[0b11000010, 0b10000000])
                    .unwrap()
                    .chars()
                    .next()
                    .unwrap();
                let last = std::str::from_utf8(&[0b11000010, 0b10111111])
                    .unwrap()
                    .chars()
                    .next()
                    .unwrap();
                let mut utf8 = [0; 2];
                for ch in first..=last {
                    ch.encode_utf8(&mut utf8);
                    let description = format!("UTF-8 [{:02x} {:02x}] = `{}`", utf8[0], utf8[1], ch);
                    let input = std::str::from_utf8(&utf8).expect(&description);

                    dbg!((input, &description));
                    if ch == '\u{0085}' {
                        assert_eq!(normalize_xml11_eols(input), "\n", "{}", description);
                    } else {
                        assert_eq!(normalize_xml11_eols(input), input, "{}", description);
                    }
                }
                assert_eq!((first..=last).count(), 64);
            }

            #[test]
            fn utf8_0x0d_0xc2() {
                // All possible characters encoded in 2 bytes in UTF-8 which first byte is 0xC2 (0b11000010)
                // Second byte follows the pattern 10xxxxxx
                let first = std::str::from_utf8(&[0b11000010, 0b10000000])
                    .unwrap()
                    .chars()
                    .next()
                    .unwrap();
                let last = std::str::from_utf8(&[0b11000010, 0b10111111])
                    .unwrap()
                    .chars()
                    .next()
                    .unwrap();
                let mut utf8 = [b'\r', 0, 0];
                for ch in first..=last {
                    ch.encode_utf8(&mut utf8[1..]);
                    let description = format!(
                        "UTF-8 [{:02x} {:02x} {:02x}] = `{}`",
                        utf8[0], utf8[1], utf8[2], ch
                    );
                    let input = std::str::from_utf8(&utf8).expect(&description);

                    dbg!((input, &description));
                    if ch == '\u{0085}' {
                        assert_eq!(normalize_xml11_eols(input), "\n", "{}", description);
                    } else {
                        // utf8 is copied, because [u8; 3] implements Copy
                        let mut expected = utf8;
                        expected[0] = b'\n';
                        let expected = std::str::from_utf8(&expected).expect(&description);
                        assert_eq!(normalize_xml11_eols(input), expected, "{}", description);
                    }
                }
                assert_eq!((first..=last).count(), 64);
            }

            #[test]
            fn utf8_0xe2() {
                // All possible characters encoded in 3 bytes in UTF-8 which first byte is 0xE2 (0b11100010)
                // Second and third bytes follows the pattern 10xxxxxx
                let first = std::str::from_utf8(&[0b11100010, 0b10000000, 0b10000000])
                    .unwrap()
                    .chars()
                    .next()
                    .unwrap();
                let last = std::str::from_utf8(&[0b11100010, 0b10111111, 0b10111111])
                    .unwrap()
                    .chars()
                    .next()
                    .unwrap();
                let mut buf = [0; 3];
                for ch in first..=last {
                    let input = &*ch.encode_utf8(&mut buf);
                    let buf = input.as_bytes();
                    let description = format!(
                        "UTF-8 [{:02x} {:02x} {:02x}] = `{}`",
                        buf[0], buf[1], buf[2], ch
                    );

                    dbg!((input, &description));
                    if ch == '\u{2028}' {
                        assert_eq!(normalize_xml11_eols(input), "\n", "{}", description);
                    } else {
                        assert_eq!(normalize_xml11_eols(input), input, "{}", description);
                    }
                }
                assert_eq!((first..=last).count(), 4096);
            }
        }

        mod xml10 {
            use super::*;
            use pretty_assertions::assert_eq;

            #[test]
            fn empty() {
                assert_eq!(normalize_xml10_eols(""), "");
            }

            #[test]
            fn already_normalized() {
                assert_eq!(
                    normalize_xml10_eols("\nalready \n\n normalized\n"),
                    "\nalready \n\n normalized\n",
                );
            }

            #[test]
            fn cr_lf() {
                assert_eq!(
                    normalize_xml10_eols("\r\nsome\r\n\r\ntext"),
                    "\nsome\n\ntext"
                );
            }

            #[test]
            fn cr_u0085() {
                assert_eq!(
                    normalize_xml10_eols("\r\u{0085}some\r\u{0085}\r\u{0085}text"),
                    "\n\u{0085}some\n\u{0085}\n\u{0085}text",
                );
            }

            #[test]
            fn u0085() {
                assert_eq!(
                    normalize_xml10_eols("\u{0085}some\u{0085}\u{0085}text"),
                    "\u{0085}some\u{0085}\u{0085}text",
                );
            }

            #[test]
            fn u2028() {
                assert_eq!(
                    normalize_xml10_eols("\u{2028}some\u{2028}\u{2028}text"),
                    "\u{2028}some\u{2028}\u{2028}text",
                );
            }

            #[test]
            fn mixed() {
                assert_eq!(
                    normalize_xml10_eols("\r\r\r\u{2028}\n\r\nsome\n\u{0085}\r\u{0085}text"),
                    "\n\n\n\u{2028}\n\nsome\n\u{0085}\n\u{0085}text",
                );
            }
        }
    }

    mod attribute {
        use super::*;
        use pretty_assertions::assert_eq;

        #[test]
        fn empty() {
            assert_eq!(
                normalize_xml10_attribute_value("", 5, |_| { None }),
                Ok("".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("", 5, |_| { None }),
                Ok("".into())
            );
        }

        #[test]
        fn already_normalized() {
            assert_eq!(
                normalize_xml10_attribute_value("already normalized", 5, |_| { None }),
                Ok("already normalized".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("already normalized", 5, |_| { None }),
                Ok("already normalized".into())
            );
        }

        #[test]
        fn only_spaces() {
            assert_eq!(
                normalize_xml10_attribute_value("   ", 5, |_| { None }),
                Ok("   ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("   ", 5, |_| { None }),
                Ok("   ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\t\t\t", 5, |_| { None }),
                Ok("   ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\t\t\t", 5, |_| { None }),
                Ok("   ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\r\r\r", 5, |_| { None }),
                Ok("   ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\r\r\r", 5, |_| { None }),
                Ok("   ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\n\n\n", 5, |_| { None }),
                Ok("   ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\n\n\n", 5, |_| { None }),
                Ok("   ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\r\n\r\n\r\n", 5, |_| { None }),
                Ok("   ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\r\n\r\n\r\n", 5, |_| { None }),
                Ok("   ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\t\t\n\n\r\r  ", 5, |_| None),
                Ok("        ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\t\t\n\n\r\r  ", 5, |_| None),
                Ok("        ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\u{0085}\u{0085}\u{0085}", 5, |_| { None }),
                Ok("\u{0085}\u{0085}\u{0085}".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\u{0085}\u{0085}\u{0085}", 5, |_| { None }),
                Ok("   ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\r\u{0085}\r\u{0085}\r\u{0085}", 5, |_| { None }),
                Ok(" \u{0085} \u{0085} \u{0085}".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\r\u{0085}\r\u{0085}\r\u{0085}", 5, |_| { None }),
                Ok("   ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\u{2028}\u{2028}\u{2028}", 5, |_| { None }),
                Ok("\u{2028}\u{2028}\u{2028}".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\u{2028}\u{2028}\u{2028}", 5, |_| { None }),
                Ok("   ".into())
            );
        }

        #[test]
        fn mixed_content_normalization() {
            // Text with both whitespace and character references
            assert_eq!(
                normalize_xml10_attribute_value("hello\t&#32;\nworld", 5, |_| None),
                Ok("hello   world".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("hello\t&#32;\nworld", 5, |_| None),
                Ok("hello   world".into())
            );

            // Whitespace around entities
            assert_eq!(
                normalize_xml10_attribute_value("text &entity; \n more", 5, |_| {
                    Some("replacement")
                }),
                Ok("text replacement   more".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("text &entity; \n more", 5, |_| {
                    Some("replacement")
                }),
                Ok("text replacement   more".into())
            );

            // Complex mix of tabs, newlines, and character references
            // \t → space, &#65; → A, \r\n → space, &#66; → B, \t → space
            assert_eq!(
                normalize_xml10_attribute_value("\t&#65;\r\n&#66;\t", 5, |_| None),
                Ok(" A B ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\t&#65;\r\n&#66;\t", 5, |_| None),
                Ok(" A B ".into())
            );
        }

        #[test]
        fn leading_trailing_whitespace() {
            // Leading whitespace preserved but normalized
            assert_eq!(
                normalize_xml10_attribute_value("  text", 5, |_| None),
                Ok("  text".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("  text", 5, |_| None),
                Ok("  text".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("\t\ttext", 5, |_| None),
                Ok("  text".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\t\ttext", 5, |_| None),
                Ok("  text".into())
            );

            // Trailing whitespace preserved but normalized
            assert_eq!(
                normalize_xml10_attribute_value("text  ", 5, |_| None),
                Ok("text  ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("text  ", 5, |_| None),
                Ok("text  ".into())
            );

            assert_eq!(
                normalize_xml10_attribute_value("text\n\n", 5, |_| None),
                Ok("text  ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("text\n\n", 5, |_| None),
                Ok("text  ".into())
            );

            // Both leading and trailing
            assert_eq!(
                normalize_xml10_attribute_value("\n\ntext\n\n", 5, |_| None),
                Ok("  text  ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("\n\ntext\n\n", 5, |_| None),
                Ok("  text  ".into())
            );
        }

        #[test]
        fn characters() {
            assert_eq!(
                normalize_xml10_attribute_value("string with &#32; character", 5, |_| { None }),
                Ok("string with   character".into())
            );
            assert_eq!(
                normalize_xml10_attribute_value("string with &#x20; character", 5, |_| { None }),
                Ok("string with   character".into())
            );

            assert_eq!(
                normalize_xml11_attribute_value("string with &#32; character", 5, |_| { None }),
                Ok("string with   character".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("string with &#x20; character", 5, |_| { None }),
                Ok("string with   character".into())
            );
        }

        #[test]
        fn character_reference_edge_cases() {
            // Invalid hex character references
            assert!(matches!(
                normalize_xml10_attribute_value("&#xGG;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidNumber(_)
                ))
            ));
            assert!(matches!(
                normalize_xml11_attribute_value("&#xGG;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidNumber(_)
                ))
            ));

            // Invalid decimal character references
            assert!(matches!(
                normalize_xml10_attribute_value("&#ABC;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidNumber(_)
                ))
            ));

            // Out-of-range Unicode (beyond U+10FFFF)
            assert_eq!(
                normalize_xml10_attribute_value("&#x110000;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidCodepoint(0x110000)
                ))
            );
            assert_eq!(
                normalize_xml11_attribute_value("&#x110000;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidCodepoint(0x110000)
                ))
            );

            // Large decimal value that is not a valid Unicode codepoint
            assert_eq!(
                normalize_xml10_attribute_value("&#999999999;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidCodepoint(999999999)
                ))
            );

            // Non-whitespace character references
            assert_eq!(
                normalize_xml10_attribute_value("&#65;&#66;&#67;", 5, |_| None),
                Ok("ABC".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("&#65;&#66;&#67;", 5, |_| None),
                Ok("ABC".into())
            );

            // Character references at boundaries
            assert_eq!(
                normalize_xml10_attribute_value("&#32;text", 5, |_| None),
                Ok(" text".into())
            );
            assert_eq!(
                normalize_xml10_attribute_value("text&#32;", 5, |_| None),
                Ok("text ".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("&#32;text", 5, |_| None),
                Ok(" text".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("text&#32;", 5, |_| None),
                Ok("text ".into())
            );
        }

        #[test]
        fn entities() {
            assert_eq!(
                normalize_xml10_attribute_value("string with &entity; reference", 5, |_| {
                    Some("replacement")
                }),
                Ok("string with replacement reference".into())
            );
            assert_eq!(
                normalize_xml10_attribute_value("string with &entity-1; reference", 5, |entity| {
                    match entity {
                        "entity-1" => Some("recursive &entity-2;"),
                        "entity-2" => Some("entity&#32;2"),
                        _ => None,
                    }
                }),
                Ok("string with recursive entity 2 reference".into())
            );
            // Special case: '&' should not treated as unterminated reference, but everything '&...' should
            assert_eq!(
                normalize_xml10_attribute_value(
                    "string with &entity;amp; reference",
                    5,
                    |entity| {
                        match entity {
                            "entity" => Some("&amp;"),
                            "amp" => Some("&"),
                            _ => None,
                        }
                    }
                ),
                Ok("string with &amp; reference".into())
            );

            assert_eq!(
                normalize_xml11_attribute_value("string with &entity; reference", 5, |_| {
                    Some("replacement")
                }),
                Ok("string with replacement reference".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("string with &entity-1; reference", 5, |entity| {
                    match entity {
                        "entity-1" => Some("recursive &entity-2;"),
                        "entity-2" => Some("entity&#32;2"),
                        _ => None,
                    }
                }),
                Ok("string with recursive entity 2 reference".into())
            );
            // Special case: '&' should not treated as unterminated reference, but everything '&...' should
            assert_eq!(
                normalize_xml11_attribute_value(
                    "string with &entity;amp; reference",
                    5,
                    |entity| {
                        match entity {
                            "entity" => Some("&amp;"),
                            "amp" => Some("&"),
                            _ => None,
                        }
                    }
                ),
                Ok("string with &amp; reference".into())
            );
        }

        #[test]
        fn unknown_entity() {
            assert_eq!(
                normalize_xml10_attribute_value(
                    "string with unknown &entity; reference",
                    //                   ^     ^ = 21..27
                    5,
                    |_| None
                ),
                Err(EscapeError::UnrecognizedEntity(
                    21..27,
                    "entity".to_string(),
                ))
            );

            assert_eq!(
                normalize_xml11_attribute_value(
                    "string with unknown &entity; reference",
                    //                   ^     ^ = 21..27
                    5,
                    |_| None
                ),
                Err(EscapeError::UnrecognizedEntity(
                    21..27,
                    "entity".to_string(),
                ))
            );
        }

        #[test]
        fn predefined_entities() {
            // Test how predefined XML entities are handled
            assert_eq!(
                normalize_xml10_attribute_value(
                    "&lt;&gt;&quot;&apos;",
                    5,
                    resolve_predefined_entity
                ),
                Ok("<>\"'".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value(
                    "&lt;&gt;&quot;&apos;",
                    5,
                    resolve_predefined_entity
                ),
                Ok("<>\"'".into())
            );

            // &amp; followed by more entities
            assert_eq!(
                normalize_xml10_attribute_value("&amp;&lt;", 5, resolve_predefined_entity),
                Ok("&<".into())
            );
            assert_eq!(
                normalize_xml11_attribute_value("&amp;&lt;", 5, resolve_predefined_entity),
                Ok("&<".into())
            );

            // Multiple &amp; in sequence
            assert_eq!(
                normalize_xml10_attribute_value("&amp;&amp;&amp;", 5, resolve_predefined_entity),
                Ok("&&&".into())
            );
        }

        #[test]
        fn unclosed_entity() {
            // Text consists only of an unterminated entity reference - no name
            assert_eq!(
                normalize_xml10_attribute_value("& ", 5, |_| None),
                Err(EscapeError::UnterminatedEntity(0..2))
            );
            assert_eq!(
                normalize_xml11_attribute_value("& ", 5, |_| None),
                Err(EscapeError::UnterminatedEntity(0..2))
            );

            // Text consists only of an unterminated character reference - no value
            assert_eq!(
                normalize_xml10_attribute_value("&# ", 5, |_| None),
                Err(EscapeError::UnterminatedEntity(0..3))
            );
            assert_eq!(
                normalize_xml11_attribute_value("&# ", 5, |_| None),
                Err(EscapeError::UnterminatedEntity(0..3))
            );

            // Text consists only of an unterminated entity reference
            assert_eq!(
                normalize_xml10_attribute_value("&entity", 5, |_| Some("text")),
                Err(EscapeError::UnterminatedEntity(0..7))
            );
            assert_eq!(
                normalize_xml11_attribute_value("&entity", 5, |_| Some("text")),
                Err(EscapeError::UnterminatedEntity(0..7))
            );

            // Unclosed entity reference within text
            assert_eq!(
                normalize_xml10_attribute_value(
                    "string with unclosed &entity reference",
                    //                    ^ = 21           ^ = 38
                    5,
                    |_| Some("replacement")
                ),
                Err(EscapeError::UnterminatedEntity(21..38))
            );
            assert_eq!(
                normalize_xml11_attribute_value(
                    "string with unclosed &entity reference",
                    //                    ^ = 21           ^ = 38
                    5,
                    |_| Some("replacement")
                ),
                Err(EscapeError::UnterminatedEntity(21..38))
            );

            // Unclosed character reference within text
            assert_eq!(
                normalize_xml10_attribute_value(
                    "string with unclosed &#32 (character) reference",
                    //                    ^ = 21                    ^ = 47
                    5,
                    |_| None
                ),
                Err(EscapeError::UnterminatedEntity(21..47))
            );
            assert_eq!(
                normalize_xml11_attribute_value(
                    "string with unclosed &#32 (character) reference",
                    //                    ^ = 21                    ^ = 47
                    5,
                    |_| None
                ),
                Err(EscapeError::UnterminatedEntity(21..47))
            );
        }

        #[test]
        fn malformed_entity() {
            // Empty entity name - treated as unrecognized entity with empty name
            assert_eq!(
                normalize_xml10_attribute_value("&;", 5, |_| None),
                Err(EscapeError::UnrecognizedEntity(1..1, "".to_string()))
            );
            assert_eq!(
                normalize_xml11_attribute_value("&;", 5, |_| None),
                Err(EscapeError::UnrecognizedEntity(1..1, "".to_string()))
            );

            // Numeric entity name (should be treated as unknown entity)
            assert_eq!(
                normalize_xml10_attribute_value("&123;", 5, |_| None),
                Err(EscapeError::UnrecognizedEntity(1..4, "123".to_string()))
            );
            assert_eq!(
                normalize_xml11_attribute_value("&123;", 5, |_| None),
                Err(EscapeError::UnrecognizedEntity(1..4, "123".to_string()))
            );

            // Empty character reference
            assert!(matches!(
                normalize_xml10_attribute_value("&#;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidNumber(_)
                ))
            ));
            assert!(matches!(
                normalize_xml10_attribute_value("&#x;", 5, |_| None),
                Err(EscapeError::InvalidCharRef(
                    ParseCharRefError::InvalidNumber(_)
                ))
            ));
        }

        /// An entity that references itself directly from its own replacement text
        /// is reported as recursive
        #[test]
        fn recursive_entity() {
            assert_eq!(
                normalize_xml10_attribute_value("&entity; reference", 5, |_| Some(
                    "recursive &entity;"
                )),
                Err(EscapeError::RecursiveEntity("entity".to_string())),
            );

            assert_eq!(
                normalize_xml11_attribute_value("&entity; reference", 5, |_| Some(
                    "recursive &entity;"
                )),
                Err(EscapeError::RecursiveEntity("entity".to_string())),
            );
        }

        /// An entity that references itself indirectly, through a chain of other
        /// entities, is reported as recursive as soon as the loop is closed, long before
        /// the nesting limit (128 here) would be reached
        #[test]
        fn indirectly_recursive_entity() {
            let resolve = |entity: &str| match entity {
                "start" => Some("&a;"),
                "a" => Some("a &b;"),
                "b" => Some("b &c;"),
                "c" => Some("c &a;"),
                _ => None,
            };

            assert_eq!(
                normalize_xml10_attribute_value("&start;", 128, resolve),
                Err(EscapeError::RecursiveEntity("a".to_string())),
            );
            assert_eq!(
                normalize_xml11_attribute_value("&start;", 128, resolve),
                Err(EscapeError::RecursiveEntity("a".to_string())),
            );
        }

        /// An entity can be referenced several times, as long as it is not
        /// referenced from its own replacement text
        #[test]
        fn repeated_entity() {
            let resolve = |entity: &str| match entity {
                "outer" => Some("&inner;-&inner;"),
                "inner" => Some("text"),
                _ => None,
            };

            assert_eq!(
                normalize_xml10_attribute_value("&outer; &inner; &outer;", 5, resolve),
                Ok("text-text text text-text".into()),
            );
            assert_eq!(
                normalize_xml11_attribute_value("&outer; &inner; &outer;", 5, resolve),
                Ok("text-text text text-text".into()),
            );
        }

        #[test]
        fn recursion_depth() {
            // Test at exactly 4 levels with limit of 5 (should work)
            // e1 → e2 → e3 → e4 → text (4 entity expansions)
            assert_eq!(
                normalize_xml10_attribute_value("&e1;", 5, |entity| {
                    match entity {
                        "e1" => Some("&e2;"),
                        "e2" => Some("&e3;"),
                        "e3" => Some("&e4;"),
                        "e4" => Some("text"),
                        _ => None,
                    }
                }),
                Ok("text".into())
            );

            // Test at exactly 5 levels with limit of 5 (should work at boundary)
            // e1 → e2 → e3 → e4 → e5 → text (5 entity expansions)
            assert_eq!(
                normalize_xml10_attribute_value("&e1;", 5, |entity| {
                    match entity {
                        "e1" => Some("&e2;"),
                        "e2" => Some("&e3;"),
                        "e3" => Some("&e4;"),
                        "e4" => Some("&e5;"),
                        "e5" => Some("text"),
                        _ => None,
                    }
                }),
                Ok("text".into())
            );

            // Test at exactly 6 levels with limit of 5 (should fail)
            // e1 → e2 → e3 → e4 → e5 → e6 → text (6 entity expansions exceeds limit)
            assert_eq!(
                normalize_xml10_attribute_value("&e1;", 5, |entity| {
                    match entity {
                        "e1" => Some("&e2;"),
                        "e2" => Some("&e3;"),
                        "e3" => Some("&e4;"),
                        "e4" => Some("&e5;"),
                        "e5" => Some("&e6;"),
                        "e6" => Some("text"),
                        _ => None,
                    }
                }),
                Err(EscapeError::TooManyNestedEntities)
            );
        }

        /// Each entity references the previous one 10 times, so `&l8;` would expand
        /// to 3 * 10^8 bytes although the expansion chain is only 9 entities long
        #[test]
        fn billion_laughs() {
            let resolve = |entity: &str| match entity {
                "l0" => Some("lol"),
                "l1" => Some("&l0;&l0;&l0;&l0;&l0;&l0;&l0;&l0;&l0;&l0;"),
                "l2" => Some("&l1;&l1;&l1;&l1;&l1;&l1;&l1;&l1;&l1;&l1;"),
                "l3" => Some("&l2;&l2;&l2;&l2;&l2;&l2;&l2;&l2;&l2;&l2;"),
                "l4" => Some("&l3;&l3;&l3;&l3;&l3;&l3;&l3;&l3;&l3;&l3;"),
                "l5" => Some("&l4;&l4;&l4;&l4;&l4;&l4;&l4;&l4;&l4;&l4;"),
                "l6" => Some("&l5;&l5;&l5;&l5;&l5;&l5;&l5;&l5;&l5;&l5;"),
                "l7" => Some("&l6;&l6;&l6;&l6;&l6;&l6;&l6;&l6;&l6;&l6;"),
                "l8" => Some("&l7;&l7;&l7;&l7;&l7;&l7;&l7;&l7;&l7;&l7;"),
                _ => None,
            };

            assert_eq!(
                normalize_xml10_attribute_value("&l3;", 9, resolve).map(|v| v.len()),
                Ok(3_000)
            );
            assert_eq!(
                normalize_xml10_attribute_value("&l8;", 9, resolve),
                Err(EscapeError::TooLargeEntityExpansion)
            );
            assert_eq!(
                normalize_xml11_attribute_value("&l8;", 9, resolve),
                Err(EscapeError::TooLargeEntityExpansion)
            );
        }

        /// The limit bounds the length that the value reaches while entities are
        /// expanded into it, so a replacement text that is itself made of entity
        /// references is not counted on top of what it expands to
        #[test]
        fn custom_expansion_limit() {
            let normalize = |value, max_expansion| {
                normalize_attribute_value(
                    value,
                    5,
                    max_expansion,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    |entity| match entity {
                        "two-outer" => Some("&outer;&outer;"),
                        "outer" => Some("&inner;&inner;"),
                        "inner" => Some("text"),
                        _ => None,
                    },
                )
            };

            // `&outer;` becomes `&inner;&inner;` (14 bytes) and then `texttext`
            // (8 bytes), so 14 bytes is the longest the value gets
            assert_eq!(normalize("&outer;", 14), Ok("texttext".into()));
            assert_eq!(
                normalize("&outer;", 13),
                Err(EscapeError::TooLargeEntityExpansion)
            );
            assert_eq!(normalize("&outer;", usize::MAX), Ok("texttext".into()));

            // The longest value here is `texttext&inner;&inner;` (22 bytes), reached
            // while the second `&outer;` is expanded. The replacement texts of all
            // expanded entities are 58 bytes long in total
            assert_eq!(normalize("&two-outer;", 22), Ok("texttexttexttext".into()));
            assert_eq!(
                normalize("&two-outer;", 21),
                Err(EscapeError::TooLargeEntityExpansion)
            );

            // Character references and `&amp;` are not entities that could be expanded
            assert_eq!(normalize("&#32;&amp;\t", 0), Ok(" & ".into()));
            assert_eq!(
                normalize("&inner;", 0),
                Err(EscapeError::TooLargeEntityExpansion)
            );
        }

        /// `normalize_attribute_value` can expand more than the default limit allows
        #[test]
        fn expansion_limit_over_default() {
            let entity = "x".repeat(DEFAULT_MAX_ENTITY_EXPANSION + 1);
            let resolve = |_: &str| Some(entity.as_str());

            assert_eq!(
                normalize_xml10_attribute_value("&e;", 5, resolve),
                Err(EscapeError::TooLargeEntityExpansion)
            );
            assert_eq!(
                normalize_attribute_value(
                    "&e;",
                    5,
                    entity.len(),
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    resolve,
                )
                .map(|v| v.len()),
                Ok(entity.len())
            );
        }

        /// Empty entity replacement succeeds even with a zero or tiny byte limit
        #[test]
        fn empty_entity() {
            let normalize = |max_expansion| {
                normalize_attribute_value(
                    "&empty;",
                    5,
                    max_expansion,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    |entity| match entity {
                        "empty" => Some(""),
                        _ => None,
                    },
                )
            };

            assert_eq!(normalize(0), Ok("".into()));
            assert_eq!(normalize(1), Ok("".into()));
        }

        /// A small explicit byte limit still allows normal shallow or unary chains
        /// thanks to the minimum work allowance
        #[test]
        fn small_expansion_limit() {
            let resolve = |entity: &str| match entity {
                "e1" => Some("&e2;"),
                "e2" => Some("&e3;"),
                "e3" => Some("&e4;"),
                "e4" => Some("&e5;"),
                "e5" => Some("text"),
                _ => None,
            };

            assert_eq!(
                normalize_attribute_value(
                    "&e1;",
                    5,
                    4,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    resolve,
                ),
                Ok("text".into())
            );
            assert_eq!(
                normalize_attribute_value(
                    "&e1;",
                    5,
                    3,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    resolve,
                ),
                Err(EscapeError::TooLargeEntityExpansion)
            );
        }

        /// Effective cumulative work limit used by the default attribute normalization
        /// helpers (`DEFAULT_MAX_ENTITY_EXPANSION.max(MIN_ENTITY_EXPANSION_WORK)`).
        const DEFAULT_WORK_LIMIT: usize =
            if DEFAULT_MAX_ENTITY_EXPANSION > MIN_ENTITY_EXPANSION_WORK {
                DEFAULT_MAX_ENTITY_EXPANSION
            } else {
                MIN_ENTITY_EXPANSION_WORK
            };

        /// Empty-leaf "billion laughs" keeps the intermediate value tiny, but still
        /// exceeds the cumulative entity expansion work limit in bounded steps
        #[test]
        fn empty_billion_laughs() {
            const FANOUT: usize = 10;
            const DEPTH: usize = 8; // l8 -> l7 -> ... -> l0
            // Each `&l0;` leaf is resolved under 8 ancestors (`l8`..`l1`) with a 4-byte
            // reference, costing `1 + 8 * 4 = 33` work units. Even ignoring work from
            // intermediate levels (`l1`..`l8`), at most `MAX_LEAVES` leaves can run before
            // exceeding `DEFAULT_WORK_LIMIT`. In a 10-ary tree of depth 8, non-leaf calls
            // add at most `MAX_LEAVES / 9 + 8`, bounding total resolver calls far below
            // the 111_111_111 calls of a full `&l8;` expansion and failing fast if work
            // accounting ever regresses.
            const LEAF_WORK: usize = 1 + DEPTH * "&l0;".len();
            const MAX_LEAVES: usize = DEFAULT_WORK_LIMIT / LEAF_WORK + 1;
            const MAX_CALLS: usize = MAX_LEAVES + MAX_LEAVES / (FANOUT - 1) + DEPTH;

            let resolve = |entity: &str| match entity {
                "l0" => Some(""),
                "l1" => Some("&l0;&l0;&l0;&l0;&l0;&l0;&l0;&l0;&l0;&l0;"),
                "l2" => Some("&l1;&l1;&l1;&l1;&l1;&l1;&l1;&l1;&l1;&l1;"),
                "l3" => Some("&l2;&l2;&l2;&l2;&l2;&l2;&l2;&l2;&l2;&l2;"),
                "l4" => Some("&l3;&l3;&l3;&l3;&l3;&l3;&l3;&l3;&l3;&l3;"),
                "l5" => Some("&l4;&l4;&l4;&l4;&l4;&l4;&l4;&l4;&l4;&l4;"),
                "l6" => Some("&l5;&l5;&l5;&l5;&l5;&l5;&l5;&l5;&l5;&l5;"),
                "l7" => Some("&l6;&l6;&l6;&l6;&l6;&l6;&l6;&l6;&l6;&l6;"),
                "l8" => Some("&l7;&l7;&l7;&l7;&l7;&l7;&l7;&l7;&l7;&l7;"),
                _ => None,
            };

            assert_eq!(
                normalize_xml10_attribute_value("&l3;", DEPTH + 1, resolve),
                Ok("".into())
            );

            let mut calls = 0usize;
            assert_eq!(
                normalize_xml10_attribute_value("&l8;", DEPTH + 1, |entity| {
                    calls += 1;
                    assert!(
                        calls <= MAX_CALLS,
                        "unexpectedly high resolver calls: {calls} > {MAX_CALLS}"
                    );
                    resolve(entity)
                }),
                Err(EscapeError::TooLargeEntityExpansion)
            );

            let mut calls_xml11 = 0usize;
            assert_eq!(
                normalize_xml11_attribute_value("&l8;", DEPTH + 1, |entity| {
                    calls_xml11 += 1;
                    assert!(
                        calls_xml11 <= MAX_CALLS,
                        "unexpectedly high resolver calls: {calls_xml11} > {MAX_CALLS}"
                    );
                    resolve(entity)
                }),
                Err(EscapeError::TooLargeEntityExpansion)
            );
            assert_eq!(calls, calls_xml11);
        }

        /// A deep unary wrapper chain fanned out over a non-empty leaf stays well
        /// below the byte length limit, but is still bounded by cumulative work
        #[test]
        fn nested_expansion_work_limit() {
            const CHAIN_LEN: usize = 116; // u0..=u115
            const FANOUT: usize = 10;
            const BRANCH_LEVELS: usize = 3; // b3 -> b2 -> b1
            // Along one `&u115;` -> ... -> `&u0;` chain, active ancestors run from 3 to 118
            // and every `&uN;` reference is at least 4 bytes (`"&u0;"`), so one full chain
            // costs at least `MIN_CHAIN_WORK` work units. This bounds total resolver calls
            // before exceeding `DEFAULT_WORK_LIMIT` well below the 116_111 calls of a full
            // `&b3;` expansion and fails fast if work accounting regresses.
            const FIRST_ANCESTORS: usize = BRANCH_LEVELS;
            const LAST_ANCESTORS: usize = BRANCH_LEVELS + CHAIN_LEN - 1;
            const MIN_CHAIN_WORK: usize =
                CHAIN_LEN + "&u0;".len() * (FIRST_ANCESTORS + LAST_ANCESTORS) * CHAIN_LEN / 2;
            const MAX_CHAINS: usize = DEFAULT_WORK_LIMIT / MIN_CHAIN_WORK + 1;
            const MAX_BRANCH_CALLS: usize = 1 + FANOUT + FANOUT * FANOUT;
            const MAX_CALLS: usize = MAX_BRANCH_CALLS + MAX_CHAINS * CHAIN_LEN;

            let values: Vec<String> = (0..CHAIN_LEN)
                .map(|i| {
                    if i == 0 {
                        "a".to_string()
                    } else {
                        format!("&u{};", i - 1)
                    }
                })
                .collect();
            let fan1 = format!("&u{};", CHAIN_LEN - 1).repeat(FANOUT);
            let fan2 = "&b1;".repeat(FANOUT);
            let fan3 = "&b2;".repeat(FANOUT);

            let mut calls = 0usize;
            let result = normalize_xml10_attribute_value("&b3;", 128, |entity| {
                calls += 1;
                assert!(
                    calls <= MAX_CALLS,
                    "unexpectedly high resolver calls: {calls} > {MAX_CALLS}"
                );
                match entity {
                    "b3" => Some(fan3.as_str()),
                    "b2" => Some(fan2.as_str()),
                    "b1" => Some(fan1.as_str()),
                    _ => entity
                        .strip_prefix('u')
                        .and_then(|n| n.parse::<usize>().ok())
                        .and_then(|idx| values.get(idx))
                        .map(String::as_str),
                }
            });
            assert_eq!(result, Err(EscapeError::TooLargeEntityExpansion));
        }

        /// Work accumulates across sibling expansions and rejects once the inclusive
        /// limit is exceeded, even when peak value length stays smaller
        #[test]
        fn expansion_work_boundary() {
            const OUTER: &str = "&o;";
            const INNER: &str = "&i;";
            // Each `&o;` -> `&i;` -> `""` costs 1 (for `o` at top level)
            // + (1 + INNER.len()) (for `i` with 1 active ancestor).
            const WORK_PER_SIBLING: usize = 1 + (1 + INNER.len());
            // Smallest sibling count whose cumulative work strictly exceeds
            // `MIN_ENTITY_EXPANSION_WORK`, so `max_expansion` controls `work_limit`.
            const SIBLINGS: usize = MIN_ENTITY_EXPANSION_WORK / WORK_PER_SIBLING + 1;
            const TOTAL_WORK: usize = SIBLINGS * WORK_PER_SIBLING;

            let input = OUTER.repeat(SIBLINGS);
            assert!(input.len() < TOTAL_WORK - 1);

            let normalize = |max_expansion| {
                normalize_attribute_value(
                    &input,
                    2,
                    max_expansion,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    |entity| match entity {
                        "o" => Some(INNER),
                        "i" => Some(""),
                        _ => None,
                    },
                )
            };

            assert_eq!(normalize(TOTAL_WORK), Ok("".into()));
            assert_eq!(
                normalize(TOTAL_WORK - 1),
                Err(EscapeError::TooLargeEntityExpansion)
            );
            assert_eq!(normalize(usize::MAX), Ok("".into()));
        }

        /// Exact minimum work allowance boundary (`MIN_ENTITY_EXPANSION_WORK` vs
        /// `MIN_ENTITY_EXPANSION_WORK + 1`) when the caller specifies a smaller byte limit,
        /// plus multi-byte UTF-8 entity name byte-width charging
        #[test]
        fn expansion_work_minimum_floor_and_utf8_width() {
            const OUTER: &str = "&o;";
            // Multi-byte UTF-8 entity reference: `&` + 2-byte `é` + `;` = 4 bytes.
            const INNER: &str = "&\u{00E9};";
            const FILLER: &str = "&a;";
            // Each `&o;` -> `&é;` -> `""` costs 1 (for `o`) + (1 + INNER.len()) (for `é`
            // with 1 ancestor) = 6; each top-level `&a;` filler costs 1.
            const WORK_PER_SIBLING: usize = 1 + (1 + INNER.len());
            const SIBLINGS: usize = MIN_ENTITY_EXPANSION_WORK / WORK_PER_SIBLING;
            const REMAINDER: usize = MIN_ENTITY_EXPANSION_WORK % WORK_PER_SIBLING;

            let mut at_floor = OUTER.repeat(SIBLINGS);
            at_floor.push_str(&FILLER.repeat(REMAINDER));
            let mut over_floor = at_floor.clone();
            over_floor.push_str(FILLER);

            // Peak expanded length occurs when the first `&o;` expands to `&é;`,
            // which stays well below `MIN_ENTITY_EXPANSION_WORK`.
            let peak_len = over_floor.len() - OUTER.len() + INNER.len();
            assert!(peak_len < MIN_ENTITY_EXPANSION_WORK);

            let resolve = |entity: &str| match entity {
                "o" => Some(INNER),
                "\u{00E9}" | "a" => Some(""),
                _ => None,
            };

            assert_eq!(
                normalize_attribute_value(
                    &at_floor,
                    2,
                    peak_len,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    resolve,
                ),
                Ok("".into())
            );
            assert_eq!(
                normalize_attribute_value(
                    &over_floor,
                    2,
                    peak_len,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    resolve,
                ),
                Err(EscapeError::TooLargeEntityExpansion)
            );
        }

        /// Stateful `FnMut` resolvers and the zero-allocation borrowed fast path
        /// continue to work as documented
        #[test]
        fn stateful_resolver_and_borrowed_fast_path() {
            let borrowed = normalize_xml10_attribute_value("plain attribute value", 1, |_| None);
            assert!(matches!(
                borrowed,
                Ok(Cow::Borrowed("plain attribute value"))
            ));

            let mut count = 0usize;
            let resolved = normalize_xml10_attribute_value("&x;-&x;-&x;", 2, |entity| {
                if entity == "x" {
                    count += 1;
                    match count {
                        1 => Some("first"),
                        2 => Some("second"),
                        _ => Some("third"),
                    }
                } else {
                    None
                }
            });
            assert_eq!(resolved, Ok("first-second-third".into()));
        }

        /// Cycle detection still takes precedence over cumulative work exhaustion
        #[test]
        fn recursive_entity_before_work_limit() {
            const OUTER: &str = "&o;";
            const INNER: &str = "&i;";
            const CYCLE_A: &str = "&a;";
            const CYCLE_B: &str = "&b;";
            // Each `&o;` -> `&i;` -> `""` costs 1 (for `o`) + (1 + INNER.len()) (for `i`).
            const WORK_PER_SIBLING: usize = 1 + (1 + INNER.len());
            // Prefix work exceeds `MIN_ENTITY_EXPANSION_WORK` so `max_expansion` directly
            // sets `work_limit` for both the direct and indirect cycle cases.
            const SIBLINGS: usize = MIN_ENTITY_EXPANSION_WORK / WORK_PER_SIBLING + 1;
            const PREFIX_WORK: usize = SIBLINGS * WORK_PER_SIBLING;
            // Direct cycle: outer `&a;` brings work to `DIRECT_LIMIT`; inner `&a;` would
            // exceed `DIRECT_LIMIT` while closing the cycle on `a`.
            const DIRECT_LIMIT: usize = PREFIX_WORK + 1;
            // Indirect cycle: `&a;` then `&b;` (1 ancestor) brings work to `INDIRECT_LIMIT`;
            // nested `&a;` (2 ancestors) would exceed `INDIRECT_LIMIT` while closing the cycle.
            const INDIRECT_LIMIT: usize = DIRECT_LIMIT + (1 + CYCLE_B.len());

            let mut input = OUTER.repeat(SIBLINGS);
            input.push_str(CYCLE_A);
            assert!(input.len() < DIRECT_LIMIT);

            assert_eq!(
                normalize_attribute_value(
                    &input,
                    5,
                    DIRECT_LIMIT,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    |entity| match entity {
                        "o" => Some(INNER),
                        "i" => Some(""),
                        "a" => Some(CYCLE_A),
                        _ => None,
                    },
                ),
                Err(EscapeError::RecursiveEntity("a".into()))
            );

            assert_eq!(
                normalize_attribute_value(
                    &input,
                    5,
                    INDIRECT_LIMIT,
                    is_xml10_normalization_char,
                    normalize_xml10_eol_step,
                    |entity| match entity {
                        "o" => Some(INNER),
                        "i" => Some(""),
                        "a" => Some(CYCLE_B),
                        "b" => Some(CYCLE_A),
                        _ => None,
                    },
                ),
                Err(EscapeError::RecursiveEntity("a".into()))
            );
        }
    }
}
