//! Icons and fonts inside the executable.

use gpui_kit::{App, AssetSource, Result, SharedString};
use rust_embed::RustEmbed;
use std::borrow::Cow;

#[derive(RustEmbed)]
#[folder = "../../assets"]
#[include = "icons/*.svg"]
#[include = "fonts/*.ttf"]
#[include = "data/*.json"]
struct Files;

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match Files::get(path) {
            Some(f) => Ok(Some(f.data)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }
    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(Files::iter().filter(|p| p.starts_with(path)).map(|p| p.to_string().into()).collect())
    }
}

pub fn data(name: &str) -> Cow<'static, [u8]> {
    Files::get(name).map(|f| f.data).unwrap_or_default()
}

pub fn load_fonts(cx: &App) {
    let fonts = Files::iter().filter(|p| p.starts_with("fonts/")).filter_map(|p| Files::get(&p)).map(|f| f.data).collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        log::error!("fonts: {e}");
    }
}
