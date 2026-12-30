//! Discord REST HTTPS MITM proxy and request/response interception.

mod http1;

use crate::intercept::{
    ProxyInterceptor, RestRequest, RestRequestAction, RestResponse, RestResponseAction,
    UpstreamClient,
};
use dexcore::{DexError, DexResult};
use http::{HeaderMap, Method};
use http1::{is_hop_by_hop_or_framing, read_http_request, write_http_response};
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tracing::debug;

/// Handle an incoming REST HTTPS connection over MITM TLS (supports HTTP/1.1 keep-alive).
pub async fn handle_rest_connection<S>(
    mut stream: S,
    default_host: String,
    default_port: u16,
    upstream: UpstreamClient,
    interceptor: Arc<dyn ProxyInterceptor>,
) -> DexResult<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut read_buf = Vec::with_capacity(4096);

    loop {
        let Some((req, close_after)) =
            read_http_request(&mut stream, &mut read_buf, &default_host).await?
        else {
            return Ok(());
        };

        let sanitized_path = req.uri.split('?').next().unwrap_or("/");
        let method_log = req.method.clone();
        let host_log = req.host.clone();

        let response = match interceptor.on_rest_request(req.clone()).await {
            RestRequestAction::Respond(synthetic) => synthetic,
            RestRequestAction::Pass => {
                let upstream_resp = forward_rest_request(&upstream, &req, default_port).await?;
                apply_response_hook(&*interceptor, &req, upstream_resp).await
            }
            RestRequestAction::Modify(modified_req) => {
                let upstream_resp =
                    forward_rest_request(&upstream, &modified_req, default_port).await?;
                apply_response_hook(&*interceptor, &modified_req, upstream_resp).await
            }
        };

        debug!(
            method = %method_log,
            host = %host_log,
            path = %sanitized_path,
            status = response.status,
            "REST request proxied"
        );

        write_http_response(&mut stream, &response, close_after).await?;

        if close_after {
            let _ = stream.shutdown().await;
            return Ok(());
        }
    }
}

async fn apply_response_hook(
    interceptor: &dyn ProxyInterceptor,
    req: &RestRequest,
    resp: RestResponse,
) -> RestResponse {
    match interceptor.on_rest_response(req, resp.clone()).await {
        RestResponseAction::Pass => resp,
        RestResponseAction::Modify(modified) => modified,
        RestResponseAction::Suppress => RestResponse {
            status: 204,
            reason: "No Content".to_string(),
            headers: HeaderMap::new(),
            body: Vec::new(),
        },
    }
}

async fn forward_rest_request(
    upstream: &UpstreamClient,
    req: &RestRequest,
    default_port: u16,
) -> DexResult<RestResponse> {
    let authority = if req.host.contains(':') || default_port == 443 {
        req.host.clone()
    } else {
        format!("{}:{}", req.host, default_port)
    };
    let uri_path = if req.uri.starts_with('/') {
        req.uri.as_str()
    } else {
        "/"
    };
    let url = format!("https://{authority}{uri_path}");

    let method = Method::from_bytes(req.method.as_bytes())
        .map_err(|e| DexError::proxy(format!("Invalid HTTP method '{}': {e}", req.method)))?;

    let mut builder = upstream.http_client.request(method, &url);
    for (name, value) in &req.headers {
        let lower = name.as_str().to_ascii_lowercase();
        if is_hop_by_hop_or_framing(&lower) || lower == "host" || lower == "accept-encoding" {
            continue;
        }
        builder = builder.header(name.clone(), value.clone());
    }

    if !req.body.is_empty() {
        builder = builder.body(req.body.clone());
    }

    let resp = builder
        .send()
        .await
        .map_err(|e| DexError::proxy(format!("Upstream REST request failed: {e}")))?;

    let status = resp.status();
    let reason = status.canonical_reason().unwrap_or("OK").to_string();

    let mut resp_headers = HeaderMap::new();
    for (name, value) in resp.headers() {
        let lower = name.as_str().to_ascii_lowercase();
        if is_hop_by_hop_or_framing(&lower) || lower == "content-encoding" {
            continue;
        }
        resp_headers.append(name.clone(), value.clone());
    }

    let body = resp
        .bytes()
        .await
        .map_err(|e| DexError::proxy(format!("Failed reading upstream REST body: {e}")))?
        .to_vec();

    Ok(RestResponse {
        status: status.as_u16(),
        reason,
        headers: resp_headers,
        body,
    })
}
