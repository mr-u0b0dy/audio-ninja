// SPDX-License-Identifier: Apache-2.0

//! Seats through the API, with the layouts they belong to, and after a
//! restart.

use axum::{
    body::Body,
    http::Request,
    routing::{get, post, put},
    Router,
};
use serde_json::{json, Value};
use tower::util::ServiceExt;

use audio_ninja_daemon::persist::ConfigStore;
use audio_ninja_daemon::{api, layouts, seats, AppState, OutputKind};

fn app(state: AppState) -> Router {
    Router::new()
        .route("/seats", get(seats::get_seats).post(seats::create))
        .route("/seats/current", post(seats::sit))
        .route("/seats/{id}", put(seats::update).delete(seats::remove))
        .route("/layout", post(api::set_layout))
        .route("/layouts", post(layouts::create))
        .route(
            "/layouts/{id}",
            put(layouts::update).delete(layouts::remove),
        )
        .route("/layouts/{id}/activate", post(layouts::activate))
        .route("/config", get(api::get_config))
        .with_state(state)
}

/// Send, check the status, and return the JSON body.
async fn call(app: &Router, want: u16, method: &str, uri: &str, body: Option<Value>) -> Value {
    let mut req = Request::builder().method(method).uri(uri);
    if body.is_some() {
        req = req.header("content-type", "application/json");
    }
    let body = body.map_or_else(Body::empty, |b| Body::from(b.to_string()));
    let resp = app.clone().oneshot(req.body(body).unwrap()).await.unwrap();
    let status = resp.status().as_u16();
    let bytes = axum::body::to_bytes(resp.into_body(), usize::MAX)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert_eq!(status, want, "{method} {uri}: {text}");
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn living_room() -> Value {
    json!({"name": "Living room", "speakers": [
        {"id": "FL", "label": "M+030", "distance": 2.5},
        {"id": "FR", "label": "M-030", "distance": 2.5},
        {"id": "SUB", "label": "LFE1", "distance": 2.0}]})
}

fn names(view: &Value) -> Vec<&str> {
    let saved = view["saved"].as_array().unwrap();
    saved.iter().map(|s| s["name"].as_str().unwrap()).collect()
}

#[tokio::test]
async fn test_sit_down_save_and_come_back() {
    let app = app(AppState::new(OutputKind::Null));
    let main = json!({"right_m": 0.0, "front_m": 0.0, "id": "main"});
    assert_eq!(
        call(&app, 200, "GET", "/seats", None).await,
        json!({"available": false, "distances_set": false, "current": main, "saved": [],
               "speakers": []})
    );
    let there = json!({"right_m": -1.2, "front_m": 0.304});
    let v = call(&app, 409, "POST", "/seats/current", Some(there.clone())).await;
    assert!(v["error"].as_str().unwrap().contains("speaker layout"));

    call(&app, 200, "POST", "/layout", Some(json!({"preset": "5.1"}))).await;
    let v = call(&app, 200, "GET", "/seats", None).await;
    assert_eq!(
        (&v["available"], &v["distances_set"]),
        (&json!(true), &json!(false))
    );
    call(&app, 200, "POST", "/layout", Some(living_room())).await;

    let v = call(&app, 200, "POST", "/seats/current", Some(there)).await;
    assert_eq!(v["distances_set"], true);
    assert_eq!(
        v["current"],
        json!({"right_m": -1.2, "front_m": 0.3, "id": null})
    );
    let speakers = v["speakers"].as_array().unwrap();
    assert_eq!(speakers.len(), 3);
    // The left speaker is closer now: it waits, and plays quieter.
    assert_eq!(speakers[0]["speaker_id"], "FL");
    assert!(speakers[0]["delay_ms"].as_f64().unwrap() > 2.0);
    assert!(speakers[0]["gain_db"].as_f64().unwrap() < -2.0);
    assert_eq!(
        (&speakers[1]["delay_ms"], &speakers[1]["gain_db"]),
        (&json!(0.0), &json!(0.0))
    );

    let v = call(
        &app,
        201,
        "POST",
        "/seats",
        Some(json!({"name": " Armchair "})),
    )
    .await;
    assert_eq!(v["current"]["id"], "armchair");
    assert_eq!(
        v["saved"],
        json!([{"id": "armchair", "name": "Armchair", "right_m": -1.2, "front_m": 0.3}])
    );
    let sofa = json!({"name": "Sofa right", "right_m": 0.8, "front_m": 0});
    let v = call(&app, 201, "POST", "/seats", Some(sofa)).await;
    assert_eq!(
        v["current"]["id"], "armchair",
        "saving one is not sitting there"
    );

    let v = call(
        &app,
        200,
        "POST",
        "/seats/current",
        Some(json!({"id": "sofa-right"})),
    )
    .await;
    assert_eq!(v["current"]["right_m"], 0.8);
    // Whoever sits there moves with it.
    let v = call(
        &app,
        200,
        "PUT",
        "/seats/sofa-right",
        Some(json!({"right_m": 1, "front_m": 0})),
    )
    .await;
    assert_eq!(
        v["current"],
        json!({"right_m": 1.0, "front_m": 0.0, "id": "sofa-right"})
    );
    let v = call(
        &app,
        200,
        "PUT",
        "/seats/sofa-right",
        Some(json!({"name": "Sofa"})),
    )
    .await;
    assert_eq!(names(&v), ["Armchair", "Sofa"]);
    assert_eq!(v["saved"][1]["id"], "sofa-right");

    call(&app, 204, "DELETE", "/seats/sofa-right", None).await;
    let v = call(&app, 200, "GET", "/seats", None).await;
    assert_eq!(
        v["current"],
        json!({"right_m": 1.0, "front_m": 0.0, "id": null})
    );
    let v = call(
        &app,
        200,
        "POST",
        "/seats/current",
        Some(json!({"id": "main"})),
    )
    .await;
    assert_eq!((&v["current"], &v["speakers"]), (&main, &json!([])));
}

#[tokio::test]
async fn test_what_makes_no_sense_is_refused() {
    let app = app(AppState::new(OutputKind::Null));
    call(&app, 200, "POST", "/layout", Some(living_room())).await;
    let chair = json!({"name": "Chair", "right_m": 1, "front_m": 1});
    call(&app, 201, "POST", "/seats", Some(chair)).await;
    for (want, uri, body, why) in [
        (400, "/seats/current", json!({"right_m": 1}), "both"),
        (400, "/seats/current", json!({}), "either"),
        (
            400,
            "/seats/current",
            json!({"id": "main", "right_m": 0, "front_m": 0}),
            "either",
        ),
        (
            400,
            "/seats/current",
            json!({"right_m": 9, "front_m": 9}),
            "within 10 m",
        ),
        (
            404,
            "/seats/current",
            json!({"id": "nowhere"}),
            "no saved seat",
        ),
        (
            400,
            "/seats",
            json!({"right_m": 1, "front_m": 0}),
            "needs a name",
        ),
        (
            400,
            "/seats",
            json!({"name": " ", "right_m": 1, "front_m": 0}),
            "characters",
        ),
        (400, "/seats", json!({"name": "Here"}), "main seat"),
        (
            409,
            "/seats",
            json!({"name": "chair", "right_m": 1, "front_m": 0}),
            "already",
        ),
    ] {
        let v = call(&app, want, "POST", uri, Some(body)).await;
        assert!(v["error"].as_str().unwrap().contains(why), "{v}");
    }
    call(
        &app,
        422,
        "POST",
        "/seats/current",
        Some(json!({"left_m": 1})),
    )
    .await;
    call(&app, 404, "DELETE", "/seats/main", None).await;
    call(
        &app,
        404,
        "PUT",
        "/seats/nowhere",
        Some(json!({"name": "x"})),
    )
    .await;
    // No letter that an id can have, and the id of the main seat.
    let v = call(
        &app,
        201,
        "POST",
        "/seats",
        Some(json!({"name": "कुर्सी", "right_m": 1, "front_m": 0})),
    )
    .await;
    assert_eq!(v["saved"][1]["id"], "seat");
    let v = call(
        &app,
        201,
        "POST",
        "/seats",
        Some(json!({"name": "Main", "right_m": 2, "front_m": 0})),
    )
    .await;
    assert_eq!(v["saved"][2]["id"], "main-2");
}

#[tokio::test]
async fn test_seats_belong_to_their_layout() {
    let app = app(AppState::new(OutputKind::Null));
    call(&app, 200, "POST", "/layout", Some(living_room())).await;
    let chair = json!({"name": "Chair", "right_m": 1, "front_m": 1});
    call(&app, 201, "POST", "/seats", Some(chair.clone())).await;
    call(
        &app,
        200,
        "POST",
        "/seats/current",
        Some(json!({"id": "chair"})),
    )
    .await;

    // Saving the layout in use changes nothing about who sits where.
    call(
        &app,
        201,
        "POST",
        "/layouts",
        Some(json!({"name": "Lounge"})),
    )
    .await;
    let v = call(&app, 200, "GET", "/seats", None).await;
    assert_eq!(
        (names(&v), &v["current"]["id"]),
        (vec!["Chair"], &json!("chair"))
    );
    // Nor does moving a speaker.
    call(&app, 200, "PUT", "/layouts/lounge", Some(living_room())).await;
    let v = call(&app, 200, "GET", "/seats", None).await;
    assert_eq!(v["current"]["id"], "chair");

    // Another layout starts at its main seat, with seats of its own.
    let desk = json!({"name": "Desk", "preset": "stereo"});
    call(&app, 201, "POST", "/layouts", Some(desk)).await;
    call(&app, 200, "POST", "/layouts/desk/activate", None).await;
    let v = call(&app, 200, "GET", "/seats", None).await;
    assert_eq!((names(&v), &v["current"]["id"]), (vec![], &json!("main")));
    call(
        &app,
        404,
        "POST",
        "/seats/current",
        Some(json!({"id": "chair"})),
    )
    .await;
    call(&app, 201, "POST", "/seats", Some(chair)).await;

    // Back again: the chair is still there.
    call(&app, 200, "POST", "/layouts/lounge/activate", None).await;
    let v = call(&app, 200, "GET", "/seats", None).await;
    assert_eq!(
        (names(&v), &v["current"]["id"]),
        (vec!["Chair"], &json!("main"))
    );
    assert_eq!(v["saved"][0]["id"], "chair");

    // A copy of the layout is the same room.
    call(
        &app,
        201,
        "POST",
        "/layouts",
        Some(json!({"name": "Night"})),
    )
    .await;
    let v = call(&app, 200, "GET", "/seats", None).await;
    assert_eq!(names(&v), ["Chair"]);

    // Seats go with their layout, unless it is in use.
    call(&app, 204, "DELETE", "/layouts/night", None).await;
    call(&app, 204, "DELETE", "/layouts/desk", None).await;
    assert_eq!(
        names(&call(&app, 200, "GET", "/seats", None).await),
        ["Chair"]
    );
    call(&app, 200, "POST", "/layouts/lounge/activate", None).await;
    assert_eq!(
        names(&call(&app, 200, "GET", "/seats", None).await),
        ["Chair"]
    );
}

#[tokio::test]
async fn test_seats_come_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("daemon.toml");
    let restored = || async {
        let state = AppState::with_config(OutputKind::Null, ConfigStore::new(&path));
        state.restore().await;
        app(state)
    };
    let first = restored().await;
    call(&first, 201, "POST", "/layouts", Some(living_room())).await;
    call(&first, 200, "POST", "/layouts/living-room/activate", None).await;
    assert!(!std::fs::read_to_string(&path).unwrap().contains("seats"));
    let chair = json!({"name": "Chair", "right_m": -1.25, "front_m": 0.5});
    call(&first, 201, "POST", "/seats", Some(chair)).await;
    let v = call(
        &first,
        200,
        "POST",
        "/seats/current",
        Some(json!({"id": "chair"})),
    )
    .await;
    drop(first);
    let again = restored().await;
    assert_eq!(call(&again, 200, "GET", "/seats", None).await, v);

    // A file somebody edited loses only what makes no sense.
    let text = std::fs::read_to_string(&path).unwrap();
    let broken = text.replace("front_m = 0.5", "front_m = 50.0");
    assert_ne!(text, broken);
    std::fs::write(&path, broken).unwrap();
    let edited = restored().await;
    let v = call(&edited, 200, "GET", "/seats", None).await;
    assert_eq!((names(&v), &v["current"]["id"]), (vec![], &json!("main")));
    let config = call(&edited, 200, "GET", "/config", None).await;
    let warnings = config["warnings"].to_string();
    assert!(warnings.contains("stored seat ignored"), "{warnings}");
}
