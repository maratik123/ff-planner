#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")] // hide console window on Windows in release

#[cfg(not(target_arch = "wasm32"))]
fn load_icon() -> Option<egui::IconData> {
    eframe::icon_data::from_png_bytes(&include_bytes!("../assets/favicon-512x512.png")[..]).ok()
}

// When compiling natively:
#[cfg(not(target_arch = "wasm32"))]
fn main() -> eframe::Result {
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

#[cfg(any(target_arch = "wasm32", test))]
fn escape_html(message: &str) -> String {
    message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

#[cfg(any(target_arch = "wasm32", test))]
fn loading_text_error_html(message: &str) -> String {
    format!("<p>{}</p>", escape_html(message))
}

#[cfg(target_arch = "wasm32")]
fn show_loading_error(document: &web_sys::Document, message: &str) {
    if let Some(loading_text) = document.get_element_by_id("loading_text") {
        loading_text.set_inner_html(&loading_text_error_html(message));
    }
}

// When compiling to web using trunk:
#[cfg(target_arch = "wasm32")]
fn main() {
    use eframe::wasm_bindgen::JsCast as _;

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
                Box::new(|cc| Ok(Box::new(ff_planner::TemplateApp::new(cc)))),
            )
            .await;

        // Remove the loading text and spinner:
        if let Some(loading_text) = document.get_element_by_id("loading_text") {
            match start_result {
                Ok(()) => {
                    loading_text.remove();
                }
                Err(err) => {
                    log::error!("Failed to start eframe: {err:?}");
                    loading_text.set_inner_html(&loading_text_error_html(
                        "The app has crashed. See the developer console for details.",
                    ));
                }
            }
        }
    });
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::load_icon;
    use std::assert_matches;

    #[test]
    fn embedded_icon_loads() {
        assert_matches!(load_icon(), Some(_));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod panic_tests {
    use super::loading_text_error_html;

    #[test]
    fn loading_text_error_html_wraps_message() {
        assert_eq!(loading_text_error_html("boom"), "<p>boom</p>");
    }

    #[test]
    fn loading_text_error_html_escapes_html() {
        assert_eq!(
            loading_text_error_html("<script>alert(\"x\")</script>"),
            "<p>&lt;script&gt;alert(&quot;x&quot;)&lt;/script&gt;</p>"
        );
        assert_eq!(loading_text_error_html("a & b"), "<p>a &amp; b</p>");
    }
}
