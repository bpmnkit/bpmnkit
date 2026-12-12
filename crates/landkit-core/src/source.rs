//! Source files, the workspace and byte spans.

/// One `.land` file; `path` is relative to the workspace root with `/` separators.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct SourceFile {
    pub path: String,
    pub text: String,
}

/// All `.land` files of a landscape, sorted by path; the index is the file id of a [`Span`].
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Workspace {
    pub files: Vec<SourceFile>,
}

/// Byte range `[start, end)` in file `file` of the [`Workspace`].
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Span {
    pub file: u32,
    pub start: u32,
    pub end: u32,
}

impl SourceFile {
    pub fn new(path: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            text: text.into(),
        }
    }

    /// 1-based line and column of a byte offset; columns count chars, so they match what an
    /// editor shows for non-ASCII titles. Offsets past the end clamp to the end.
    pub fn line_col(&self, offset: u32) -> (u32, u32) {
        let end = (offset as usize).min(self.text.len());
        let before = &self.text[..floor_char_boundary(&self.text, end)];
        let line = before.matches('\n').count() as u32 + 1;
        let line_start = before.rfind('\n').map_or(0, |i| i + 1);
        let col = before[line_start..].chars().count() as u32 + 1;
        (line, col)
    }
}

fn floor_char_boundary(s: &str, mut i: usize) -> usize {
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

impl Workspace {
    /// Sorts by path so file ids and every output are independent of discovery order.
    pub fn new(mut files: Vec<SourceFile>) -> Self {
        files.sort_by(|a, b| a.path.cmp(&b.path));
        Self { files }
    }

    pub fn file(&self, id: u32) -> Option<&SourceFile> {
        self.files.get(id as usize)
    }

    pub fn id_of(&self, path: &str) -> Option<u32> {
        self.files
            .iter()
            .position(|f| f.path == path)
            .map(|i| i as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_sorts_by_path() {
        let ws = Workspace::new(vec![
            SourceFile::new("b.land", ""),
            SourceFile::new("a/x.land", ""),
        ]);
        assert_eq!(ws.files[0].path, "a/x.land");
        assert_eq!(ws.id_of("b.land"), Some(1));
        assert_eq!(ws.id_of("c.land"), None);
    }

    #[test]
    fn line_col_is_one_based_and_counts_chars() {
        let f = SourceFile::new("m.land", "a -> b\nsystem é \"É\"\n");
        assert_eq!(f.line_col(0), (1, 1));
        assert_eq!(f.line_col(5), (1, 6));
        assert_eq!(f.line_col(7), (2, 1));
        // `é` is two bytes; the quote after it is column 10.
        assert_eq!(f.line_col(17), (2, 10));
        assert_eq!(f.line_col(999), (3, 1));
    }
}
