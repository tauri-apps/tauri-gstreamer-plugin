// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

use std::sync::{LazyLock, Mutex, MutexGuard};

use gst::glib;
use gst::subclass::prelude::*;
use gst_base::prelude::*;
use gst_base::subclass::prelude::*;
use gstreamer as gst;
use gstreamer_base as gst_base;

use super::source::{self, Location, Source};

// for debugging
// GST_DEBUG=tauri_asset:5 <your-binary-using-the-plugin>
static CAT: LazyLock<gst::DebugCategory> = LazyLock::new(|| {
    gst::DebugCategory::new(
        "tauri_asset",
        gst::DebugColorFlags::empty(),
        Some("Tauri Asset Element"),
    )
});

#[derive(Default)]
struct State {
    location: Option<Box<dyn Location>>,
    /// The open media, while the element is started.
    source: Option<Box<dyn Source>>,
}

/// Source element reading what a URI handled by [`source::parse_uri`] points to.
///
/// This is a source element of its own rather than a bin around `filesrc`:
/// a ghost pad proxying `filesrc` fails to activate in pull mode inside
/// `uridecodebin`/`urisourcebin` on GStreamer < 1.24.
#[derive(Default)]
pub struct TauriAsset {
    state: Mutex<State>,
}

impl TauriAsset {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[glib::object_subclass]
impl ObjectSubclass for TauriAsset {
    const NAME: &'static str = "GstTauriAsset";
    type Type = super::TauriAsset;
    type ParentType = gst_base::BaseSrc;
    type Interfaces = (gst::URIHandler,);
}

impl ObjectImpl for TauriAsset {
    fn constructed(&self) {
        self.parent_constructed();
        self.obj().set_format(gst::Format::Bytes);
    }
}

impl GstObjectImpl for TauriAsset {}

impl ElementImpl for TauriAsset {
    fn metadata() -> Option<&'static gst::subclass::ElementMetadata> {
        static METADATA: LazyLock<gst::subclass::ElementMetadata> = LazyLock::new(|| {
            gst::subclass::ElementMetadata::new(
                "Tauri Asset Source",
                "Source/File",
                "Reads media requested through Tauri's asset:// and tauri:// protocols",
                "Tauri Programme within The Commons Conservancy",
            )
        });
        Some(&*METADATA)
    }

    fn pad_templates() -> &'static [gst::PadTemplate] {
        static PAD_TEMPLATES: LazyLock<Vec<gst::PadTemplate>> = LazyLock::new(|| {
            vec![
                gst::PadTemplate::new(
                    "src",
                    gst::PadDirection::Src,
                    gst::PadPresence::Always,
                    &gst::Caps::new_any(),
                )
                .unwrap(),
            ]
        });
        PAD_TEMPLATES.as_ref()
    }
}

impl BaseSrcImpl for TauriAsset {
    fn is_seekable(&self) -> bool {
        self.state()
            .source
            .as_ref()
            .is_some_and(|source| source.size().is_some())
    }

    fn size(&self) -> Option<u64> {
        self.state().source.as_ref()?.size()
    }

    fn start(&self) -> Result<(), gst::ErrorMessage> {
        let mut state = self.state();
        let location = state.location.as_ref().ok_or_else(|| {
            gst::error_msg!(gst::ResourceError::NotFound, ["No URI set to read from"])
        })?;
        let source = location.open()?;
        gst::debug!(
            CAT,
            imp = self,
            "Opened {}, size {:?}",
            location.uri(),
            source.size()
        );
        state.source = Some(source);

        Ok(())
    }

    fn stop(&self) -> Result<(), gst::ErrorMessage> {
        self.state().source = None;
        Ok(())
    }

    fn fill(
        &self,
        offset: u64,
        _length: u32,
        buffer: &mut gst::BufferRef,
    ) -> Result<gst::FlowSuccess, gst::FlowError> {
        let mut state = self.state();
        let Some(source) = state.source.as_mut() else {
            gst::element_imp_error!(self, gst::CoreError::Failed, ["Not started yet"]);
            return Err(gst::FlowError::Error);
        };

        let wanted = buffer.size();
        let read = {
            let mut map = buffer.map_writable().map_err(|_| {
                gst::element_imp_error!(self, gst::CoreError::Failed, ["Failed to map buffer"]);
                gst::FlowError::Error
            })?;
            source.read_at(offset, map.as_mut_slice()).map_err(|msg| {
                self.post_error_message(msg);
                gst::FlowError::Error
            })?
        };

        if read == 0 && wanted > 0 {
            return Err(gst::FlowError::Eos);
        }
        buffer.set_size(read);

        Ok(gst::FlowSuccess::Ok)
    }
}

impl URIHandlerImpl for TauriAsset {
    const URI_TYPE: gst::URIType = gst::URIType::Src;

    fn protocols() -> &'static [&'static str] {
        source::PROTOCOLS
    }

    fn uri(&self) -> Option<String> {
        self.state()
            .location
            .as_ref()
            .map(|location| location.uri())
    }

    fn set_uri(&self, uri: &str) -> Result<(), glib::Error> {
        let location =
            source::parse_uri(uri).inspect_err(|err| gst::error!(CAT, imp = self, "{err}"))?;

        let mut state = self.state();
        if state.source.is_some() {
            let msg = "Changing the URI while the file is open is not supported";
            gst::error!(CAT, imp = self, "{msg}");
            return Err(glib::Error::new(gst::URIError::BadState, msg));
        }

        gst::debug!(CAT, imp = self, "URI set to {}", location.uri());
        state.location = Some(location);

        Ok(())
    }
}
