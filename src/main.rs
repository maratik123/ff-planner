#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // hide console window on Windows in release

mod fonts;
mod loading_error;

#[cfg(not(target_arch = "wasm32"))]
fn load_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(
        &include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/assets/favicon-512x512.png"
        ))[..],
    )
    .ok()
}

#[cfg(not(target_arch = "wasm32"))]
fn native_main() -> eframe::Result {
    env_logger::init(); // Log to stderr (if you run with `RUST_LOG=debug`).

    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([400.0, 300.0])
        .with_min_inner_size([300.0, 220.0]);
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "ff_planner",
        native_options,
        Box::new(|cc| Ok(Box::new(ff_planner::TemplateApp::new(cc)))),
    )
}

#[cfg(target_arch = "wasm32")]
fn wasm_main() {
    use eframe::wasm_bindgen::JsCast as _;
    use loading_error::{loading_text_error_html, show_loading_error};

    // Redirect `log` message to `console.log` and friends:
    if let Err(e) = eframe::WebLogger::init(log::LevelFilter::Debug) {
        log::error!("failed to init WebLogger: {e}");
    }

    let web_options = eframe::WebOptions::default();

    wasm_bindgen_futures::spawn_local(async {
        let Some(document) = web_sys::window().and_then(|w| w.document()) else {
            log::error!("No window or document available");
            return;
        };

        let font_definitions = match fonts::load_font_definitions().await {
            Ok(defs) => defs,
            Err(err) => {
                log::error!("Failed to load fonts: {err}");
                show_loading_error(
                    &document,
                    "The app failed to initialize: fonts could not be loaded.",
                );
                return;
            }
        };

        let Some(canvas) = document
            .get_element_by_id("the_canvas_id")
            .and_then(|el| el.dyn_into::<web_sys::HtmlCanvasElement>().ok())
        else {
            log::error!("the_canvas_id not found or not a HtmlCanvasElement");
            show_loading_error(&document, "The app failed to initialize: canvas not found.");
            return;
        };

        let start_result = eframe::WebRunner::new()
            .start(
                canvas,
                web_options,
                Box::new(move |cc| {
                    cc.egui_ctx.set_fonts(font_definitions.clone());
                    Ok(Box::new(ff_planner::TemplateApp::new(cc)))
                }),
            )
            .await;

        // Remove the loading text and spinner:
        if let Some(loading_text) = document.get_element_by_id("loading_text") {
            if let Err(err) = &start_result {
                log::error!("Failed to start eframe: {err:?}");
            }
            match loading_text_action(start_result.is_ok()) {
                LoadingTextAction::Remove => loading_text.remove(),
                LoadingTextAction::ShowError(msg) => {
                    loading_text.set_inner_html(&loading_text_error_html(&msg));
                }
            }
        }
    });
}

#[cfg(any(target_arch = "wasm32", test))]
enum LoadingTextAction {
    Remove,
    ShowError(String),
}

#[cfg(any(target_arch = "wasm32", test))]
fn loading_text_action(start_ok: bool) -> LoadingTextAction {
    if start_ok {
        LoadingTextAction::Remove
    } else {
        LoadingTextAction::ShowError(
            "The app has crashed. See the developer console for details.".to_owned(),
        )
    }
}

// When compiling natively:
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
    native_main()
}

// When compiling to web using trunk:
#[cfg(target_arch = "wasm32")]
fn main() {
    wasm_main()
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{LoadingTextAction, load_icon, loading_text_action};
    use std::assert_matches;

    #[test]
    fn loading_text_action_removes_on_success() {
        match loading_text_action(true) {
            LoadingTextAction::Remove => {}
            LoadingTextAction::ShowError(_) => panic!("expected Remove"),
        }
    }

    #[test]
    fn loading_text_action_shows_error_on_failure() {
        match loading_text_action(false) {
            LoadingTextAction::ShowError(msg) => {
                assert!(msg.contains("crashed"));
            }
            LoadingTextAction::Remove => panic!("expected ShowError"),
        }
    }

    #[test]
    fn embedded_icon_loads() {
        assert_matches!(load_icon(), Some(_));
    }

    #[test]
    fn embedded_icon_has_dimensions() {
        let icon = load_icon().expect("icon must load");
        assert!(icon.width > 0 && icon.height > 0);
        assert_eq!(icon.rgba.len(), (icon.width * icon.height * 4) as usize);
    }
}
