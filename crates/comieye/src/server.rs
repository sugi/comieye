use std::sync::{Arc, RwLock};

use axum::{
    Router,
    http::{HeaderValue, StatusCode, Uri, header},
    middleware,
    response::{IntoResponse, Response},
};
use rust_embed::RustEmbed;

use comieye_core::{
    db::Db,
    places::Places,
    settings::{BookSettings, Settings},
};

use crate::{
    api,
    books::Books,
    caller::{self, Access},
    jobs::{self, Job},
};

pub struct AppState {
    pub access: Access,
    pub places: Places,
    settings: RwLock<Arc<Settings>>,
    pub db: Arc<Db>,
    pub thumbs: Arc<Db>,
    pub books: Books,
    pub scan: Arc<Job>,
    pub make_thumbs: Arc<Job>,
}

impl AppState {
    pub fn new(
        places: Places,
        settings: Settings,
        access: Access,
        books: Books,
    ) -> comieye_core::Result<Self> {
        let db = Arc::new(Db::library(&places.data)?);
        let thumbs = Arc::new(Db::thumbs(&places.data)?);
        let make_thumbs = Job::new("thumbs", |_| {});
        let after = make_thumbs.clone();
        // Also when nothing changed, because an earlier run may not have finished.
        let scan = Job::new("scan", move |_| after.request());
        let settings = RwLock::new(Arc::new(settings));
        Ok(Self { access, places, settings, db, thumbs, books, scan, make_thumbs })
    }

    pub fn start_scans(&self) {
        jobs::watch(self.places.settings.clone(), self.scan.clone());
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.settings.read().unwrap().clone()
    }

    /// Replaces the settings with what `f` reads or writes, one caller at a time.
    pub fn change_settings(
        &self,
        f: impl FnOnce() -> comieye_core::Result<Settings>,
    ) -> comieye_core::Result<Arc<Settings>> {
        let mut now = self.settings.write().unwrap();
        *now = Arc::new(f()?);
        Ok(now.clone())
    }

    /// The values that apply to one book.
    pub fn settings_for(&self, id: i64) -> comieye_core::Result<BookSettings> {
        self.settings().for_stored(&self.db.overrides(id)?)
    }
}

pub type Shared = Arc<AppState>;

#[derive(RustEmbed)]
#[folder = "../../ui/dist"]
pub struct Ui;

const CSP: &str = "default-src 'self'; img-src 'self' blob:; object-src 'none'; base-uri 'none'; \
                   form-action 'self'; frame-ancestors 'none'";

async fn ui(uri: Uri) -> Response {
    match uri.path() {
        "/" => file("index.html"),
        p => file(p.trim_start_matches('/')),
    }
}

/// A file of the UI.
pub fn file(path: &str) -> Response {
    let Some(file) = Ui::get(path) else { return StatusCode::NOT_FOUND.into_response() };
    let kind = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    ([(header::CONTENT_TYPE, kind)], file.data).into_response()
}

async fn headers(req: axum::extract::Request, next: middleware::Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    // Other websites cannot show covers from here.
    h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    res
}

pub fn router(state: Shared) -> Router {
    let mut api = api::router();
    if let Access::Web(web) = &state.access {
        api = api.merge(web.router());
    }
    Router::new()
        .nest("/api", api)
        .fallback(ui)
        .layer(middleware::from_fn_with_state(state.clone(), caller::identify))
        .layer(middleware::from_fn(headers))
        .with_state(state)
}
