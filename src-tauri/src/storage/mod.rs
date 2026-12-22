pub(crate) mod files;
mod sqlite;

pub use files::{PackageEntry, PackageError};
pub use sqlite::{CatalogError, SkillCatalog};
