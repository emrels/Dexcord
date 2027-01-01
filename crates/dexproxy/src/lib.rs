//! Dexcord proxy server for Gateway and REST interception.

pub mod ca;
mod compressed;
mod full_state;
pub mod gateway;
pub mod intercept;
mod outgoing;
pub mod plugin_interceptor;
mod plugin_view;
mod presence;
pub mod proxy;
pub mod rest;
mod stream;
pub mod ui_bridge;

pub use intercept::{
    BoxFuture, FullState, GatewayDirection, GatewayMessage, InterceptAction, NoopInterceptor,
    ProxyInterceptor, RestRequest, RestRequestAction, RestResponse, RestResponseAction,
};
pub use plugin_interceptor::PluginProxyInterceptor;
pub use proxy::{ProxyOptions, ProxyServer};
pub use ui_bridge::serve_ui;

use dexcore::{DexConfig, DexResult};

/// Run the proxy server with the given configuration.
pub async fn run(config: DexConfig) -> DexResult<()> {
    let server = ProxyServer::new(config).await?;
    server.run().await
}
