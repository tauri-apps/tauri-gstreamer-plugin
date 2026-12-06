// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Reads the media embedded in the app's frontend for `tauri://` URIs. The
//! Tauri runtime shares them through the sealed memfd that
//! `TAURI_EMBEDDED_MEDIA` points to.

mod format;
mod store;

use gst::glib;
use gstreamer as gst;

use super::source::{Location, Source, bad_uri};
use store::Media;

pub const SCHEME: &str = "tauri";

pub struct EmbeddedLocation {
    /// As received, `uri()` reports it back.
    uri: String,
    /// The key in the memfd index, which is the decoded path without query or fragment.
    key: String,
}

impl EmbeddedLocation {
    /// Takes the decoded path of a `tauri://localhost/` URI as the key.
    pub fn parse(uri: &str) -> Result<Self, glib::Error> {
        let path = uri
            .strip_prefix("tauri://localhost")
            .filter(|path| path.starts_with('/'))
            .ok_or_else(|| bad_uri(format!("Expected {SCHEME}://localhost/<path>: {uri}")))?;
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let key = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .map_err(|_| bad_uri(format!("Failed to decode percent-encoded URI: {uri}")))?
            .into_owned();
        if key == "/" {
            return Err(bad_uri(format!("URI does not contain a path: {uri}")));
        }
        Ok(EmbeddedLocation {
            uri: uri.to_owned(),
            key,
        })
    }
}

impl Location for EmbeddedLocation {
    fn uri(&self) -> String {
        self.uri.clone()
    }

    fn open(&self) -> Result<Box<dyn Source>, gst::ErrorMessage> {
        let store = store::store()
            .map_err(|err| gst::error_msg!(gst::ResourceError::NotFound, ["{err}"]))?;
        let media = store.get(&self.key).ok_or_else(|| {
            gst::error_msg!(
                gst::ResourceError::NotFound,
                ["{} is not an embedded media file", self.key]
            )
        })?;
        Ok(Box::new(media))
    }
}

/// All the elements of the process read the same memfd descriptor, and a
/// descriptor has a single read position. `Media::pread` passes the position
/// with each read instead of moving that shared one, so two videos playing at
/// the same time never read each other's bytes.
impl Source for Media<'static> {
    fn size(&self) -> Option<u64> {
        Some(self.len())
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<usize, gst::ErrorMessage> {
        self.pread(offset, buf).map_err(|err| {
            gst::error_msg!(
                gst::ResourceError::Read,
                ["Failed to read at {offset}: {err}"]
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_keys() {
        for (uri, key) in [
            ("tauri://localhost/clip.mp4", "/clip.mp4"),
            (
                "tauri://localhost/media/clip.mp4?v=2#t=10",
                "/media/clip.mp4",
            ),
        ] {
            let location = EmbeddedLocation::parse(uri).expect(uri);
            assert_eq!(location.key, key, "{uri}");
            assert_eq!(location.uri(), uri);
        }
    }

    #[test]
    fn rejects_bad_uris() {
        for uri in [
            "tauri://example.com/clip.mp4",
            "tauri://localhost",
            "tauri://localhost/",
            "tauri://localhost/?v=2",
            "tauri://localhost:8080/clip.mp4",
            "tauri://localhost.evil/clip.mp4",
            "tauri://localhost/%FF.mp4",
        ] {
            let err = EmbeddedLocation::parse(uri).err().expect(uri);
            assert!(err.matches(gst::URIError::BadUri), "{uri}: {err}");
        }
    }
}
