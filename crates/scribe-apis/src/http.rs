use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::error::{ApiError, ApiResult};
use serde::de::DeserializeOwned;
use serde::Serialize;

pub const USER_AGENT: &str =
    "ScribeNotes/5.5.2 (desktop; local-first; https://github.com/peterdinis611/Scribe-Notes-App)";

const DEFAULT_TIMEOUT_SECS: u64 = 12;

fn map_ureq(err: ureq::Error) -> ApiError {
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            ApiError::network(format!(
                "HTTP {code}: {}",
                body.chars().take(200).collect::<String>()
            ))
        }
        other => ApiError::network(other.to_string()),
    }
}

pub fn get_json<T: DeserializeOwned>(url: &str) -> ApiResult<T> {
    get_json_with_headers(url, &[])
}

pub fn get_json_with_headers<T: DeserializeOwned>(
    url: &str,
    headers: &[(&str, &str)],
) -> ApiResult<T> {
    let body = get_text(url, "application/json", headers, true)?;
    serde_json::from_str(&body).map_err(|err| ApiError::parse(err.to_string()))
}

/// GET text with the shared host pace and, for header-less calls, a short TTL cache.
pub fn get_text(url: &str, accept: &str, headers: &[(&str, &str)], cache: bool) -> ApiResult<String> {
    let cacheable = cache && headers.is_empty();
    if cacheable {
        if let Some(hit) = recall(url) {
            return Ok(hit);
        }
    }
    pace(url);
    let mut request = ureq::get(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", accept)
        .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS));
    for (key, value) in headers {
        request = request.set(key, value);
    }
    let body = request
        .call()
        .map_err(map_ureq)?
        .into_string()
        .map_err(|err| ApiError::parse(err.to_string()))?;
    if cacheable {
        remember(url, &body);
    }
    Ok(body)
}

/// `application/x-www-form-urlencoded` POST → JSON body.
pub fn post_form_json<T: DeserializeOwned>(url: &str, form: &[(&str, &str)]) -> ApiResult<T> {
    pace(url);
    let response = ureq::post(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .set("Content-Type", "application/x-www-form-urlencoded")
        .timeout(std::time::Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send_form(form)
        .map_err(map_ureq)?;
    response
        .into_json()
        .map_err(|err| ApiError::parse(err.to_string()))
}

/// JSON POST → JSON body.
pub fn post_json<T: DeserializeOwned, B: Serialize>(url: &str, body: &B) -> ApiResult<T> {
    pace(url);
    let response = ureq::post(url)
        .set("User-Agent", USER_AGENT)
        .set("Accept", "application/json")
        .set("Content-Type", "application/json")
        .timeout(std::time::Duration::from_secs(DEFAULT_TIMEOUT_SECS))
        .send_json(body)
        .map_err(map_ureq)?;
    response
        .into_json()
        .map_err(|err| ApiError::parse(err.to_string()))
}

const CACHE_MAX: usize = 96;
const CACHE_BODY_MAX: usize = 256 * 1024;

struct Slot {
    next_at: Instant,
}

struct Entry {
    body: String,
    expires_at: Instant,
}

struct Gate {
    hosts: HashMap<String, Slot>,
    order: VecDeque<String>,
    bodies: HashMap<String, Entry>,
}

fn gate() -> &'static Mutex<Gate> {
    static GATE: std::sync::OnceLock<Mutex<Gate>> = std::sync::OnceLock::new();
    GATE.get_or_init(|| {
        Mutex::new(Gate {
            hosts: HashMap::new(),
            order: VecDeque::new(),
            bodies: HashMap::new(),
        })
    })
}

fn host_of(url: &str) -> &str {
    let rest = url.split("://").nth(1).unwrap_or(url);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.split('@').next_back().unwrap_or(host)
}

/// Minimum gap between calls to one host, and how long a successful GET may be reused.
fn policy(host: &str) -> (Duration, Duration) {
    let host = host.to_ascii_lowercase();
    if host.contains("nominatim")
        || host.contains("photon")
        || host.contains("overpass")
        || host.contains("musicbrainz")
        || host.contains("coverartarchive")
    {
        (Duration::from_millis(1100), Duration::from_secs(15 * 60))
    } else if host.contains("languagetool") {
        (Duration::from_millis(1200), Duration::from_secs(120))
    } else if host.contains("arxiv") {
        (Duration::from_secs(1), Duration::from_secs(10 * 60))
    } else {
        (Duration::from_millis(200), Duration::from_secs(90))
    }
}

fn reserve(gate: &mut Gate, host: &str, min_interval: Duration, now: Instant) -> Duration {
    if gate.hosts.len() > 64 {
        gate.hosts
            .retain(|_, slot| slot.next_at + Duration::from_secs(600) > now);
    }
    let slot = gate
        .hosts
        .entry(host.to_string())
        .or_insert(Slot { next_at: now });
    let wait = slot.next_at.saturating_duration_since(now);
    let start = if slot.next_at > now { slot.next_at } else { now };
    slot.next_at = start + min_interval;
    wait
}

/// Block until this host's usage policy allows another call.
pub fn pace(url: &str) {
    let host = host_of(url).to_string();
    let (interval, _) = policy(&host);
    let wait = {
        let Ok(mut guard) = gate().lock() else {
            return;
        };
        reserve(&mut guard, &host, interval, Instant::now())
    };
    if !wait.is_zero() {
        std::thread::sleep(wait);
    }
}

fn recall(url: &str) -> Option<String> {
    let Ok(mut guard) = gate().lock() else {
        return None;
    };
    let now = Instant::now();
    let fresh = guard
        .bodies
        .get(url)
        .is_some_and(|entry| entry.expires_at > now);
    if !fresh {
        if guard.bodies.remove(url).is_some() {
            guard.order.retain(|key| key != url);
        }
        return None;
    }
    guard.bodies.get(url).map(|entry| entry.body.clone())
}

fn remember(url: &str, body: &str) {
    if body.len() > CACHE_BODY_MAX {
        return;
    }
    let Ok(mut guard) = gate().lock() else {
        return;
    };
    let ttl = policy(host_of(url)).1;
    if guard.bodies.contains_key(url) {
        guard.order.retain(|key| key != url);
    }
    guard.order.push_back(url.to_string());
    guard.bodies.insert(
        url.to_string(),
        Entry {
            body: body.to_string(),
            expires_at: Instant::now() + ttl,
        },
    );
    while guard.order.len() > CACHE_MAX {
        if let Some(old) = guard.order.pop_front() {
            guard.bodies.remove(&old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_and_strict_policy() {
        assert_eq!(
            host_of("https://nominatim.openstreetmap.org/search?q=a"),
            "nominatim.openstreetmap.org"
        );
        let (gap, ttl) = policy("nominatim.openstreetmap.org");
        assert!(gap >= Duration::from_secs(1));
        assert!(ttl >= Duration::from_secs(60));
        let (gap, _) = policy("api.open-meteo.com");
        assert!(gap < Duration::from_millis(500));
    }

    #[test]
    fn second_call_to_a_strict_host_must_wait() {
        let mut gate = Gate {
            hosts: HashMap::new(),
            order: VecDeque::new(),
            bodies: HashMap::new(),
        };
        let now = Instant::now();
        let first = reserve(
            &mut gate,
            "nominatim.openstreetmap.org",
            Duration::from_secs(1),
            now,
        );
        let second = reserve(
            &mut gate,
            "nominatim.openstreetmap.org",
            Duration::from_secs(1),
            now,
        );
        assert!(first.is_zero());
        assert!(second >= Duration::from_secs(1));
        let other = reserve(&mut gate, "api.open-meteo.com", Duration::from_millis(200), now);
        assert!(other.is_zero());
    }

    #[test]
    fn remember_then_recall_and_skip_oversized() {
        let url = "https://example.test/cache-probe";
        remember(url, "{\"ok\":true}");
        assert_eq!(recall(url).as_deref(), Some("{\"ok\":true}"));
        let huge = "x".repeat(CACHE_BODY_MAX + 1);
        remember(url, &huge);
        assert_eq!(recall(url).as_deref(), Some("{\"ok\":true}"));
    }
}

