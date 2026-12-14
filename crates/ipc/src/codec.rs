//! JSON lines: one message per line.

use std::io::{BufRead, Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

/// The longest line [`read_message`] accepts, in bytes.
pub const MAX_MESSAGE_BYTES: u64 = 1 << 20;

/// Why a message could not be written or read.
#[derive(Debug, thiserror::Error)]
pub enum CodecError {
    /// The line is not valid JSON for the expected message.
    #[error("invalid message: {0}")]
    Json(#[from] serde_json::Error),
    /// The connection failed.
    #[error("connection error: {0}")]
    Io(#[from] std::io::Error),
    /// The line is longer than [`MAX_MESSAGE_BYTES`].
    #[error("message is longer than {MAX_MESSAGE_BYTES} bytes")]
    TooLong,
}

/// Encodes a message as one line of JSON, newline included.
///
/// # Errors
///
/// [`CodecError::Json`] when the message cannot be serialized.
pub fn encode<T: Serialize>(message: &T) -> Result<String, CodecError> {
    let mut line = serde_json::to_string(message)?;
    line.push('\n');
    Ok(line)
}

/// Decodes a message from one line of JSON, with or without its newline.
///
/// # Errors
///
/// [`CodecError::Json`] when the line is not the expected message.
pub fn decode<T: DeserializeOwned>(line: &str) -> Result<T, CodecError> {
    Ok(serde_json::from_str(line.trim_end_matches(['\r', '\n']))?)
}

/// Writes one message as a line and flushes.
///
/// # Errors
///
/// [`CodecError::Json`] when the message cannot be serialized and [`CodecError::Io`]
/// when the write fails.
pub fn write_message<W: Write, T: Serialize>(
    writer: &mut W,
    message: &T,
) -> Result<(), CodecError> {
    writer.write_all(encode(message)?.as_bytes())?;
    writer.flush()?;
    Ok(())
}

/// Reads one message. Returns `None` when the stream has ended.
///
/// # Errors
///
/// [`CodecError::Io`] when the read fails, [`CodecError::TooLong`] for an oversized
/// line, and [`CodecError::Json`] when the line is not the expected message.
pub fn read_message<R: BufRead, T: DeserializeOwned>(
    reader: &mut R,
) -> Result<Option<T>, CodecError> {
    let mut line = String::new();
    let read = reader
        .by_ref()
        .take(MAX_MESSAGE_BYTES + 1)
        .read_line(&mut line)?;
    if read == 0 {
        return Ok(None);
    }
    if u64::try_from(read).unwrap_or(u64::MAX) > MAX_MESSAGE_BYTES {
        return Err(CodecError::TooLong);
    }
    decode(&line).map(Some)
}
