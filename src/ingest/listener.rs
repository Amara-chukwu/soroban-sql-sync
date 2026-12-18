use crate::config::Config;
use crate::ingest::decoder::XdrDecoder;
use crate::metrics::METRICS;
use crate::storage::{EventRepository, SyncCheckpoint};
use crate::types::{DecodedEvent, RawEvent};
use anyhow::Result;
use async_trait::async_trait;
use sqlx::PgPool;
use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use stellar_rpc_client::{Client, Event, EventStart, EventType, GetEventsResponse};
use tokio::time::{sleep, Instant};
use tracing::{error, info, warn};

const DEFAULT_POLL_INTERVAL_MS: u64 = 5_000;
const DEFAULT_BASE_BACKOFF_MS: u64 = 1_000;
const DEFAULT_MAX_BACKOFF_MS: u64 = 30_000;
const DEFAULT_BATCH_LIMIT: usize = 100;

/// The ledgers a Soroban RPC currently serves events for, inclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionWindow {
    pub oldest: u32,
    pub latest: u32,
}

/// The two RPC calls the listener makes. A trait so tests can stand in for the
/// RPC; [`Client`] is the real implementation.
#[async_trait]
pub trait EventSource: Send + Sync {
    /// The oldest and latest ledgers the RPC serves events for (`getHealth`).
    async fn retention_window(&self) -> Result<RetentionWindow>;

    /// One `getEvents` page of contract events for `contract_ids`.
    async fn events(
        &self,
        start: EventStart,
        contract_ids: &[String],
        limit: usize,
    ) -> Result<GetEventsResponse>;
}

#[async_trait]
impl EventSource for Client {
    async fn retention_window(&self) -> Result<RetentionWindow> {
        let health = self.get_health().await?;
        Ok(RetentionWindow {
            oldest: health.oldest_ledger,
            latest: health.latest_ledger,
        })
    }

    async fn events(
        &self,
        start: EventStart,
        contract_ids: &[String],
        limit: usize,
    ) -> Result<GetEventsResponse> {
        Ok(self
            .get_events(
                start,
                Some(EventType::Contract),
                contract_ids,
                &[],
                Some(limit),
            )
            .await?)
    }
}

/// Where a `getEvents` request starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartPosition {
    /// Continue right after the position a previous page ended at.
    Cursor(String),
    /// Start at this ledger, inclusive. Only used when there is no usable cursor.
    Ledger(u32),
}

impl From<StartPosition> for EventStart {
    fn from(position: StartPosition) -> Self {
        match position {
            StartPosition::Cursor(cursor) => EventStart::Cursor(cursor),
            StartPosition::Ledger(ledger) => EventStart::Ledger(ledger),
        }
    }
}

/// Ledgers that fell out of the RPC retention window before they were read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SkippedLedgers {
    pub from: u32,
    pub to: u32,
}

/// Picks where to start reading after a (re)start, from the saved checkpoint
/// and the ledgers the RPC still serves.
///
/// - With a cursor whose ledger is still inside the window, continue from the
///   cursor, so a ledger that was only partly read is neither skipped nor read
///   twice.
/// - Without a usable cursor, start at the checkpoint ledger itself rather than
///   the one after it. It may have been read only partly, and events already
///   stored are skipped on insert.
/// - Without a checkpoint, start at the latest ledger.
///
/// A ledger start is always clamped to `[oldest, latest]`; `getEvents` rejects
/// anything outside it. When the checkpoint is older than `oldest`, the
/// ledgers that can no longer be read are returned so the caller can report
/// them.
pub fn resolve_start(
    checkpoint: Option<&SyncCheckpoint>,
    window: RetentionWindow,
) -> (StartPosition, Option<SkippedLedgers>) {
    let Some(checkpoint) = checkpoint else {
        return (StartPosition::Ledger(window.latest), None);
    };

    if let Some(cursor) = &checkpoint.cursor {
        let reached = cursor_ledger(cursor).unwrap_or(checkpoint.last_ledger);
        if (window.oldest..=window.latest).contains(&reached) {
            return (StartPosition::Cursor(cursor.clone()), None);
        }
    }

    let wanted = checkpoint.last_ledger;
    let start = wanted.clamp(window.oldest, window.latest.max(window.oldest));
    let skipped = (wanted < window.oldest).then(|| SkippedLedgers {
        from: wanted,
        to: window.oldest - 1,
    });
    (StartPosition::Ledger(start), skipped)
}

/// The ledger a `getEvents` cursor points into, if it has the format the
/// Soroban RPC uses: `<TOID>-<event index>`, where the TOID's upper 32 bits are
/// the ledger sequence. The format is not a documented guarantee, so callers
/// treat `None` as "unknown" and fall back to other information.
pub fn cursor_ledger(cursor: &str) -> Option<u32> {
    let toid: u64 = cursor.split_once('-')?.0.parse().ok()?;
    u32::try_from(toid >> 32).ok()
}

/// What one poll read.
#[derive(Debug, Default)]
pub struct PollOutcome {
    /// Events from the watched contracts, in RPC order.
    pub events: Vec<RawEvent>,
    /// The page hit the batch limit, so more events are probably waiting and
    /// the next poll should not wait for the poll interval.
    pub page_full: bool,
}

/// The listener's position between polls.
#[derive(Debug, Default)]
pub struct ListenerState {
    checkpoint: Option<SyncCheckpoint>,
    loaded: bool,
    /// Set when the next request may page with the in-memory cursor. Cleared
    /// after a failed poll so the position is checked against the RPC
    /// retention window again before it is reused.
    cursor_trusted: bool,
}

impl ListenerState {
    pub fn checkpoint(&self) -> Option<&SyncCheckpoint> {
        self.checkpoint.as_ref()
    }

    /// Call after a failed poll.
    pub fn distrust_cursor(&mut self) {
        self.cursor_trusted = false;
    }
}

/// Whether the listener is running in this process, shared with `/health`.
#[derive(Debug, Clone, Default)]
pub struct ListenerStatus {
    started_at: Arc<Mutex<Option<Instant>>>,
}

impl ListenerStatus {
    /// How long the listener has been running, or `None` when it is not.
    pub fn running_for(&self) -> Option<Duration> {
        self.started_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .map(|started_at| started_at.elapsed())
    }

    /// Reports the listener as running until the returned guard is dropped,
    /// however the listener ends.
    pub fn mark_running(&self) -> RunningGuard {
        self.set(Some(Instant::now()));
        RunningGuard(self.clone())
    }

    fn set(&self, started_at: Option<Instant>) {
        *self
            .started_at
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = started_at;
    }
}

#[must_use = "the listener is reported as stopped once the guard is dropped"]
pub struct RunningGuard(ListenerStatus);

impl Drop for RunningGuard {
    fn drop(&mut self) {
        self.0.set(None);
    }
}

pub struct EventListener {
    config: Config,
    status: ListenerStatus,
    pool: Option<PgPool>,
    poll_interval: Duration,
    base_backoff_ms: u64,
    max_backoff_ms: u64,
    batch_limit: usize,
}

impl EventListener {
    pub fn new(config: Config) -> Self {
        Self {
            config,
            status: ListenerStatus::default(),
            pool: None,
            poll_interval: Duration::from_millis(DEFAULT_POLL_INTERVAL_MS),
            base_backoff_ms: DEFAULT_BASE_BACKOFF_MS,
            max_backoff_ms: DEFAULT_MAX_BACKOFF_MS,
            batch_limit: DEFAULT_BATCH_LIMIT,
        }
    }

    pub fn with_pool(mut self, pool: PgPool) -> Self {
        self.pool = Some(pool);
        self
    }

    /// Reports whether the listener is running through `status`.
    pub fn with_status(mut self, status: ListenerStatus) -> Self {
        self.status = status;
        self
    }

    pub fn with_poll_interval(mut self, poll_interval: Duration) -> Self {
        self.poll_interval = poll_interval;
        self
    }

    pub fn with_batch_limit(mut self, batch_limit: usize) -> Self {
        self.batch_limit = batch_limit.max(1);
        self
    }

    pub fn backoff_duration(&self, attempt: u32) -> Duration {
        compute_backoff(attempt, self.base_backoff_ms, self.max_backoff_ms)
    }

    pub async fn load_checkpoint(&self) -> Result<Option<SyncCheckpoint>> {
        let Some(pool) = &self.pool else {
            return Ok(None);
        };
        EventRepository::new(pool.clone()).load_checkpoint().await
    }

    pub fn filter_watched_events(&self, events: Vec<Event>) -> Vec<RawEvent> {
        let mut matched = Vec::new();
        for ev in events {
            if !self
                .config
                .contract_ids
                .iter()
                .any(|cid| cid == &ev.contract_id)
            {
                continue;
            }
            let tx_hash = ev.tx_hash.clone().unwrap_or_else(|| ev.id.clone());
            let payload_json = serde_json::json!({
                "id": ev.id,
                "type": ev.event_type,
                "topic": ev.topic,
                "value": ev.value,
            });
            let xdr_payload = payload_json.to_string();

            info!(
                ledger = ev.ledger,
                contract_id = %ev.contract_id,
                tx_hash = %tx_hash,
                event_id = %ev.id,
                topic_count = ev.topic.len(),
                xdr_payload = %xdr_payload,
                "Ingested Soroban contract event"
            );

            matched.push(RawEvent {
                event_id: ev.id,
                ledger_seq: u64::from(ev.ledger),
                ledger_closed_at: ev.ledger_closed_at,
                tx_hash,
                contract_id: ev.contract_id,
                xdr_payload,
            });
        }
        matched
    }

    /// Reads one `getEvents` page and stores it together with the new
    /// checkpoint.
    ///
    /// The first request after a (re)start begins at the position chosen by
    /// [`resolve_start`]. Every later request pages with the cursor the
    /// previous response returned, so a ledger with more events than the
    /// batch limit is read completely and a poll that finds nothing cannot
    /// push the start past the latest ledger.
    pub async fn poll_once<S: EventSource + ?Sized>(
        &self,
        source: &S,
        state: &mut ListenerState,
    ) -> Result<PollOutcome> {
        if !state.loaded {
            state.checkpoint = self.load_checkpoint().await?;
            state.loaded = true;
        }

        let trusted_cursor = state
            .checkpoint
            .as_ref()
            .and_then(|cp| cp.cursor.clone())
            .filter(|_| state.cursor_trusted);
        let start = match trusted_cursor {
            Some(cursor) => StartPosition::Cursor(cursor),
            None => {
                let window = source
                    .retention_window()
                    .await
                    .inspect_err(|_| METRICS.rpc_error())?;
                let (start, skipped) = resolve_start(state.checkpoint.as_ref(), window);
                if let Some(skipped) = skipped {
                    warn!(
                        skipped_from = skipped.from,
                        skipped_to = skipped.to,
                        oldest_ledger = window.oldest,
                        "Checkpoint is older than the RPC retention window; events in ledgers \
                         {}..={} can no longer be read from this RPC and were skipped. \
                         Resuming from ledger {}",
                        skipped.from,
                        skipped.to,
                        window.oldest
                    );
                }
                start
            }
        };

        let response = source
            .events(
                start.clone().into(),
                &self.config.contract_ids,
                self.batch_limit,
            )
            .await
            .inspect_err(|_| METRICS.rpc_error())?;
        METRICS.set_rpc_latest_ledger(u64::from(response.latest_ledger));

        let page_full = response.events.len() >= self.batch_limit;
        let highest_event_ledger = response.events.iter().map(|e| e.ledger).max();
        // The ledger the new cursor points into. On a full page that is the
        // last event's ledger, which may be only partly read; otherwise the
        // RPC has scanned up to it.
        let reached = cursor_ledger(&response.cursor).or(if page_full {
            highest_event_ledger
        } else {
            Some(response.latest_ledger)
        });
        let previous = state.checkpoint.as_ref().map(|cp| cp.last_ledger);
        let start_ledger = match start {
            StartPosition::Ledger(ledger) => Some(ledger),
            StartPosition::Cursor(_) => None,
        };
        let last_ledger = [previous, reached, highest_event_ledger, start_ledger]
            .into_iter()
            .flatten()
            .max()
            .unwrap_or(response.latest_ledger);
        let checkpoint = SyncCheckpoint {
            last_ledger,
            cursor: Some(response.cursor),
        };

        let raw_events = self.filter_watched_events(response.events);
        // The batch and the new checkpoint are written in one transaction. If
        // it fails, the checkpoint stays where it was and the page is fetched
        // again; events already stored are skipped.
        self.store_batch(&raw_events, &checkpoint).await?;
        METRICS.set_indexed_ledger(u64::from(checkpoint.last_ledger));
        state.checkpoint = Some(checkpoint);
        state.cursor_trusted = true;

        Ok(PollOutcome {
            events: raw_events,
            page_full,
        })
    }

    /// Decodes a batch and writes it to PostgreSQL with the checkpoint. Events
    /// that fail to decode are stored as `decode_error` rows rather than
    /// stopping ingestion.
    async fn store_batch(
        &self,
        raw_events: &[RawEvent],
        checkpoint: &SyncCheckpoint,
    ) -> Result<()> {
        let Some(pool) = &self.pool else {
            return Ok(());
        };
        let decoder = XdrDecoder::new();
        let batch: Vec<(RawEvent, DecodedEvent)> = raw_events
            .iter()
            .map(|raw| (raw.clone(), decoder.decode_non_fatal(raw)))
            .collect();
        let stored = EventRepository::new(pool.clone())
            .store_batch(&batch, Some(checkpoint))
            .await?;
        METRICS.add_events_ingested(stored);
        if !batch.is_empty() {
            info!(received = batch.len(), stored, "Stored contract events");
        }
        Ok(())
    }

    /// Polls until `shutdown` completes. Shutdown also interrupts the wait
    /// between polls and the retry backoff.
    pub async fn run(&self, shutdown: impl Future<Output = ()>) -> Result<()> {
        info!(
            rpc_url = %self.config.soroban_rpc_url,
            contracts = ?self.config.contract_ids,
            "EventListener starting for contracts"
        );

        let client = Client::new(&self.config.soroban_rpc_url)?;
        let _running = self.status.mark_running();
        let mut state = ListenerState::default();
        let mut consecutive_failures: u32 = 0;
        tokio::pin!(shutdown);

        loop {
            let delay = tokio::select! {
                _ = &mut shutdown => break,
                poll_res = self.poll_once(&client, &mut state) => match poll_res {
                    Ok(outcome) => {
                        consecutive_failures = 0;
                        if !outcome.events.is_empty() {
                            info!(count = outcome.events.len(), "Processed batch of contract events");
                        }
                        // A full page means the RPC has more right now: read it
                        // without waiting for the poll interval.
                        if outcome.page_full {
                            Duration::ZERO
                        } else {
                            self.poll_interval
                        }
                    }
                    Err(err) => {
                        // Check the position against the retention window
                        // again before reusing it: if the listener could not
                        // reach the RPC for longer than the window, the cursor
                        // is no longer accepted.
                        state.distrust_cursor();
                        consecutive_failures = consecutive_failures.saturating_add(1);
                        let delay = self.backoff_duration(consecutive_failures);
                        warn!(
                            attempt = consecutive_failures,
                            backoff_ms = delay.as_millis() as u64,
                            error = %err,
                            "Transient Soroban RPC poll failure; retrying after backoff"
                        );
                        error!("RPC poll error details: {err:#}");
                        delay
                    }
                },
            };

            tokio::select! {
                _ = &mut shutdown => break,
                _ = sleep(delay) => {}
            }
        }

        info!("EventListener stopped");
        Ok(())
    }
}

pub fn compute_backoff(attempt: u32, base_ms: u64, max_ms: u64) -> Duration {
    let shift = attempt.saturating_sub(1).min(16);
    let factor = 1_u64.checked_shl(shift).unwrap_or(u64::MAX);
    let delay_ms = base_ms.saturating_mul(factor).min(max_ms);
    Duration::from_millis(delay_ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTRACT: &str = "CCONTRACT1";

    /// Event id in the format the Soroban RPC uses: `<TOID>-<event index>`.
    fn event_id(ledger: u32, tx: u64, index: u32) -> String {
        format!(
            "{:019}-{:010}",
            (u64::from(ledger) << 32) | (tx << 12),
            index
        )
    }

    fn event(ledger: u32, tx: u64, index: u32) -> Event {
        Event {
            event_type: "contract".to_string(),
            ledger,
            ledger_closed_at: "2026-04-17T00:00:00Z".to_string(),
            contract_id: CONTRACT.to_string(),
            id: event_id(ledger, tx, index),
            operation_index: Some(0),
            transaction_index: Some(0),
            tx_hash: Some(format!("tx-{ledger}-{tx}")),
            #[allow(deprecated)]
            is_successful_contract_call: Some(true),
            topic: vec!["AAAADwAAAAh0cmFuc2Zlcg==".to_string()],
            value: "AAAAAwAAABk=".to_string(),
        }
    }

    /// `count` events in one ledger, one per transaction.
    fn ledger_events(ledger: u32, count: u64) -> Vec<Event> {
        (1..=count).map(|tx| event(ledger, tx, 0)).collect()
    }

    /// A stand-in for `getEvents` and `getHealth` that follows the Soroban RPC
    /// rules the listener depends on: `startLedger` must be inside
    /// `[oldest, latest]`, a cursor continues strictly after itself, a full
    /// page's cursor is its last event's id, and any other page's cursor points
    /// at the end of the latest ledger.
    struct MockRpc {
        events: Mutex<Vec<Event>>,
        window: Mutex<RetentionWindow>,
        requests: Mutex<Vec<StartPosition>>,
    }

    impl MockRpc {
        fn new(oldest: u32, latest: u32, mut events: Vec<Event>) -> Self {
            events.sort_by(|a, b| a.id.cmp(&b.id));
            Self {
                events: Mutex::new(events),
                window: Mutex::new(RetentionWindow { oldest, latest }),
                requests: Mutex::new(Vec::new()),
            }
        }

        fn requests(&self) -> Vec<StartPosition> {
            self.requests.lock().unwrap().clone()
        }
    }

    #[async_trait]
    impl EventSource for MockRpc {
        async fn retention_window(&self) -> Result<RetentionWindow> {
            Ok(*self.window.lock().unwrap())
        }

        async fn events(
            &self,
            start: EventStart,
            _contract_ids: &[String],
            limit: usize,
        ) -> Result<GetEventsResponse> {
            let window = *self.window.lock().unwrap();
            let all = self.events.lock().unwrap().clone();
            let after: Vec<Event> = match &start {
                EventStart::Ledger(ledger) => {
                    self.requests
                        .lock()
                        .unwrap()
                        .push(StartPosition::Ledger(*ledger));
                    if !(window.oldest..=window.latest).contains(ledger) {
                        anyhow::bail!(
                            "startLedger must be within the ledger range: {} - {}",
                            window.oldest,
                            window.latest
                        );
                    }
                    all.into_iter().filter(|e| e.ledger >= *ledger).collect()
                }
                EventStart::Cursor(cursor) => {
                    self.requests
                        .lock()
                        .unwrap()
                        .push(StartPosition::Cursor(cursor.clone()));
                    all.into_iter().filter(|e| &e.id > cursor).collect()
                }
                EventStart::LedgerRange(_) => unreachable!("the listener never sends a range"),
            };
            let page: Vec<Event> = after
                .into_iter()
                .filter(|e| e.ledger <= window.latest)
                .take(limit)
                .collect();
            let cursor = if page.len() == limit {
                page.last().unwrap().id.clone()
            } else {
                format!(
                    "{:019}-{:010}",
                    (u64::from(window.latest) << 32) | 0xFFFF_FFFF,
                    i32::MAX
                )
            };
            Ok(GetEventsResponse {
                events: page,
                latest_ledger: window.latest,
                latest_ledger_close_time: "0".to_string(),
                oldest_ledger: window.oldest,
                oldest_ledger_close_time: "0".to_string(),
                cursor,
            })
        }
    }

    fn checkpoint(last_ledger: u32, cursor: Option<&str>) -> SyncCheckpoint {
        SyncCheckpoint {
            last_ledger,
            cursor: cursor.map(str::to_string),
        }
    }

    const WINDOW: RetentionWindow = RetentionWindow {
        oldest: 1_000,
        latest: 2_000,
    };

    #[test]
    fn without_a_checkpoint_reading_starts_at_the_latest_ledger() {
        assert_eq!(
            resolve_start(None, WINDOW),
            (StartPosition::Ledger(2_000), None)
        );
    }

    #[test]
    fn a_cursor_inside_the_window_is_reused() {
        let cursor = event_id(1_500, 3, 1);
        assert_eq!(
            resolve_start(Some(&checkpoint(1_500, Some(&cursor))), WINDOW),
            (StartPosition::Cursor(cursor), None)
        );
    }

    #[test]
    fn a_checkpoint_without_a_cursor_rereads_its_own_ledger() {
        // Rows written before the listener paged with cursors have no cursor.
        assert_eq!(
            resolve_start(Some(&checkpoint(1_500, None)), WINDOW),
            (StartPosition::Ledger(1_500), None)
        );
    }

    #[test]
    fn a_checkpoint_older_than_the_window_starts_at_oldest_and_reports_the_gap() {
        let stale_cursor = event_id(400, 1, 0);
        for cp in [checkpoint(400, None), checkpoint(400, Some(&stale_cursor))] {
            assert_eq!(
                resolve_start(Some(&cp), WINDOW),
                (
                    StartPosition::Ledger(1_000),
                    Some(SkippedLedgers { from: 400, to: 999 })
                )
            );
        }
    }

    #[test]
    fn a_checkpoint_past_the_latest_ledger_is_clamped_to_latest() {
        // An RPC that lags behind the one that served the checkpoint.
        assert_eq!(
            resolve_start(Some(&checkpoint(2_500, None)), WINDOW),
            (StartPosition::Ledger(2_000), None)
        );
        let ahead = event_id(2_500, 1, 0);
        assert_eq!(
            resolve_start(Some(&checkpoint(2_500, Some(&ahead))), WINDOW),
            (StartPosition::Ledger(2_000), None)
        );
    }

    #[test]
    fn the_start_ledger_is_always_inside_the_window() {
        for last_ledger in [0, 1, 999, 1_000, 1_001, 1_999, 2_000, 2_001, u32::MAX] {
            let (start, _) = resolve_start(Some(&checkpoint(last_ledger, None)), WINDOW);
            let StartPosition::Ledger(ledger) = start else {
                panic!("no cursor was saved")
            };
            assert!(
                (WINDOW.oldest..=WINDOW.latest).contains(&ledger),
                "{last_ledger} -> {ledger}"
            );
        }
    }

    #[test]
    fn cursor_ledger_reads_the_ledger_out_of_an_rpc_cursor() {
        assert_eq!(cursor_ledger(&event_id(120, 5, 2)), Some(120));
        assert_eq!(cursor_ledger("0000000515396075520-0000000001"), Some(120));
        assert_eq!(cursor_ledger("opaque"), None);
        assert_eq!(cursor_ledger("x-1"), None);
    }

    #[tokio::test]
    async fn a_ledger_with_more_events_than_the_batch_limit_is_read_completely() {
        // 25 events in ledger 1_500, 3 in 1_501; pages of 10.
        let mut events = ledger_events(1_500, 25);
        events.extend(ledger_events(1_501, 3));
        let expected: Vec<String> = events.iter().map(|e| e.id.clone()).collect();
        let rpc = MockRpc::new(WINDOW.oldest, WINDOW.latest, events);
        let listener = EventListener::new(sample_config()).with_batch_limit(10);
        let mut state = ListenerState {
            checkpoint: Some(checkpoint(1_500, None)),
            loaded: true,
            cursor_trusted: false,
        };

        let mut read = Vec::new();
        let mut full_pages = 0;
        for _ in 0..10 {
            let outcome = listener.poll_once(&rpc, &mut state).await.unwrap();
            read.extend(outcome.events.into_iter().map(|e| e.event_id));
            if !outcome.page_full {
                break;
            }
            full_pages += 1;
        }

        assert_eq!(read, expected, "every event once, in order");
        assert_eq!(full_pages, 2);
        let requests = rpc.requests();
        assert_eq!(requests[0], StartPosition::Ledger(1_500));
        assert!(
            requests[1..]
                .iter()
                .all(|r| matches!(r, StartPosition::Cursor(_))),
            "every request after the first pages with the cursor: {requests:?}"
        );
        assert_eq!(state.checkpoint().unwrap().last_ledger, WINDOW.latest);
    }

    /// An RPC that always fails, like an unreachable node.
    struct DownRpc;

    #[async_trait]
    impl EventSource for DownRpc {
        async fn retention_window(&self) -> Result<RetentionWindow> {
            anyhow::bail!("rpc unreachable")
        }

        async fn events(
            &self,
            _start: EventStart,
            _contract_ids: &[String],
            _limit: usize,
        ) -> Result<GetEventsResponse> {
            anyhow::bail!("rpc unreachable")
        }
    }

    #[tokio::test]
    async fn rpc_failures_are_counted() {
        let listener = EventListener::new(sample_config());
        let before = METRICS.rpc_errors();
        let mut state = ListenerState::default();
        assert!(listener.poll_once(&DownRpc, &mut state).await.is_err());
        // other tests poll in parallel, so check the counter moved rather than by how much
        assert!(METRICS.rpc_errors() > before);
    }

    #[tokio::test]
    async fn a_successful_poll_records_the_indexed_and_rpc_ledgers() {
        let rpc = MockRpc::new(WINDOW.oldest, WINDOW.latest, Vec::new());
        let listener = EventListener::new(sample_config());
        let mut state = ListenerState::default();
        listener.poll_once(&rpc, &mut state).await.unwrap();
        let text = METRICS.render();
        assert!(
            text.contains("soroban_sync_latest_indexed_ledger "),
            "{text}"
        );
        assert!(text.contains("soroban_sync_rpc_latest_ledger "), "{text}");
    }

    #[tokio::test]
    async fn a_poll_that_finds_nothing_does_not_leave_the_ledger_range() {
        // No ledger closes between the polls, which used to push startLedger
        // to latest + 1 and fail every following poll.
        let rpc = MockRpc::new(WINDOW.oldest, WINDOW.latest, Vec::new());
        let listener = EventListener::new(sample_config());
        let mut state = ListenerState::default();

        for _ in 0..3 {
            let outcome = listener.poll_once(&rpc, &mut state).await.unwrap();
            assert!(outcome.events.is_empty());
            assert!(!outcome.page_full);
        }
        let requests = rpc.requests();
        assert_eq!(requests[0], StartPosition::Ledger(WINDOW.latest));
        assert!(matches!(requests[1], StartPosition::Cursor(_)));
        assert!(matches!(requests[2], StartPosition::Cursor(_)));
    }

    #[tokio::test]
    async fn a_failed_poll_rechecks_the_retention_window_before_reusing_the_cursor() {
        // The listener read up to ledger 1_200, then could not reach the RPC
        // while the window moved past it.
        let rpc = MockRpc::new(WINDOW.oldest, WINDOW.latest, ledger_events(1_200, 2));
        let listener = EventListener::new(sample_config());
        let mut state = ListenerState {
            checkpoint: Some(checkpoint(1_200, None)),
            loaded: true,
            cursor_trusted: false,
        };
        listener.poll_once(&rpc, &mut state).await.unwrap();

        *rpc.window.lock().unwrap() = RetentionWindow {
            oldest: 2_500,
            latest: 3_000,
        };
        state.distrust_cursor();
        listener.poll_once(&rpc, &mut state).await.unwrap();

        assert_eq!(rpc.requests().last(), Some(&StartPosition::Ledger(2_500)));
    }

    // Database tests are ignored by default. CI runs them against PostgreSQL;
    // locally, set DATABASE_URL and run `cargo test -- --include-ignored`.
    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "needs PostgreSQL: set DATABASE_URL"]
    async fn checkpoint_and_cursor_survive_restart_and_write_no_ledger_rows(pool: PgPool) {
        let first = EventListener::new(sample_config()).with_pool(pool.clone());
        assert_eq!(first.load_checkpoint().await.unwrap(), None);
        let repo = EventRepository::new(pool.clone());
        repo.store_batch(&[], Some(&checkpoint(100, Some("c-100"))))
            .await
            .unwrap();
        repo.store_batch(&[], Some(&checkpoint(250, Some("c-250"))))
            .await
            .unwrap();

        // A new listener on the same database resumes where the first stopped.
        let restarted = EventListener::new(sample_config()).with_pool(pool.clone());
        assert_eq!(
            restarted.load_checkpoint().await.unwrap(),
            Some(checkpoint(250, Some("c-250")))
        );

        let ledger_rows: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM ledgers")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(ledger_rows, 0);
    }

    #[sqlx::test(migrations = "./migrations")]
    #[ignore = "needs PostgreSQL: set DATABASE_URL"]
    async fn restarting_in_the_middle_of_a_ledger_neither_skips_nor_duplicates(pool: PgPool) {
        // 15 events in ledger 1_500, pages of 10: the first listener stops
        // after one page, in the middle of the ledger.
        let rpc = MockRpc::new(WINDOW.oldest, WINDOW.latest, ledger_events(1_500, 15));
        let repo = EventRepository::new(pool.clone());
        repo.store_batch(&[], Some(&checkpoint(1_500, None)))
            .await
            .unwrap();

        let first = EventListener::new(sample_config())
            .with_pool(pool.clone())
            .with_batch_limit(10);
        let mut first_state = ListenerState::default();
        let page = first.poll_once(&rpc, &mut first_state).await.unwrap();
        assert_eq!(page.events.len(), 10);
        assert!(page.page_full);
        let saved = repo.load_checkpoint().await.unwrap().unwrap();
        assert_eq!(
            saved.cursor.as_deref(),
            Some(event_id(1_500, 10, 0).as_str())
        );
        drop(first);

        let restarted = EventListener::new(sample_config())
            .with_pool(pool.clone())
            .with_batch_limit(10);
        let mut state = ListenerState::default();
        let rest = restarted.poll_once(&rpc, &mut state).await.unwrap();

        // The restarted listener continues from the saved cursor and reads only
        // the five events the first one had not reached.
        assert_eq!(
            rpc.requests().last(),
            Some(&StartPosition::Cursor(event_id(1_500, 10, 0)))
        );
        let ids: Vec<String> = rest.events.iter().map(|e| e.event_id.clone()).collect();
        let expected: Vec<String> = (11..=15).map(|tx| event_id(1_500, tx, 0)).collect();
        assert_eq!(ids, expected);

        let stored: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM contract_events")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(stored, 15);
    }

    #[tokio::test]
    async fn status_is_running_only_while_the_listener_runs() {
        let status = ListenerStatus::default();
        assert_eq!(status.running_for(), None);

        let listener = EventListener::new(sample_config()).with_status(status.clone());
        let seen = status.clone();
        listener
            .run(async move { assert!(seen.running_for().is_some()) })
            .await
            .unwrap();
        assert_eq!(status.running_for(), None);
    }

    fn sample_config() -> Config {
        Config {
            database_url: "postgres://localhost/soroban_sql_sync_test".to_string(),
            soroban_rpc_url: "https://soroban-testnet.stellar.org:443".to_string(),
            contract_ids: vec!["CCONTRACT1".to_string(), "CCONTRACT2".to_string()],
            api_addr: "127.0.0.1:3000".parse().unwrap(),
            galexie_dir: None,
            cors_allowed_origins: vec![],
        }
    }

    #[test]
    fn test_exponential_backoff_caps_at_max() {
        let listener = EventListener::new(sample_config());
        assert_eq!(listener.backoff_duration(1), Duration::from_millis(1_000));
        assert_eq!(listener.backoff_duration(2), Duration::from_millis(2_000));
        assert_eq!(listener.backoff_duration(3), Duration::from_millis(4_000));
        assert_eq!(listener.backoff_duration(10), Duration::from_millis(30_000));
    }

    #[test]
    fn test_filter_watched_events_matches_configured_contracts() {
        let listener = EventListener::new(sample_config());
        let events = vec![
            Event {
                event_type: "contract".to_string(),
                ledger: 120,
                ledger_closed_at: "2026-04-17T00:00:00Z".to_string(),
                contract_id: "CCONTRACT1".to_string(),
                id: "000120-0001".to_string(),
                operation_index: Some(0),
                transaction_index: Some(0),
                tx_hash: Some("txhash120".to_string()),
                #[allow(deprecated)]
                is_successful_contract_call: Some(true),
                topic: vec!["AAAADwAAAAh0cmFuc2Zlcg==".to_string()],
                value: "AAAAAwAAABk=".to_string(),
            },
            Event {
                event_type: "contract".to_string(),
                ledger: 121,
                ledger_closed_at: "2026-04-17T00:00:05Z".to_string(),
                contract_id: "CUNWATCHED".to_string(),
                id: "000121-0001".to_string(),
                operation_index: Some(0),
                transaction_index: Some(0),
                tx_hash: Some("txhash121".to_string()),
                #[allow(deprecated)]
                is_successful_contract_call: Some(true),
                topic: vec![],
                value: "AAAAAwAAABk=".to_string(),
            },
        ];

        let filtered = listener.filter_watched_events(events);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].contract_id, "CCONTRACT1");
        assert_eq!(filtered[0].ledger_seq, 120);
        assert_eq!(filtered[0].tx_hash, "txhash120");
        assert!(filtered[0].xdr_payload.contains("AAAADwAAAAh0cmFuc2Zlcg=="));
    }
}
