use ra_ap_ide::{FileId, LineCol, LineIndex, TextRange};
use ra_ap_vfs::{AbsPath, Vfs};

pub(in crate::index) fn relative_path(vfs: &Vfs, root: &AbsPath, file: FileId) -> Option<String> {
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

/// A range as SCIP writes it: three numbers when it stays on one line, four otherwise.
pub(super) fn scip_range(lines: &LineIndex, range: TextRange) -> Vec<i32> {
    let LineCol { line, col } = lines.line_col(range.start());
    let end = lines.line_col(range.end());
    let number = |value: u32| i32::try_from(value).expect("a position that fits SCIP's range");
    if line == end.line {
        vec![number(line), number(col), number(end.col)]
    } else {
        vec![number(line), number(col), number(end.line), number(end.col)]
    }
}
