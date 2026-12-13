mod allow_list;
mod attributes;
mod glob;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use allow_list::AllowList;
pub use attributes::Attributes;

use crate::log;

const CONFIG: &str = "allowed_symlinks.txt";
const VALIDATION_EXCEPTION: &str = "net.minecraft.world.level.validation.ContentValidationException";
const JUNCTION_SUFFIX: &str = " (Allowing Junctions is not supported)";

pub struct ForbiddenLink {
    link: PathBuf,
    target: PathBuf,
    junction: bool,
}

pub struct Refusal {
    directory: PathBuf,
    issues: Vec<ForbiddenLink>,
}

impl Refusal {
    pub fn message(&self) -> String {
        let links: Vec<String> = self
            .issues
            .iter()
            .map(|issue| format!("{}->{}{}", issue.link.display(), issue.target.display(), if issue.junction { JUNCTION_SUFFIX } else { "" }))
            .collect();
        format!("Failed to validate '{}'. Found forbidden symlinks: {}", self.directory.display(), links.join(", "))
    }

    pub fn exception(&self) -> String {
        format!("{VALIDATION_EXCEPTION}: {}", self.message())
    }
}

pub enum Link {
    None,
    Allowed(PathBuf),
    Forbidden(Refusal),
}

#[derive(Default)]
pub struct DirectoryValidator {
    allowed: AllowList,
}

impl DirectoryValidator {
    pub fn read(universe: &Path) -> DirectoryValidator {
        let config = universe.join(CONFIG);
        if !config.exists() {
            return DirectoryValidator::default();
        }
        let parsed = fs::read_to_string(&config).map_err(|error| calcite_java::file_exception(&config, &error)).and_then(|text| AllowList::parse(&text));
        match parsed {
            Ok(allowed) => DirectoryValidator { allowed },
            Err(exception) => {
                log::error(&format!("Failed to parse {CONFIG}, disallowing all symbolic links\n{exception}"));
                DirectoryValidator::default()
            }
        }
    }

    pub fn validate_and_resolve_link(&self, path: &Path, attributes: &Attributes) -> io::Result<Link> {
        let forbidden = if attributes.symbolic_link {
            let target = fs::read_link(path)?;
            if self.allowed.matches(&target) {
                return Ok(Link::Allowed(target));
            }
            ForbiddenLink { link: path.to_owned(), target, junction: false }
        } else if attributes.reparse_point {
            ForbiddenLink { link: path.to_owned(), target: attributes::real_path(path)?, junction: true }
        } else {
            return Ok(Link::None);
        };
        Ok(Link::Forbidden(Refusal { directory: path.to_owned(), issues: vec![forbidden] }))
    }

    pub fn validate_directory(&self, directory: &Path, allow_top_symlink: bool) -> io::Result<Option<Refusal>> {
        let attributes = match Attributes::read(directory) {
            Ok(attributes) => attributes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if attributes.regular_file {
            return Err(io::Error::other(format!("Path {} is not a directory", directory.display())));
        }
        let mut directory = directory.to_owned();
        if !allow_top_symlink {
            if let Link::Forbidden(refusal) = self.validate_and_resolve_link(&directory, &attributes)? {
                return Ok(Some(refusal));
            }
        } else if attributes.symbolic_link {
            directory = fs::read_link(&directory)?;
        }
        self.validate_known_directory(&directory)
    }

    pub fn validate_known_directory(&self, directory: &Path) -> io::Result<Option<Refusal>> {
        let mut issues = Vec::new();
        self.walk(directory, &mut issues)?;
        Ok((!issues.is_empty()).then(|| Refusal { directory: directory.to_owned(), issues }))
    }

    fn walk(&self, path: &Path, issues: &mut Vec<ForbiddenLink>) -> io::Result<()> {
        let attributes = Attributes::read(path)?;
        if let Link::Forbidden(refusal) = self.validate_and_resolve_link(path, &attributes)? {
            issues.extend(refusal.issues);
        }
        if attributes.directory {
            for entry in fs::read_dir(path)? {
                self.walk(&entry?.path(), issues)?;
            }
        }
        Ok(())
    }
}
