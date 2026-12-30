//! Timers of script plugins, with the built engine (`dev/build-js.ps1`):
//! `DEXCORD_JS_ENGINE=<path> cargo test -- --ignored script_`

use crate::script_plugins::{manifest, marked, start};
use dexcore::scene::Target;
use dexplugin::manifest::LoadedPlugin;
use dexplugin::runtime::PluginInstance;
use dexproxy::PluginProxyInterceptor;
use std::time::Duration;
use tokio::time::{advance, Instant};

const SECOND: Duration = Duration::from_secs(1);

/// What the plugin marked so far, by the names it gave.
fn said(plugin: &PluginInstance) -> Vec<String> {
    let name = |target| match target {
        Target::Element(name) => name,
        Target::Message(id) => id,
    };
    marked(plugin).into_iter().map(name).collect()
}

/// Let `seconds` pass and run what is due then.
async fn pass(plugin: &mut PluginInstance, seconds: u64) {
    advance(SECOND * seconds as u32).await;
    plugin.on_timers().await.unwrap();
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_timers_run_when_due_and_once_or_again() {
    let source = r#"export default (dx) => {
        const say = (what) => dx.style({ element: what }, { hidden: true });
        let ticks = 0;
        dx.setTimeout(() => say("once"), 2000);
        const every = dx.setInterval(() => {
            say(`tick${++ticks}`);
            if (ticks === 3) every.remove();
        }, 1000);
    };"#;
    let mut plugin = start(r#""appearance""#, source).await.unwrap();
    plugin.on_timers().await.unwrap();
    assert!(said(&plugin).is_empty());

    pass(&mut plugin, 1).await;
    assert_eq!(said(&plugin), ["tick1"]);
    // Both are due: in the order they fell due.
    pass(&mut plugin, 1).await;
    assert_eq!(said(&plugin), ["tick1", "once", "tick2"]);
    pass(&mut plugin, 1).await;
    assert_eq!(said(&plugin), ["tick1", "once", "tick2", "tick3"]);
    assert_eq!(plugin.next_timer(), None);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_timer_removed_by_one_run_before_it_does_not_run() {
    let source = r#"export default (dx) => {
        const say = (what) => dx.style({ element: what }, { hidden: true });
        let second;
        dx.setTimeout(() => { second.remove(); say("first"); }, 1000);
        second = dx.setTimeout(() => say("second"), 1000);
        dx.setTimeout(() => { throw new Error("thrown"); }, 1000);
        dx.setTimeout(async () => say("async"), 1000);
    };"#;
    let mut plugin = start(r#""appearance""#, source).await.unwrap();
    pass(&mut plugin, 1).await;
    assert_eq!(said(&plugin), ["first", "async"]);
    assert_eq!(plugin.next_timer(), None);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_timers_have_limits() {
    let source = r#"export default (dx) => {
        const say = (what) => dx.style({ element: what }, { hidden: true });
        const refused = (ms) => {
            try { dx.setTimeout(() => {}, ms).remove(); return false; } catch { return true; }
        };
        if ([999, 86400001, -1, NaN, Infinity, "5000", undefined].every(refused)) say("durations");
        if (!refused(1000) && !refused(86400000)) say("ends");
        for (let n = 0; n < 16; n++) dx.setTimeout(() => {}, 5000);
        if (refused(5000)) say("most");
    };"#;
    let plugin = start(r#""appearance""#, source).await.unwrap();
    assert_eq!(said(&plugin), ["durations", "ends", "most"]);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_is_called_for_timers_at_most_once_a_second() {
    let source = r#"export default (dx) => {
        const say = (what) => dx.style({ element: what }, { hidden: true });
        dx.setTimeout(() => say("one"), 1000);
        dx.setTimeout(() => say("two"), 1500);
    };"#;
    let started = Instant::now();
    let mut plugin = start(r#""appearance""#, source).await.unwrap();
    pass(&mut plugin, 1).await;
    assert_eq!(plugin.next_timer(), Some(started + SECOND * 2));
    advance(SECOND / 2).await;
    plugin.on_timers().await.unwrap();
    assert_eq!(said(&plugin), ["one"]);
    advance(SECOND / 2).await;
    plugin.on_timers().await.unwrap();
    assert_eq!(said(&plugin), ["one", "two"]);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_missed_runs_are_not_made_up() {
    let source = r#"export default (dx) => {
        let ticks = 0;
        dx.setInterval(() => dx.style({ element: `tick${++ticks}` }, { hidden: true }), 1000);
    };"#;
    let mut plugin = start(r#""appearance""#, source).await.unwrap();
    pass(&mut plugin, 10).await;
    plugin.on_timers().await.unwrap();
    assert_eq!(said(&plugin), ["tick1"]);
    assert_eq!(plugin.next_timer(), Some(Instant::now() + SECOND));
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_with_a_looping_timer_is_started_over_and_then_stopped() {
    let source = r#"export default (dx) => {
        dx.setInterval(() => { for (;;) {} }, 1000);
    };"#;
    let mut plugin = start("", source).await.unwrap();
    let mut failed = 0;
    for _ in 0..300 {
        advance(SECOND).await;
        failed += usize::from(plugin.on_timers().await.is_err());
    }
    assert_eq!(failed, 3);
    assert_eq!(plugin.next_timer(), None);
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_failed_in_a_timer_is_started_over_and_its_timers_wait() {
    // However long the others still had to wait.
    for other in ["", "dx.setInterval(() => {}, 86400000);"] {
        let source = format!(
            r#"export default (dx) => {{
                {other}
                dx.setTimeout(() => {{ for (;;) {{}} }}, 1000);
            }};"#
        );
        let mut plugin = start("", &source).await.unwrap();
        advance(SECOND).await;
        assert!(plugin.on_timers().await.is_err());
        let failed = Instant::now();
        assert_eq!(plugin.next_timer(), Some(failed + SECOND));
        // Nothing else may ever call it, so it is not left until something does.
        pass(&mut plugin, 1).await;
        assert_eq!(plugin.next_timer(), Some(failed + SECOND * 60));
    }
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_that_fails_every_other_time_costs_one_failure_a_minute() {
    let source = r#"export default (dx) => {
        let runs = 0;
        dx.setInterval(() => { if (++runs % 2 === 0) for (;;) {} }, 1000);
    };"#;
    let mut plugin = start("", source).await.unwrap();
    let mut failed = 0;
    for _ in 0..600 {
        advance(SECOND).await;
        failed += usize::from(plugin.on_timers().await.is_err());
    }
    // It keeps running, as calls work in between.
    assert!((5..=10).contains(&failed), "{failed}");
    assert!(plugin.next_timer().is_some());
}

#[tokio::test(start_paused = true)]
#[ignore = "needs DEXCORD_JS_ENGINE"]
async fn script_without_gateway_or_interface_runs_its_timers_in_the_proxy() {
    let source = r#"export default (dx) => {
        dx.setTimeout(() => dx.storage.set("ran", true), 1000);
    };"#;
    let folder = tempfile::tempdir().unwrap();
    let plugin = LoadedPlugin {
        manifest: manifest(r#""storage""#, "").unwrap(),
        path: folder.path().to_path_buf(),
        code: source.as_bytes().to_vec(),
        modules: Default::default(),
        enabled: true,
        instance_id: uuid::Uuid::new_v4(),
    };
    let interceptor = PluginProxyInterceptor::new().with_storage_on_disk();
    interceptor
        .sync(vec![(plugin, Default::default())])
        .await
        .unwrap();
    assert_eq!(interceptor.plugin_names(), ["demo"]);

    let stored = folder.path().join("storage.json");
    assert!(interceptor.run_due_timers().await <= Instant::now() + SECOND);
    assert!(!stored.exists());
    advance(SECOND).await;
    interceptor.run_due_timers().await;
    assert_eq!(std::fs::read_to_string(stored).unwrap(), r#"{"ran":true}"#);
}
