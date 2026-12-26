//! The single outbound HTTP path for the app.
//!
//! Every buffered request the app makes lands here. This is the one place that
//! owns:
//!
//! * **gzip** — reqwest is built with `.gzip(true)`, which adds
//!   `Accept-Encoding: gzip` to every request and transparently decodes the
//!   response. Bodies are then re-compressed at maximum level for storage.
//! * **ETag revalidation** — a stored validator is replayed as `If-None-Match`
//!   / `If-Modified-Since`; a 304 costs one set of headers instead of a body.
//! * **Freshness** — while a stored copy is younger than the server's
//!   `max-age`, or the caller's `max_age_ms` for content it knows does not
//!   change, it is served without asking the server at all.
//! * **LRU persistence** — see [`crate::net::cache`].
//! * **Stale-on-error** — if the network fails outright but we hold a cached
//!   body, the app gets the stale copy rather than nothing.
//! * **Regional routing** — a DNS-balanced ExpTech name is sent to its pool's
//!   healthy regional node instead (see [`crate::net::endpoints`]).
//! * **Retries** — no answer, a 5xx or a 429 is tried again, up to
//!   `retry::MAX_ATTEMPTS` times within the caller's timeout: at once on another
//!   healthy node when there is one, else after an exponential backoff.
//! * **Rate limits** — a 429 or 503 with `Retry-After` cools its host down for
//!   that long: meanwhile a stored copy is served as it is, and a request
//!   without one waits the cooldown out if its timeout allows. At most
//!   `retry::HOST_CONCURRENCY` requests go to one host at a time, which smooths a
//!   burst of map tiles into a steady stream.
//! * **Single flight** — identical cacheable requests in flight at once share
//!   one exchange.
//!
//! The frontend therefore neither retries nor backs off: it asks once and gets
//! an answer, a stored one, or an error that means it.
//!
//! Long-lived responses (SSE) deliberately do *not* come through here, since a
//! cache has nothing to offer an infinite stream: an app's SSE asks
//! [`ProxyState::resolve`] for the node and tells [`ProxyState::report`] how it went.

mod exchange_log;
mod freshness;
mod proxy;
mod retry;

use std::sync::{Mutex, MutexGuard};

pub use super::types::{Fetched, ProxyRequest};
pub use proxy::ProxyState;

/// The log target of every file here: one name for the whole proxy.
const LOG: &str = module_path!();

/// Who the proxy says it is, and whom it talks to: the app's to say.
#[derive(Clone, Debug)]
pub struct ProxyConfig {
    /// Every request's `User-Agent`: the app's name and version, `TREM-Lite/0.1.0`.
    pub user_agent: String,
    /// The only hosts it sends to; `*.example.com` covers sub.example.com and
    /// example.com itself.
    pub allowed_hosts: &'static [&'static str],
}

fn host_allowed(allowed: &[&str], host: &str) -> bool {
    allowed.iter().any(|pattern| {
        match pattern.strip_prefix("*.") {
            // `*.example.com` covers sub.example.com and example.com itself.
            Some(suffix) => host
                .strip_suffix(suffix)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.')),
            None => host == *pattern,
        }
    })
}

/// Every critical section behind this is a map lookup or insert, or a few field
/// writes; a panic in one cannot leave anything half-written in a way worth
/// refusing to read.
pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// TREM-Lite's list.
    const ALLOWED_HOSTS: &[&str] = &["*.exptech.dev", "*.exptech.com.tw", "cdn.jsdelivr.net"];

    #[test]
    fn only_listed_hosts_and_their_subdomains_are_allowed() {
        let allowed = |host| host_allowed(ALLOWED_HOSTS, host);
        assert!(allowed("exptech.dev"));
        assert!(allowed("api.core-tnn1.exptech.dev"));
        assert!(allowed("cdn.jsdelivr.net"));
        assert!(!allowed("evilexptech.dev"));
        assert!(!allowed("exptech.dev.example.com"));
        assert!(!allowed("x.cdn.jsdelivr.net"));
    }
}
