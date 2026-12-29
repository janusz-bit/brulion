//! Single-threaded Reqwest adapters for `brulion_host::Http` and `HttpTransport`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use brulion_host::{
    Header as HostHeader, Http, HttpCallback, HttpError, HttpRequest, HttpResponse, HttpResult,
    RequestId,
};
use brulion_sync::http::{HttpTransport, TransportRequest, TransportResponse};
use brulion_sync::remote::{Callback, Post};
use tauri_plugin_http::reqwest;

use crate::sync::execute_http_request;

use super::MAX_HOST_HTTP_BYTES;

/// Bridges [`brulion_host::Http`] (used by [`brulion_github`]) onto `reqwest::Client` through the
/// active blocking thread's [`SyncEventLoop`].
///
/// Every callback is delivered on the event loop after `send` returns, preserving `Http::send`'s
/// non-reentrant contract and supporting cooperative `cancel(id)`.
pub(crate) struct ReqwestHostHttp {
    client: reqwest::Client,
    handle: Rc<tauri::async_runtime::RuntimeHandle>,
    post: Post,
    next_id: Cell<u64>,
    pending: Rc<RefCell<HashMap<u64, HttpCallback>>>,
}

impl ReqwestHostHttp {
    pub(crate) fn new(
        client: reqwest::Client,
        handle: Rc<tauri::async_runtime::RuntimeHandle>,
        post: Post,
    ) -> Self {
        Self {
            client,
            handle,
            post,
            next_id: Cell::new(1),
            pending: Rc::new(RefCell::new(HashMap::new())),
        }
    }
}

fn execute_host_http(
    client: &reqwest::Client,
    handle: &tauri::async_runtime::RuntimeHandle,
    request: HttpRequest,
) -> HttpResult {
    let headers: Vec<(String, String)> = request
        .headers
        .into_iter()
        .map(|h| (h.name, h.value))
        .collect();
    let timeout_ms = i32::try_from(request.timeout_ms).unwrap_or(60_000);
    let resp = handle.block_on(execute_http_request(
        client.clone(),
        request.method,
        request.url,
        headers,
        request.body,
        timeout_ms,
        MAX_HOST_HTTP_BYTES,
    ));
    if resp.timed_out {
        return Err(HttpError::Timeout);
    }
    if resp.too_large {
        return Err(HttpError::Network("Response body too large".to_owned()));
    }
    if resp.status == 0 {
        let msg = if resp.network_error.is_empty() {
            "Network request failed".to_owned()
        } else {
            resp.network_error
        };
        return Err(HttpError::Network(msg));
    }
    let status = u16::try_from(resp.status).unwrap_or(0);
    let out_headers = resp
        .headers
        .into_iter()
        .map(|(name, value)| HostHeader::new(name, value))
        .collect();
    Ok(HttpResponse {
        status,
        headers: out_headers,
        body: resp.body,
    })
}

impl Http for ReqwestHostHttp {
    fn send(&self, request: HttpRequest, done: HttpCallback) -> RequestId {
        let id = self.next_id.get();
        self.next_id.set(id.wrapping_add(1));
        self.pending.borrow_mut().insert(id, done);
        let pending = Rc::clone(&self.pending);
        let client = self.client.clone();
        let handle = Rc::clone(&self.handle);
        (self.post)(Box::new(move || {
            let Some(callback) = pending.borrow_mut().remove(&id) else {
                return;
            };
            let result = execute_host_http(&client, &handle, request);
            callback(result);
        }));
        RequestId(id)
    }

    fn cancel(&self, id: RequestId) {
        if let Some(callback) = self.pending.borrow_mut().remove(&id.0) {
            (self.post)(Box::new(move || callback(Err(HttpError::Cancelled))));
        }
    }
}

/// Optional observer called with `(request_url, response)` when [`QueuedReqwestHttpTransport`]
/// completes a request (used to read extra JSON fields such as `needFiles` / `globalFiles` from
/// Syncthing's `/rest/db/status` without issuing a second request).
pub(crate) type TransportObserver = Rc<dyn Fn(&str, &TransportResponse)>;

/// Single-threaded [`HttpTransport`] adapter backed by `reqwest::Client` that dispatches every
/// request via [`Post`] so callbacks never re-enter caller `RefCell` borrows.
pub(crate) struct QueuedReqwestHttpTransport {
    client: reqwest::Client,
    handle: Rc<tauri::async_runtime::RuntimeHandle>,
    post: Post,
    observer: Option<TransportObserver>,
}

impl QueuedReqwestHttpTransport {
    pub(crate) fn new(
        client: reqwest::Client,
        handle: Rc<tauri::async_runtime::RuntimeHandle>,
        post: Post,
        observer: Option<TransportObserver>,
    ) -> Self {
        Self {
            client,
            handle,
            post,
            observer,
        }
    }
}

impl HttpTransport for QueuedReqwestHttpTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let client = self.client.clone();
        let handle = Rc::clone(&self.handle);
        let observer = self.observer.clone();
        (self.post)(Box::new(move || {
            if request.abort.as_ref().is_some_and(|a| a.aborted()) {
                done(TransportResponse {
                    network_error: "Stopped".to_owned(),
                    ..TransportResponse::default()
                });
                return;
            }
            let url_for_observer = request.url.clone();
            let response = handle.block_on(execute_http_request(
                client,
                request.method,
                request.url,
                request.headers,
                request.body,
                request.timeout_ms,
                request.max_body_bytes,
            ));
            if let Some(obs) = observer {
                obs(&url_for_observer, &response);
            }
            done(response);
        }));
    }
}

/// Helper wrapper allowing unit tests to inspect responses from any [`HttpTransport`].
#[cfg(test)]
pub(super) struct ObservingTransport {
    pub(super) inner: Rc<dyn HttpTransport>,
    pub(super) observer: TransportObserver,
}

#[cfg(test)]
impl HttpTransport for ObservingTransport {
    fn send(&self, request: TransportRequest, done: Callback<TransportResponse>) {
        let url = request.url.clone();
        let obs = Rc::clone(&self.observer);
        self.inner.send(
            request,
            Box::new(move |response| {
                obs(&url, &response);
                done(response);
            }),
        );
    }
}
