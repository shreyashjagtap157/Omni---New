//! Deterministic property fuzzing for the lexer (no `cargo-fuzz` dependency).
//!
//! A seeded PRNG feeds many randomized byte inputs through the scanner in both
//! `SecurityMode::Strict` and `SecurityMode::Lenient`, asserting the same lossless
//! round-trip and security invariants that `cargo fuzz` would check in CI. This
//! converts the CI-declared-but-offline-uneffected fuzz budget into an enforced
//! local gate that runs under `cargo test --workspace --locked`.

use crate::{SecurityMode, Span, TokenKind};
use omni_unicode::classify::prohibited_kind;

/// Tiny xorshift64 PRNG: deterministic, dependency-free, enough for fuzz inputs.
struct Rng {
    state: u64,
}

impl Rng {
    fn new(seed: u64) -> Self {
        // Avoid a zero state (xorshift64 never reaches zero from nonzero).
        Self { state: seed.wrapping_mul(0x9E3779B97F4A7C15).wrapping_add(1) }
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.state = x;
        x
    }

    /// A byte biased toward interesting lexer characters but covering all 256.
    fn next_byte(&mut self) -> u8 {
        let pick = (self.next_u64() % 4) as u8;
        match pick {
            0 => self.next_u64() as u8, // fully random byte
            1 => b" \t\r\n;:+-*/=<>!&|().,[]{}"[(self.next_u64() % 24) as usize],
            2 => {
                b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_"
                    [(self.next_u64() % 63) as usize]
            }
            _ => 0x00u8, // NUL / invalid-UTF-8 seed
        }
    }
}

/// Reconstruct the byte stream from tokens and trivia, asserting it is exact.
/// Mirrors the CI fuzz harness invariant so both stay in sync.
fn assert_lossless_round_trip(data: &[u8], mode: SecurityMode) {
    let mut scanner = crate::Scanner::with_security_mode(data, 0, mode);
    let mut out: Vec<u8> = Vec::with_capacity(data.len() + 16);

    let emit = |out: &mut Vec<u8>, lo: usize, hi: usize| {
        assert!(lo <= hi, "span must be half-open");
        assert!(hi <= data.len(), "span must stay within the input");
        out.extend_from_slice(&data[lo..hi]);
    };

    while let Some(token) = scanner.next_token() {
        for trivia in &token.leading_trivia {
            emit(&mut out, trivia.span.start as usize, trivia.span.end as usize);
        }
        emit(&mut out, token.span.start as usize, token.span.end as usize);
        for trivia in &token.trailing_trivia {
            emit(&mut out, trivia.span.start as usize, trivia.span.end as usize);
        }

        match token.error_reason {
            Some(_) => assert_eq!(
                token.kind,
                TokenKind::Error,
                "an error token must say so (mode={mode:?})"
            ),
            None => assert_ne!(
                token.kind,
                TokenKind::Error,
                "an error token must say why (mode={mode:?})"
            ),
        }

        if let Some(crate::ErrorReason::ProhibitedSource { kind }) = token.error_reason {
            assert!(token.span.end > token.span.start, "a prohibited span must be non-empty");
            let text =
                std::str::from_utf8(&data[token.span.start as usize..token.span.end as usize])
                    .expect("a prohibited span must be valid UTF-8");
            assert!(
                text.chars().any(|c| prohibited_kind(c) == Some(kind)),
                "a ProhibitedSource token must span a code point of the class it reports"
            );
        }

        if token.kind != TokenKind::Error {
            let text =
                std::str::from_utf8(&data[token.span.start as usize..token.span.end as usize])
                    .unwrap_or("");
            if let Some(kind) = text.chars().find_map(prohibited_kind) {
                let inside_literal = matches!(
                    token.kind,
                    TokenKind::String
                        | TokenKind::RawString
                        | TokenKind::InterpolatedString
                        | TokenKind::Char
                        | TokenKind::Byte
                );
                assert!(
                    inside_literal,
                    "a valid {:?} token must not carry a prohibited code point ({kind}) outside a literal",
                    token.kind
                );
            }
        }
    }
    for trivia in scanner.take_eof_trivia() {
        emit(&mut out, trivia.span.start as usize, trivia.span.end as usize);
    }

    assert_eq!(
        data,
        out.as_slice(),
        "lossless reconstruction failed (mode={mode:?})\noriginal:      {data:?}\nreconstructed: {out:?}"
    );
}

#[test]
fn fuzz_round_trip_strict_mode() {
    let mut rng = Rng::new(0x5F3759DF5F3759DF);
    let rounds = 2000;
    for round in 0..rounds {
        let len = (rng.next_u64() % 64) as usize;
        let mut data = Vec::with_capacity(len);
        for _ in 0..len {
            data.push(rng.next_byte());
        }
        assert_lossless_round_trip(&data, SecurityMode::Strict);
        assert_lossless_round_trip(&data, SecurityMode::Lenient);
        if round % 500 == 0 {
            eprintln!("fuzz round {round}/{rounds} ({len} bytes) ok");
        }
    }
}

/// Edge inputs that historically stress the scanner (empty, single byte,
/// lone bidi controls, NUL-heavy, maximal literal prefixes).
#[test]
fn fuzz_edge_inputs_strict_and_lenient() {
    let edges: Vec<Vec<u8>> = vec![
        vec![],
        vec![0],
        vec![b'a'],
        vec![b';'],
        vec![b'/', b'/'],
        vec![b'/', b'*'],
        vec![b'"'],
        vec![b'"', b'a', b'"'],
        vec![0xE2, 0x80, 0xAE], // LRI
        vec![0xE2, 0x80, 0xAF], // PDI
        vec![0, 0, 0],
        vec![b'f', b'n', b' ', b'm', b'a', b'i', b'n'],
        vec![b' ', b' ', b' ', b'\t'],
        vec![0xEF, 0xBF, 0xBD], // replacement char bytes
        vec![b'0', b'x'],
        vec![b'1', b'_', b'2'],
    ];
    for data in edges {
        assert_lossless_round_trip(&data, SecurityMode::Strict);
        assert_lossless_round_trip(&data, SecurityMode::Lenient);
    }
}

/// A span reported by any token must be a valid, non-wrapping byte range of the
/// input (defensive against integer/span overflow under adversarial input).
#[test]
fn fuzz_spans_stay_in_bounds() {
    let mut rng = Rng::new(0xDEADBEEFCAFEBABE);
    for _ in 0..500 {
        let len = (rng.next_u64() % 32) as usize;
        let data: Vec<u8> = (0..len).map(|_| rng.next_byte()).collect();
        for mode in [SecurityMode::Strict, SecurityMode::Lenient] {
            let mut scanner = crate::Scanner::with_security_mode(&data, 0, mode);
            while let Some(token) = scanner.next_token() {
                let s: Span = token.span;
                assert!(
                    s.start <= s.end && s.end <= data.len() as u32,
                    "token span out of bounds: {s:?} len={} mode={mode:?}",
                    data.len()
                );
                for trivia in token.leading_trivia.iter().chain(token.trailing_trivia.iter()) {
                    let t: Span = trivia.span;
                    assert!(
                        t.start <= t.end && t.end <= data.len() as u32,
                        "trivia span out of bounds: {t:?} len={} mode={mode:?}",
                        data.len()
                    );
                }
            }
            scanner.take_eof_trivia();
        }
    }
}
