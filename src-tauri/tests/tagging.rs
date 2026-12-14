//! The `tagging_` commands through Tauri's mock runtime. No model is
//! installed and nothing is downloaded.

mod common;

use common::invoke;
use owlbum_core::appdata::AppData;
use owlbum_core::tagging::runtime::TaggingProgress;
use owlbum_core::tagging::service::ModelsState;
use serde_json::json;
use tauri::test::{MockRuntime, mock_builder};

struct Fixture {
    _app: common::TestApp,
    window: tauri::WebviewWindow<MockRuntime>,
    /// Last: the folder goes after everything that uses it.
    _tmp: tempfile::TempDir,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let data = AppData::open(&tmp.path().join("data")).unwrap();
    let (app, window) = common::window(owlbum_lib::with_app_data(
        owlbum_lib::setup(mock_builder()),
        data,
    ));
    Fixture {
        _app: app,
        window,
        _tmp: tmp,
    }
}

#[test]
fn tagging_models_lists_the_catalogue_with_nothing_installed() {
    let f = fixture();
    let state: ModelsState = invoke(&f.window, "tagging_models", json!({}))
        .unwrap()
        .deserialize()
        .unwrap();
    let ids: Vec<&str> = state.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(
        ids,
        [
            "florence2-base-q8",
            "florence2-large-q8",
            "clip-base-q8",
            "clip-large-q8",
            "yunet-2023mar"
        ]
    );
    let value = serde_json::to_value(&state).unwrap();
    assert_eq!(value["models"][0]["state"], "absent");
    assert_eq!(value["models"][0]["method"], "describe");
    assert_eq!(
        value["taggers"],
        json!({ "taggers": [], "meaning": null, "meaning_choice": null })
    );
    assert_eq!(value["downloading"], json!(null));
}

#[test]
fn the_tagger_commands_change_the_list() {
    let f = fixture();
    let draft = |name: &str, method: &str, model: &str| json!({ "name": name, "method": method, "model_id": model, "options": {} });
    let list = invoke(
        &f.window,
        "tagging_tagger_add",
        json!({ "tagger": draft("Description", "describe", "florence2-base-q8") }),
    )
    .unwrap()
    .deserialize::<serde_json::Value>()
    .unwrap();
    assert_eq!(list["taggers"][0]["id"], "describe");
    assert_eq!(list["taggers"][0]["options"]["own_words"], json!([]));
    let err = invoke(
        &f.window,
        "tagging_tagger_add",
        json!({ "tagger": draft("Words", "match_words", "florence2-base-q8") }),
    )
    .unwrap_err();
    assert_eq!(err["code"], "tagger_invalid");
    assert_eq!(err["details"]["field"], "model");
    let list = invoke(
        &f.window,
        "tagging_tagger_add",
        json!({ "tagger": {
            "name": "Water",
            "method": "match_words",
            "model_id": "clip-base-q8",
            "options": { "words": "own", "own_words": ["Lake", "river"], "max_labels": 3 }
        } }),
    )
    .unwrap()
    .deserialize::<serde_json::Value>()
    .unwrap();
    let water = list["taggers"][1]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        list["taggers"][1]["options"]["own_words"],
        json!(["lake", "river"])
    );
    invoke(
        &f.window,
        "tagging_tagger_move",
        json!({ "id": water, "to": 0 }),
    )
    .unwrap();
    invoke(
        &f.window,
        "tagging_tagger_pause",
        json!({ "id": water, "paused": true }),
    )
    .unwrap();
    invoke(
        &f.window,
        "tagging_tagger_update",
        json!({ "id": "describe", "tagger": draft("Captions", "describe", "florence2-base-q8") }),
    )
    .unwrap();
    let list = invoke(&f.window, "tagging_taggers", json!({}))
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
    assert_eq!(list["taggers"][0]["id"], water.as_str());
    assert_eq!(list["taggers"][0]["paused"], true);
    assert_eq!(list["taggers"][1]["name"], "Captions");
    assert_eq!(list["meaning"], json!(null), "no model is installed");
    let list = invoke(&f.window, "tagging_tagger_meaning", json!({ "id": water }))
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
    assert_eq!(list["meaning_choice"], water.as_str());
    let err = invoke(&f.window, "tagging_tagger_remove", json!({ "id": "nope" })).unwrap_err();
    assert_eq!(err["code"], "no_such_tagger");
    let list = invoke(&f.window, "tagging_tagger_remove", json!({ "id": water }))
        .unwrap()
        .deserialize::<serde_json::Value>()
        .unwrap();
    assert_eq!(list["taggers"].as_array().unwrap().len(), 1);
    assert_eq!(list["meaning_choice"], json!(null));
    let err = invoke(&f.window, "tagging_download", json!({ "model": "nope" })).unwrap_err();
    assert_eq!(err["code"], "no_such_model");
    let err = invoke(&f.window, "tagging_remove", json!({ "model": "nope" })).unwrap_err();
    assert_eq!(err["code"], "no_such_model");
}

#[test]
fn tagging_status_is_idle_with_no_model_and_pause_is_not_saved() {
    let f = fixture();
    invoke(&f.window, "tagging_pause", json!({ "paused": true })).unwrap();
    let s: TaggingProgress = invoke(&f.window, "tagging_status", json!({}))
        .unwrap()
        .deserialize()
        .unwrap();
    assert_eq!((s.total, s.running, s.paused), (0, false, true));
    assert!(!s.started, "nothing is tagged until Start tagging");
    invoke(&f.window, "tagging_start", json!({})).unwrap();
    let s: TaggingProgress = invoke(&f.window, "tagging_status", json!({}))
        .unwrap()
        .deserialize()
        .unwrap();
    assert!(s.started && !s.paused, "Start tagging clears the pause");
    invoke(&f.window, "tagging_focus", json!({ "ids": [1, 2] })).unwrap();
    let cleared = invoke(&f.window, "tagging_retry_failed", json!({})).unwrap();
    assert_eq!(
        cleared.deserialize::<serde_json::Value>().unwrap(),
        json!({ "cleared": 0 })
    );
}

#[test]
fn a_licence_opens_at_an_address_rust_makes() {
    use std::sync::{Arc, Mutex};
    use tauri::Manager;
    let f = fixture();
    let opened = Arc::new(Mutex::new(Vec::<String>::new()));
    let seen = Arc::clone(&opened);
    f.window
        .app_handle()
        .manage(owlbum_lib::commands::app::Browser(Arc::new(move |url| {
            seen.lock().unwrap().push(url.to_owned());
            Ok(())
        })));
    let open = |licence: &str, repo: &str| {
        invoke(
            &f.window,
            "tagging_licence_open",
            json!({ "licence": licence, "repo": repo }),
        )
    };
    open("MIT", "onnx-community/Florence-2-base-ft").expect("a known licence opens");
    open("other", "owner/name").expect("another one opens the model's page");
    assert_eq!(
        open("Not stated", "my folder").unwrap_err()["code"],
        "model_not_usable"
    );
    assert_eq!(
        *opened.lock().unwrap(),
        [
            "https://spdx.org/licenses/MIT.html",
            "https://huggingface.co/owner/name"
        ]
    );
}
