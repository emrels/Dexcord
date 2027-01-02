//! `proxy`: the proxy in the foreground, with the enabled plugins.

use dexcli::{
    configured_plugins, log_updates, open_plugin_loader, persist_ca, plugin_stamp, watch_plugins,
    Desktop,
};
use dexcore::{DexConfig, DexResult};
use dexproxy::PluginProxyInterceptor;
use tracing::info;

pub(crate) async fn run(
    port: u16,
    bind: String,
    no_plugins: bool,
    config: &DexConfig,
) -> DexResult<()> {
    info!(
        "Starting proxy on {}:{} (plugins: {})",
        bind,
        port,
        if no_plugins { "disabled" } else { "enabled" }
    );

    let mut proxy_config = config.proxy.clone();
    proxy_config.port = port;
    proxy_config.bind_addr = bind;
    persist_ca(&mut proxy_config, &dexcore::data_dir());

    let mut full_config = config.clone();
    full_config.proxy = proxy_config;

    if no_plugins {
        info!("Running proxy without plugins (safe mode)");
        dexproxy::run(full_config).await
    } else {
        // Load plugins and create interceptor (respecting enable/disable state)
        let stamp = plugin_stamp(&dexcore::data_dir());
        let loader = open_plugin_loader(&dexcore::data_dir())?;
        if config.plugins.check_updates {
            tokio::spawn(log_updates(loader.plugins()));
        }
        let loaded_plugins = configured_plugins(&loader);
        info!("Loading {} enabled plugin(s)", loaded_plugins.len());

        let interceptor = PluginProxyInterceptor::new()
            .with_storage_on_disk()
            .with_device(std::sync::Arc::new(Desktop))
            .noting_changes_in(dexcore::data_dir().join("changed-messages"));
        interceptor.sync(loaded_plugins).await?;
        let interceptor = std::sync::Arc::new(interceptor);
        tokio::spawn(watch_plugins(
            dexcore::data_dir(),
            stamp,
            interceptor.clone(),
        ));
        let timed = interceptor.clone();
        tokio::spawn(async move { timed.run_timers().await });
        let panels = interceptor.clone();
        tokio::spawn(async move {
            let pipe = dexcore::scene::ui_pipe_name();
            if let Err(e) = dexproxy::serve_ui(pipe, panels).await {
                tracing::warn!("Plugins cannot draw in this run: {e}");
            }
        });

        let options = dexproxy::ProxyOptions {
            interceptor: Some(interceptor),
            ..Default::default()
        };

        let server = dexproxy::ProxyServer::with_options(full_config, options).await?;
        server.run().await
    }
}
