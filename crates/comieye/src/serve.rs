//! `comieye serve`: the library and the reader for web browsers.

use std::{
    io::IsTerminal,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    os::fd::{FromRawFd, OwnedFd},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, ensure};
use axum::{
    Router,
    body::{Body, HttpBody},
    extract::Request,
    http::{Method, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
};
use comieye_core::{db::Db, places::Places, settings::Settings};
use futures_util::{StreamExt, stream};
use qrcode::{EcLevel, QrCode, render::unicode::Dense1x2};
use tokio::signal::unix::{SignalKind, signal};

use crate::{
    auth::{self, Auth},
    books::Books,
    caller::{Access, Caller},
    scan,
    server::{self, AppState, Shared},
};

#[derive(clap::Args)]
pub struct Args {
    /// Address and port, instead of the one in the settings file. 0.0.0.0:8424 is reachable for other devices.
    #[arg(long)]
    address: Option<SocketAddr>,
    /// Instead of `idle_exit_minutes`, for tests.
    #[arg(long, hide = true)]
    idle_exit_seconds: Option<u64>,
}

/// Everything that is served without a login, besides the login page itself.
const PUBLIC: [&str; 3] = ["/api/login", "/login/login.css", "/login/login.js"];

const NEEDS_PASSWORD: &str = "That needs a password.\n\
    Set one with this command, then start comieye again:\n\n    comieye password\n";

/// The time given to running requests at the end.
const LAST_REQUESTS: Duration = Duration::from_secs(5);

pub fn run(args: Args) -> Result<()> {
    let places = Places::from_env();
    let settings = Settings::load(&places.settings)?;
    let listener = match from_systemd()? {
        Some(l) => l,
        None => {
            let address = args.address.unwrap_or(settings.web.address);
            TcpListener::bind(address).with_context(|| format!("cannot listen on {address}"))?
        }
    };
    let idle_exit = args.idle_exit_seconds.unwrap_or(settings.web.idle_exit_minutes as u64 * 60);
    let address = listener.local_addr().context("the socket must be a TCP socket")?;
    let state = state(places, settings, address.ip())?;
    let shown = SocketAddr::new(shown(address.ip()), address.port());
    let url = format!("http://{shown}/");
    println!("comieye is at {url}");
    if !shown.ip().is_loopback() && std::io::stdout().is_terminal() {
        println!("{}", qr_code(&url)?);
    }
    if !address.ip().to_canonical().is_loopback() {
        eprintln!("The connection is not encrypted. Others in the same network could read the password.");
        eprintln!("Use it only in a network that you trust, or behind an HTTPS proxy.");
    }
    tokio::runtime::Runtime::new()?.block_on(async {
        listener.set_nonblocking(true)?;
        state.start_scans();
        let end = async { tokio::select! { () = idle(&state, Duration::from_secs(idle_exit)) => (), () = told_to_end() => () } };
        serve(tokio::net::TcpListener::from_std(listener)?, state.clone(), end).await
    })
}

pub fn state(places: Places, settings: Settings, ip: IpAddr) -> Result<Shared> {
    let db = Db::web(&places.data)?;
    let only_local = ip.to_canonical().is_loopback();
    if !auth::has_password(&db)? {
        ensure!(only_local, "Other devices can reach comieye at {ip}. {NEEDS_PASSWORD}");
        let names = settings.web.hosts.is_empty();
        ensure!(
            names,
            "`hosts` in the settings file means that other devices can reach comieye. {NEEDS_PASSWORD}"
        );
        eprintln!("No password is set, so every user of this computer can open comieye.");
        eprintln!("To change that, run: comieye password");
    }
    let auth = Auth::new(db, settings.web.hosts.clone(), only_local);
    let web = Web { auth: Arc::new(auth), activity: Arc::default() };
    let books = Books::new(scan::options(&places));
    Ok(Arc::new(AppState::new(places, settings, Access::Web(Arc::new(web)), books)?))
}

/// The socket that systemd opened for this process, as described in sd_listen_fds(3).
fn from_systemd() -> Result<Option<TcpListener>> {
    let number = |name| std::env::var(name).ok().and_then(|v| v.parse::<u32>().ok());
    if number("LISTEN_PID") != Some(std::process::id()) {
        return Ok(None);
    }
    ensure!(number("LISTEN_FDS") == Some(1), "the socket unit must have exactly one ListenStream");
    // SAFETY: systemd opened descriptor 3 for this process, and nothing else here knows about it.
    let socket = unsafe { OwnedFd::from_raw_fd(3) };
    // The copy is closed in child processes. They would otherwise keep the port open.
    Ok(Some(socket.try_clone()?.into()))
}

/// The address to type into a browser. Nothing is sent to find it.
fn shown(ip: IpAddr) -> IpAddr {
    if !ip.is_unspecified() {
        return ip.to_canonical();
    }
    let outside = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| {
        s.connect((Ipv4Addr::new(192, 0, 2, 1), 9))?;
        s.local_addr()
    });
    outside.map_or(Ipv4Addr::LOCALHOST.into(), |a| a.ip())
}

/// Sets black and white itself, because many cameras cannot read a light code on a dark terminal.
fn qr_code(url: &str) -> Result<String> {
    let code = QrCode::with_error_correction_level(url, EcLevel::L).map_err(|e| anyhow!("{e}"))?;
    let text = code.render().dark_color(Dense1x2::Dark).light_color(Dense1x2::Light).build();
    Ok(text.lines().map(|l| format!("\x1b[38;5;16;48;5;231m{l}\x1b[0m\n")).collect())
}

async fn told_to_end() {
    match signal(SignalKind::terminate()) {
        Ok(mut terminate) => tokio::select! { _ = terminate.recv() => (), _ = tokio::signal::ctrl_c() => () },
        Err(_) => drop(tokio::signal::ctrl_c().await),
    }
}

pub async fn serve(
    listener: tokio::net::TcpListener,
    state: Shared,
    end: impl Future<Output = ()>,
) -> Result<()> {
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let app = server::router(state).into_make_service_with_connect_info::<SocketAddr>();
    let server = axum::serve(listener, app).with_graceful_shutdown(async { drop(stopped.await) });
    let mut server = tokio::spawn(server.into_future());
    tokio::select! {
        ended = &mut server => return Ok(ended??),
        () = end => drop(stop),
    }
    // A browser that stopped reading would otherwise keep the program running.
    let _ = tokio::time::timeout(LAST_REQUESTS, server).await;
    Ok(())
}

/// Waits until nobody has used the program for a while.
pub async fn idle(state: &Shared, limit: Duration) {
    let Access::Web(web) = &state.access else { return std::future::pending().await };
    loop {
        if state.scan.status().running || state.make_thumbs.status().running {
            drop(web.activity.begin());
        }
        let quiet = web.activity.quiet();
        let Some(left) = limit.checked_sub(quiet).filter(|l| !l.is_zero()) else { return };
        tokio::time::sleep(left.min(limit / 10).min(Duration::from_secs(10))).await;
    }
}

/// Whether somebody uses the program, and since when nobody does.
struct Activity(Mutex<(usize, Instant)>);

/// Work that a browser waits for.
struct Work(Arc<Activity>);

impl Default for Activity {
    fn default() -> Self {
        Self(Mutex::new((0, Instant::now())))
    }
}

impl Activity {
    fn begin(self: &Arc<Self>) -> Work {
        self.0.lock().unwrap().0 += 1;
        Work(self.clone())
    }

    fn quiet(&self) -> Duration {
        let (running, last) = *self.0.lock().unwrap();
        if running > 0 { Duration::ZERO } else { last.elapsed() }
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        let mut a = self.0.0.lock().unwrap();
        *a = (a.0 - 1, Instant::now());
    }
}

pub struct Web {
    auth: Arc<Auth>,
    activity: Arc<Activity>,
}

impl Web {
    pub fn router(&self) -> Router<Shared> {
        auth::router(self.auth.clone())
    }

    pub fn needs_login(&self) -> comieye_core::Result<bool> {
        self.auth.has_password()
    }

    pub async fn identify(&self, mut req: Request, next: Next) -> Response {
        let reads = matches!(*req.method(), Method::GET | Method::HEAD);
        if let Err(why) = self.auth.check_address(req.headers(), !reads) {
            return (StatusCode::FORBIDDEN, why).into_response();
        }
        let path = req.uri().path();
        if PUBLIC.contains(&path) {
            return next.run(req).await;
        }
        match self.auth.is_logged_in(req.headers()).await {
            Ok(true) => {}
            Ok(false) if path == "/" => {
                return (StatusCode::UNAUTHORIZED, server::file("login/login.html")).into_response();
            }
            Ok(false) => return StatusCode::UNAUTHORIZED.into_response(),
            Err(e) => return e.into_response(),
        }
        // An open tab asks for this every few seconds, also when nobody looks at it.
        let is_used = !(reads && path == "/api/scan");
        req.extensions_mut().insert(Caller::Web);
        if !is_used {
            return next.run(req).await;
        }
        let work = self.activity.begin();
        let answer = next.run(req).await;
        drop(work);
        let activity = self.activity.clone();
        answer.map(|body| match body.size_hint().exact() {
            Some(_) => body,
            None => {
                let (mut parts, mut work) = (body.into_data_stream(), None);
                // A browser that stopped reading does not ask for the next part, so nothing counts then.
                Body::from_stream(stream::poll_fn(move |cx| {
                    work.get_or_insert_with(|| activity.begin());
                    let part = parts.poll_next_unpin(cx);
                    if part.is_ready() {
                        work = None;
                    }
                    part
                }))
            }
        })
    }
}

#[cfg(test)]
mod tests;
