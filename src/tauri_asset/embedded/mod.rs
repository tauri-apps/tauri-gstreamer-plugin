// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Reads the media embedded in the app's frontend for `tauri://` URIs. The
//! Tauri runtime shares them through the sealed memfd that
//! `TAURI_EMBEDDED_MEDIA` points to.

mod format;
mod store;
