use std::path::Path;

/// The learning history: which surface the user chose for a reading, and after which bunsetsu.
#[derive(Clone, Debug, Default)]
pub struct History {}

impl History {
    /// Reads `history.tsv`. A missing file is an empty history.
    pub fn load(path: &Path) -> std::io::Result<Self> {
        let _ = path;
        todo!()
    }

    /// Writes atomically: a temporary file in the same directory, then a rename.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let _ = path;
        todo!()
    }
}
