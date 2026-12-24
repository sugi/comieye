use std::sync::Arc;

use axum::{
    Json, Router,
    body::Body,
    extract::{Path, Query, State},
    http::header,
    response::{IntoResponse, Response},
    routing::get,
};
use bytes::Bytes;
use comieye_core::{
    Result,
    book::Book,
    error::Cancel,
    image::{Fit, Pixels, RenderSpec, Rendered, View, render_unit},
    units::{Pairing, Units, units},
};
use futures_util::{Stream, StreamExt, stream};
use serde::{Deserialize, Serialize};

use crate::{
    correction::Correction,
    error::{ApiResult, blocking},
    server::Shared,
};

/// Pages prepared at the same time for one reader.
const PAGES_AT_ONCE: usize = 8;

pub fn router() -> Router<Shared> {
    Router::new().route("/books/{id}/units", get(list)).route("/books/{id}/stream", get(pages))
}

/// Cancels the work of a request when the browser goes away.
struct CancelOnDrop(Cancel);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

#[derive(Deserialize)]
struct ListQuery {
    spread: bool,
    shift: bool,
    /// Number of units the UI already has. The answer waits until there are more.
    #[serde(default)]
    have: usize,
}

#[derive(Serialize)]
struct UnitList {
    units: Vec<Vec<usize>>,
    complete: bool,
}

async fn list(
    State(s): State<Shared>,
    Path(id): Path<i64>,
    Query(q): Query<ListQuery>,
) -> ApiResult<Json<UnitList>> {
    let stop = CancelOnDrop(Cancel::default());
    let cancel = stop.0.clone();
    let pairing = Pairing { spread: q.spread, shift: q.shift };
    let u = blocking(move || Ok(wait_for_units(&*s.books.get(&s.db, id)?, pairing, q.have + 1, &cancel)?))
        .await?;
    Ok(Json(UnitList { units: u.list, complete: u.complete }))
}

/// Waits until `count` units are known, or the whole list.
fn wait_for_units(book: &Book, pairing: Pairing, count: usize, cancel: &Cancel) -> Result<Units> {
    let mut sizes = book.known_sizes();
    loop {
        let u = units(&sizes, book.len(), pairing);
        if u.complete || u.list.len() >= count {
            return Ok(u);
        }
        sizes = book.wait_for_sizes(sizes.len() + 1, cancel)?;
    }
}

#[derive(Clone, Copy, Deserialize)]
pub struct StreamQuery {
    w: u32,
    h: u32,
    fit: Fit,
    upscale: bool,
    rtl: bool,
    spread: bool,
    shift: bool,
    /// First unit to send.
    unit: usize,
    /// Send later units (true) or earlier ones.
    forward: bool,
}

#[derive(Serialize)]
struct FrameHeader {
    unit: usize,
    w: u32,
    h: u32,
    pages: Vec<FramePage>,
}

#[derive(Serialize)]
struct FramePage {
    page: usize,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Header length, header as JSON, image length, image. Lengths are 32 bits, little endian.
fn frame(unit: usize, r: Rendered) -> Vec<u8> {
    let pages = r.pages.into_iter().zip(&r.layout.pages);
    let pages =
        pages.map(|((page, error), p)| FramePage { page, x: p.x, y: p.y, w: p.w, h: p.h, error }).collect();
    let header = FrameHeader { unit, w: r.layout.w, h: r.layout.h, pages };
    let header = serde_json::to_vec(&header).expect("plain values");
    let mut out = Vec::with_capacity(header.len() + r.jpeg.len() + 8);
    for part in [&header, &r.jpeg] {
        out.extend((part.len() as u32).to_le_bytes());
        out.extend(part);
    }
    out
}

/// One unit, or `None` after the last one.
fn prepare(
    book: &Book,
    q: &StreamQuery,
    correction: &Correction,
    unit: usize,
    cancel: &Cancel,
) -> Result<Option<Vec<u8>>> {
    let u = wait_for_units(book, Pairing { spread: q.spread, shift: q.shift }, unit + 1, cancel)?;
    let Some(pages) = u.list.get(unit) else { return Ok(None) };
    let last = pages.last().map_or(0, |p| p + 1);
    let sizes = book.wait_for_sizes(last, cancel)?;
    let view = View { w: q.w.clamp(1, 16384), h: q.h.clamp(1, 16384), fit: q.fit, allow_upscale: q.upscale };
    let spec = RenderSpec { view, rtl: q.rtl, quality: 90 };
    let correct = |_, px: &Pixels| correction.for_page(px);
    render_unit(book, pages, &sizes, &spec, &correct, cancel).map(|r| Some(frame(unit, r)))
}

/// Units in order, a few of them prepared ahead. Dropping the stream stops the work.
fn prepared(
    book: Arc<Book>,
    q: StreamQuery,
    correction: Correction,
) -> impl Stream<Item = std::io::Result<Bytes>> {
    let stop = CancelOnDrop(Cancel::default());
    let cancel = stop.0.clone();
    let order =
        (0..).map_while(move |i| if q.forward { q.unit.checked_add(i) } else { q.unit.checked_sub(i) });
    let cpus = std::thread::available_parallelism().map_or(4, |n| n.get());
    let at_once = (PAGES_AT_ONCE.min(cpus) / if q.spread { 2 } else { 1 }).max(1);
    let correction = Arc::new(correction);
    stream::iter(order)
        .map(move |unit| {
            let (book, correction, cancel) = (book.clone(), correction.clone(), cancel.clone());
            tokio::task::spawn_blocking(move || prepare(&book, &q, &correction, unit, &cancel))
        })
        .buffered(at_once)
        .map(move |r| {
            let _keep = &stop;
            match r {
                Ok(Ok(f)) => Ok(f.map(Bytes::from)),
                Ok(Err(e)) => Err(std::io::Error::other(e)),
                Err(e) => Err(std::io::Error::other(e)),
            }
        })
        .take_while(|r| std::future::ready(!matches!(r, Ok(None))))
        .filter_map(|r| std::future::ready(r.transpose()))
}

async fn pages(
    State(s): State<Shared>,
    Path(id): Path<i64>,
    Query(q): Query<StreamQuery>,
) -> ApiResult<Response> {
    let (book, correction) = blocking(move || {
        let open = s.books.open(&s.db, id)?;
        let correction = Correction::new(s.settings_for(id)?.enhance, &open, &s.db);
        Ok((open.book, correction))
    })
    .await?;
    let body = Body::from_stream(prepared(book, q, correction));
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], body).into_response())
}
