// Copyright 2026-2026 Tauri Programme within The Commons Conservancy
// SPDX-License-Identifier: Apache-2.0
// SPDX-License-Identifier: MIT

//! Access to the memfd shared by the Tauri runtime.

use std::{collections::HashMap, fs::File, io, os::unix::fs::FileExt, path::Path, sync::OnceLock};

use rustix::fs::{SealFlags, fcntl_get_seals};

use super::format::{Entry, HEADER_LEN, parse_entries, parse_header};

const ENV_VAR: &str = "TAURI_EMBEDDED_MEDIA";
const REQUIRED_SEALS: SealFlags = SealFlags::SHRINK
    .union(SealFlags::GROW)
    .union(SealFlags::WRITE);

/// The embedded media file, with its index loaded.
pub struct Store {
    file: File,
    entries: HashMap<String, Entry>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Store, String> {
        let file =
            File::open(path).map_err(|err| format!("cannot open {}: {err}", path.display()))?;
        // Fails with EINVAL on anything but a memfd.
        let seals = fcntl_get_seals(&file)
            .map_err(|err| format!("{} is not a sealed memfd: {err}", path.display()))?;
        if !seals.contains(REQUIRED_SEALS) {
            return Err(format!(
                "{} is missing seals, has {seals:?}",
                path.display()
            ));
        }
        let file_len = file
            .metadata()
            .map_err(|err| format!("cannot read the size of {}: {err}", path.display()))?
            .len();

        let mut header = [0u8; HEADER_LEN];
        file.read_exact_at(&mut header, 0)
            .map_err(|err| format!("cannot read the header: {err}"))?;
        let header = parse_header(&header, file_len)?;

        // Bounded by `file_len`, checked by `parse_header`.
        let mut index = vec![0u8; header.index_len as usize];
        file.read_exact_at(&mut index, header.index_offset)
            .map_err(|err| format!("cannot read the index: {err}"))?;
        let entries = parse_entries(&index, header.count, file_len)?;

        Ok(Store { file, entries })
    }

    pub fn get(&self, key: &str) -> Option<Media<'_>> {
        self.entries.get(key).map(|&entry| Media {
            file: &self.file,
            entry,
        })
    }
}

/// One embedded file, read in place in the memfd.
pub struct Media<'a> {
    file: &'a File,
    entry: Entry,
}

impl Media<'_> {
    pub fn len(&self) -> u64 {
        self.entry.len
    }

    /// Reads from `pos` within the entry, short only at its end.
    ///
    /// It never seeks, because every element of the process shares the fd and
    /// a seek followed by a read would race.
    pub fn pread(&self, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
        let available = self.entry.len.saturating_sub(pos);
        let wanted = buf
            .len()
            .min(usize::try_from(available).unwrap_or(usize::MAX));
        let mut read = 0;
        while read < wanted {
            let at = self.entry.offset + pos + read as u64;
            match self.file.read_at(&mut buf[read..wanted], at) {
                Ok(0) => break,
                Ok(n) => read += n,
                Err(err) if err.kind() == io::ErrorKind::Interrupted => {}
                Err(err) => return Err(err),
            }
        }
        Ok(read)
    }
}

/// The embedded media of the Tauri app that started this process, opened once.
/// The error is cached too, since the environment does not change.
pub fn store() -> Result<&'static Store, String> {
    static STORE: OnceLock<Result<Store, String>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            let path = std::env::var_os(ENV_VAR)
                .ok_or_else(|| format!("{ENV_VAR} is not set, the app has no embedded media"))?;
            Store::open(Path::new(&path))
        })
        .as_ref()
        .map_err(Clone::clone)
}

#[cfg(test)]
mod tests {
    use std::{
        fs::File,
        io::Write,
        os::fd::{AsRawFd, OwnedFd},
        path::{Path, PathBuf},
    };

    use rustix::fs::{MemfdFlags, SealFlags, fcntl_add_seals, memfd_create};

    use super::*;

    const EXAMPLE_ENTRY_HEADER: &[u8] = &[
        b'T', b'A', b'U', b'R', b'I', b'M', b'E', b'D', // magic
        1, 0, 0, 0, // version
        1, 0, 0, 0, // count
        35, 0, 0, 0, 0, 0, 0, 0, // index_offset
        26, 0, 0, 0, 0, 0, 0, 0, // index_len
        b'a', b'b', b'c', // content of /a.mp3
        32, 0, 0, 0, 0, 0, 0, 0, // data_offset
        3, 0, 0, 0, 0, 0, 0, 0, // data_len
        6, 0, 0, 0, // key_len
        b'/', b'a', b'.', b'm', b'p', b'3', // key
    ];

    fn memfd_with(bytes: &[u8], seal: bool) -> OwnedFd {
        let fd = memfd_create(c"test", MemfdFlags::CLOEXEC | MemfdFlags::ALLOW_SEALING).unwrap();
        let mut file = File::from(fd);
        file.write_all(bytes).unwrap();
        if seal {
            fcntl_add_seals(
                &file,
                SealFlags::SHRINK | SealFlags::GROW | SealFlags::WRITE,
            )
            .unwrap();
        }
        file.into()
    }

    fn proc_path(fd: &OwnedFd) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", fd.as_raw_fd()))
    }

    #[test]
    fn reads_entries_of_a_sealed_memfd() {
        let fd = memfd_with(EXAMPLE_ENTRY_HEADER, true);
        let store = Store::open(&proc_path(&fd)).unwrap();
        let media = store.get("/a.mp3").unwrap();
        assert_eq!(media.len(), 3);

        let mut buf = [0u8; 10];
        assert_eq!(media.pread(0, &mut buf).unwrap(), 3);
        assert_eq!(&buf[..3], b"abc");
        assert_eq!(media.pread(1, &mut buf).unwrap(), 2);
        assert_eq!(&buf[..2], b"bc");
        assert_eq!(media.pread(3, &mut buf).unwrap(), 0);
        assert_eq!(media.pread(u64::MAX, &mut buf).unwrap(), 0);
    }

    #[test]
    fn reads_no_further_than_the_buffer() {
        let fd = memfd_with(EXAMPLE_ENTRY_HEADER, true);
        let store = Store::open(&proc_path(&fd)).unwrap();
        let mut buf = [0u8; 2];
        assert_eq!(store.get("/a.mp3").unwrap().pread(0, &mut buf).unwrap(), 2);
        assert_eq!(&buf, b"ab");
    }

    #[test]
    fn unknown_keys_have_no_media() {
        let fd = memfd_with(EXAMPLE_ENTRY_HEADER, true);
        let store = Store::open(&proc_path(&fd)).unwrap();
        assert!(store.get("/missing.mp3").is_none());
        assert!(store.get("a.mp3").is_none());
    }

    #[test]
    fn refuses_an_unsealed_memfd() {
        let fd = memfd_with(EXAMPLE_ENTRY_HEADER, false);
        let err = Store::open(&proc_path(&fd)).err().unwrap();
        assert!(err.contains("seal"), "{err}");
    }

    #[test]
    fn refuses_a_regular_file() {
        let path = std::env::temp_dir().join(format!("tauriasset-{}", std::process::id()));
        std::fs::write(&path, EXAMPLE_ENTRY_HEADER).unwrap();
        let result = Store::open(Path::new(&path));
        let _ = std::fs::remove_file(&path);
        assert!(result.err().unwrap().contains("seal"));
    }

    #[test]
    fn refuses_a_corrupt_memfd() {
        let mut bytes = EXAMPLE_ENTRY_HEADER.to_vec();
        bytes[0] = b'X';
        let fd = memfd_with(&bytes, true);
        assert!(Store::open(&proc_path(&fd)).is_err());
    }
}
