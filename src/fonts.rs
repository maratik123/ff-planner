//! Runtime font loading for the WASM build.
//!
//! Fonts are fetched over HTTP so they stay out of the wasm binary.
//! `egui-icons.ttf` is embedded (3.5 kB) since it is tiny and always needed.

#[cfg(target_arch = "wasm32")]
pub(crate) async fn load_font_definitions() -> Result<egui::FontDefinitions, String> {
    use egui::{FontData, FontDefinitions, FontFamily, FontTweak};
    use std::collections::BTreeMap;
    use std::sync::Arc;
    use wasm_bindgen::JsCast as _;

    let window = web_sys::window().ok_or_else(|| "no window".to_owned())?;

    async fn fetch_font(window: &web_sys::Window, url: &str) -> Result<Vec<u8>, String> {
        let promise = window.fetch_with_str(url);
        let response = wasm_bindgen_futures::JsFuture::from(promise)
            .await
            .map_err(|e| format!("fetch {url}: {e:?}"))?
            .dyn_into::<web_sys::Response>()
            .map_err(|_| format!("fetch {url}: not a Response"))?;
        if !response.ok() {
            return Err(format!("fetch {url}: HTTP {}", response.status()));
        }
        let buffer_promise = response
            .array_buffer()
            .map_err(|e| format!("fetch {url}: array_buffer: {e:?}"))?;
        let buffer = wasm_bindgen_futures::JsFuture::from(buffer_promise)
            .await
            .map_err(|e| format!("fetch {url}: array_buffer await: {e:?}"))?
            .dyn_into::<js_sys::ArrayBuffer>()
            .map_err(|_| format!("fetch {url}: not an ArrayBuffer"))?;
        Ok(js_sys::Uint8Array::new(&buffer).to_vec())
    }

    let (ubuntu, hack, noto, emoji) = futures::try_join!(
        fetch_font(&window, "assets/fonts/Ubuntu-Light.ttf"),
        fetch_font(&window, "assets/fonts/Hack-Regular.ttf"),
        fetch_font(&window, "assets/fonts/NotoEmoji-Regular.ttf"),
        fetch_font(&window, "assets/fonts/emoji-icon-font.ttf"),
    )?;

    let mut font_data: BTreeMap<String, Arc<FontData>> = BTreeMap::new();

    font_data.insert("Hack".to_owned(), Arc::new(FontData::from_owned(hack)));
    font_data.insert(
        "Ubuntu-Light".to_owned(),
        Arc::new(FontData::from_owned(ubuntu)),
    );
    font_data.insert(
        "egui-icons".to_owned(),
        Arc::new(
            FontData::from_static(include_bytes!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/fonts/egui-icons.ttf"
            )))
            .tweak(FontTweak {
                scale: 0.90,
                ..Default::default()
            }),
        ),
    );
    font_data.insert(
        "NotoEmoji-Regular".to_owned(),
        Arc::new(FontData::from_owned(noto).tweak(FontTweak {
            scale: 0.81,
            ..Default::default()
        })),
    );
    font_data.insert(
        "emoji-icon-font".to_owned(),
        Arc::new(FontData::from_owned(emoji).tweak(FontTweak {
            scale: 0.90,
            ..Default::default()
        })),
    );

    let fallback = |fonts: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = fonts.iter().map(|s| (*s).to_owned()).collect();
        v.extend(["egui-icons", "NotoEmoji-Regular", "emoji-icon-font"].map(|s| s.to_owned()));
        v
    };

    let mut families = BTreeMap::new();
    families.insert(FontFamily::Monospace, fallback(&["Hack", "Ubuntu-Light"]));
    families.insert(FontFamily::Proportional, fallback(&["Ubuntu-Light"]));

    Ok(FontDefinitions {
        font_data,
        families,
    })
}
