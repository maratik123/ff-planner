//! Export/import of plans and URL-sharing via hash encoding.

use crate::app::TemplateApp;
use crate::buildings::parse::BUILDING_DEFS;
use crate::frame_cache::FrameCache;
use crate::history::layout_history::LayoutHistory;
use crate::migrate::CURRENT_SCHEMA_VERSION;
use crate::placement::layout::Layout;
use crate::selection::Selection;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use egui_async::Bind;

/// Maximum size of a compressed URL-hash blob (before decompression).
pub(crate) const MAX_COMPRESSED_BYTES: usize = 16 * 1024;
/// Maximum size of the decompressed JSON payload (also applied to file import).
pub(crate) const MAX_DECOMPRESSED_BYTES: usize = 10 * 1024 * 1024;

/// Errors that can occur when importing a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum ImportError {
    /// Input is not valid JSON in the expected format.
    InvalidJson(String),
    /// The plan was saved with a newer schema version than this build supports.
    UnsupportedVersion(u32),
    /// The plan references buildings that do not exist in the embedded dump.
    UnknownBuildings(Vec<String>),
    /// The payload exceeds the size limits.
    TooLarge(&'static str),
    /// Serialization of the app state failed.
    Serialization(String),
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson(msg) => write!(f, "Invalid plan file: {msg}"),
            Self::UnsupportedVersion(v) => write!(
                f,
                "Plan was saved with schema version {v}, this build supports up to {CURRENT_SCHEMA_VERSION}"
            ),
            Self::UnknownBuildings(ids) => {
                write!(f, "Unknown buildings: {}", ids.join(", "))
            }
            Self::TooLarge(detail) => write!(f, "Plan too large: {detail}"),
            Self::Serialization(msg) => write!(f, "Export failed: {msg}"),
        }
    }
}

impl std::error::Error for ImportError {}

/// Export payload: only the durable plan state (layout + selection), never transient UI.
#[derive(serde::Serialize)]
struct ExportPayload<'a> {
    schema_version: u32,
    layout: &'a Layout,
    selected: &'a Selection,
}

/// Serialize the durable plan state (`schema_version` + layout + selection) to JSON.
pub(crate) fn export_json(app: &TemplateApp) -> Result<String, ImportError> {
    let payload = ExportPayload {
        schema_version: app.schema_version,
        layout: &app.layout,
        selected: &app.selected,
    };
    serde_json::to_string(&payload).map_err(|e| ImportError::Serialization(e.to_string()))
}

impl TemplateApp {
    /// Reset all transient UI/session state to fresh defaults.
    pub(crate) fn reset_transient_state(&mut self) {
        self.tooltip_cache = None;
        self.history = LayoutHistory::default();
        self.drag = None;
        self.frame_cache = FrameCache::default();
        self.palette.palette_cache = None;
        self.import_bind = Bind::new(false);
        self.export_bind = Bind::new(false);
        self.status_message = None;
        self.dialogs.share_url_dialog_open = false;
        self.dialogs.share_url_input.clear();
        self.dialogs.share_url_focus_pending = false;
        self.dialogs.shortcuts_dialog_open = false;
    }
}

/// Parse and validate a plan from JSON.
pub(crate) fn import_json(input: &str) -> Result<TemplateApp, ImportError> {
    if input.len() > MAX_DECOMPRESSED_BYTES {
        return Err(ImportError::TooLarge("decompressed JSON exceeds 10 MB"));
    }
    let mut app: TemplateApp =
        serde_json::from_str(input).map_err(|e| ImportError::InvalidJson(e.to_string()))?;
    // Fresh transient state: nothing from the source session may survive an import.
    app.reset_transient_state();
    if app.schema_version > CURRENT_SCHEMA_VERSION {
        return Err(ImportError::UnsupportedVersion(app.schema_version));
    }
    let building_defs = &*BUILDING_DEFS;
    let unknown: Vec<String> = app
        .layout
        .iter()
        .filter_map(|(_, b)| {
            if building_defs.get(&b.building_identifier).is_some() {
                None
            } else {
                Some(b.building_identifier.clone())
            }
        })
        .collect();
    if !unknown.is_empty() {
        return Err(ImportError::UnknownBuildings(unknown));
    }
    app.migrate();
    Ok(app)
}

/// Encode the app state into a URL-safe hash string (deflate + base64).
pub(crate) fn encode_url_hash(app: &TemplateApp) -> Result<String, ImportError> {
    let json = export_json(app)?;
    let compressed = miniz_oxide::deflate::compress_to_vec(json.as_bytes(), 6);
    Ok(URL_SAFE_NO_PAD.encode(compressed))
}

/// Decode a URL hash back into an app state.
pub(crate) fn decode_url_hash(hash: &str) -> Result<TemplateApp, ImportError> {
    let hash = hash.strip_prefix('#').unwrap_or(hash);
    let compressed = URL_SAFE_NO_PAD
        .decode(hash)
        .map_err(|e| ImportError::InvalidJson(format!("base64 decode failed: {e}")))?;
    if compressed.len() > MAX_COMPRESSED_BYTES {
        return Err(ImportError::TooLarge("compressed blob exceeds 16 KB"));
    }
    let json =
        miniz_oxide::inflate::decompress_to_vec_with_limit(&compressed, MAX_DECOMPRESSED_BYTES)
            .map_err(|e| {
                if e.status == miniz_oxide::inflate::TINFLStatus::HasMoreOutput {
                    ImportError::TooLarge("decompressed JSON exceeds 10 MB")
                } else {
                    ImportError::InvalidJson(format!("decompress failed: {e}"))
                }
            })?;
    let json = String::from_utf8(json)
        .map_err(|e| ImportError::InvalidJson(format!("utf8 decode failed: {e}")))?;
    import_json(&json)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::placement::types::{PlacedBuilding, Rotation, TilePos};
    use crate::selection::Selection;

    fn sample_app() -> TemplateApp {
        let mut app = TemplateApp::default();
        let id = app
            .layout
            .add("Academy", TilePos { x: 0, y: 0 }, Rotation::Zero)
            .expect("add");
        app.selected = Selection::from([id].as_slice());
        app
    }

    #[test]
    fn export_import_roundtrip() {
        let app = sample_app();
        let json = export_json(&app).expect("export");
        let back = import_json(&json).expect("import");
        assert_eq!(back.layout, app.layout);
        assert_eq!(back.selected, app.selected);
        assert_eq!(back.schema_version, CURRENT_SCHEMA_VERSION);
    }

    #[test]
    fn url_hash_roundtrip() {
        let app = sample_app();
        let hash = encode_url_hash(&app).expect("encode");
        let back = decode_url_hash(&hash).expect("decode");
        assert_eq!(back.layout, app.layout);
        assert_eq!(back.selected, app.selected);
    }

    #[test]
    fn url_hash_decode_with_leading_hash_prefix() {
        let app = sample_app();
        let hash = encode_url_hash(&app).expect("encode");
        let back = decode_url_hash(&format!("#{hash}")).expect("decode");
        assert_eq!(back.layout, app.layout);
    }

    #[test]
    fn import_rejects_garbage() {
        let err = import_json("not json").err().expect("must fail");
        assert!(matches!(err, ImportError::InvalidJson(_)));
    }

    #[test]
    fn import_rejects_newer_schema_version() {
        let json = r#"{"schema_version":999,"layout":{"buildings":[]},"selected":[]}"#;
        let err = import_json(json).err().expect("must fail");
        assert!(matches!(err, ImportError::UnsupportedVersion(999)));
    }

    #[test]
    fn import_rejects_unknown_buildings() {
        let mut app = sample_app();
        // Corrupt the identifier directly.
        let _id = app.layout.insert_unchecked(PlacedBuilding {
            building_identifier: "NoSuchBuilding".to_owned(),
            pos: TilePos { x: 50, y: 0 },
            rotation: Rotation::Zero,
        });
        let json = export_json(&app).expect("export");
        let err = import_json(&json).err().expect("must fail");
        assert!(
            matches!(err, ImportError::UnknownBuildings(ids) if ids.contains(&"NoSuchBuilding".to_owned()))
        );
    }

    #[test]
    fn decode_rejects_garbage() {
        let err = decode_url_hash("!!!not-base64!!!")
            .err()
            .expect("must fail");
        assert!(matches!(err, ImportError::InvalidJson(_)));
    }

    #[test]
    fn export_returns_ok_on_valid_app() {
        let app = sample_app();
        let json = export_json(&app).expect("export");
        assert_ne!(json, "");
    }

    #[test]
    fn encode_url_hash_returns_ok_on_valid_app() {
        let app = sample_app();
        let hash = encode_url_hash(&app).expect("encode");
        assert_ne!(hash, "");
    }

    #[test]
    fn export_is_minified() {
        let app = sample_app();
        let json = export_json(&app).expect("export");
        assert!(!json.contains('\n'));
        assert!(!json.contains('\t'));
        assert!(!json.contains(": "));
    }

    #[test]
    fn import_rejects_oversized_json() {
        let big = "x".repeat(MAX_DECOMPRESSED_BYTES + 1);
        let err = import_json(&big).err().expect("must fail");
        assert!(matches!(err, ImportError::TooLarge(_)));
    }

    #[test]
    fn decode_rejects_oversized_compressed_blob() {
        let big = vec![0u8; MAX_COMPRESSED_BYTES + 1];
        let hash = URL_SAFE_NO_PAD.encode(&big);
        let err = decode_url_hash(&hash).err().expect("must fail");
        assert!(matches!(err, ImportError::TooLarge(_)));
    }

    #[test]
    fn decode_rejects_oversized_decompressed_payload() {
        // Highly compressible payload that expands beyond the limit.
        let payload = "a".repeat(MAX_DECOMPRESSED_BYTES + 1);
        let compressed = miniz_oxide::deflate::compress_to_vec(payload.as_bytes(), 6);
        let hash = URL_SAFE_NO_PAD.encode(&compressed);
        let err = decode_url_hash(&hash).err().expect("must fail");
        assert!(matches!(err, ImportError::TooLarge(_)));
    }

    #[test]
    fn url_hash_roundtrip_for_large_app() {
        let mut app = TemplateApp::default();
        let mut ids = Vec::new();
        for i in 0..30 {
            let pos = TilePos {
                x: (i % 5) * 6,
                y: (i / 5) * 5,
            };
            let id = app.layout.add("Academy", pos, Rotation::Zero).expect("add");
            ids.push(id);
        }
        app.selected = Selection::from(ids.as_slice());
        let hash = encode_url_hash(&app).expect("encode");
        let back = decode_url_hash(&hash).expect("decode");
        assert_eq!(back.layout, app.layout);
        assert_eq!(back.selected, app.selected);
    }

    #[test]
    fn export_is_valid_json() {
        let app = sample_app();
        let json = export_json(&app).expect("export");
        let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid json");
        assert!(parsed.get("schema_version").is_some());
    }

    #[test]
    fn export_omits_transient_state_and_import_resets_it() {
        use crate::drag::state::DragState;
        use crate::history::command::Command;
        use crate::panels::palette::filter::{PaletteFilter, PaletteGroups};
        use std::collections::BTreeMap;

        let mut app = sample_app();
        let mut scratch = Layout::default();
        let placed = PlacedBuilding {
            building_identifier: "Academy".to_owned(),
            pos: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
        };
        app.history
            .exec(Command::Add { placed, id: None }, &mut scratch);
        app.drag = Some(DragState {
            start_pointer: egui::Pos2::ZERO,
            entries: BTreeMap::new(),
            delta: TilePos { x: 0, y: 0 },
            rotation: Rotation::Zero,
            moved: true,
            session: None,
        });
        app.palette.palette_cache = Some((PaletteFilter::default(), PaletteGroups::default()));
        app.import_bind
            .request(async { Ok::<Option<String>, String>(Some("x".to_owned())) });
        app.export_bind
            .request(async { Ok::<Option<String>, String>(Some("y".to_owned())) });
        app.status_message = Some("stale".to_owned());
        app.dialogs.share_url_dialog_open = true;
        app.dialogs.share_url_input = "http://example".to_owned();
        app.dialogs.share_url_focus_pending = true;
        app.dialogs.shortcuts_dialog_open = true;

        let json = export_json(&app).expect("export");
        for key in [
            "history",
            "drag",
            "frame_cache",
            "palette_cache",
            "import_bind",
            "export_bind",
            "status_message",
            "share_url_dialog_open",
            "share_url_input",
            "share_url_focus_pending",
            "shortcuts_dialog_open",
        ] {
            assert!(!json.contains(key), "export must not contain {key}: {json}");
        }

        let mut back = import_json(&json).expect("import");
        assert!(back.drag.is_none());
        assert!(back.palette.palette_cache.is_none());
        assert!(back.import_bind.take().is_none());
        assert!(back.export_bind.take().is_none());
        assert!(back.status_message.is_none());
        assert!(!back.dialogs.share_url_dialog_open);
        assert_eq!(back.dialogs.share_url_input, "");
        assert!(!back.dialogs.share_url_focus_pending);
        assert!(!back.dialogs.shortcuts_dialog_open);
        let mut undo_scratch = Layout::default();
        assert!(back.history.undo(&mut undo_scratch).is_none());
    }
}
