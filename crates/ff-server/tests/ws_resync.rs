//! Invariant test for the WebSocket resync algorithm.
//!
//! Mirrors the pattern used by `runs::spawn_relay` (produce: persist → broadcast)
//! and `api::handle_ws` (consume: subscribe → snapshot cutoff → DB replay →
//! live loop with seq dedup). Asserts exactly-once delivery under concurrent
//! inserts — the race I failed to catch by hand and that showed duplicate
//! events in the UI until we introduced sequence-ID based dedup.
//!
//! Keep this test aligned with the real code in `api.rs` / `runs.rs` — if
//! those change, update here too. The earlier version of the production
//! logic would FAIL this test.

use sqlx::{sqlite::SqliteConnectOptions, SqlitePool};
use std::{collections::HashSet, str::FromStr, sync::Arc, time::Duration};
use tokio::sync::broadcast;

type EventEnvelope = (i64, String);

const EVENT_COUNT: usize = 200;

async fn make_db() -> SqlitePool {
    let opts = SqliteConnectOptions::from_str("sqlite::memory:")
        .unwrap()
        .create_if_missing(true);
    let pool = SqlitePool::connect_with(opts).await.unwrap();
    sqlx::query(
        "CREATE TABLE run_events (
            id        INTEGER PRIMARY KEY AUTOINCREMENT,
            run_id    TEXT NOT NULL,
            payload   TEXT NOT NULL
        )",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool
}

/// Producer: insert into run_events (gets rowid), then broadcast (rowid, payload).
/// This is the relay pattern from `runs::spawn_relay`.
async fn producer(
    db: SqlitePool,
    bcast: broadcast::Sender<EventEnvelope>,
    run_id: String,
    n: usize,
) {
    for i in 0..n {
        let payload = format!("event-{i}");
        let res = sqlx::query("INSERT INTO run_events (run_id, payload) VALUES (?, ?)")
            .bind(&run_id)
            .bind(&payload)
            .execute(&db)
            .await
            .unwrap();
        let seq = res.last_insert_rowid();
        let _ = bcast.send((seq, payload));
        tokio::task::yield_now().await;
    }
}

/// Subscriber: mirrors `api::handle_ws`.
///
///   1. subscribe to broadcast FIRST
///   2. snapshot `MAX(id)` as cutoff
///   3. replay `id <= cutoff` from DB (with seq) — sets `last_seen`
///   4. live loop — skip envelopes with seq <= last_seen, collect the rest
///
/// Returns the ordered list of payloads it observed.
async fn subscribe_and_collect(
    db: SqlitePool,
    bcast: broadcast::Sender<EventEnvelope>,
    run_id: String,
    expected_count: usize,
) -> Vec<String> {
    let mut rx = bcast.subscribe();

    let cutoff: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM run_events WHERE run_id = ?")
            .bind(&run_id)
            .fetch_one(&db)
            .await
            .unwrap();

    let past: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, payload FROM run_events WHERE run_id = ? AND id <= ? ORDER BY id ASC",
    )
    .bind(&run_id)
    .bind(cutoff)
    .fetch_all(&db)
    .await
    .unwrap();

    let mut received = Vec::new();
    let mut last_seen: i64 = 0;
    for (id, payload) in past {
        received.push(payload);
        last_seen = id;
    }

    // Now drain the broadcast until we hit the expected total, deduping by seq.
    while received.len() < expected_count {
        match tokio::time::timeout(Duration::from_secs(5), rx.recv()).await {
            Ok(Ok((seq, payload))) => {
                if seq <= last_seen {
                    continue; // duplicate of replay
                }
                last_seen = seq;
                received.push(payload);
            }
            Ok(Err(broadcast::error::RecvError::Lagged(_))) => continue,
            Ok(Err(broadcast::error::RecvError::Closed)) => break,
            Err(_) => break, // overall timeout
        }
    }
    received
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn subscriber_sees_each_event_exactly_once_under_concurrent_inserts() {
    let db = make_db().await;
    let run_id = "test-run".to_string();

    // Broadcast must be big enough to not drop events; matches production (1024).
    let (bcast, _keepalive) = broadcast::channel::<EventEnvelope>(1024);

    // Start the producer.
    let prod_handle = tokio::spawn(producer(
        db.clone(),
        bcast.clone(),
        run_id.clone(),
        EVENT_COUNT,
    ));

    // Give the producer a head start so the subscriber joins mid-stream —
    // this is the race condition we're testing.
    tokio::time::sleep(Duration::from_millis(5)).await;

    let received = subscribe_and_collect(db, bcast, run_id, EVENT_COUNT).await;
    prod_handle.await.unwrap();

    // (a) Total count matches — no lost events.
    assert_eq!(
        received.len(),
        EVENT_COUNT,
        "expected exactly {EVENT_COUNT} events, got {}",
        received.len()
    );

    // (b) No duplicates.
    let unique: HashSet<&String> = received.iter().collect();
    assert_eq!(
        unique.len(),
        received.len(),
        "found {} duplicates among {} received events",
        received.len() - unique.len(),
        received.len()
    );

    // (c) Every expected payload is present.
    for i in 0..EVENT_COUNT {
        let expected = format!("event-{i}");
        assert!(
            unique.contains(&expected),
            "missing expected payload {expected}"
        );
    }
}

#[tokio::test]
async fn late_subscriber_after_producer_finished_replays_everything() {
    // Edge case: subscriber starts AFTER producer has finished. All events
    // are already in the DB; cutoff = MAX(id); live broadcast yields nothing.
    // Subscriber must still observe all events via DB replay.
    let db = make_db().await;
    let run_id = "late".to_string();
    let (bcast, _keepalive) = broadcast::channel::<EventEnvelope>(1024);

    producer(db.clone(), bcast.clone(), run_id.clone(), 50).await;

    // Drop and resubscribe to simulate a fresh subscriber with no shared receiver
    let mut rx = bcast.subscribe();

    // Subscriber handshake
    let cutoff: i64 =
        sqlx::query_scalar("SELECT COALESCE(MAX(id), 0) FROM run_events WHERE run_id = ?")
            .bind(&run_id)
            .fetch_one(&db)
            .await
            .unwrap();
    let past: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, payload FROM run_events WHERE run_id = ? AND id <= ? ORDER BY id ASC",
    )
    .bind(&run_id)
    .bind(cutoff)
    .fetch_all(&db)
    .await
    .unwrap();

    assert_eq!(past.len(), 50);

    // Live loop should receive nothing more within a short timeout.
    let more = tokio::time::timeout(Duration::from_millis(50), rx.recv()).await;
    assert!(
        more.is_err(),
        "late subscriber should not receive anything live; got {more:?}"
    );

    // Suppress unused-variable warnings for `_keepalive` on very fast CI
    drop::<Arc<_>>(Arc::new(()));
}
