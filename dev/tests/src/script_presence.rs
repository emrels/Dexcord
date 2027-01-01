//! What a script plugin makes of the status and activities others see. The
//! tests that run one need the built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::start;
use dexproxy::{
    GatewayDirection, GatewayMessage, InterceptAction, PluginProxyInterceptor, ProxyInterceptor,
};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::time::advance;
use tokio_tungstenite::tungstenite::Message;

const PRESENCE: &str = r#""presence""#;
const PAST: Duration = Duration::from_secs(6);

/// What Phoenix sends while a game runs.
fn playing() -> Value {
    json!({ "op": 3, "d": {
        "status": "idle", "since": 0, "afk": false,
        "activities": [{
            "type": 0, "name": "Game", "application_id": "12", "timestamps": { "start": 5 },
        }],
    }})
}

async fn with(sources: &[&str]) -> PluginProxyInterceptor {
    let mut interceptor = PluginProxyInterceptor::new();
    for source in sources {
        interceptor.add_plugin(start(PRESENCE, source).await.unwrap());
    }
    interceptor
}

/// What goes out of what the client sends.
async fn out(interceptor: &PluginProxyInterceptor, frame: &Value) -> Value {
    let message = GatewayMessage {
        direction: GatewayDirection::ClientToServer,
        frame: Message::Text(frame.to_string()),
    };
    let InterceptAction::Modify(Message::Text(text)) =
        interceptor.on_gateway_message(message).await
    else {
        panic!("it goes on as text");
    };
    serde_json::from_str(&text).unwrap()
}

async fn due(interceptor: &PluginProxyInterceptor) -> Option<Value> {
    let message = interceptor.due_client_message().await?;
    Some(serde_json::from_str(message.to_text().unwrap()).unwrap())
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_changes_what_others_see_and_the_rest_stays() {
    let adds = r#"export default (dx) => dx.on("presenceSend", (p) => {
        const [game] = p.activities;
        if (`${game.type} ${game.name} ${game.startedAt} ${game.details}` !== "playing Game 5 null") throw 1;
        p.status = "dnd";
        p.add({ name: "a", details: "b", state: "c", startedAt: 7, type: "watching" });
    });"#;
    let mut wanted = playing();
    wanted["d"]["status"] = json!("dnd");
    let added = json!({ "type": 3, "name": "a", "details": "b", "state": "c",
                        "timestamps": { "start": 7 } });
    wanted["d"]["activities"]
        .as_array_mut()
        .unwrap()
        .push(added.clone());
    assert_eq!(out(&with(&[adds]).await, &playing()).await, wanted);

    // The next plugin sees what this one made of it.
    let hides = r#"export default (dx) => dx.on("presenceSend", (p) => {
        for (const a of p.activities) if (a.name === "Game") a.remove();
        if (p.activities.length !== 2 || p.status !== "dnd") throw 1;
    });"#;
    wanted["d"]["activities"] = json!([added]);
    assert_eq!(out(&with(&[adds, hides]).await, &playing()).await, wanted);
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_handlers_of_one_plugin_build_on_each_other() {
    let source = r#"export default (dx) => {
        dx.on("presenceSend", (p) => { p.add({ name: "first" }); p.add({ name: "gone" }); });
        dx.on("presenceSend", (p) => p.activities.find((a) => a.name === "gone").remove());
        dx.on("presenceSend", (p) => { p.status = "online"; p.add({ name: "lost" }); throw 1; });
    };"#;
    let sent = out(&with(&[source]).await, &playing()).await;
    let activities = sent["d"]["activities"].as_array().unwrap();
    let names: Vec<_> = activities.iter().map(|a| a["name"].clone()).collect();
    assert_eq!(names, ["Game", "first"]);
    assert_eq!(sent["d"]["status"], "idle");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_cannot_send_what_is_not_allowed() {
    for bad in [
        r#"p.status = "offline""#,
        r#"p.add({ name: "a", type: "custom" })"#,
        r#"p.add({ name: " " })"#,
        r#"p.add({ name: "a\nb" })"#,
        r#"p.add({ name: "a".repeat(129) })"#,
        r#"p.add({ name: "a", startedAt: 1.5 })"#,
        r#"for (let n = 0; n < 5; n++) p.add({ name: "a" })"#,
        // Past the engine's own checks: the host has them too.
        r#"JSON.stringify = () => '{"added":[{"type":"custom","name":"a"}]}'"#,
        r#"JSON.stringify = () => '{"added":[{"type":"playing","name":"a","url":"b"}]}'"#,
        r#"JSON.stringify = () => '{"added":[{"type":"playing","name":""}]}'"#,
        r#"JSON.stringify = () => '{"status":"unknown"}'"#,
        r#"JSON.stringify = () => "no""#,
    ] {
        let source =
            format!(r#"export default (dx) => dx.on("presenceSend", (p) => {{ {bad}; }});"#);
        let sent = out(&with(&[&source]).await, &playing()).await;
        assert_eq!(sent, playing(), "{bad}");
    }
    // The forged answers above do arrive.
    let forged = r#"export default (dx) => dx.on("presenceSend", () => {
        JSON.stringify = () => '{"status":"dnd"}';
    });"#;
    let sent = out(&with(&[forged]).await, &playing()).await;
    assert_eq!(sent["d"]["status"], "dnd");

    for bad in [
        r#"dx.on("presenceSend", () => {})"#,
        "dx.presence.refresh()",
    ] {
        let source = format!("export default (dx) => {{ {bad}; }};");
        let all = r#""messages", "outgoing", "block""#;
        assert!(start(all, &source).await.is_err(), "{bad}");
    }
}

/// Counts the times it is asked, and asks again each time.
const COUNTS: &str = r#"export default (dx) => {
    let asked = 0;
    dx.on("presenceSend", (p) => { p.add({ name: `${++asked}` }); dx.presence.refresh(); });
    dx.setInterval(() => dx.presence.refresh(), 20_000);
};"#;

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_has_others_told_again_but_not_too_often() {
    let interceptor = with(&[COUNTS]).await;
    // There is nothing to send again yet.
    assert_eq!(due(&interceptor).await, None);
    let first = out(&interceptor, &playing()).await;
    assert_eq!(first["d"]["activities"][1]["name"], "1");
    // What the handler itself asked for does not count.
    advance(PAST).await;
    assert_eq!(due(&interceptor).await, None);

    advance(Duration::from_secs(15)).await;
    interceptor.run_due_timers().await;
    let second = due(&interceptor).await.expect("it is sent again");
    // Made from what Discord sent, not from what went out.
    assert_eq!(second["d"]["activities"].as_array().unwrap().len(), 2);
    assert_eq!(second["d"]["activities"][1]["name"], "2");

    // Just after one went out, the next has to wait.
    advance(Duration::from_secs(18)).await;
    out(&interceptor, &playing()).await;
    advance(Duration::from_secs(3)).await;
    interceptor.run_due_timers().await;
    assert_eq!(due(&interceptor).await, None);
    advance(Duration::from_secs(3)).await;
    assert!(due(&interceptor).await.is_some());
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_leaves_nothing_behind_when_it_goes() {
    let adds = r#"export default (dx) => dx.on("presenceSend", (p) => p.add({ name: "mine" }));"#;
    let interceptor = with(&[adds]).await;
    assert_ne!(out(&interceptor, &playing()).await, playing());
    interceptor.sync(Vec::new()).await.unwrap();
    advance(PAST).await;
    assert_eq!(due(&interceptor).await, Some(playing()));
    advance(PAST).await;
    assert_eq!(due(&interceptor).await, None);

    // One that fails for good, in something else.
    let fails = r#"export default (dx) => {
        dx.on("presenceSend", (p) => p.add({ name: "mine" }));
        dx.setInterval(() => { for (;;) {} }, 1000);
    };"#;
    let interceptor = with(&[fails]).await;
    assert_ne!(out(&interceptor, &playing()).await, playing());
    for _ in 0..8 {
        advance(Duration::from_secs(61)).await;
        interceptor.run_due_timers().await;
    }
    assert_eq!(due(&interceptor).await, Some(playing()));
}

const HIDES: &str = r#"export default (dx) => dx.on("presenceSend", (p) => {
    for (const activity of p.activities) activity.remove();
});"#;

fn resume() -> Value {
    json!({ "op": 6, "d": { "token": "t", "seq": 1 } })
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_presence_that_may_be_lost_is_sent_again_once() {
    let interceptor = with(&[HIDES]).await;
    let hidden = out(&interceptor, &playing()).await;
    assert_eq!(hidden["d"]["activities"], json!([]));
    out(&interceptor, &resume()).await;
    advance(PAST).await;
    assert_eq!(due(&interceptor).await, Some(hidden));
    advance(PAST).await;
    assert_eq!(due(&interceptor).await, None);

    // Also what was restored when the plugin went.
    interceptor.sync(Vec::new()).await.unwrap();
    assert_eq!(due(&interceptor).await, Some(playing()));
    out(&interceptor, &resume()).await;
    advance(PAST).await;
    assert_eq!(due(&interceptor).await, Some(playing()));

    // What the client sent itself is its own to send again.
    let interceptor = with(&[]).await;
    assert_eq!(out(&interceptor, &playing()).await, playing());
    out(&interceptor, &resume()).await;
    advance(PAST).await;
    assert_eq!(due(&interceptor).await, None);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_failed_once_is_asked_again() {
    // In its handler: the storage outlives the restart.
    let fails = r#"export default (dx) => dx.on("presenceSend", (p) => {
        if (!dx.storage.get("failed")) { dx.storage.set("failed", true); for (;;) {} }
        for (const activity of p.activities) activity.remove();
    });"#;
    let mut interceptor = PluginProxyInterceptor::new();
    let both = r#""presence", "storage""#;
    interceptor.add_plugin(start(both, fails).await.unwrap());
    assert_eq!(out(&interceptor, &playing()).await, playing());
    assert_eq!(due(&interceptor).await, None);
    advance(PAST).await;
    let again = due(&interceptor).await.expect("it is asked again");
    assert_eq!(again["d"]["activities"], json!([]));

    // In something else, which starts it over with another answer.
    let fails = r#"export default (dx) => {
        const run = (dx.storage.get("run") ?? 0) + 1;
        dx.storage.set("run", run);
        dx.on("presenceSend", (p) => p.add({ name: `run ${run}` }));
        if (run === 1) dx.setTimeout(() => { for (;;) {} }, 1000);
    };"#;
    let mut interceptor = PluginProxyInterceptor::new();
    interceptor.add_plugin(start(both, fails).await.unwrap());
    out(&interceptor, &playing()).await;
    advance(PAST).await;
    interceptor.run_due_timers().await;
    let again = due(&interceptor).await.expect("it is asked again");
    assert_eq!(again["d"]["activities"][1]["name"], "run 2");
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_sees_no_presence_that_cannot_be_read() {
    for text in [
        r#"{"op":3, "d":{"status":"idle"}}"#,
        r#"{"op":3, "d":null}"#,
    ] {
        let message = GatewayMessage {
            direction: GatewayDirection::ClientToServer,
            frame: Message::Text(text.to_string()),
        };
        let sent = with(&[HIDES]).await.on_gateway_message(message).await;
        let InterceptAction::Modify(Message::Text(sent)) = sent else {
            panic!("it goes on as text");
        };
        assert_eq!(sent, text);
    }
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_presence_ends_with_the_session_and_unpacks_nothing() {
    let interceptor = with(&[COUNTS]).await;
    assert!(!interceptor.reads_server_messages().await);
    out(&interceptor, &playing()).await;
    let identify = json!({ "op": 2, "d": { "token": "t", "presence": { "status": "unknown" } } });
    assert_eq!(out(&interceptor, &identify).await, identify);
    advance(Duration::from_secs(21)).await;
    interceptor.run_due_timers().await;
    assert_eq!(due(&interceptor).await, None);
}
