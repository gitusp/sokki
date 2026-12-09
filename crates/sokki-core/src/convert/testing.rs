use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use super::{Converter, History};
use crate::dict::{MozcSource, SystemDict, build};

/// `testdata/mini/connection.bin` holds little-endian i16: the size, then the costs. This
/// writes it out as Mozc's `connection_single_column.txt`.
fn connection_text(bin: &[u8]) -> String {
    bin.chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]).to_string() + "\n")
        .collect()
}

/// The Mozc extract in `testdata/mini/` (see `scripts/extract_mini.py`).
pub(crate) fn mini_source() -> MozcSource {
    MozcSource {
        id_def: include_str!("../../testdata/mini/id.def").into(),
        connection_single_column: connection_text(include_bytes!(
            "../../testdata/mini/connection.bin"
        )),
        dictionaries: vec![include_str!("../../testdata/mini/dictionary.txt").into()],
        segmenter_def: include_str!("../../testdata/mini/segmenter.def").into(),
        boundary_def: include_str!("../../testdata/mini/boundary.def").into(),
    }
}

/// The mini extract, compiled in memory.
pub(crate) fn mini_dict() -> SystemDict {
    let mut bytes = Vec::new();
    build(&mini_source(), &mut bytes).expect("the mini fixture compiles");
    SystemDict::from_bytes(bytes).expect("the mini fixture loads")
}

/// A converter over the small Mozc extract in `testdata/mini/`, with an empty history.
pub(crate) fn mini_converter() -> Converter {
    Converter::new(mini_dict(), History::default(), None)
}

/// A fresh directory under the system temp dir, removed on drop.
pub(crate) struct TempDir(PathBuf);

impl TempDir {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("sokki-test-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        TempDir(dir)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
