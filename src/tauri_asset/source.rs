// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! What the element needs from a URI scheme. Each scheme lives in its own
//! module and implements [`Location`] and [`Source`].

use gst::glib;
use gstreamer as gst;

use super::{asset, embedded};

/// Schemes the element handles. GStreamer caches this list in its registry,
/// so it must not depend on the environment.
pub const PROTOCOLS: &[&str] = &[asset::SCHEME, embedded::SCHEME];

/// The resource a URI points to. `set_uri` parses it and `start` opens it.
pub trait Location: Send {
    /// The URI `uri()` reports back.
    fn uri(&self) -> String;

    fn open(&self) -> Result<Box<dyn Source>, gst::ErrorMessage>;
}

/// The media being read, between `start` and `stop`.
pub trait Source: Send {
    /// Known only when random access works, which also makes the element seekable.
    fn size(&self) -> Option<u64>;

    /// Fills `buf` from `offset`, short only at the end of the media.
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, gst::ErrorMessage>;
}

/// Parses `uri` with the module of the scheme it names.
pub fn parse_uri(uri: &str) -> Result<Box<dyn Location>, glib::Error> {
    match uri.split_once("://").map(|(scheme, _)| scheme) {
        Some(asset::SCHEME) => Ok(Box::new(asset::AssetLocation::parse(uri)?)),
        Some(embedded::SCHEME) => Ok(Box::new(embedded::EmbeddedLocation::parse(uri)?)),
        // GStreamer only hands over the schemes of `PROTOCOLS`.
        _ => Err(glib::Error::new(
            gst::URIError::UnsupportedProtocol,
            &format!("Unsupported URI: {uri}"),
        )),
    }
}

pub fn bad_uri(msg: String) -> glib::Error {
    glib::Error::new(gst::URIError::BadUri, &msg)
}
