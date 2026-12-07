use super::{Object, normalize, schema};
use crate::catalog::Catalog;
use serde_json::json;

#[test]
fn compact_display_defaults_to_hide_all() {
    let config = normalize(&Object::new(), &Object::new(), &Catalog::default(), false).unwrap();
    assert_eq!(schema().defaults["compact_message_display"], "hide_all");
    assert_eq!(config["compact_message_display"], "hide_all");
}

#[test]
fn compact_display_preserves_saved_modes_and_accepts_hide_all_updates() {
    let catalog = Catalog::default();
    for mode in ["full", "brief", "hidden", "hide_all"] {
        let saved = json!({"compact_message_display": mode})
            .as_object()
            .unwrap()
            .clone();
        let loaded = normalize(&saved, &Object::new(), &catalog, false).unwrap();
        assert_eq!(loaded["compact_message_display"], mode);
        let patch = json!({"compact_message_display": "hide_all"})
            .as_object()
            .unwrap()
            .clone();
        let updated = normalize(&patch, &loaded, &catalog, true).unwrap();
        assert_eq!(updated["compact_message_display"], "hide_all");
        assert_eq!(
            normalize(&Object::new(), &updated, &catalog, false).unwrap()["compact_message_display"],
            "hide_all"
        );
    }
}
