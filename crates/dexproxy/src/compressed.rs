//! The Gateway's compressed server stream, opened up and packed again.
//!
//! Discord compresses everything its Gateway sends as one stream per
//! connection, so a message cannot be left out or changed on its own: once one
//! may be, all of them are unpacked here and packed into a stream of our own.

use crate::intercept::{GatewayDirection, GatewayMessage, InterceptAction, ProxyInterceptor};
use crate::plugin_view;
use dexcore::{DexError, DexResult};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress};
use tokio_tungstenite::tungstenite::Message;
use tracing::debug;
use zstd::stream::raw::{Decoder, Encoder, InBuffer, Operation, OutBuffer};

/// Most that one message may unpack to.
const MAX_MESSAGE: usize = 64 * 1024 * 1024;
const CHUNK: usize = 64 * 1024;
/// What ends a message in a `zlib-stream`; it may arrive in several frames.
const SYNC_FLUSH: [u8; 4] = [0, 0, 0xff, 0xff];

/// Both directions of one connection's compression.
pub(crate) enum ServerStream {
    Zstd {
        read: Decoder<'static>,
        write: Encoder<'static>,
    },
    Zlib {
        read: Decompress,
        write: Compress,
        pending: Vec<u8>,
    },
}

impl ServerStream {
    /// The stream of JSON the client asks for in `uri`; `None` for anything else,
    /// which then passes through as it is.
    pub(crate) fn for_uri(uri: &str) -> DexResult<Option<Self>> {
        let query = uri.split_once('?').map_or("", |(_, query)| query);
        if !query.split('&').any(|pair| pair == "encoding=json") {
            return Ok(None);
        }
        for pair in query.split('&') {
            match pair {
                "compress=zstd-stream" => {
                    return Ok(Some(Self::Zstd {
                        read: Decoder::new().map_err(broken)?,
                        write: Encoder::new(0).map_err(broken)?,
                    }))
                }
                "compress=zlib-stream" => {
                    return Ok(Some(Self::Zlib {
                        read: Decompress::new(true),
                        write: Compress::new(Compression::default(), true),
                        pending: Vec::new(),
                    }))
                }
                _ => {}
            }
        }
        Ok(None)
    }

    /// Unpack a frame from Discord. `None` until a message is complete.
    pub(crate) fn unpack(&mut self, frame: &[u8]) -> DexResult<Option<String>> {
        let message = match self {
            Self::Zstd { read, .. } => run(read, frame)?,
            Self::Zlib { read, pending, .. } => {
                pending.extend_from_slice(frame);
                if pending.len() > MAX_MESSAGE {
                    return Err(too_large());
                }
                if !pending.ends_with(&SYNC_FLUSH) {
                    return Ok(None);
                }
                let message = inflate(read, pending)?;
                pending.clear();
                message
            }
        };
        if message.is_empty() {
            return Ok(None);
        }
        String::from_utf8(message)
            .map(Some)
            .map_err(|_| DexError::proxy("Gateway message is not UTF-8"))
    }

    /// Pack a message as the next frame for the client.
    pub(crate) fn pack(&mut self, message: &str) -> DexResult<Vec<u8>> {
        match self {
            Self::Zstd { write, .. } => {
                let mut frame = run(write, message.as_bytes())?;
                let mut chunk = vec![0; CHUNK];
                loop {
                    let mut output = OutBuffer::around(chunk.as_mut_slice());
                    let left = write.flush(&mut output).map_err(broken)?;
                    let written = output.pos();
                    frame.extend_from_slice(&chunk[..written]);
                    if left == 0 {
                        return Ok(frame);
                    }
                }
            }
            Self::Zlib { write, .. } => deflate(write, message.as_bytes()),
        }
    }
}

/// Feed all of `data` to a zstd coder and collect what it gives.
fn run(coder: &mut impl Operation, data: &[u8]) -> DexResult<Vec<u8>> {
    let mut input = InBuffer::around(data);
    let mut chunk = vec![0; CHUNK];
    let mut all = Vec::new();
    loop {
        let mut output = OutBuffer::around(chunk.as_mut_slice());
        coder.run(&mut input, &mut output).map_err(broken)?;
        let written = output.pos();
        all.extend_from_slice(&chunk[..written]);
        if all.len() > MAX_MESSAGE {
            return Err(too_large());
        }
        // A full chunk can mean there is more to come.
        if input.pos() == data.len() && written < CHUNK {
            return Ok(all);
        }
    }
}

fn inflate(read: &mut Decompress, data: &[u8]) -> DexResult<Vec<u8>> {
    let mut used = 0;
    let mut all = Vec::new();
    loop {
        all.reserve(CHUNK);
        let (before_in, before_out) = (read.total_in(), all.len());
        read.decompress_vec(&data[used..], &mut all, FlushDecompress::Sync)
            .map_err(broken)?;
        used += (read.total_in() - before_in) as usize;
        if all.len() > MAX_MESSAGE {
            return Err(too_large());
        }
        if used == data.len() && all.len() < all.capacity() {
            return Ok(all);
        }
        if read.total_in() == before_in && all.len() == before_out {
            return Err(DexError::proxy("Gateway zlib stream does not advance"));
        }
    }
}

fn deflate(write: &mut Compress, data: &[u8]) -> DexResult<Vec<u8>> {
    let mut used = 0;
    let mut all = Vec::new();
    loop {
        all.reserve(CHUNK);
        let before = write.total_in();
        write
            .compress_vec(&data[used..], &mut all, FlushCompress::Sync)
            .map_err(broken)?;
        used += (write.total_in() - before) as usize;
        // Room left over means the flush is complete.
        if used == data.len() && all.len() < all.capacity() {
            return Ok(all);
        }
    }
}

fn broken(error: impl std::fmt::Display) -> DexError {
    DexError::proxy(format!("Gateway compression failed: {error}"))
}

fn too_large() -> DexError {
    DexError::proxy("Gateway message is too large to unpack")
}

/// Take a frame of the compressed stream through `interceptor`. Returns what to
/// send the client, or `None` when there is nothing to.
pub(crate) async fn relay(
    stream: &mut ServerStream,
    frame: &[u8],
    interceptor: &dyn ProxyInterceptor,
) -> DexResult<Option<Vec<u8>>> {
    let Some(text) = stream.unpack(frame)? else {
        return Ok(None);
    };
    interceptor.observe_server_message(&text).await;
    let shown = plugin_view::is_message_event(&text);
    // Everything else is shown as before: that something arrived.
    let seen = if shown {
        Message::Text(text.clone())
    } else {
        Message::Binary(frame.to_vec())
    };
    if shown {
        crate::gateway::log_frame_metadata(GatewayDirection::ServerToClient, &seen);
    }
    let action = interceptor
        .on_gateway_message(GatewayMessage {
            direction: GatewayDirection::ServerToClient,
            frame: seen,
        })
        .await;
    let given = match action {
        InterceptAction::Suppress if shown => {
            debug!("Suppressed server-to-client Gateway message");
            return Ok(None);
        }
        InterceptAction::Modify(Message::Text(changed))
            if shown && plugin_view::same_dispatch(&text, &changed) =>
        {
            changed
        }
        _ => text,
    };
    let given = (interceptor.view_server_message(&given).await).unwrap_or(given);
    stream.pack(&given).map(Some)
}
