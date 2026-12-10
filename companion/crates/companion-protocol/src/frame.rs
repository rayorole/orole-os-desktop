//! One line of the connection.

use std::fmt;

use serde::{Deserialize, Serialize, de::Error as _};
use serde_json::Value;

pub const PROTOCOL_VERSION: u32 = 1;

/// The longest line either side accepts, without its line end.
pub const MAX_FRAME: usize = 4 << 20;

/// Why a call failed. `message` is written for people.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct RpcError {
    pub code: String,
    pub message: String,
}

impl RpcError {
    pub fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self { code: code.into(), message: message.into() }
    }

    pub fn is(&self, code: &str) -> bool {
        self.code == code
    }
}

impl fmt::Display for RpcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for RpcError {}

#[derive(Clone, Debug, PartialEq)]
pub enum Incoming {
    Reply { id: u64, result: Result<Value, RpcError> },
    Event { topic: String, data: Value },
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Frame {
    id: u64,
    result: Value,
    error: Option<RpcError>,
    event: Option<String>,
    data: Value,
}

/// Reads one line, with or without its line end.
pub fn decode(line: &[u8]) -> Result<Incoming, serde_json::Error> {
    let line = line.trim_ascii_end();
    if line.len() > MAX_FRAME {
        return Err(serde_json::Error::custom("the message is too large"));
    }
    // Go passes on JSON written by agents as it is, also where serde is stricter.
    let frame = serde_json::from_slice::<Frame>(line)
        .or_else(|_| serde_json::from_slice(&cut_deep_values(&replace_half_characters(line))))?;
    match frame {
        Frame { event: Some(topic), data, .. } => Ok(Incoming::Event { topic, data }),
        Frame { id, error: Some(error), .. } => Ok(Incoming::Reply { id, result: Err(error) }),
        Frame { id: 0, .. } => Err(serde_json::Error::custom("the message is no reply and no event")),
        Frame { id, result, .. } => Ok(Incoming::Reply { id, result: Ok(result) }),
    }
}

/// The line for one request, with its line end.
pub fn encode(id: u64, method: &str, params: &impl Serialize) -> Vec<u8> {
    #[derive(Serialize)]
    struct Request<'a, P> {
        id: u64,
        method: &'a str,
        params: &'a P,
    }
    let mut line = serde_json::to_vec(&Request { id, method, params }).expect("parameters are plain data");
    line.push(b'\n');
    line
}

/// JavaScript writes half an emoji as a lone `\ud83d`, which serde refuses; it becomes U+FFFD.
fn replace_half_characters(line: &[u8]) -> Vec<u8> {
    let unit = |at: usize| {
        let digits = line.get(at..at + 6)?.strip_prefix(b"\\u")?;
        u16::from_str_radix(std::str::from_utf8(digits).ok()?, 16).ok()
    };
    let mut fixed = Vec::new();
    let (mut at, mut copied) = (0, 0);
    while let Some(next) = line.get(at..).and_then(|rest| rest.iter().position(|b| *b == b'\\')) {
        at += next;
        at += match unit(at) {
            Some(0xd800..0xdc00) if matches!(unit(at + 6), Some(0xdc00..0xe000)) => 12,
            Some(0xd800..0xe000) => {
                fixed.extend_from_slice(&line[copied..at]);
                fixed.extend_from_slice(b"\\ufffd");
                copied = at + 6;
                6
            }
            _ => 2,
        };
    }
    fixed.extend_from_slice(&line[copied..]);
    fixed
}

/// Lists and objects nested deeper than serde reads become the text "…".
fn cut_deep_values(line: &[u8]) -> Vec<u8> {
    const DEEPEST: usize = 127;
    let mut cut = Vec::with_capacity(line.len());
    let (mut depth, mut in_text, mut escaped) = (0_usize, false, false);
    for &byte in line {
        let before = depth;
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = in_text,
            b'"' => in_text = !in_text,
            b'[' | b'{' if !in_text => depth += 1,
            b']' | b'}' if !in_text => depth = depth.saturating_sub(1),
            _ => {}
        }
        if before.max(depth) <= DEEPEST {
            cut.push(byte);
        } else if before == DEEPEST {
            cut.extend_from_slice("\"…\"".as_bytes());
        }
    }
    cut
}
