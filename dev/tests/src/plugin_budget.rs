//! What all plugins may use together, against plugins that try to take it, with
//! the built engine: `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::manifest;
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::{
    Blockable, Budget, Ceilings, PluginInstance, PluginRuntime, RuntimeOptions, SendChanges,
    SendDraft, SendVerdict,
};
use std::time::Duration;

/// A script plugin called `name`, started against `budget`.
async fn start(budget: &Budget, name: &str, source: &str) -> dexcore::DexResult<PluginInstance> {
    let mut manifest = manifest(r#""outgoing", "block""#, "").unwrap();
    manifest.name = name.to_string();
    let plugin = LoadedPlugin {
        manifest,
        path: std::env::temp_dir(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let options = RuntimeOptions {
        budget: budget.clone(),
        ..RuntimeOptions::default()
    };
    PluginRuntime::with_options(options)?
        .instantiate(&plugin)
        .await
}

/// Changes what is sent after `rounds` of work.
fn working(rounds: u32) -> String {
    format!(
        r#"export default (dx) => dx.on("messageSend", (e) => {{
            for (let i = 0; i < {rounds}; i++) {{}}
            e.content += "!";
        }});"#
    )
}

fn changed(content: &str) -> SendVerdict {
    SendVerdict::Changed(SendChanges {
        content: Some(content.into()),
        ..SendChanges::default()
    })
}

async fn send(plugin: &mut PluginInstance) -> SendVerdict {
    assert!(plugin.takes_message_send());
    let draft = SendDraft {
        channel_id: "1".into(),
        content: "a".into(),
        ..SendDraft::default()
    };
    plugin.on_message_send(&draft).await.unwrap()
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_takes_the_most_time_waits_and_the_others_go_on() {
    let budget = Budget::new(Ceilings {
        time: Duration::from_millis(100),
        window: Duration::from_secs(3600),
        ..Ceilings::default()
    });
    let mut light = start(&budget, "light", &working(1)).await.unwrap();
    let mut heavy = start(&budget, "heavy", &working(100_000)).await.unwrap();
    assert_eq!(send(&mut light).await, changed("a!"));

    let mut sent = 0;
    while heavy.takes_message_send() {
        send(&mut heavy).await;
        sent += 1;
        assert!(sent < 10_000, "it never waits");
    }
    assert!(heavy.waits());
    // All the time there is, is used up, and not by this one.
    assert!(!light.waits());
    assert_eq!(send(&mut light).await, changed("a!"));
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_waited_is_heard_again_in_the_next_window() {
    let budget = Budget::new(Ceilings {
        time: Duration::from_nanos(1),
        window: Duration::from_millis(500),
        ..Ceilings::default()
    });
    let source = working(1).replacen("=> {", "=> { dx.block(\"typing\");", 1);
    let mut plugin = start(&budget, "demo", &source).await.unwrap();
    send(&mut plugin).await;
    assert!(!plugin.takes_message_send());
    // What it blocks stays blocked meanwhile.
    assert!(plugin.waits() && plugin.blocks(Blockable::Typing));
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(plugin.takes_message_send());
}

#[tokio::test]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_memory_is_counted_together_and_given_back() {
    let roomy = Budget::default();
    let small = start(&roomy, "small", &working(1)).await.unwrap();
    let one = roomy.memory_held();
    assert!(one > 0);
    drop(small);
    assert_eq!(roomy.memory_held(), 0);

    // Room for one and a half: the second does not start.
    let tight = Budget::new(Ceilings {
        memory: one + one / 2,
        floor: 0,
        ..Ceilings::default()
    });
    let first = start(&tight, "first", &working(1)).await.unwrap();
    assert!(start(&tight, "second", &working(1)).await.is_err());
    assert_eq!(tight.memory_held(), one);
    drop(first);
    assert!(start(&tight, "second", &working(1)).await.is_ok());

    // What is under the floor a plugin gets whatever the others hold.
    let shared = Budget::new(Ceilings {
        memory: 0,
        floor: one * 2,
        ..Ceilings::default()
    });
    let held = start(&shared, "first", &working(1)).await.unwrap();
    let also = start(&shared, "second", &working(1)).await.unwrap();
    assert_eq!(shared.memory_held(), one * 2);
    drop((held, also));
}
