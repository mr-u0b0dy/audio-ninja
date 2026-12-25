// SPDX-License-Identifier: Apache-2.0

//! Saved layouts (roadmap L5) through the API: keep several, switch
//! between them, share them as files, find them again after a restart.

use axum::{
    body::Body,
    http::{Request, StatusCode},
    routing::{get, post},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, layouts, AppState, OutputKind};

fn app(state: AppState) -> Router {
    Router::new()
        .route("/layout", get(api::get_layout).post(api::set_layout))
        .route("/routing", get(api::get_routing).post(api::set_routing))
        .route("/layouts", get(layouts::list_layouts).post(layouts::create))
        .route("/layouts/presets", get(layouts::list_presets))
        .route("/layouts/import", post(layouts::import))
        .route(
            "/layouts/{id}",
            get(layouts::get_saved)
                .put(layouts::update)
                .delete(layouts::remove),
        )
        .route("/layouts/{id}/activate", post(layouts::activate))
        .route("/layouts/{id}/export", get(layouts::export))
        .with_state(state)
}

async fn restored(path: &std::path::Path) -> Router {
    let state = AppState::with_config(OutputKind::Null, ConfigStore::new(path));
    state.restore().await;
    app(state)
}

async fn send_text(
    app: &Router,
    method: &str,
    uri: &str,
    body: Option<String>,
) -> (StatusCode, String) {
    let mut req = Request::builder().method(method).uri(uri);
    if body.is_some() {
        req = req.header("content-type", "application/json");
    }
    let body = body.map_or_else(Body::empty, Body::from);
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    (status, String::from_utf8(bytes.to_vec()).unwrap())
}

/// Send, check the status, and return the JSON body.
async fn call(app: &Router, want: u16, method: &str, uri: &str, body: Option<Value>) -> Value {
    let (code, text) = send_text(app, method, uri, body.map(|b| b.to_string())).await;
    assert_eq!(code.as_u16(), want, "{method} {uri}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn wire(speakers: &[(&str, usize)], sink: &str) -> Value {
    let routes: Vec<Value> = speakers
        .iter()
        .map(|(id, ch)| json!({"speaker_id": id, "sink_id": sink, "channel": ch, "trim_db": -1.5}))
        .collect();
    json!({ "routes": routes })
}

fn wired(routing: &Value) -> Vec<(String, u64)> {
    routing["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["speaker_id"].as_str().unwrap().to_string(),
                r["channel"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn pairs(list: &[(&str, u64)]) -> Vec<(String, u64)> {
    list.iter().map(|(s, c)| (s.to_string(), *c)).collect()
}

#[tokio::test]
async fn test_start_from_a_preset_edit_rename_delete() {
    let app = app(AppState::new(OutputKind::Null));
    assert_eq!(
        call(&app, 200, "GET", "/layouts", None).await,
        json!({"active": null, "layouts": []})
    );
    let made = json!({"preset": "5.1", "name": "Living room"});
    let made = call(&app, 201, "POST", "/layouts", Some(made)).await;
    assert_eq!(made["id"], "living-room");
    assert_eq!(made["based_on"], "5.1");
    assert_eq!(made["active"], false);
    assert_eq!(made["speakers"].as_array().unwrap().len(), 6);
    // Saving does not play on it.
    call(&app, 404, "GET", "/layout", None).await;

    // What GET gives, PUT takes; the origin stays.
    let mut edited = made.clone();
    edited["speakers"][0]["azimuth"] = json!(-27.5);
    edited["speakers"][0]["name"] = json!("Bookshelf");
    edited["speakers"][1]["latency"] = json!(0.0125);
    edited["speakers"].as_array_mut().unwrap().pop();
    let answer = call(&app, 200, "PUT", "/layouts/living-room", Some(edited)).await;
    let got = call(&app, 200, "GET", "/layouts/living-room", None).await;
    assert_eq!(answer, got);
    assert_eq!(got["speakers"].as_array().unwrap().len(), 5);
    assert_eq!(got["speakers"][0]["azimuth"], -27.5);
    assert_eq!(got["speakers"][0]["name"], "Bookshelf");
    assert_eq!(got["speakers"][1]["latency"], 0.0125);
    assert_eq!(got["based_on"], "5.1");

    let renamed = json!({"name": "Sofa"});
    let renamed = call(&app, 200, "PUT", "/layouts/living-room", Some(renamed)).await;
    assert_eq!(renamed["name"], "Sofa");
    assert_eq!(renamed["id"], "living-room");
    assert_eq!(renamed["speakers"], got["speakers"]);

    for bad in [
        json!({"name": "  "}),
        json!({"speakers": []}),
        json!({"preset": "no such"}),
        json!({"speakers": [{"id": "a", "azimuth": 0.0, "latency": -1.0}]}),
    ] {
        call(&app, 400, "PUT", "/layouts/living-room", Some(bad.clone())).await;
        call(&app, 404, "PUT", "/layouts/nope", Some(bad)).await;
    }
    assert_eq!(
        call(&app, 200, "GET", "/layouts/living-room", None).await,
        renamed
    );

    // Two layouts may share a name, not an id.
    let twin = json!({"preset": "stereo", "name": "Living room"});
    let twin = call(&app, 201, "POST", "/layouts", Some(twin)).await;
    assert_eq!(twin["id"], "living-room-2");
    call(&app, 204, "DELETE", "/layouts/living-room", None).await;
    call(&app, 404, "DELETE", "/layouts/living-room", None).await;
    let list = call(&app, 200, "GET", "/layouts", None).await;
    assert_eq!(list["layouts"].as_array().unwrap().len(), 1);
    assert_eq!(list["layouts"][0]["speaker_count"], 2);
}

#[tokio::test]
async fn test_export_then_import_is_identical() {
    let dir = tempfile::tempdir().unwrap();
    let here = restored(&dir.path().join("here.toml")).await;
    let room = json!({
        "name": "Wohnzimmer Süd",
        "based_on": "7.1.4",
        "speakers": [
            {"id": "left", "name": "Links", "label": "M+030", "azimuth": -28.3, "elevation": 1.7, "distance": 2.61},
            {"id": "sub.back", "name": "Sub", "label": "LFE2", "azimuth": 150.1, "elevation": -20.0, "distance": 3.1, "max_spl_db": 118.5},
            {"id": "ceiling", "name": "Ceiling", "azimuth": 180.0, "elevation": 60.0, "distance": 1.8, "latency": 0.0213}
        ]
    });
    let made = call(&here, 201, "POST", "/layouts", Some(room)).await;
    let id = made["id"].as_str().unwrap();
    let uri = format!("/layouts/{id}/export");
    let (code, file) = send_text(&here, "GET", &uri, None).await;
    assert_eq!(code, StatusCode::OK);
    let parsed: Value = serde_json::from_str(&file).unwrap();
    assert_eq!(parsed["format"], "audio-ninja-layout");
    assert_eq!(parsed["version"], 1);
    assert!(
        file.contains("\"azimuth\": -28.3,"),
        "short numbers: {file}"
    );

    // On another machine, and after that one restarted.
    let path = dir.path().join("there.toml");
    let there = restored(&path).await;
    let (code, answer) = send_text(&there, "POST", "/layouts/import", Some(file.clone())).await;
    assert_eq!(code, StatusCode::CREATED, "{answer}");
    let there = restored(&path).await;
    assert_eq!(
        call(&there, 200, "GET", &format!("/layouts/{id}"), None).await,
        made
    );
    let (_, again) = send_text(&there, "GET", &uri, None).await;
    assert_eq!(again, file);
    // Importing again adds a copy.
    let copy = call(&there, 201, "POST", "/layouts/import", Some(parsed.clone())).await;
    assert_ne!(copy["id"], made["id"]);
    assert_eq!(copy["speakers"], made["speakers"]);

    let mut newer = parsed.clone();
    newer["version"] = json!(9);
    let refused = call(&there, 400, "POST", "/layouts/import", Some(newer)).await;
    assert!(refused["error"].as_str().unwrap().contains("newer"));
    call(
        &there,
        400,
        "POST",
        "/layouts/import",
        Some(json!({"a": 1})),
    )
    .await;
}

#[tokio::test]
async fn test_switching_keeps_wiring_lists_gaps_and_recalls_the_rest() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let app = restored(&path).await;
    let new = |preset: &str, name: &str| Some(json!({"preset": preset, "name": name}));
    call(&app, 201, "POST", "/layouts", new("5.1", "Film")).await;
    call(&app, 201, "POST", "/layouts", new("3.1", "Desk")).await;

    // Nothing is wired: auto routing plays both.
    let film = call(&app, 200, "POST", "/layouts/film/activate", None).await;
    assert_eq!(film["active"], true);
    assert_eq!(film["routing_mode"], "auto");
    assert_eq!(film["needs_wiring"], json!([]));

    // Wire all of Film but SR.
    let film_wires = [("FL", 0), ("FR", 1), ("C", 2), ("LFE", 3), ("SL", 4)];
    call(
        &app,
        200,
        "POST",
        "/routing",
        Some(wire(&film_wires, "null:8")),
    )
    .await;

    let desk = call(&app, 200, "POST", "/layouts/desk/activate", None).await;
    assert_eq!(desk["routing_mode"], "manual");
    assert_eq!(desk["needs_wiring"], json!([]), "all four ids match");
    let routing = call(&app, 200, "GET", "/routing", None).await;
    assert_eq!(
        wired(&routing),
        pairs(&[("FL", 0), ("FR", 1), ("C", 2), ("LFE", 3)])
    );
    assert_eq!(routing["routes"][0]["trim_db"], -1.5);

    // A change made on Desk carries over; SL comes back on its own
    // channel; SR never had one.
    let desk_wires = [("FL", 6), ("FR", 1), ("C", 2)];
    call(
        &app,
        200,
        "POST",
        "/routing",
        Some(wire(&desk_wires, "null:8")),
    )
    .await;
    let film = call(&app, 200, "POST", "/layouts/film/activate", None).await;
    assert_eq!(film["needs_wiring"], json!(["SR"]));
    let expected = pairs(&[("FL", 6), ("FR", 1), ("C", 2), ("LFE", 3), ("SL", 4)]);
    let routing = call(&app, 200, "GET", "/routing", None).await;
    assert_eq!(wired(&routing), expected);

    // A restart brings back the library, the active layout and the wiring.
    let app = restored(&path).await;
    let list = call(&app, 200, "GET", "/layouts", None).await;
    assert_eq!(list["active"], "film");
    assert_eq!(list["layouts"].as_array().unwrap().len(), 2);
    assert_eq!(
        call(&app, 200, "GET", "/layout", None).await["name"],
        "Film"
    );
    let routing = call(&app, 200, "GET", "/routing", None).await;
    assert_eq!(wired(&routing), expected);
    let desk = call(&app, 200, "POST", "/layouts/desk/activate", None).await;
    assert_eq!(desk["needs_wiring"], json!([]), "Desk recalls LFE");
    call(&app, 404, "POST", "/layouts/nope/activate", None).await;
}

#[tokio::test]
async fn test_a_missing_output_is_listed_and_its_wiring_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    // Saved while a device was there that is unplugged now.
    let app = restored(&path).await;
    let made = json!({"preset": "stereo", "name": "Desk"});
    call(&app, 201, "POST", "/layouts", Some(made)).await;
    let text = std::fs::read_to_string(&path).unwrap()
        + "\n[[saved_layouts.routes]]\nspeaker_id = \"FL\"\nsink_id = \"null:4\"\nchannel = 0\n\
           \n[[saved_layouts.routes]]\nspeaker_id = \"FR\"\nsink_id = \"cpal:gone\"\nchannel = 0\n";
    std::fs::write(&path, text).unwrap();

    let app = restored(&path).await;
    let desk = call(&app, 200, "POST", "/layouts/desk/activate", None).await;
    assert_eq!(desk["needs_wiring"], json!(["FR"]));
    let routing = call(&app, 200, "GET", "/routing", None).await;
    assert_eq!(wired(&routing), pairs(&[("FL", 0)]));
    let stored = ConfigStore::new(&path).load().unwrap().unwrap();
    assert_eq!(stored.routes.len(), 2, "kept for when it is back");
}

#[tokio::test]
async fn test_the_active_layout_is_the_one_in_use() {
    let app = app(AppState::new(OutputKind::Null));
    call(&app, 409, "POST", "/layouts", Some(json!({"name": "Now"}))).await;
    call(&app, 200, "POST", "/layout", Some(json!({"preset": "3.1"}))).await;
    let wires = [("FL", 0), ("FR", 1), ("C", 2), ("LFE", 3)];
    call(&app, 200, "POST", "/routing", Some(wire(&wires, "null:8"))).await;

    // Save what is in use: it becomes the active layout, wiring untouched.
    let now = call(&app, 201, "POST", "/layouts", Some(json!({"name": "Now"}))).await;
    assert_eq!(now["active"], true);
    assert_eq!(now["needs_wiring"], json!([]));
    assert_eq!(
        wired(&call(&app, 200, "GET", "/routing", None).await).len(),
        4
    );

    // Changing the active layout applies at once.
    let mut edited = now.clone();
    edited["speakers"][2]["id"] = json!("middle");
    let edited = call(&app, 200, "PUT", "/layouts/now", Some(edited)).await;
    assert_eq!(edited["needs_wiring"], json!(["middle"]));
    let live = call(&app, 200, "GET", "/layout", None).await;
    assert_eq!(live["speakers"], edited["speakers"]);

    // An unsaved layout leaves nothing active, and the saved one its wiring.
    call(
        &app,
        200,
        "POST",
        "/layout",
        Some(json!({"preset": "stereo"})),
    )
    .await;
    let list = call(&app, 200, "GET", "/layouts", None).await;
    assert_eq!(list["active"], Value::Null);
    let back = call(&app, 200, "POST", "/layouts/now/activate", None).await;
    assert_eq!(back["needs_wiring"], json!(["middle"]));

    // Deleting the active layout does not change what plays.
    call(&app, 204, "DELETE", "/layouts/now", None).await;
    let live = call(&app, 200, "GET", "/layout", None).await;
    assert_eq!(live["speakers"], edited["speakers"]);
    let list = call(&app, 200, "GET", "/layouts", None).await;
    assert_eq!(list, json!({"active": null, "layouts": []}));
}

#[tokio::test]
async fn test_presets_are_listed_by_group_and_can_be_used() {
    let app = app(AppState::new(OutputKind::Null));
    // A saved layout called "presets" cannot hide the list.
    let named = json!({"preset": "stereo", "name": "Presets"});
    call(&app, 201, "POST", "/layouts", Some(named)).await;

    let list = call(&app, 200, "GET", "/layouts/presets", None).await;
    let groups: Vec<&str> = list["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["id"].as_str().unwrap())
        .collect();
    assert_eq!(groups, ["small-rooms", "home-theatre", "iamf", "bs2051"]);

    let presets = list["presets"].as_array().unwrap();
    assert_eq!(presets.len(), 27);
    for p in presets {
        let id = &p["id"];
        assert!(p["groups"]
            .as_array()
            .unwrap()
            .iter()
            .all(|g| groups.contains(&g.as_str().unwrap())));
        // Setting it gives exactly the speakers the list shows.
        let set = call(&app, 200, "POST", "/layout", Some(json!({"preset": id}))).await;
        assert_eq!(set["speakers"], p["speakers"], "{id}");
        for alias in p["aliases"].as_array().unwrap() {
            let set = call(&app, 200, "POST", "/layout", Some(json!({"preset": alias}))).await;
            assert_eq!(set["speakers"], p["speakers"], "{alias}");
        }
    }
    let five = presets.iter().find(|p| p["id"] == "5.1").unwrap();
    assert_eq!(five["groups"], json!(["iamf", "bs2051"]));
    assert_eq!(five["speakers"][0]["label"], "M+030");
    assert_eq!(five["speakers"][0]["azimuth"], -30.0);
}
