#[cfg(test)]
const SW_JS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/sw.js"));
#[cfg(test)]
const MANIFEST_JSON: &str =
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/manifest.json"));

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sw_js_has_versioned_cache() {
        assert!(
            SW_JS.contains("CACHE_VERSION"),
            "sw.js must define a cache version"
        );
        assert!(
            SW_JS.contains("ff-planner-pwa"),
            "cache name must be versioned"
        );
    }

    #[test]
    fn sw_js_cleans_old_caches_and_claims_clients() {
        assert!(SW_JS.contains("activate"), "sw.js must handle activate");
        assert!(SW_JS.contains("delete"), "sw.js must delete old caches");
        assert!(SW_JS.contains("skipWaiting"), "sw.js must call skipWaiting");
        assert!(
            SW_JS.contains("clients.claim"),
            "sw.js must call clients.claim"
        );
    }

    #[test]
    fn manifest_id_and_start_url_are_consistent() {
        let manifest: serde_json::Value =
            serde_json::from_str(MANIFEST_JSON).expect("valid manifest JSON");
        let id = manifest["id"].as_str().expect("id is a string");
        let start_url = manifest["start_url"]
            .as_str()
            .expect("start_url is a string");
        let id_relative = id.starts_with("./") || id.starts_with("../");
        let start_url_relative = start_url.starts_with("./") || start_url.starts_with("../");
        assert_eq!(
            id_relative, start_url_relative,
            "id and start_url must both be relative or both be absolute: id={id} start_url={start_url}"
        );
    }
}

#[cfg(test)]
mod trunk_output_tests {
    use super::*;

    const INDEX_HTML: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/index.html"));

    fn files_to_cache() -> Vec<String> {
        let start = SW_JS.find("filesToCache = [").expect("filesToCache list");
        let end = SW_JS.find("];").expect("closing bracket");
        SW_JS[start..end]
            .split('\'')
            .skip(1)
            .step_by(2)
            .map(|s| s.trim().to_owned())
            .collect()
    }

    #[test]
    fn sw_js_caches_trunk_copied_fonts() {
        let mut copied_fonts: Vec<String> = Vec::new();
        for line in INDEX_HTML.lines() {
            if line.contains("rel=\"copy-file\"") && line.contains("assets/fonts/") {
                let href = line
                    .split("href=\"")
                    .nth(1)
                    .expect("href")
                    .split('"')
                    .next()
                    .expect("href value");
                copied_fonts.push(format!("./{href}"));
            }
        }
        assert!(!copied_fonts.is_empty(), "no font copy-file links found");
        let cache = files_to_cache();
        for font in &copied_fonts {
            assert!(cache.contains(font), "sw.js must cache {font}");
        }
    }
}
