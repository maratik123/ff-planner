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
