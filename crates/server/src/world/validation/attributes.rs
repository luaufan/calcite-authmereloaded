use std::fs;
use std::io;
use std::path::{Path, PathBuf};

pub struct Attributes {
    pub symbolic_link: bool,
    pub directory: bool,
    pub regular_file: bool,
    pub reparse_point: bool,
}

impl Attributes {
    #[cfg(not(windows))]
    pub fn read(path: &Path) -> io::Result<Attributes> {
        let metadata = fs::symlink_metadata(path)?;
        Ok(Attributes { symbolic_link: metadata.is_symlink(), directory: metadata.is_dir(), regular_file: metadata.is_file(), reparse_point: false })
    }

    #[cfg(windows)]
    pub fn read(path: &Path) -> io::Result<Attributes> {
        use std::os::windows::fs::MetadataExt;
        const DIRECTORY: u32 = 0x10;
        const DEVICE: u32 = 0x40;
        const REPARSE_POINT: u32 = 0x400;
        let flags = fs::symlink_metadata(path)?.file_attributes();
        let symbolic_link = flags & REPARSE_POINT != 0 && calcite_reparse::is_symbolic_link(path)?;
        let directory = !symbolic_link && flags & DIRECTORY != 0;
        let other = !symbolic_link && flags & (DEVICE | REPARSE_POINT) != 0;
        Ok(Attributes { symbolic_link, directory, regular_file: !symbolic_link && !directory && !other, reparse_point: !symbolic_link && flags & REPARSE_POINT != 0 })
    }
}

pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    let resolved = fs::canonicalize(path)?;
    if !cfg!(windows) {
        return Ok(resolved);
    }
    let text = resolved.to_string_lossy();
    Ok(match (text.strip_prefix(r"\\?\UNC\"), text.strip_prefix(r"\\?\")) {
        (Some(share), _) => PathBuf::from(format!(r"\\{share}")),
        (None, Some(local)) => PathBuf::from(local),
        (None, None) => resolved,
    })
}
