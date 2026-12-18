//! Process-wide counters and gauges, served by `GET /metrics` in the Prometheus text format.
//!
//! Hand-rolled on atomics so the service needs no metrics crate. The listener and the decoder
//! update [`METRICS`] directly; the API middleware records every request that matches a route.

use std::{
    collections::BTreeMap,
    fmt::Write,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};

/// Upper bounds, in seconds, of the request latency histogram buckets.
const LATENCY_BUCKETS: [f64; 10] = [0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0];

/// The one set of metrics for this process.
pub static METRICS: Metrics = Metrics::new();

#[derive(Default)]
struct Histogram {
    /// Observations at or below the matching bound in [`LATENCY_BUCKETS`] (already cumulative).
    buckets: [u64; LATENCY_BUCKETS.len()],
    count: u64,
    sum: f64,
}

struct Http {
    /// (method, route, status) -> requests. The route is the matched pattern, such as
    /// `/events/{contract_id}`, so the label set stays small.
    requests: BTreeMap<(String, String, u16), u64>,
    latency: BTreeMap<String, Histogram>,
}

pub struct Metrics {
    events_ingested: AtomicU64,
    decode_errors: AtomicU64,
    rpc_errors: AtomicU64,
    /// 0 until the listener has saved a checkpoint.
    indexed_ledger: AtomicU64,
    /// 0 until the RPC has answered.
    rpc_latest_ledger: AtomicU64,
    http: Mutex<Http>,
}

impl Default for Metrics {
    fn default() -> Self {
        Self::new()
    }
}

impl Metrics {
    pub const fn new() -> Self {
        Self {
            events_ingested: AtomicU64::new(0),
            decode_errors: AtomicU64::new(0),
            rpc_errors: AtomicU64::new(0),
            indexed_ledger: AtomicU64::new(0),
            rpc_latest_ledger: AtomicU64::new(0),
            http: Mutex::new(Http {
                requests: BTreeMap::new(),
                latency: BTreeMap::new(),
            }),
        }
    }

    pub fn add_events_ingested(&self, count: u64) {
        self.events_ingested.fetch_add(count, Ordering::Relaxed);
    }

    pub fn decode_error(&self) {
        self.decode_errors.fetch_add(1, Ordering::Relaxed);
    }

    pub fn rpc_error(&self) {
        self.rpc_errors.fetch_add(1, Ordering::Relaxed);
    }

    pub fn set_indexed_ledger(&self, ledger: u64) {
        self.indexed_ledger.store(ledger, Ordering::Relaxed);
    }

    pub fn set_rpc_latest_ledger(&self, ledger: u64) {
        self.rpc_latest_ledger.store(ledger, Ordering::Relaxed);
    }

    pub fn events_ingested(&self) -> u64 {
        self.events_ingested.load(Ordering::Relaxed)
    }

    pub fn decode_errors(&self) -> u64 {
        self.decode_errors.load(Ordering::Relaxed)
    }

    pub fn rpc_errors(&self) -> u64 {
        self.rpc_errors.load(Ordering::Relaxed)
    }

    pub fn observe_request(&self, method: &str, route: &str, status: u16, elapsed: Duration) {
        let seconds = elapsed.as_secs_f64();
        let mut http = self.http.lock().unwrap_or_else(|e| e.into_inner());
        *http
            .requests
            .entry((method.to_string(), route.to_string(), status))
            .or_default() += 1;
        let histogram = http.latency.entry(route.to_string()).or_default();
        for (slot, bound) in histogram.buckets.iter_mut().zip(LATENCY_BUCKETS) {
            if seconds <= bound {
                *slot += 1;
            }
        }
        histogram.count += 1;
        histogram.sum += seconds;
    }

    /// The Prometheus text exposition of every metric. Ledger gauges are left out until a
    /// value is known, so a missing series means "not yet" rather than a lag of zero.
    pub fn render(&self) -> String {
        let mut out = String::new();
        let indexed = self.indexed_ledger.load(Ordering::Relaxed);
        let rpc_latest = self.rpc_latest_ledger.load(Ordering::Relaxed);

        if indexed > 0 {
            gauge(
                &mut out,
                "soroban_sync_latest_indexed_ledger",
                "Latest ledger the listener has indexed.",
                indexed,
            );
        }
        if rpc_latest > 0 {
            gauge(
                &mut out,
                "soroban_sync_rpc_latest_ledger",
                "Latest ledger reported by the Soroban RPC.",
                rpc_latest,
            );
        }
        if indexed > 0 && rpc_latest > 0 {
            gauge(
                &mut out,
                "soroban_sync_ingestion_lag_ledgers",
                "Ledgers between the RPC's latest ledger and the latest indexed ledger.",
                rpc_latest.saturating_sub(indexed),
            );
        }
        counter(
            &mut out,
            "soroban_sync_events_ingested_total",
            "Contract events stored.",
            self.events_ingested(),
        );
        counter(
            &mut out,
            "soroban_sync_decode_errors_total",
            "Events whose XDR payload could not be decoded.",
            self.decode_errors(),
        );
        counter(
            &mut out,
            "soroban_sync_rpc_errors_total",
            "Failed Soroban RPC calls.",
            self.rpc_errors(),
        );

        let http = self.http.lock().unwrap_or_else(|e| e.into_inner());
        out.push_str(
            "# HELP soroban_sync_http_requests_total HTTP requests by method, route and status.\n",
        );
        out.push_str("# TYPE soroban_sync_http_requests_total counter\n");
        for ((method, route, status), count) in &http.requests {
            let _ = writeln!(
                out,
                "soroban_sync_http_requests_total{{method=\"{method}\",route=\"{route}\",status=\"{status}\"}} {count}"
            );
        }
        out.push_str(
            "# HELP soroban_sync_http_request_duration_seconds HTTP request latency by route.\n",
        );
        out.push_str("# TYPE soroban_sync_http_request_duration_seconds histogram\n");
        for (route, histogram) in &http.latency {
            let name = "soroban_sync_http_request_duration_seconds";
            for (bound, count) in LATENCY_BUCKETS.iter().zip(histogram.buckets) {
                let _ = writeln!(
                    out,
                    "{name}_bucket{{route=\"{route}\",le=\"{bound}\"}} {count}"
                );
            }
            let _ = writeln!(
                out,
                "{name}_bucket{{route=\"{route}\",le=\"+Inf\"}} {}",
                histogram.count
            );
            let _ = writeln!(out, "{name}_sum{{route=\"{route}\"}} {}", histogram.sum);
            let _ = writeln!(out, "{name}_count{{route=\"{route}\"}} {}", histogram.count);
        }
        out
    }
}

fn gauge(out: &mut String, name: &str, help: &str, value: u64) {
    let _ = writeln!(
        out,
        "# HELP {name} {help}\n# TYPE {name} gauge\n{name} {value}"
    );
}

fn counter(out: &mut String, name: &str, help: &str, value: u64) {
    let _ = writeln!(
        out,
        "# HELP {name} {help}\n# TYPE {name} counter\n{name} {value}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_start_at_zero_and_only_go_up() {
        let m = Metrics::new();
        let text = m.render();
        assert!(text.contains("soroban_sync_events_ingested_total 0\n"));
        assert!(text.contains("soroban_sync_decode_errors_total 0\n"));
        assert!(text.contains("soroban_sync_rpc_errors_total 0\n"));

        m.add_events_ingested(3);
        m.add_events_ingested(2);
        m.decode_error();
        m.rpc_error();
        m.rpc_error();
        let text = m.render();
        assert!(text.contains("soroban_sync_events_ingested_total 5\n"));
        assert!(text.contains("soroban_sync_decode_errors_total 1\n"));
        assert!(text.contains("soroban_sync_rpc_errors_total 2\n"));
    }

    #[test]
    fn ledger_gauges_appear_once_known_and_lag_never_goes_negative() {
        let m = Metrics::new();
        assert!(!m.render().contains("soroban_sync_ingestion_lag_ledgers"));

        m.set_indexed_ledger(990);
        m.set_rpc_latest_ledger(1_000);
        let text = m.render();
        assert!(text.contains("soroban_sync_latest_indexed_ledger 990\n"));
        assert!(text.contains("soroban_sync_rpc_latest_ledger 1000\n"));
        assert!(text.contains("soroban_sync_ingestion_lag_ledgers 10\n"));

        // the listener can briefly be ahead of a lagging RPC node
        m.set_indexed_ledger(1_005);
        assert!(m
            .render()
            .contains("soroban_sync_ingestion_lag_ledgers 0\n"));
    }

    #[test]
    fn requests_are_counted_and_timed_per_route() {
        let m = Metrics::new();
        m.observe_request("GET", "/health", 200, Duration::from_millis(3));
        m.observe_request("GET", "/health", 200, Duration::from_millis(30));
        m.observe_request("GET", "/events/{contract_id}", 400, Duration::from_secs(10));

        let text = m.render();
        assert!(text.contains(
            "soroban_sync_http_requests_total{method=\"GET\",route=\"/health\",status=\"200\"} 2\n"
        ));
        assert!(text.contains(
            "soroban_sync_http_requests_total{method=\"GET\",route=\"/events/{contract_id}\",status=\"400\"} 1\n"
        ));
        // 3 ms is in every bucket, 30 ms only from 0.05 up
        assert!(text.contains("duration_seconds_bucket{route=\"/health\",le=\"0.005\"} 1\n"));
        assert!(text.contains("duration_seconds_bucket{route=\"/health\",le=\"0.025\"} 1\n"));
        assert!(text.contains("duration_seconds_bucket{route=\"/health\",le=\"0.05\"} 2\n"));
        assert!(text.contains("duration_seconds_bucket{route=\"/health\",le=\"+Inf\"} 2\n"));
        assert!(text.contains("duration_seconds_count{route=\"/health\"} 2\n"));
        // slower than every bucket: only +Inf counts it
        assert!(
            text.contains("duration_seconds_bucket{route=\"/events/{contract_id}\",le=\"5\"} 0\n")
        );
        assert!(text
            .contains("duration_seconds_bucket{route=\"/events/{contract_id}\",le=\"+Inf\"} 1\n"));
    }
}
