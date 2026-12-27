//! Fast UTF-8 validation helpers for [`Reader`](super::Reader).
//!
//! This module isolates the crate's only `unsafe` code (`std::str::from_utf8_unchecked`),
//! keeping every `unsafe` block strictly backed by either:
//! - an inline proof that every byte in the slice is ASCII (`0x00..=0x7F`),
//! - a proof that a slice was just copied verbatim from a `&str`, or
//! - a validated UTF-8 prefix invariant on an immutable `&[u8]` slice.

use std::str::Utf8Error;

/// Chunk size (64 KiB) used for lazy bulk UTF-8 validation of `&[u8]` inputs.
///
/// Validating 64 KiB at once amortizes `std::str::from_utf8` call overhead over
/// thousands of small events while avoiding eager scanning of unread tail data
/// (e.g., when callers stop early or skip embedded binary sections with
/// [`Reader::stream`](super::Reader::stream)).
const VALIDATION_CHUNK_SIZE: usize = 64 * 1024;

/// Tracks a validated UTF-8 prefix length of an immutable `&[u8]` slice.
///
/// # Soundness Invariant
///
/// For the associated byte slice `input: &[u8]`:
/// - `valid_len <= input.len()`, and
/// - `&input[..valid_len]` is valid UTF-8 (hence `valid_len` is on a UTF-8
///   character boundary of `input`).
///
/// For any `Reader<R>` whose `R` is not `&[u8]`, `valid_len` MUST remain `0`.
/// Any operation that can mutate, replace, or externally advance `input` (such
/// as `Reader::get_mut`, `Reader::stream`, or buffered `BufRead` /
/// `AsyncBufRead` reads) MUST call [`Self::invalidate`].
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ValidatedUtf8Prefix {
    valid_len: usize,
}

impl ValidatedUtf8Prefix {
    /// Creates an empty validated prefix (`valid_len == 0`).
    #[inline]
    pub(crate) const fn new() -> Self {
        Self { valid_len: 0 }
    }

    /// Creates a validated prefix covering the entire string slice `s`.
    ///
    /// Must only be paired with `s.as_bytes()`.
    #[inline]
    pub(crate) const fn from_str(s: &str) -> Self {
        Self { valid_len: s.len() }
    }

    /// Resets the validated prefix to `0`.
    #[inline]
    pub(crate) const fn invalidate(&mut self) {
        self.valid_len = 0;
    }

    /// Advances the prefix after `count` bytes ending on a UTF-8 character
    /// boundary (pure ASCII bytes or a complete UTF-8 BOM) were removed from
    /// the front of `input`.
    #[inline]
    pub(crate) const fn consume_char_boundary(&mut self, count: usize) {
        self.valid_len = self.valid_len.saturating_sub(count);
    }

    /// Splits `len` bytes from the front of `input` and returns them as `&str`,
    /// amortizing UTF-8 validation in [`VALIDATION_CHUNK_SIZE`] chunks.
    ///
    /// Returns the exact same [`Utf8Error`] as `std::str::from_utf8(&input[..len])`
    /// if the split slice is not valid UTF-8.
    #[inline]
    #[allow(unsafe_code)]
    pub(crate) fn split_str<'a>(
        &mut self,
        input: &mut &'a [u8],
        len: usize,
    ) -> Result<&'a str, Utf8Error> {
        let slice = *input;
        debug_assert!(len <= slice.len());
        debug_assert!(self.valid_len <= slice.len());

        // Fast path: `len` lies within the already-validated UTF-8 prefix and
        // ends on a UTF-8 character boundary (`len == valid_len`, or the byte
        // immediately after `len` is not a UTF-8 continuation byte `10xxxxxx`).
        if len <= self.valid_len && (len == self.valid_len || (slice[len] & 0xC0) != 0x80) {
            let (bytes, rest) = slice.split_at(len);
            *input = rest;
            self.valid_len -= len;
            // SAFETY: By invariant, `&slice[..old_valid_len]` is valid UTF-8.
            // Because `len <= old_valid_len` and `len` is a UTF-8 character
            // boundary within that prefix, both `bytes = &slice[..len]` and
            // `&rest[..old_valid_len - len]` are valid UTF-8.
            return Ok(unsafe { std::str::from_utf8_unchecked(bytes) });
        }

        self.split_str_slow(input, len)
    }

    #[cold]
    #[inline(never)]
    #[allow(unsafe_code)]
    fn split_str_slow<'a>(
        &mut self,
        input: &mut &'a [u8],
        len: usize,
    ) -> Result<&'a str, Utf8Error> {
        let slice = *input;
        debug_assert!(len <= slice.len());
        debug_assert!(self.valid_len <= slice.len());

        // Extend the validated prefix by at least `VALIDATION_CHUNK_SIZE` bytes
        // (or `len` if this event exceeds a chunk).
        if self.valid_len < len {
            let target = slice.len().min(
                self.valid_len
                    .saturating_add(VALIDATION_CHUNK_SIZE)
                    .max(len),
            );
            match std::str::from_utf8(&slice[self.valid_len..target]) {
                Ok(_) => self.valid_len = target,
                Err(e) => self.valid_len += e.valid_up_to(),
            }
        }

        let (bytes, rest) = slice.split_at(len);
        *input = rest;

        if len <= self.valid_len && (len == self.valid_len || (slice[len] & 0xC0) != 0x80) {
            self.valid_len -= len;
            // SAFETY: `&slice[..old_valid_len]` was valid UTF-8 and we just
            // validated `&slice[old_valid_len..new_valid_len]`, so their
            // concatenation `&slice[..new_valid_len]` is valid UTF-8. `len` is
            // a UTF-8 character boundary within it, so both `bytes` and
            // `&rest[..new_valid_len - len]` are valid UTF-8.
            return Ok(unsafe { std::str::from_utf8_unchecked(bytes) });
        }

        // Either `bytes` contains invalid UTF-8 or `len` split a multi-byte
        // character. Reset prefix tracking and delegate to `std::str::from_utf8`
        // for the exact `Utf8Error`.
        self.valid_len = 0;
        std::str::from_utf8(bytes)
    }
}

const ASCII_MASK_U32: u32 = 0x8080_8080;
const ASCII_MASK_U64: u64 = 0x8080_8080_8080_8080;

/// Compact, zero-bounds-check inline ASCII check optimized for XML events.
///
/// Unlike `[u8]::is_ascii()`, this stays small enough to inline into hot
/// `BufRead` loops without register spills or out-of-line calls, while still
/// scanning 8 bytes per iteration via unaligned `u64` loads.
#[inline(always)]
fn is_ascii_inline(bytes: &[u8]) -> bool {
    if let Some(&last) = bytes.last_chunk::<8>() {
        let mut acc = u64::from_ne_bytes(last);
        // `chunks_exact(8)` covers `[0 .. (len / 8) * 8]` and `last_chunk::<8>()`
        // covers `[len - 8 .. len]`. Because `len % 8 <= 7`, `(len / 8) * 8 > len - 8`,
        // so the union covers every byte in `bytes[0..len]`.
        for chunk in bytes.chunks_exact(8) {
            acc |= u64::from_ne_bytes(chunk.try_into().unwrap());
        }
        return (acc & ASCII_MASK_U64) == 0;
    }
    if let (Some(&first), Some(&last)) = (bytes.first_chunk::<4>(), bytes.last_chunk::<4>()) {
        return ((u32::from_ne_bytes(first) | u32::from_ne_bytes(last)) & ASCII_MASK_U32) == 0;
    }
    let len = bytes.len();
    len == 0 || (bytes[0] | bytes[len >> 1] | bytes[len - 1]) < 0x80
}

/// Validates `bytes` as UTF-8, using an inline ASCII fast path to avoid
/// per-event call overhead into `std::str::from_utf8` on ASCII events.
///
/// Returns the exact same [`Utf8Error`] as [`std::str::from_utf8`] on invalid
/// input.
#[inline]
#[allow(unsafe_code)]
pub(crate) fn from_utf8(bytes: &[u8]) -> Result<&str, Utf8Error> {
    if is_ascii_inline(bytes) {
        // SAFETY: Every byte in `bytes` has bit 7 == 0 (ASCII 0x00..=0x7F),
        // which is always valid UTF-8.
        return Ok(unsafe { std::str::from_utf8_unchecked(bytes) });
    }
    std::str::from_utf8(bytes)
}

/// Accumulates event bytes into a `&'b mut Vec<u8>` while tracking whether every
/// appended byte is ASCII (`< 0x80`).
///
/// # Soundness Invariant
///
/// `buf` is exclusively borrowed for the lifetime of `Utf8Buf`. `all_ascii` is
/// `true` only if every byte in `buf[start..]` was appended through
/// [`Self::push_ascii`] or [`Self::extend_from_slice`] and verified to have
/// bit 7 == 0 (ASCII).
///
/// Checking ASCII directly on each incoming source slice (already warm in L1
/// cache from delimiter scanning) avoids reading back from `buf` after writes
/// (preventing store-to-load forwarding stalls) and avoids redundant checks on
/// subsequent chunks once any non-ASCII byte has been seen.
pub(crate) struct Utf8Buf<'b> {
    buf: &'b mut Vec<u8>,
    start: usize,
    all_ascii: bool,
}

impl<'b> Utf8Buf<'b> {
    /// Starts accumulating a new event at the current end of `buf`.
    #[inline(always)]
    pub(crate) fn new(buf: &'b mut Vec<u8>) -> Self {
        let start = buf.len();
        Self {
            buf,
            start,
            all_ascii: true,
        }
    }

    /// Appends a single byte, preserving `all_ascii` only if `byte < 0x80`.
    #[inline(always)]
    pub(crate) fn push_ascii(&mut self, byte: u8) {
        debug_assert!(byte.is_ascii());
        self.all_ascii &= byte < 0x80;
        self.buf.push(byte);
    }

    /// Appends `src` to the buffer and updates the ASCII invariant by inspecting `src`.
    #[inline(always)]
    pub(crate) fn extend_from_slice(&mut self, src: &[u8]) {
        if self.all_ascii {
            self.all_ascii = is_ascii_inline(src);
        }
        self.buf.extend_from_slice(src);
    }

    /// Returns the bytes accumulated for the current event so far.
    #[inline(always)]
    pub(crate) fn as_bytes(&self) -> &[u8] {
        &self.buf[self.start..]
    }

    /// Releases the underlying buffer without finalizing (used when no bytes were
    /// consumed and the caller transitions directly to markup or reference parsing).
    #[inline(always)]
    pub(crate) const fn into_buf(self) -> &'b mut Vec<u8> {
        self.buf
    }

    /// Validates the accumulated bytes as UTF-8 and returns them as `&'b str`.
    #[inline(always)]
    #[allow(unsafe_code)]
    pub(crate) fn finish(self) -> Result<&'b str, Utf8Error> {
        let bytes = &self.buf[self.start..];
        if self.all_ascii {
            // SAFETY: Every byte in `buf[start..]` was appended via `push_ascii`
            // or `extend_from_slice` while `all_ascii` remained `true`, proving
            // every byte is ASCII (`0x00..=0x7F`) and therefore valid UTF-8.
            return Ok(unsafe { std::str::from_utf8_unchecked(bytes) });
        }
        std::str::from_utf8(bytes)
    }
}

/// Appends `s` to `buf` and returns a `&str` borrowing the newly appended bytes.
#[inline]
#[allow(unsafe_code)]
pub(crate) fn push_str_slice<'b>(buf: &'b mut Vec<u8>, s: &str) -> &'b str {
    let start = buf.len();
    buf.extend_from_slice(s.as_bytes());
    // SAFETY: `&buf[start..]` was just copied verbatim from `s: &str`, which is
    // guaranteed to be valid UTF-8.
    unsafe { std::str::from_utf8_unchecked(&buf[start..]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_utf8_matches_std_across_lengths_and_positions() {
        // Test every length 0..=80 for pure ASCII, single non-ASCII UTF-8 char,
        // and single invalid byte at every possible offset.
        for len in 0..=80 {
            let ascii = vec![b'a'; len];
            assert_eq!(from_utf8(&ascii), std::str::from_utf8(&ascii));

            for pos in 0..len {
                // Invalid byte at `pos`
                let mut invalid = vec![b'a'; len];
                invalid[pos] = 0xFF;
                assert_eq!(
                    from_utf8(&invalid),
                    std::str::from_utf8(&invalid),
                    "invalid byte at pos={pos}, len={len}"
                );

                // Valid 2-byte UTF-8 sequence at `pos`
                if pos + 2 <= len {
                    let mut utf8_2 = vec![b'a'; len];
                    utf8_2[pos] = 0xC3;
                    utf8_2[pos + 1] = 0xA9; // 'é'
                    assert_eq!(
                        from_utf8(&utf8_2),
                        std::str::from_utf8(&utf8_2),
                        "2-byte utf8 at pos={pos}, len={len}"
                    );
                }

                // Valid 3-byte UTF-8 sequence at `pos`
                if pos + 3 <= len {
                    let mut utf8_3 = vec![b'a'; len];
                    utf8_3[pos] = 0xE4;
                    utf8_3[pos + 1] = 0xB8;
                    utf8_3[pos + 2] = 0x96; // '世'
                    assert_eq!(
                        from_utf8(&utf8_3),
                        std::str::from_utf8(&utf8_3),
                        "3-byte utf8 at pos={pos}, len={len}"
                    );
                }

                // Valid 4-byte UTF-8 sequence at `pos`
                if pos + 4 <= len {
                    let mut utf8_4 = vec![b'a'; len];
                    utf8_4[pos] = 0xF0;
                    utf8_4[pos + 1] = 0x9F;
                    utf8_4[pos + 2] = 0xA6;
                    utf8_4[pos + 3] = 0x80; // '🦀'
                    assert_eq!(
                        from_utf8(&utf8_4),
                        std::str::from_utf8(&utf8_4),
                        "4-byte utf8 at pos={pos}, len={len}"
                    );
                }
            }
        }
    }

    #[test]
    fn validated_prefix_chunk_boundary_multibyte() {
        // Place a 3-byte UTF-8 char straddling VALIDATION_CHUNK_SIZE.
        let mut data = vec![b'x'; VALIDATION_CHUNK_SIZE - 1];
        data.extend_from_slice("世".as_bytes()); // bytes [CHUNK-1 .. CHUNK+2]
        data.extend_from_slice(b"tail");

        let mut slice = data.as_slice();
        let mut prefix = ValidatedUtf8Prefix::new();

        // First small split triggers chunk validation, stopping before '世'.
        assert_eq!(prefix.split_str(&mut slice, 10).unwrap(), "xxxxxxxxxx");
        // Split up to just before '世'.
        let before = VALIDATION_CHUNK_SIZE - 1 - 10;
        assert_eq!(prefix.split_str(&mut slice, before).unwrap().len(), before);
        // Split spanning '世' + "tail".
        assert_eq!(prefix.split_str(&mut slice, 7).unwrap(), "世tail");
        assert!(slice.is_empty());
    }

    #[test]
    fn validated_prefix_mid_char_split_returns_err() {
        let mut slice = "世".as_bytes();
        let mut prefix = ValidatedUtf8Prefix::from_str("世");

        // Even with a pre-validated prefix, splitting mid-codepoint must NOT
        // return invalid UTF-8; it must fail cleanly with Utf8Error.
        let err = prefix.split_str(&mut slice, 1).unwrap_err();
        assert_eq!(err.valid_up_to(), 0);
        assert_eq!(err.error_len(), None);
    }
}
