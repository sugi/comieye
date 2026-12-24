//! Reading sessions, last positions and statistics.

use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};

use crate::{
    Result,
    db::{Db, now},
};

/// A session in which no page was read is kept from this active time on.
const SHORTEST_MS: i64 = 10_000;
const SESSIONS_PER_BOOK: i64 = 100;
/// No session counts for more. Without a limit, the sum of stored values could leave the range of SQLite.
const LONGEST_MS: i64 = 366 * 24 * 60 * 60 * 1000;

/// What a reader says about its session. All values are totals, so that a repeated report changes nothing and a
/// late one never undoes a newer one.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Report {
    /// By the clock of the server, in milliseconds since 1970.
    pub started_at: i64,
    pub page: usize,
    /// When the reader came to `page`, in milliseconds after the start. Decides which position is the newest.
    pub turned_ms: i64,
    pub pages_read: u32,
    pub active_ms: i64,
    /// The last page was read.
    pub finished: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Session {
    pub started_at: i64,
    pub active_ms: i64,
    pub pages_read: u32,
    pub finished: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct BookHistory {
    /// How many sessions ended with the last page read.
    pub finished: u32,
    /// The newest ones, newest first.
    pub sessions: Vec<Session>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RecentBook {
    pub id: i64,
    pub title: String,
    pub page: usize,
    /// 0 when not known. The scan did not see a book outside the library, and stored page sizes have to do.
    pub pages: usize,
    pub read_at: i64,
    pub finished: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub active_ms: i64,
    pub pages_read: i64,
    pub books_finished: i64,
}

impl Db {
    pub fn record(&self, book: i64, session: i64, r: &Report) -> Result<()> {
        // A clock that is ahead must not make its position the newest for good.
        let now = now();
        let started = r.started_at.clamp(0, now);
        let turned = started.saturating_add(r.turned_ms.max(0)).min(now);
        let active = r.active_ms.clamp(0, LONGEST_MS);
        self.write(|c| {
            c.prepare_cached(
                "INSERT INTO positions (book_id, page, updated_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (book_id) DO UPDATE SET page = ?2, updated_at = ?3 WHERE updated_at <= ?3",
            )?
            .execute(params![book, r.page as i64, turned])?;
            if r.pages_read == 0 && active < SHORTEST_MS {
                return Ok(());
            }
            c.prepare_cached(
                "INSERT INTO sessions (id, book_id, started_at, updated_at, active_ms, pages_read, finished)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (id) DO UPDATE SET updated_at = MAX(updated_at, ?4), active_ms = MAX(active_ms, ?5),
                 pages_read = MAX(pages_read, ?6), finished = MAX(finished, ?7)",
            )?
            .execute(params![session, book, started, turned, active, r.pages_read, r.finished])?;
            c.prepare_cached("UPDATE books SET last_read_at = MAX(IFNULL(last_read_at, 0), ?2) WHERE id = ?1")?
                .execute([book, turned])?;
            Ok(())
        })
    }

    /// Page at which a book with this number of pages goes on. A finished book starts again.
    pub fn resume_page(&self, book: i64, pages: usize) -> Result<usize> {
        let sql = "SELECT page, EXISTS (SELECT 1 FROM sessions WHERE book_id = ?1 AND finished)
                   FROM positions WHERE book_id = ?1";
        let row = self.with(|c| {
            let mut q = c.prepare_cached(sql)?;
            Ok(q.query_row([book], |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, bool>(1)?)))
                .optional()?)
        })?;
        Ok(match row {
            Some((page, finished)) if page + 1 < pages || !finished => page.min(pages.saturating_sub(1)),
            _ => 0,
        })
    }

    pub fn book_history(&self, book: i64) -> Result<BookHistory> {
        self.with(|c| {
            let finished = c
                .prepare_cached("SELECT COUNT(*) FROM sessions WHERE book_id = ?1 AND finished")?
                .query_row([book], |r| r.get(0))?;
            let mut q = c.prepare_cached(
                "SELECT started_at, active_ms, pages_read, finished FROM sessions WHERE book_id = ?1
                 ORDER BY started_at DESC LIMIT ?2",
            )?;
            let session = |r: &Row| {
                Ok(Session {
                    started_at: r.get(0)?,
                    active_ms: r.get(1)?,
                    pages_read: r.get(2)?,
                    finished: r.get(3)?,
                })
            };
            let sessions =
                q.query_map([book, SESSIONS_PER_BOOK], session)?.collect::<rusqlite::Result<_>>()?;
            Ok(BookHistory { finished, sessions })
        })
    }

    /// Newest first, without the books that are missing now.
    pub fn recent_books(&self, limit: usize) -> Result<Vec<RecentBook>> {
        let rows = self.with(|c| {
            let mut q = c.prepare_cached(
                "SELECT b.id, p.page, COALESCE(NULLIF(b.pages, 0), json_array_length(i.sizes), 0), s.read_at, s.finished
                 FROM books b
                 JOIN (SELECT book_id, MAX(updated_at) AS read_at, SUM(finished) AS finished
                       FROM sessions GROUP BY book_id) s ON s.book_id = b.id
                 JOIN positions p ON p.book_id = b.id LEFT JOIN page_info i ON i.book_id = b.id
                 WHERE b.missing_since IS NULL ORDER BY s.read_at DESC LIMIT ?1",
            )?;
            let book = |r: &Row| {
                Ok(RecentBook {
                    id: r.get(0)?,
                    title: String::new(),
                    page: r.get::<_, i64>(1)? as usize,
                    pages: r.get::<_, i64>(2)? as usize,
                    read_at: r.get(3)?,
                    finished: r.get(4)?,
                })
            };
            Ok(q.query_map([limit as i64], book)?.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        rows.into_iter()
            .filter_map(|r| match self.book(r.id) {
                Ok(row) => row.map(|b| Ok(RecentBook { title: b.display_title(), ..r })),
                Err(e) => Some(Err(e)),
            })
            .collect()
    }

    /// Start of the oldest session.
    pub fn first_session(&self) -> Result<Option<i64>> {
        self.with(|c| {
            Ok(c.query_row("SELECT MIN(started_at) FROM sessions WHERE started_at >= 0", [], |r| r.get(0))?)
        })
    }

    /// Totals between each two neighbours in `starts`. A session counts where it started. The caller passes the
    /// limits, because only the browser knows the time zone of the user.
    pub fn totals(&self, starts: &[i64]) -> Result<Vec<Totals>> {
        self.with(|c| {
            let mut q = c.prepare_cached(
                "SELECT IFNULL(SUM(MIN(MAX(active_ms, 0), ?3)), 0), IFNULL(SUM(pages_read), 0),
                 COUNT(DISTINCT CASE WHEN finished THEN book_id END)
                 FROM sessions WHERE started_at >= ?1 AND started_at < ?2",
            )?;
            let totals = |r: &Row| {
                Ok(Totals { active_ms: r.get(0)?, pages_read: r.get(1)?, books_finished: r.get(2)? })
            };
            starts.windows(2).map(|w| Ok(q.query_row([w[0], w[1], LONGEST_MS], totals)?)).collect()
        })
    }
}
