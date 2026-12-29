//! `core/services/catalog.ts`: the public catalog, read from `catalog/catalog.json`. Building it from valorant-api.com
//! is ported in phase 2; until then an app without the file has no catalog and says so.

use crate::files::{self, Saved};
use std::path::Path;
use sv_shared::types::{Catalog, CatalogStatus};

pub fn load(file: &Path) -> Catalog {
    match files::read_json::<Catalog>(file) {
        Saved::Ok(c) if !c.skins.is_empty() => Catalog { status: CatalogStatus::Ready, ..c },
        Saved::Unreadable(e) => Catalog { status: CatalogStatus::Error, error: Some(format!("the saved copy can’t be read: {e}")), ..Default::default() },
        _ => Catalog { status: CatalogStatus::Error, error: Some("no saved copy yet".into()), ..Default::default() },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TempDir;

    #[test]
    fn a_missing_or_damaged_catalog_says_so() {
        let d = TempDir::new("catalog");
        let f = d.path().join("catalog.json");
        assert_eq!(load(&f).error.as_deref(), Some("no saved copy yet"));
        std::fs::write(&f, "{").unwrap();
        assert!(load(&f).error.is_some_and(|e| e.contains("can’t be read")));
        std::fs::write(&f, r#"{"status":"loading","fetchedAt":1.0,"skins":[{"id":"a","name":"A","firstSeen":0}]}"#).unwrap();
        assert_eq!((load(&f).status, load(&f).skins.len()), (CatalogStatus::Ready, 1));
    }
}
