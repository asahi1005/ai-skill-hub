pub(crate) mod files;
pub(crate) mod install_files;
mod sqlite;

pub use files::{PackageEntry, PackageError};
pub use sqlite::{CatalogError, InstallationError, SkillCatalog};
