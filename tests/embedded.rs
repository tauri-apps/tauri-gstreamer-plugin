// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Reads `tauri://` URIs through the element. These tests have their own test
//! binary because the plugin opens `TAURI_EMBEDDED_MEDIA` only once per process.

use std::os::fd::{AsRawFd, IntoRawFd};
use std::sync::{LazyLock, Once};

use std::{fs::File, io::Write, os::fd::OwnedFd};

use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

use gst::prelude::*;
use gstreamer as gst;
use gstreamer_check as gst_check;

const FLAC: &[u8] = include_bytes!("test_mono_s16.flac");
const PATTERN_LEN: usize = 1 << 20;
static PATTERN: LazyLock<Vec<u8>> =
    LazyLock::new(|| (0..PATTERN_LEN).map(|i| (i * 7) as u8).collect());

fn init() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        let fd = media_memfd(&[
            ("/test_mono_s16.flac", FLAC),
            ("/videos/my clip.flac", FLAC),
            ("/pattern.raw", PATTERN.as_slice()),
        ])
        .into_raw_fd();
        // SAFETY: every test calls `init()` first and waits on this `Once`, so
        // no other thread of this binary reads the environment meanwhile.
        unsafe { std::env::set_var("TAURI_EMBEDDED_MEDIA", format!("/proc/self/fd/{fd}")) };
        gst::init().unwrap();
        gsttauriasset::plugin_register_static().unwrap();
    });
}

fn element_for(uri: &str) -> gst::Element {
    init();
    let element = gst::ElementFactory::make("tauriasset").build().unwrap();
    element
        .dynamic_cast_ref::<gst::URIHandler>()
        .unwrap()
        .set_uri(uri)
        .unwrap();
    element
}

fn read_all(uri: &str) -> Vec<u8> {
    init();
    let mut h = gst_check::Harness::new("tauriasset");
    h.element()
        .unwrap()
        .dynamic_cast_ref::<gst::URIHandler>()
        .unwrap()
        .set_uri(uri)
        .unwrap();
    h.play();
    h.pull().unwrap().map_readable().unwrap().to_vec()
}

#[test]
fn test_writer_matches_the_contract() {
    let fd = media_memfd(&[("/a.mp3", b"abc")]);
    let bytes = std::fs::read(format!("/proc/self/fd/{}", fd.as_raw_fd())).unwrap();
    assert_eq!(
        bytes,
        [
            b'T', b'A', b'U', b'R', b'I', b'M', b'E', b'D', 1, 0, 0, 0, 1, 0, 0, 0, 35, 0, 0, 0, 0,
            0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0, b'a', b'b', b'c', 32, 0, 0, 0, 0, 0, 0, 0, 3, 0, 0,
            0, 0, 0, 0, 0, 6, 0, 0, 0, b'/', b'a', b'.', b'm', b'p', b'3',
        ]
    );
}

#[test]
fn test_reads_an_embedded_file() {
    assert_eq!(read_all("tauri://localhost/test_mono_s16.flac"), FLAC);
}

#[test]
fn test_reads_a_percent_encoded_path_with_query_and_fragment() {
    assert_eq!(
        read_all("tauri://localhost/videos/my%20clip.flac?v=2#t=10"),
        FLAC
    );
}

#[test]
fn test_unknown_key_fails_to_start() {
    let element = element_for("tauri://localhost/missing.flac");
    assert!(element.set_state(gst::State::Paused).is_err());
    let _ = element.set_state(gst::State::Null);
}

#[test]
fn test_embedded_media_is_seekable() {
    let element = element_for("tauri://localhost/pattern.raw");
    let pad = element.static_pad("src").unwrap();
    pad.activate_mode(gst::PadMode::Pull, true).unwrap();
    let mut query = gst::query::Seeking::new(gst::Format::Bytes);
    assert!(element.query(&mut query));
    assert!(query.result().0, "seekable");
    pad.activate_mode(gst::PadMode::Pull, false).unwrap();
}

#[test]
fn test_concurrent_random_reads_in_pull_mode() {
    init();
    let threads: Vec<_> = (0..2u64)
        .map(|t| {
            std::thread::spawn(move || {
                let element = element_for("tauri://localhost/pattern.raw");
                let pad = element.static_pad("src").unwrap();
                pad.activate_mode(gst::PadMode::Pull, true).unwrap();
                for i in 0..200u64 {
                    let offset = (i * 4099 + t * 65_537) % PATTERN_LEN as u64;
                    let buffer = pad.range(offset, 1000).unwrap();
                    let map = buffer.map_readable().unwrap();
                    let end = (offset as usize + 1000).min(PATTERN_LEN);
                    assert_eq!(&*map, &PATTERN[offset as usize..end], "offset {offset}");
                }
                pad.activate_mode(gst::PadMode::Pull, false).unwrap();
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
}

/// Writes `entries` in the embedded media format v1 into a sealed memfd,
/// like the Tauri runtime does.
pub fn media_memfd(entries: &[(&str, &[u8])]) -> OwnedFd {
    const HEADER_LEN: u64 = 32;

    let mut data = Vec::new();
    let mut index = Vec::new();
    for (key, bytes) in entries {
        index.extend_from_slice(&(HEADER_LEN + data.len() as u64).to_le_bytes());
        index.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        index.extend_from_slice(&(key.len() as u32).to_le_bytes());
        index.extend_from_slice(key.as_bytes());
        data.extend_from_slice(bytes);
    }

    let mut header = Vec::with_capacity(HEADER_LEN as usize);
    header.extend_from_slice(b"TAURIMED");
    header.extend_from_slice(&1u32.to_le_bytes());
    header.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    header.extend_from_slice(&(HEADER_LEN + data.len() as u64).to_le_bytes());
    header.extend_from_slice(&(index.len() as u64).to_le_bytes());

    let fd = memfd_create(
        c"test-media",
        MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING,
    )
    .unwrap();
    let mut file = File::from(fd);
    for part in [&header, &data, &index] {
        file.write_all(part).unwrap();
    }
    fcntl_add_seals(
        &file,
        SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE | SealFlags::SEAL,
    )
    .unwrap();
    file.into()
}
