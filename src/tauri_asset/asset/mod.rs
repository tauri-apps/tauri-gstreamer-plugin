// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Reads the files on disk that `asset://` URIs point to.

mod file;

use gst::glib;
use gstreamer as gst;
use percent_encoding::{AsciiSet, CONTROLS};

use super::source::{Location, Source, bad_uri};
use file::AssetFile;

pub const SCHEME: &str = "asset";

/// Characters percent-encoded when turning the path back into a URI.
const PATH_ENCODE_SET: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'`')
    .add(b'{')
    .add(b'}');

pub struct AssetLocation {
    path: String,
}

impl AssetLocation {
    /// `asset://<path>` or `asset://localhost/<path>`, percent-encoded.
    pub fn parse(uri: &str) -> Result<Self, glib::Error> {
        let path = uri
            .strip_prefix(SCHEME)
            .and_then(|rest| rest.strip_prefix("://"))
            .ok_or_else(|| bad_uri(format!("Not an {SCHEME} URI: {uri}")))?;

        // directly having full path after asset:// or having localhost as the host
        let path = match path.strip_prefix("localhost") {
            Some(rest) if rest.is_empty() || rest.starts_with('/') => rest,
            _ => path,
        };

        // Uri could be percent-encoded
        let path = percent_encoding::percent_decode_str(path)
            .decode_utf8()
            .map_err(|_| bad_uri(format!("Failed to decode percent-encoded URI: {uri}")))?
            .into_owned();
        if path.is_empty() {
            return Err(bad_uri(format!("URI does not contain location: {uri}")));
        }

        Ok(AssetLocation { path })
    }
}

impl Location for AssetLocation {
    fn uri(&self) -> String {
        let path = percent_encoding::utf8_percent_encode(&self.path, PATH_ENCODE_SET);
        format!("{SCHEME}://{path}")
    }

    fn open(&self) -> Result<Box<dyn Source>, gst::ErrorMessage> {
        Ok(Box::new(AssetFile::open(&self.path)?))
    }
}
