//! Who may use `comieye serve`: the password, the browsers that are logged in, and the addresses they use.

use std::{
    collections::HashMap,
    io::{BufRead, IsTerminal},
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};

use anyhow::{Result, ensure};
use argon2::{
    Argon2,
    password_hash::{PasswordHasher, PasswordVerifier, phc::PasswordHash},
};
use axum::{
    Json, Router,
    extract::{ConnectInfo, DefaultBodyLimit, State},
    http::{
        HeaderMap, StatusCode,
        header::{HOST, HeaderName, ORIGIN, RETRY_AFTER, SET_COOKIE},
        uri::Authority,
    },
    response::{AppendHeaders, IntoResponse, Response},
    routing::post,
};
use comieye_core::{
    db::{Db, now},
    places::Places,
};
use serde::Deserialize;

use crate::{
    caller::{cookies, new_token},
    error::{ApiError, ApiResult, blocking},
};

pub const COOKIE_NAME: &str = "comieye-web";
/// Browsers accept this name only over HTTPS. Another name lets one browser use both ways in.
pub const HTTPS_COOKIE_NAME: &str = "__Host-comieye-web";
/// The longest time that browsers keep a cookie. The server decides when a login ends.
const COOKIE_SECONDS: u32 = 400 * 24 * 3600;

const HOUR_MS: i64 = 3_600_000;
/// A browser has to log in again when it was not used for this long.
const LOGIN_ENDS_MS: i64 = 90 * 24 * HOUR_MS;

const SHORTEST_PASSWORD: usize = 8;
const LONGEST_PASSWORD: usize = 1000;

/// `comieye password`
pub fn ask_for_password() -> Result<()> {
    let stdin = std::io::stdin();
    let password = if stdin.is_terminal() {
        let p = rpassword::prompt_password("New password: ")?;
        ensure!(p == rpassword::prompt_password("Once more: ")?, "the two passwords are different");
        p
    } else {
        let mut line = String::new();
        stdin.lock().read_line(&mut line)?;
        line.trim_end_matches(['\r', '\n']).into()
    };
    set_password(&Db::web(&Places::from_env().data)?, &password)?;
    println!("The password is set. Every browser has to log in with it.");
    Ok(())
}

/// Also ends every login.
pub fn set_password(db: &Db, password: &str) -> Result<()> {
    let length = password.chars().count();
    ensure!(length >= SHORTEST_PASSWORD, "the password needs {SHORTEST_PASSWORD} characters or more");
    ensure!(length <= LONGEST_PASSWORD, "the password is longer than {LONGEST_PASSWORD} characters");
    let hash = Argon2::default().hash_password(password.as_bytes()).map_err(|e| anyhow::anyhow!("{e}"))?;
    db.write(|c| {
        c.execute("DELETE FROM sessions", [])?;
        c.execute("INSERT OR REPLACE INTO password VALUES (1, ?1)", [hash.to_string()])?;
        Ok(())
    })?;
    Ok(())
}

pub fn has_password(db: &Db) -> comieye_core::Result<bool> {
    Ok(stored_hash(db)?.is_some())
}

fn stored_hash(db: &Db) -> comieye_core::Result<Option<String>> {
    db.with(|c| Ok(c.query_row("SELECT max(hash) FROM password", [], |r| r.get(0))?))
}

fn is_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

/// Only this is stored, so a copy of the database does not let anybody in.
fn stored_id(id: &str) -> [u8; 32] {
    blake3::hash(id.as_bytes()).into()
}

pub struct Auth {
    db: Arc<Db>,
    hosts: Vec<String>,
    /// Without a password, browsers on this computer are let in.
    only_local: bool,
    /// Locked while a password is compared, so that one comparison at a time uses memory.
    throttle: Arc<tokio::sync::Mutex<Throttle>>,
}

impl Auth {
    pub fn new(db: Db, hosts: Vec<String>, only_local: bool) -> Self {
        Self { db: Arc::new(db), hosts, only_local, throttle: Arc::default() }
    }

    pub fn has_password(&self) -> comieye_core::Result<bool> {
        has_password(&self.db)
    }

    /// Refuses names that somebody else can point at this computer, and other websites.
    pub fn check_address(&self, headers: &HeaderMap, changes_something: bool) -> Result<(), &'static str> {
        let host = host(headers).ok_or("The request does not name its host.")?;
        let is_known = |name: &str| self.hosts.iter().any(|h| h.eq_ignore_ascii_case(name));
        if ip(&host).is_none() && !is_localhost(&host) && !is_known(host.host()) {
            return Err("comieye does not know this name. Use the IP address, \
                        or add the name to `hosts` under [web] in the settings file.");
        }
        if changes_something && origin(headers, &host).is_none() {
            return Err("The request came from another website, or a proxy has changed its Host header.");
        }
        Ok(())
    }

    pub async fn is_logged_in(&self, headers: &HeaderMap) -> ApiResult<bool> {
        let ids = ids(headers);
        let without_password = self.only_local && is_direct(headers);
        let db = self.db.clone();
        blocking(move || {
            if !has_password(&db)? {
                return Ok(without_password);
            }
            for id in ids {
                let get = "SELECT max(used_at) FROM sessions WHERE hash = ?1";
                let used: Option<i64> = db.with(|c| Ok(c.query_row(get, [id], |r| r.get(0))?))?;
                let Some(used) = used.filter(|u| now() - u < LOGIN_ENDS_MS) else { continue };
                if now() - used > HOUR_MS {
                    let set = "UPDATE sessions SET used_at = ?2 WHERE hash = ?1";
                    db.write(|c| Ok(c.execute(set, (id, now()))?))?;
                }
                return Ok(true);
            }
            Ok(false)
        })
        .await
    }

    /// The id for the cookie.
    async fn log_in(&self, client: IpAddr, password: String) -> ApiResult<Result<String, Duration>> {
        let (db, throttle) = (self.db.clone(), self.throttle.clone());
        // A task of its own goes on when the client leaves, so leaving early does not save the client a wait.
        let task = tokio::spawn(async move {
            let mut throttle = throttle.lock_owned().await;
            if let Err(wait) = throttle.admit(client, Instant::now()) {
                return Ok(Err(wait));
            }
            let wrong = || ApiError(StatusCode::FORBIDDEN, "Wrong password.".into());
            let id = blocking(move || {
                let hash = stored_hash(&db)?.filter(|h| is_password(&password, h)).ok_or_else(wrong)?;
                let id = new_token();
                let stored = db.write(|c| {
                    c.execute("DELETE FROM sessions WHERE used_at < ?1", [now() - LOGIN_ENDS_MS])?;
                    // Not when the password was changed in the meantime.
                    let add = "INSERT INTO sessions SELECT ?1, ?2 FROM password WHERE hash = ?3";
                    Ok(c.execute(add, (stored_id(&id), now(), hash))?)
                })?;
                if stored == 1 { Ok(id) } else { Err(wrong()) }
            })
            .await?;
            throttle.succeeded(client);
            Ok(Ok(id))
        });
        task.await.unwrap_or_else(|_| {
            Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, "the login failed inside comieye".into()))
        })
    }

    /// Every login waits until this is dropped, like behind a slow check of a password.
    #[cfg(test)]
    pub fn hold_logins(&self) -> impl Sized + use<> {
        self.throttle.clone().blocking_lock_owned()
    }

    async fn log_out(&self, headers: &HeaderMap) -> ApiResult<()> {
        let (ids, db) = (ids(headers), self.db.clone());
        blocking(move || {
            let remove = "DELETE FROM sessions WHERE hash = ?1";
            Ok(db.write(|c| {
                ids.iter().try_for_each(|id| c.execute(remove, [id]).map(drop).map_err(Into::into))
            })?)
        })
        .await
    }
}

fn ids(headers: &HeaderMap) -> Vec<[u8; 32]> {
    let ids = [COOKIE_NAME, HTTPS_COOKIE_NAME].into_iter().flat_map(|n| cookies(headers, n));
    ids.take(4).map(stored_id).collect()
}

fn host(headers: &HeaderMap) -> Option<Authority> {
    let mut all = headers.get_all(HOST).iter();
    let host = all.next().filter(|_| all.next().is_none())?.to_str().ok()?;
    if host.contains('@') { None } else { host.parse().ok() }
}

fn ip(host: &Authority) -> Option<IpAddr> {
    host.host().trim_start_matches('[').trim_end_matches(']').parse().ok()
}

fn is_localhost(host: &Authority) -> bool {
    host.host().eq_ignore_ascii_case("localhost")
}

/// The scheme that the browser used, when the page that sent the request belongs to this server.
fn origin(headers: &HeaderMap, host: &Authority) -> Option<&'static str> {
    let (scheme, from) = headers.get(ORIGIN)?.to_str().ok()?.split_once("://")?;
    let (scheme, port) = [("http", 80), ("https", 443)].into_iter().find(|s| s.0 == scheme)?;
    let from: Authority = from.parse().ok()?;
    let ports = [&from, host].map(|a| a.port_u16().unwrap_or(port));
    (from.host().eq_ignore_ascii_case(host.host()) && ports[0] == ports[1]).then_some(scheme)
}

const FORWARDED: [HeaderName; 4] = [
    HeaderName::from_static("forwarded"),
    HeaderName::from_static("via"),
    HeaderName::from_static("x-forwarded-for"),
    HeaderName::from_static("x-real-ip"),
];

/// Whether a browser on this computer sent the request, as far as this can be seen, and not a proxy for others.
fn is_direct(headers: &HeaderMap) -> bool {
    let is_local =
        |h: Authority| is_localhost(&h) || ip(&h).is_some_and(|ip| ip.to_canonical().is_loopback());
    host(headers).is_some_and(is_local) && !FORWARDED.iter().any(|h| headers.contains_key(h))
}

/// The address whose wrong passwords are counted together.
fn client(peer: IpAddr, headers: &HeaderMap) -> IpAddr {
    let peer = peer.to_canonical();
    // Only a proxy on this computer is believed. It adds the address of its client at the end.
    let forwarded = headers.get_all("x-forwarded-for").iter().next_back();
    let forwarded =
        forwarded.and_then(|v| v.to_str().ok()?.rsplit(',').next()?.trim().parse::<IpAddr>().ok());
    match forwarded.filter(|_| peer.is_loopback()).map_or(peer, |f| f.to_canonical()) {
        // One customer gets at least this many addresses.
        IpAddr::V6(a) => Ipv6Addr::from_bits(a.to_bits() >> 64 << 64).into(),
        v4 => v4,
    }
}

/// Makes guessing slow. Each client has to wait longer after each wrong password. All clients together also get
/// a limited number of tries, which one client cannot use up because of its own waiting time.
struct Throttle {
    clients: HashMap<IpAddr, Client>,
    left: f64,
    filled: Instant,
}

struct Client {
    tries: u32,
    last: Instant,
}

const TRIES_WITHOUT_WAITING: u32 = 5;
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const FORGOTTEN_AFTER: Duration = Duration::from_secs(3600);
const MOST_CLIENTS: usize = 1000;
const ALL_TRIES: f64 = 30.0;
const NEW_TRIES_PER_SECOND: f64 = 0.5;

impl Default for Throttle {
    fn default() -> Self {
        Self { clients: HashMap::new(), left: ALL_TRIES, filled: Instant::now() }
    }
}

impl Client {
    fn next_try(&self) -> Instant {
        let doubled = self.tries.checked_sub(TRIES_WITHOUT_WAITING).map(|n| 1 << n.min(10));
        self.last + Duration::from_secs(doubled.unwrap_or(0)).min(LONGEST_WAIT)
    }
}

impl Throttle {
    /// Counts the try as a wrong one until `succeeded` is called. An error is the time to wait.
    fn admit(&mut self, client: IpAddr, now: Instant) -> Result<(), Duration> {
        self.clients.retain(|_, c| now.duration_since(c.last) < FORGOTTEN_AFTER);
        if let Some(c) = self.clients.get(&client).filter(|c| c.next_try() > now) {
            return Err(c.next_try() - now);
        }
        let new = now.duration_since(self.filled).as_secs_f64() * NEW_TRIES_PER_SECOND;
        (self.left, self.filled) = ((self.left + new).min(ALL_TRIES), now);
        if self.left < 1.0 {
            return Err(Duration::from_secs_f64((1.0 - self.left) / NEW_TRIES_PER_SECOND));
        }
        self.left -= 1.0;
        if self.clients.len() >= MOST_CLIENTS && !self.clients.contains_key(&client) {
            let oldest = self.clients.iter().min_by_key(|(_, c)| c.last).map(|(ip, _)| *ip);
            oldest.map(|ip| self.clients.remove(&ip));
        }
        let c = self.clients.entry(client).or_insert(Client { tries: 0, last: now });
        (c.tries, c.last) = (c.tries + 1, now);
        Ok(())
    }

    fn succeeded(&mut self, client: IpAddr) {
        self.clients.remove(&client);
        self.left += 1.0;
    }
}

pub fn router<S: Clone + Send + Sync + 'static>(auth: Arc<Auth>) -> Router<S> {
    Router::new()
        .route("/login", post(log_in).layer(DefaultBodyLimit::max(8 << 10)))
        .route("/logout", post(log_out))
        .with_state(auth)
}

#[derive(Deserialize)]
struct Login {
    password: String,
}

async fn log_in(
    State(auth): State<Arc<Auth>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Json(login): Json<Login>,
) -> ApiResult<Response> {
    let id = match auth.log_in(client(peer.ip(), &headers), login.password).await? {
        Ok(id) => id,
        Err(wait) => {
            let seconds = wait.as_secs() + 1;
            let why = format!("Too many wrong passwords. Try again in {seconds} s.");
            let refused = ApiError(StatusCode::TOO_MANY_REQUESTS, why);
            return Ok(([(RETRY_AFTER, seconds.to_string())], refused).into_response());
        }
    };
    let is_https = host(&headers).and_then(|h| origin(&headers, &h)) == Some("https");
    Ok(([(SET_COOKIE, cookie(is_https, &id, COOKIE_SECONDS))], StatusCode::NO_CONTENT).into_response())
}

async fn log_out(State(auth): State<Arc<Auth>>, headers: HeaderMap) -> ApiResult<impl IntoResponse> {
    auth.log_out(&headers).await?;
    let gone = [false, true].map(|https| (SET_COOKIE, cookie(https, "", 0)));
    Ok((StatusCode::NO_CONTENT, AppendHeaders(gone)))
}

fn cookie(is_https: bool, id: &str, seconds: u32) -> String {
    let (name, secure) = if is_https { (HTTPS_COOKIE_NAME, "; Secure") } else { (COOKIE_NAME, "") };
    format!("{name}={id}; Path=/; Max-Age={seconds}; HttpOnly; SameSite=Strict{secure}")
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn ip(text: &str) -> IpAddr {
        text.parse().unwrap()
    }

    #[test]
    fn a_client_that_guesses_gets_slower_and_does_not_hold_up_others() {
        let mut t = Throttle::default();
        let (start, bad) = (t.filled, ip("192.168.1.66"));
        let mut tries = vec![];
        for second in 0..3600 {
            let now = start + Duration::from_secs(second);
            if t.admit(bad, now).is_ok() {
                tries.push(second);
            }
            if second % 60 == 7 {
                let owner = ip(&format!("192.168.1.{}", 100 + second % 7));
                assert_eq!(t.admit(owner, now), Ok(()), "after {second} s");
                t.succeeded(owner);
            }
        }
        assert_eq!(tries[..8], [0, 1, 2, 3, 4, 5, 7, 11]);
        assert!(tries.len() < 75, "{}", tries.len());
        assert!(t.admit(bad, start + Duration::from_secs(3600)).unwrap_err() <= LONGEST_WAIT);
    }

    #[test]
    fn tries_at_the_same_moment_are_limited_like_others() {
        let (mut t, bad) = (Throttle::default(), ip("192.168.1.66"));
        let start = t.filled;
        let mut admitted = |ms| {
            let now = start + Duration::from_millis(ms);
            (0..40).filter(|_| t.admit(bad, now).is_ok()).count()
        };
        let moments = [0, 999, 1000, 2999, 3000, 6999, 7000];
        assert_eq!(moments.map(&mut admitted), [5, 0, 1, 0, 1, 0, 1]);
    }

    #[tokio::test]
    async fn leaving_before_the_answer_does_not_save_a_try() {
        let dir = tempfile::tempdir().unwrap();
        let db = Db::web(dir.path()).unwrap();
        set_password(&db, "correct horse").unwrap();
        let (auth, bad) = (Auth::new(db, vec![], true), ip("192.168.1.66"));
        for _ in 0..3 {
            tokio::select! {
                biased;
                _ = auth.log_in(bad, "wrong horse".into()) => panic!("the answer came first"),
                () = tokio::task::yield_now() => {}
            }
        }
        let mut t = auth.throttle.lock().await;
        let now = Instant::now();
        assert_eq!((0..40).filter(|_| t.admit(bad, now).is_ok()).count(), 2);
    }

    #[test]
    fn many_clients_together_are_slow_too() {
        let mut t = Throttle::default();
        let start = t.filled;
        let admitted = (0..100_000u32).filter(|i| {
            let now = start + Duration::from_millis((i / 100).into()) * 60;
            t.admit(Ipv4Addr::from_bits(0x0a00_0000 + i).into(), now).is_ok()
        });
        let admitted = admitted.count();
        assert!((55..=65).contains(&admitted), "{admitted} in one minute");
        assert!(t.clients.len() <= MOST_CLIENTS);
        // The owner is let in again soon, however long this has been going on.
        assert!(t.admit(ip("192.168.1.7"), start + Duration::from_secs(62)).is_ok());
    }

    #[test]
    fn a_right_password_clears_the_count() {
        let (mut t, me) = (Throttle::default(), ip("192.168.1.7"));
        let now = t.filled;
        for _ in 0..20 {
            for _ in 0..4 {
                t.admit(me, now).unwrap();
            }
            t.succeeded(me);
            t.left = ALL_TRIES;
        }
    }

    #[test]
    fn only_a_proxy_on_this_computer_may_name_the_client() {
        let forwarded = |v: &str| HeaderMap::from_iter([(FORWARDED[2].clone(), v.parse().unwrap())]);
        let named = forwarded("1.1.1.1, 192.168.1.7");
        assert_eq!(client(ip("127.0.0.1"), &named), ip("192.168.1.7"));
        assert_eq!(client(ip("::ffff:127.0.0.1"), &named), ip("192.168.1.7"));
        assert_eq!(client(ip("192.168.1.66"), &named), ip("192.168.1.66"));
        assert_eq!(client(ip("127.0.0.1"), &forwarded("nonsense")), ip("127.0.0.1"));
        assert_eq!(client(ip("fd00::1:2:3:4"), &HeaderMap::new()), client(ip("fd00::9"), &HeaderMap::new()));
        assert_ne!(client(ip("fd00:0:0:1::1"), &HeaderMap::new()), client(ip("fd00::1"), &HeaderMap::new()));
    }
}
