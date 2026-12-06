// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use gstreamer as gst;

use crate::tauri_asset::source::Source;

/// A file opened through `asset://`. Each element opens its own, so seeking
/// then reading is safe, and FIFOs work.
pub struct AssetFile {
    file: File,
    /// Offset the file cursor is at, `None` when unknown (after an error).
    position: Option<u64>,
    /// Only known for regular files, which are also the only seekable ones.
    size: Option<u64>,
}

impl AssetFile {
    pub fn open(path: &str) -> Result<Self, gst::ErrorMessage> {
        let file = File::open(path).map_err(|err| {
            let code = if err.kind() == std::io::ErrorKind::NotFound {
                gst::ResourceError::NotFound
            } else {
                gst::ResourceError::OpenRead
            };
            gst::error_msg!(code, ["Could not open file {path} for reading: {err}"])
        })?;
        let metadata = file.metadata().map_err(|err| {
            gst::error_msg!(
                gst::ResourceError::OpenRead,
                ["Could not read metadata of {path}: {err}"]
            )
        })?;
        if metadata.is_dir() {
            return Err(gst::error_msg!(
                gst::ResourceError::OpenRead,
                ["{path} is a directory"]
            ));
        }

        // FIFOs, devices and procfs/sysfs entries report a length of 0 and cannot
        // seek, so only regular files get a size (and with it seekability).
        let size = metadata.file_type().is_file().then_some(metadata.len());

        Ok(AssetFile {
            file,
            position: Some(0),
            size,
        })
    }
}

impl Source for AssetFile {
    fn size(&self) -> Option<u64> {
        self.size
    }

    fn read_at(&mut self, offset: u64, data: &mut [u8]) -> Result<usize, gst::ErrorMessage> {
        if self.position != Some(offset) {
            self.position = None;
            self.file.seek(SeekFrom::Start(offset)).map_err(|err| {
                gst::error_msg!(
                    gst::ResourceError::Seek,
                    ["Failed to seek to {offset}: {err}"]
                )
            })?;
            self.position = Some(offset);
        }

        let mut read = 0;
        while read < data.len() {
            match self.file.read(&mut data[read..]) {
                Ok(0) => break,
                Ok(n) => {
                    read += n;
                    self.position = Some(offset + read as u64);
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
                Err(err) => {
                    self.position = None;
                    return Err(gst::error_msg!(
                        gst::ResourceError::Read,
                        ["Failed to read at {}: {err}", offset + read as u64]
                    ));
                }
            }
        }
        Ok(read)
    }
}
