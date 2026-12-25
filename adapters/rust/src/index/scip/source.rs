use ra_ap_ide::{FileId, LineIndex, TextRange};
use ra_ap_vfs::{AbsPath, Vfs};

pub(super) fn relative_path(vfs: &Vfs, root: &AbsPath, file: FileId) -> Option<String> {
    let relative = vfs.file_path(file).as_path()?.strip_prefix(root)?;
    crate::path::document(relative.as_str().as_ref())
}

pub(super) fn location(path: &str, lines: &LineIndex, range: TextRange) -> String {
    let start = lines.line_col(range.start());
    let end = lines.line_col(range.end());
    format!(
        "{path}:{}:{}-{}:{}",
        start.line, start.col, end.line, end.col
    )
}
