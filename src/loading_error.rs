#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn escape_html(message: &str) -> String {
    message
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[cfg(any(target_arch = "wasm32", test))]
pub(crate) fn loading_text_error_html(message: &str) -> String {
    format!("<p>{}</p>", escape_html(message))
}

#[cfg(target_arch = "wasm32")]
pub(crate) fn show_loading_error(document: &web_sys::Document, message: &str) {
    if let Some(loading_text) = document.get_element_by_id("loading_text") {
        loading_text.set_inner_html(&loading_text_error_html(message));
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::{escape_html, loading_text_error_html};

    #[test]
    fn escape_html_escapes_single_quote() {
        assert_eq!(escape_html("it's"), "it&#39;s");
    }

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
