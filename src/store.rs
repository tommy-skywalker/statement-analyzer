//! Persistent analytics + feedback storage (SQLite via rusqlite).
//! Stores one row per successful analysis and one row per feedback submission,
//! and exposes aggregate stats for the admin dashboard.

use rusqlite::{params, Connection};
use serde::Serialize;
use std::sync::Mutex;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS events (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    visitor   TEXT NOT NULL,
    ip_hash   TEXT NOT NULL,
    country   TEXT NOT NULL DEFAULT 'Unknown',
    region    TEXT NOT NULL DEFAULT '',
    city      TEXT NOT NULL DEFAULT '',
    file_kind TEXT NOT NULL DEFAULT '',
    size_bytes INTEGER NOT NULL DEFAULT 0,
    scanned   INTEGER NOT NULL DEFAULT 0,
    matched   INTEGER NOT NULL DEFAULT 0,
    currency  TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_events_visitor ON events(visitor);
CREATE INDEX IF NOT EXISTS idx_events_country ON events(country);
CREATE INDEX IF NOT EXISTS idx_events_ts ON events(ts);

CREATE TABLE IF NOT EXISTS feedback (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    visitor   TEXT NOT NULL DEFAULT '',
    country   TEXT NOT NULL DEFAULT 'Unknown',
    stars     INTEGER NOT NULL DEFAULT 0,
    review    TEXT NOT NULL DEFAULT '',
    would_pay TEXT NOT NULL DEFAULT '',
    price     TEXT NOT NULL DEFAULT ''
);

CREATE TABLE IF NOT EXISTS visits (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    visitor   TEXT NOT NULL DEFAULT '',
    ip_hash   TEXT NOT NULL DEFAULT '',
    country   TEXT NOT NULL DEFAULT 'Unknown',
    region    TEXT NOT NULL DEFAULT '',
    city      TEXT NOT NULL DEFAULT '',
    path      TEXT NOT NULL DEFAULT '',
    referrer  TEXT NOT NULL DEFAULT '',
    device    TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_visits_ts ON visits(ts);
CREATE INDEX IF NOT EXISTS idx_visits_visitor ON visits(visitor);

-- Product actions (Wrapped built, saved, shared, exports). Never holds statement content or search text.
CREATE TABLE IF NOT EXISTS actions (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    visitor   TEXT NOT NULL DEFAULT '',
    kind      TEXT NOT NULL,
    detail    TEXT NOT NULL DEFAULT ''
);
CREATE INDEX IF NOT EXISTS idx_actions_ts ON actions(ts);
"#;

pub struct EventIn {
    pub visitor: String,
    pub ip_hash: String,
    pub country: String,
    pub region: String,
    pub city: String,
    pub file_kind: String,
    pub size_bytes: i64,
    pub scanned: i64,
    pub matched: i64,
    pub currency: String,
}

pub struct VisitIn {
    pub visitor: String,
    pub ip_hash: String,
    pub country: String,
    pub region: String,
    pub city: String,
    pub path: String,
    pub referrer: String,
    pub device: String,
}

pub struct FeedbackIn {
    pub visitor: String,
    pub country: String,
    pub stars: i64,
    pub review: String,
    pub would_pay: String,
    pub price: String,
}

pub struct Store {
    // Separate connections: with WAL, reads (admin dashboard aggregations)
    // never block writes (event/feedback inserts). A slow stats query on the
    // read connection can't stall analytics recording on the write connection.
    write: Mutex<Connection>,
    read: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &str) -> anyhow::Result<Self> {
        if let Some(parent) = std::path::Path::new(path).parent() {
            if !parent.as_os_str().is_empty() {
                let _ = std::fs::create_dir_all(parent);
            }
        }
        let write = Connection::open(path)?;
        write.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL; PRAGMA busy_timeout=5000;")?;
        write.execute_batch(SCHEMA)?;

        let read = Connection::open(path)?;
        read.execute_batch("PRAGMA query_only=ON; PRAGMA busy_timeout=5000;")?;

        Ok(Self { write: Mutex::new(write), read: Mutex::new(read) })
    }

    /// Delete events + visits older than `older_than_days`. Returns rows removed.
    pub fn prune(&self, older_than_days: i64) -> i64 {
        if let Ok(conn) = self.write.lock() {
            let cutoff = now_secs() - older_than_days.max(1) * 86_400;
            let a = conn.execute("DELETE FROM events WHERE ts < ?1", params![cutoff]).unwrap_or(0);
            let b = conn.execute("DELETE FROM visits WHERE ts < ?1", params![cutoff]).unwrap_or(0);
            let c = conn.execute("DELETE FROM actions WHERE ts < ?1", params![cutoff]).unwrap_or(0);
            return (a + b + c) as i64;
        }
        0
    }

    pub fn record_visit(&self, v: &VisitIn) {
        if let Ok(conn) = self.write.lock() {
            let _ = conn.execute(
                "INSERT INTO visits (ts,visitor,ip_hash,country,region,city,path,referrer,device)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![now_secs(), v.visitor, v.ip_hash, v.country, v.region, v.city, v.path, v.referrer, v.device],
            );
        }
    }

    pub fn record_event(&self, e: &EventIn) {
        if let Ok(conn) = self.write.lock() {
            let _ = conn.execute(
                "INSERT INTO events (ts,visitor,ip_hash,country,region,city,file_kind,size_bytes,scanned,matched,currency)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11)",
                params![
                    now_secs(), e.visitor, e.ip_hash, e.country, e.region, e.city,
                    e.file_kind, e.size_bytes, e.scanned, e.matched, e.currency
                ],
            );
        }
    }

    pub fn record_action(&self, visitor: &str, kind: &str, detail: &str) {
        if let Ok(conn) = self.write.lock() {
            let _ = conn.execute(
                "INSERT INTO actions (ts,visitor,kind,detail) VALUES (?1,?2,?3,?4)",
                params![now_secs(), visitor, kind, detail],
            );
        }
    }

    pub fn record_feedback(&self, f: &FeedbackIn) {
        if let Ok(conn) = self.write.lock() {
            let _ = conn.execute(
                "INSERT INTO feedback (ts,visitor,country,stars,review,would_pay,price)
                 VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![now_secs(), f.visitor, f.country, f.stars, f.review, f.would_pay, f.price],
            );
        }
    }

    /// Everything the stats page shows, for the last `days` days (0 = everything kept).
    /// `tz` is the viewer's UTC offset in seconds so days and hours line up with their clock.
    pub fn dashboard(&self, days: i64, tz: i64) -> Dashboard {
        let conn = match self.read.lock() {
            Ok(c) => c,
            Err(_) => return Dashboard::default(),
        };
        let now = now_secs();
        let span = if days > 0 { days * 86_400 } else { 0 };
        let since = if days > 0 { now - span } else { 0 };
        let one = |sql: &str, a: i64, b: i64| -> i64 {
            conn.query_row(sql, params![a, b], |r| r.get::<_, i64>(0)).unwrap_or(0)
        };
        let win = |sql: &str| one(sql, since, now + 1);
        let prev = |sql: &str| if days > 0 { one(sql, since - span, since) } else { 0 };

        const VISITS: &str = "SELECT COUNT(*) FROM visits WHERE ts>=?1 AND ts<?2";
        const VISITORS: &str = "SELECT COUNT(DISTINCT visitor) FROM visits WHERE ts>=?1 AND ts<?2";
        const ANALYSES: &str = "SELECT COUNT(*) FROM events WHERE ts>=?1 AND ts<?2";
        const ANALYZERS: &str = "SELECT COUNT(DISTINCT visitor) FROM events WHERE ts>=?1 AND ts<?2";
        const WRAPS: &str = "SELECT COUNT(*) FROM actions WHERE kind='wrapped_built' AND ts>=?1 AND ts<?2";
        const SAVES: &str = "SELECT COUNT(*) FROM actions WHERE kind IN ('wrapped_save','wrapped_share','export') AND ts>=?1 AND ts<?2";

        let totals = Totals {
            visits: win(VISITS),
            visitors: win(VISITORS),
            app_visitors: win("SELECT COUNT(DISTINCT visitor) FROM visits WHERE path LIKE '/app%' AND ts>=?1 AND ts<?2"),
            analyses: win(ANALYSES),
            analyzers: win(ANALYZERS),
            wraps: win(WRAPS),
            wrap_visitors: win("SELECT COUNT(DISTINCT visitor) FROM actions WHERE kind='wrapped_built' AND ts>=?1 AND ts<?2"),
            saves: win(SAVES),
            savers: win("SELECT COUNT(DISTINCT visitor) FROM actions WHERE kind IN ('wrapped_save','wrapped_share','export') AND ts>=?1 AND ts<?2"),
            exports: win("SELECT COUNT(*) FROM actions WHERE kind='export' AND ts>=?1 AND ts<?2"),
            wrapped_shares: win("SELECT COUNT(*) FROM actions WHERE kind IN ('wrapped_save','wrapped_share') AND ts>=?1 AND ts<?2"),
            bytes: win("SELECT COALESCE(SUM(size_bytes),0) FROM events WHERE ts>=?1 AND ts<?2"),
            scanned: win("SELECT COALESCE(SUM(scanned),0) FROM events WHERE ts>=?1 AND ts<?2"),
            prev_visits: prev(VISITS),
            prev_visitors: prev(VISITORS),
            prev_analyses: prev(ANALYSES),
            prev_analyzers: prev(ANALYZERS),
            prev_wraps: prev(WRAPS),
            prev_saves: prev(SAVES),
            active_now: one(
                "SELECT COUNT(DISTINCT visitor) FROM (SELECT visitor,ts FROM visits UNION ALL SELECT visitor,ts FROM events UNION ALL SELECT visitor,ts FROM actions) WHERE ts>=?1 AND ts<?2",
                now - 15 * 60, now + 1),
        };

        // time series: hourly for a 1-day range, daily otherwise (all time = since the first visit, capped at a year)
        let bucket = if days == 1 { 3600 } else { 86_400 };
        let first = if days > 0 { since } else {
            conn.query_row("SELECT MIN(ts) FROM (SELECT MIN(ts) ts FROM visits UNION ALL SELECT MIN(ts) FROM events)", [], |r| r.get::<_, Option<i64>>(0))
                .ok().flatten().unwrap_or(now).max(now - 365 * 86_400)
        };
        let b0 = (first + tz).div_euclid(bucket);
        let b1 = (now + tz).div_euclid(bucket);
        let n = ((b1 - b0 + 1).max(1)).min(400) as usize;
        let b0 = b1 - n as i64 + 1;
        let mut series: Vec<Point> = (0..n).map(|i| Point { t: (b0 + i as i64) * bucket - tz, visits: 0, visitors: 0, analyses: 0 }).collect();
        let fill = |sql: &str, f: &mut dyn FnMut(usize, i64, i64)| {
            if let Ok(mut st) = conn.prepare(sql) {
                if let Ok(rows) = st.query_map(params![tz, bucket, b0 * bucket - tz], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?))) {
                    for (b, c, v) in rows.flatten() {
                        let i = b - b0;
                        if i >= 0 && (i as usize) < n { f(i as usize, c, v); }
                    }
                }
            }
        };
        fill("SELECT (ts+?1)/?2 b, COUNT(*), COUNT(DISTINCT visitor) FROM visits WHERE ts>=?3 GROUP BY b",
            &mut |i, c, v| { series[i].visits = c; series[i].visitors = v; });
        fill("SELECT (ts+?1)/?2 b, COUNT(*), 0 FROM events WHERE ts>=?3 GROUP BY b",
            &mut |i, c, _| { series[i].analyses = c; });

        let top = |sql: &str| -> Vec<Row> {
            let mut out = Vec::new();
            if let Ok(mut st) = conn.prepare(sql) {
                if let Ok(rows) = st.query_map(params![since], |r| Ok(Row { label: r.get(0)?, count: r.get(1)?, people: r.get(2)? })) {
                    out.extend(rows.flatten());
                }
            }
            out
        };
        let referrers = top("SELECT CASE WHEN referrer='' THEN 'direct' ELSE referrer END l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM visits WHERE ts>=?1 GROUP BY l ORDER BY v DESC, c DESC LIMIT 12");
        let devices = top("SELECT CASE WHEN device='' THEN 'Unknown' ELSE device END l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM visits WHERE ts>=?1 GROUP BY l ORDER BY v DESC LIMIT 8");
        let pages = top("SELECT CASE WHEN path='' THEN '/' ELSE path END l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM visits WHERE ts>=?1 GROUP BY l ORDER BY c DESC LIMIT 8");
        let countries = top("SELECT country l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM visits WHERE ts>=?1 GROUP BY l ORDER BY v DESC, c DESC LIMIT 15");
        let cities = top("SELECT city || CASE WHEN country<>'' THEN ', ' || country ELSE '' END l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM visits WHERE ts>=?1 AND city<>'' GROUP BY l ORDER BY v DESC LIMIT 10");
        let files = top("SELECT CASE WHEN file_kind='' THEN 'Other' ELSE file_kind END l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM events WHERE ts>=?1 GROUP BY l ORDER BY c DESC LIMIT 10");
        let currencies = top("SELECT CASE WHEN currency='' THEN 'Unknown' ELSE currency END l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM events WHERE ts>=?1 GROUP BY l ORDER BY c DESC LIMIT 10");
        let exports = top("SELECT CASE WHEN detail='' THEN kind ELSE detail END l, COUNT(*) c, COUNT(DISTINCT visitor) v FROM actions WHERE kind='export' AND ts>=?1 GROUP BY l ORDER BY c DESC LIMIT 10");

        // one feed of everything that happened, newest first
        let mut feed = Vec::new();
        if let Ok(mut st) = conn.prepare(
            "SELECT ts, 'visit', visitor, path, CASE WHEN referrer='' THEN 'direct' ELSE referrer END, country, city, device FROM visits WHERE ts>=?1
             UNION ALL SELECT ts, 'analysis', visitor, file_kind, matched || ' of ' || scanned, country, city, currency FROM events WHERE ts>=?1
             UNION ALL SELECT ts, kind, visitor, detail, '', '', '', '' FROM actions WHERE ts>=?1
             ORDER BY ts DESC LIMIT 80")
        {
            if let Ok(rows) = st.query_map(params![since], |r| Ok(FeedRow {
                ts: r.get(0)?, kind: r.get(1)?, visitor: short_visitor(&r.get::<_, String>(2)?),
                a: r.get(3)?, b: r.get(4)?, country: r.get(5)?, city: r.get(6)?, extra: r.get(7)?,
            })) { feed.extend(rows.flatten()); }
        }

        // feedback is shown for the whole history
        let all = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap_or(0);
        let avg_stars = conn.query_row("SELECT AVG(stars) FROM feedback WHERE stars > 0", [], |r| r.get::<_, f64>(0)).unwrap_or(0.0);
        let reviews = query_rows(&conn,
            "SELECT ts,country,stars,review,would_pay,price FROM feedback ORDER BY id DESC LIMIT 50",
            |r| Ok(Review { ts: r.get(0)?, country: r.get(1)?, stars: r.get(2)?, review: r.get(3)?, would_pay: r.get(4)?, price: r.get(5)? }));

        Dashboard {
            days, since, now, bucket, totals, series, referrers, devices, pages, countries, cities, files, currencies, exports, feed,
            feedback_count: all("SELECT COUNT(*) FROM feedback WHERE stars > 0"),
            avg_stars: (avg_stars * 100.0).round() / 100.0,
            pay_yes: all("SELECT COUNT(*) FROM feedback WHERE would_pay='yes'"),
            pay_maybe: all("SELECT COUNT(*) FROM feedback WHERE would_pay='maybe'"),
            pay_no: all("SELECT COUNT(*) FROM feedback WHERE would_pay='no'"),
            reviews,
        }
    }
}

fn query_rows<T, F>(conn: &Connection, sql: &str, mapper: F) -> Vec<T>
where
    F: Fn(&rusqlite::Row) -> rusqlite::Result<T>,
{
    let mut out = Vec::new();
    if let Ok(mut stmt) = conn.prepare(sql) {
        if let Ok(rows) = stmt.query_map([], |r| mapper(r)) {
            for row in rows.flatten() {
                out.push(row);
            }
        }
    }
    out
}

fn short_visitor(v: &str) -> String {
    v.chars().take(8).collect()
}

pub fn now_secs() -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

// ----------------------- Serializable stats -----------------------

#[derive(Default, Serialize)]
pub struct Dashboard {
    pub days: i64,
    pub since: i64,
    pub now: i64,
    pub bucket: i64,
    pub totals: Totals,
    pub series: Vec<Point>,
    pub referrers: Vec<Row>,
    pub devices: Vec<Row>,
    pub pages: Vec<Row>,
    pub countries: Vec<Row>,
    pub cities: Vec<Row>,
    pub files: Vec<Row>,
    pub currencies: Vec<Row>,
    pub exports: Vec<Row>,
    pub feed: Vec<FeedRow>,
    pub feedback_count: i64,
    pub avg_stars: f64,
    pub pay_yes: i64,
    pub pay_maybe: i64,
    pub pay_no: i64,
    pub reviews: Vec<Review>,
}

#[derive(Default, Serialize)]
pub struct Totals {
    pub visits: i64,
    pub visitors: i64,
    pub app_visitors: i64,
    pub analyses: i64,
    pub analyzers: i64,
    pub wraps: i64,
    pub wrap_visitors: i64,
    pub saves: i64,
    pub savers: i64,
    pub exports: i64,
    pub wrapped_shares: i64,
    pub bytes: i64,
    pub scanned: i64,
    pub prev_visits: i64,
    pub prev_visitors: i64,
    pub prev_analyses: i64,
    pub prev_analyzers: i64,
    pub prev_wraps: i64,
    pub prev_saves: i64,
    pub active_now: i64,
}

#[derive(Serialize)]
pub struct Point {
    pub t: i64,
    pub visits: i64,
    pub visitors: i64,
    pub analyses: i64,
}

#[derive(Serialize)]
pub struct Row {
    pub label: String,
    pub count: i64,
    pub people: i64,
}

#[derive(Serialize)]
pub struct FeedRow {
    pub ts: i64,
    pub kind: String,
    pub visitor: String,
    pub a: String,
    pub b: String,
    pub country: String,
    pub city: String,
    pub extra: String,
}

#[derive(Serialize)]
pub struct Review {
    pub ts: i64,
    pub country: String,
    pub stars: i64,
    pub review: String,
    pub would_pay: String,
    pub price: String,
}
