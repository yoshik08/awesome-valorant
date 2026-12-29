//! `shared/skinArt.ts` and `core/artGuard.ts`: which picture shows a skin, and how Riot's grey X is recognised.

use crate::types::CatalogSkin;
use serde_json::Value;
use sha2::{Digest, Sha256};

fn push(out: &mut Vec<String>, u: Option<&str>) {
    if let Some(u) = u.filter(|u| !u.is_empty())
        && !out.iter().any(|x| x == u)
    {
        out.push(u.to_owned());
    }
}

/// Every picture of a valorant-api.com skin's base look, best first: base level icon, base chroma render, skin icon.
/// The skin's own icon comes last because Riot files a grey X there for some skins (Luxe Knife, Prime Guardian…).
pub fn skin_art_candidates(s: &Value) -> Vec<String> {
    let mut out = Vec::new();
    push(&mut out, s["levels"][0]["displayIcon"].as_str());
    push(&mut out, s["chromas"][0]["fullRender"].as_str());
    push(&mut out, s["displayIcon"].as_str());
    out
}

/// A catalog skin's base-look pictures, best first.
pub fn catalog_skin_art(s: &CatalogSkin) -> Vec<String> {
    let mut out = Vec::new();
    push(&mut out, s.icon.as_deref());
    push(&mut out, s.levels.first().and_then(|l| l.icon.as_deref()));
    push(&mut out, s.chromas.first().and_then(|c| c.render.as_deref()));
    out
}

/// Images Riot ships in place of real art, by exact size and SHA-256. Never shown, never uploaded.
const PLACEHOLDER_ART: [(usize, &str); 1] = [(14_515, "6e236924d463ed12aba89c6b5c3dec87f35aeb57aac8b9068fe96377d113de8f")];

pub fn is_placeholder_art(data: &[u8]) -> bool {
    PLACEHOLDER_ART.iter().any(|(bytes, sha)| {
        *bytes == data.len() && Sha256::digest(data).iter().zip(sha.as_bytes().chunks(2)).all(|(b, hex)| format!("{b:02x}").as_bytes() == hex)
    })
}

/// `tests/skinArt.test.ts`
#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{CatalogChroma, CatalogLevel};
    use serde_json::json;

    #[test]
    fn shows_the_real_knife_not_the_grey_x() {
        let knife = json!({ "displayIcon": "x", "levels": [{ "displayIcon": "knife" }], "chromas": [{ "fullRender": "render" }] });
        assert_eq!(skin_art_candidates(&knife), ["knife", "render", "x"]);
        let melee = json!({ "displayIcon": "x", "levels": [{ "displayIcon": null }], "chromas": [{ "fullRender": "render" }] });
        assert_eq!(skin_art_candidates(&melee), ["render", "x"]);
        assert!(skin_art_candidates(&Value::Null).is_empty());
    }

    #[test]
    fn a_catalog_skin_has_no_repeated_picture() {
        let s = CatalogSkin {
            icon: Some("a".into()),
            levels: vec![CatalogLevel { icon: Some("a".into()), ..Default::default() }],
            chromas: vec![CatalogChroma { render: Some("b".into()), ..Default::default() }],
            ..Default::default()
        };
        assert_eq!(catalog_skin_art(&s), ["a", "b"]);
    }

    #[test]
    fn a_file_of_the_same_size_is_not_a_placeholder() {
        assert!(!is_placeholder_art(&[0; 14_515]));
        assert!(!is_placeholder_art(&[]));
    }
}
