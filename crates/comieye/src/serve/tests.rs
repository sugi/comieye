use std::{io::Read, net::TcpStream, os::unix::fs::PermissionsExt, path::PathBuf};

use comieye_core::{
    Result,
    book::{PageData, PageSize, PageSource},
    error::Cancel,
    image::Pixels,
};
use tempfile::TempDir;

use super::*;
use crate::{
    api, caller,
    server::Ui,
    testing::{Answer, LONG, Server, WINDOW, data, desktop, open_book, wait_until, web},
};

const PASSWORD: &str = "correct horse";

/// Pages that make large images.
struct Noise(Vec<String>);

impl PageSource for Noise {
    fn names(&self) -> &[String] {
        &self.0
    }

    fn read(&self, page: usize, _: (u32, u32), _: &Cancel) -> Result<PageData> {
        let mut v = page as u32 + 1;
        let mut next = || {
            v = v.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (v >> 24) as u8
        };
        let data = (0..1000 * 1500).map(|_| next()).collect();
        Ok(PageData::Pixels(Pixels { w: 1000, h: 1500, channels: 1, data }))
    }

    fn size(&self, _: usize, _: &Cancel) -> Result<PageSize> {
        Ok(PageSize::Pixels { w: 1000, h: 1500 })
    }
}

/// An archive that takes a long time to unpack.
struct Slow(Vec<String>);

impl PageSource for Slow {
    fn names(&self) -> &[String] {
        &self.0
    }

    fn read(&self, _: usize, _: (u32, u32), _: &Cancel) -> Result<PageData> {
        std::thread::sleep(LONG);
        Ok(PageData::Pixels(Pixels { w: 1, h: 1, channels: 1, data: vec![0] }))
    }

    fn size(&self, _: usize, _: &Cancel) -> Result<PageSize> {
        std::thread::sleep(LONG);
        Ok(PageSize::Pixels { w: 1000, h: 1500 })
    }
}

fn with_password() -> Arc<TempDir> {
    let dir = data();
    auth::set_password(&Db::web(dir.path()).unwrap(), PASSWORD).unwrap();
    dir
}

fn start(dir: Arc<TempDir>, hosts: &[&str], idle_exit: Duration) -> Server {
    start_with(Noise((0..5000).map(|p| format!("{p}.jpg")).collect()), dir, hosts, idle_exit)
}

/// `comieye serve` with one book.
fn start_with(
    source: impl PageSource + 'static,
    dir: Arc<TempDir>,
    hosts: &[&str],
    idle_exit: Duration,
) -> Server {
    let mut settings = Settings::default();
    settings.web.hosts = hosts.iter().map(|h| h.to_string()).collect();
    let mut state = web(&dir, settings);
    open_book(&mut state, source);
    Server::start(dir, state, idle_exit)
}

/// On a busy computer, more than a second can pass before the first request is handled.
const SHORT: Duration = Duration::from_secs(3);

impl Server {
    fn log_in(&self, password: &str) -> Answer {
        self.ask("POST", "/api/login", "", &serde_json::json!({ "password": password }).to_string())
    }
}

const METHODS: [&str; 7] = ["GET", "HEAD", "POST", "PUT", "DELETE", "PATCH", "OPTIONS"];

/// The paths of a router, taken from its debug output because axum has no other way to list them.
fn paths(router: &Router<Shared>) -> Vec<String> {
    let text = format!("{router:?}");
    let paths = text.split('"').filter(|t| t.starts_with('/') && !t.contains("__private"));
    paths
        .map(|p| {
            format!(
                "/api{}",
                p.replace("{id}", "1")
                    .replace("{key}", "view.fit")
                    .replace("{session}", "1")
                    .replace("{number}", "0")
            )
        })
        .collect()
}

#[test]
fn nothing_but_the_login_page_is_served_without_a_login() {
    let s = start(with_password(), &[], LONG);
    let mut paths = paths(&api::router());
    for known in ["/api/books/1/stream", "/api/library", "/api/scan", "/api/books/1/settings/view.fit"] {
        assert!(paths.contains(&known.to_string()), "{known} is not in {paths:?}");
    }
    assert!(paths.iter().all(|p| !p.contains('{')), "give the new parameter a value: {paths:?}");
    paths.push("/api/logout".into());
    paths.extend(Ui::iter().map(|f| format!("/{f}")));
    paths.extend(
        ["/none", "/api/none", "/login/../main.js", "/login/login.css/../../main.js"].map(String::from),
    );
    assert!(paths.contains(&"/main.js".to_string()), "the UI is not built");
    paths.retain(|p| !["/login/login.css", "/login/login.js"].contains(&p.as_str()));
    for path in &paths {
        for method in METHODS {
            for cookie in ["", "comieye-web=", "comieye-web=0123456789", "comieye=secret"] {
                let a = s.ask(method, path, cookie, "{}");
                assert_eq!((a.status, a.body.as_str()), (401, ""), "{method} {path} with {cookie:?}");
            }
        }
    }
    let page = s.get("/", "");
    assert_eq!(page.status, 401);
    assert!(page.body.contains("type=\"password\"") && !page.body.contains("main.js"));
    for path in ["/login/login.css", "/login/login.js"] {
        assert!(page.body.contains(&path[1..]));
        assert_eq!(s.get(path, "").status, 200);
    }

    let cookie = s.log_in(PASSWORD).cookie();
    for path in paths.iter().filter(|p| !p.contains("none") && !p.contains("stream") && !p.contains("..")) {
        assert_ne!(s.send("HEAD", path, &[("Cookie", &cookie)], "").status, 401, "{path}");
    }
    assert!(s.get("/", &cookie).body.contains("main.js"));
}

#[test]
fn a_login_lasts_over_a_restart_and_ends_with_a_new_password() {
    let s = start(with_password(), &[], LONG);
    assert_eq!(s.log_in("wrong horse").status, 403);
    let (one, two) = (s.log_in(PASSWORD), s.log_in(PASSWORD));
    assert_eq!(one.status, 204);
    for part in ["; HttpOnly", "; SameSite=Strict", "; Path=/", "; Max-Age="] {
        assert!(one.head.contains(part), "{}", one.head);
    }
    assert!(!one.head.contains("Secure"));
    assert_ne!(one.cookie(), two.cookie());

    let again = start(s.dir.clone(), &[], LONG);
    for server in [&s, &again] {
        assert_eq!(server.get("/api/library", &one.cookie()).status, 200);
    }
    let mode = |p: PathBuf| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
    let web_files = std::fs::read_dir(s.dir.path()).unwrap().flatten().map(|f| f.path());
    let modes: Vec<_> = web_files.filter(|p| p.to_string_lossy().contains("web.db")).map(mode).collect();
    assert_eq!(modes, [0o600; 3], "the database and its two side files");
    let id = one.cookie().split_once('=').unwrap().1.to_string();
    for file in std::fs::read_dir(s.dir.path()).unwrap().flatten().filter(|f| f.path().is_file()) {
        let bytes = std::fs::read(file.path()).unwrap();
        for secret in [id.as_str(), PASSWORD] {
            assert!(!bytes.windows(secret.len()).any(|w| w == secret.as_bytes()), "{:?}", file.path());
        }
    }

    assert_eq!(s.ask("POST", "/api/logout", &two.cookie(), "").status, 204);
    assert_eq!(s.get("/api/library", &two.cookie()).status, 401);
    assert_eq!(s.get("/api/library", &one.cookie()).status, 200);
    auth::set_password(&Db::web(s.dir.path()).unwrap(), "battery staple").unwrap();
    assert_eq!(again.get("/api/library", &one.cookie()).status, 401);
    assert_eq!(s.log_in(PASSWORD).status, 403);
    assert_eq!(s.log_in("battery staple").status, 204);
}

#[test]
fn a_login_that_was_not_used_for_months_has_ended() {
    let s = start(with_password(), &[], LONG);
    let cookie = s.log_in(PASSWORD).cookie();
    let db = Db::web(s.dir.path()).unwrap();
    let age = |days: i64| {
        let sql = "UPDATE sessions SET used_at = used_at - ?1";
        db.write(|c| Ok(c.execute(sql, [days * 24 * 3_600_000])?)).unwrap();
    };
    for _ in 0..3 {
        age(60);
        assert_eq!(s.get("/api/library", &cookie).status, 200);
    }
    age(91);
    assert_eq!(s.get("/api/library", &cookie).status, 401);
}

#[test]
fn a_password_is_needed_as_soon_as_somebody_else_can_connect() {
    let try_start = |dir: &TempDir, ip: &str, hosts: &[&str]| {
        let mut settings = Settings::default();
        settings.web.hosts = hosts.iter().map(|h| h.to_string()).collect();
        state(Places::inside(dir.path().into()), settings, ip.parse().unwrap()).map(drop)
    };
    let (none, set) = (data(), with_password());
    for (ip, hosts) in
        [("0.0.0.0", &[][..]), ("::", &[]), ("192.168.1.20", &[]), ("127.0.0.1", &["a.example.org"])]
    {
        let e = try_start(&none, ip, hosts).unwrap_err().to_string();
        assert!(e.contains("comieye password"), "{e}");
        try_start(&set, ip, hosts).unwrap();
    }
    for ip in ["127.0.0.1", "::1", "::ffff:127.0.0.1"] {
        try_start(&none, ip, &[]).unwrap();
    }
}

#[test]
fn without_a_password_only_browsers_on_this_computer_are_let_in() {
    let s = start(data(), &[], LONG);
    assert_eq!(s.get("/api/library", "").status, 200);
    let port = s.address.port();
    assert_eq!(s.send("GET", "/api/library", &[("Host", &format!("localhost:{port}"))], "").status, 200);
    for header in
        [("X-Forwarded-For", "192.168.1.7"), ("Forwarded", "for=192.168.1.7"), ("Host", "192.168.1.20")]
    {
        assert_eq!(s.send("GET", "/api/library", &[header], "").status, 401, "{header:?}");
    }
    auth::set_password(&Db::web(s.dir.path()).unwrap(), PASSWORD).unwrap();
    assert_eq!(s.get("/api/library", "").status, 401);
}

#[test]
fn only_known_names_and_pages_of_comieye_itself_are_answered() {
    let s = start(with_password(), &["Comics.example.org"], LONG);
    let cookie = s.log_in(PASSWORD).cookie();
    let port = s.address.port();
    let status =
        |host: &str| s.send("GET", "/api/library", &[("Host", host), ("Cookie", &cookie)], "").status;
    for host in
        ["192.168.1.20:8424", "[fd00::1]:80", "localhost", "comics.example.org", "COMICS.example.org:99"]
    {
        assert_eq!(status(host), 200, "{host}");
    }
    for host in [
        "evil.example",
        "comics.example.org.evil.example",
        "localhost.evil.example",
        "",
        "a@localhost",
        "127.0.0.1.evil.example",
    ] {
        assert_eq!(status(host), 403, "{host}");
    }

    let post = |path: &str, host: &str, origin: Option<&str>| {
        let mut headers = vec![("Host", host), ("Cookie", cookie.as_str())];
        headers.extend(origin.map(|o| ("Origin", o)));
        s.send("POST", path, &headers, &format!("{{\"password\":\"{PASSWORD}\"}}"))
    };
    let own = format!("127.0.0.1:{port}");
    for path in ["/api/login", "/api/books/1/open"] {
        for (host, origin) in [
            (own.as_str(), format!("http://{own}")),
            ("comics.example.org", "https://comics.example.org".into()),
            ("comics.example.org:80", "http://comics.example.org".into()),
            ("[fd00::1]:8424", "http://[fd00::1]:8424".into()),
        ] {
            let a = post(path, host, Some(&origin));
            assert!([200, 204].contains(&a.status), "{path} {host} {origin}: {}", a.head);
        }
        for origin in [
            None,
            Some("null"),
            Some("http://evil.example"),
            Some("http://127.0.0.1"),
            Some("http://127.0.0.1:1"),
            Some("http://127.0.0.1.evil.example"),
        ] {
            assert_eq!(post(path, &own, origin).status, 403, "{path} {origin:?}");
        }
    }
    let https = post("/api/login", "comics.example.org", Some("https://comics.example.org"));
    assert!(https.head.contains("; Secure"), "{}", https.head);
    assert_eq!(s.get("/api/library", &https.cookie()).status, 200);
}

/// Whom the server takes the sender of this cookie for.
fn seen_by(s: &Server, cookie: &str) -> &'static str {
    let a = s.get("/api/library", cookie);
    match a.status {
        401 => "nobody",
        200 if a.body.contains("\"can_change_settings\":true") => "the window",
        200 => "a browser",
        other => panic!("{other} {}", a.body),
    }
}

#[test]
fn a_browser_is_never_taken_for_the_desktop_window() {
    let dir = data();
    let window = Server::start(dir.clone(), desktop(&dir, Settings::default()), LONG);
    assert_eq!(seen_by(&window, WINDOW), "the window");

    let open = Server::start(dir.clone(), web(&dir, Settings::default()), LONG);
    assert_eq!(seen_by(&open, WINDOW), "a browser");

    let locked = start(with_password(), &[], LONG);
    let cookie = locked.log_in(PASSWORD).cookie();
    assert_eq!(seen_by(&locked, &format!("{WINDOW}; {cookie}")), "a browser");
    assert_eq!(seen_by(&locked, WINDOW), "nobody");
    let id = cookie.split_once('=').unwrap().1;
    for stolen in [cookie.clone(), format!("{}={id}", caller::COOKIE_NAME)] {
        assert_eq!(seen_by(&window, &stolen), "nobody");
    }
}

#[test]
fn many_logins_at_once_do_not_get_more_tries_or_stop_other_requests() {
    let s = start(with_password(), &[], LONG);
    let cookie = s.log_in(PASSWORD).cookie();
    let (begin, answers) = std::thread::scope(|scope| {
        let Access::Web(web) = &s.state.access else { panic!("not for browsers") };
        let held = web.auth.hold_logins();
        let tries: Vec<_> = (0..40).map(|_| scope.spawn(|| s.log_in("wrong horse"))).collect();
        for _ in 0..10 {
            assert_eq!(s.get("/api/library", &cookie).status, 200);
        }
        let begin = Instant::now();
        drop(held);
        (begin, tries.into_iter().map(|t| t.join().unwrap()).collect::<Vec<_>>())
    });
    // The first five need no time, and each further one 1 s, 2 s, 4 s and so on more.
    let time_for = |tries: usize| Duration::from_secs((1 << (tries - 5)) - 1);
    let (wrong, refused): (Vec<_>, Vec<_>) = answers.iter().partition(|a| a.status == 403);
    assert!(wrong.len() >= 5 && begin.elapsed() >= time_for(wrong.len()), "{} tries", wrong.len());
    assert!(refused.iter().all(|a| a.status == 429 && a.head.contains("retry-after: ")));
    // The right password has to wait as well.
    let status = s.log_in(PASSWORD).status;
    assert!(status == 429 || begin.elapsed() >= time_for(wrong.len() + 1), "{status}");
    // Another client behind a proxy on this computer is not held up.
    let other =
        [("Origin", format!("http://{}", s.address)), ("X-Forwarded-For", "10.9.9.9, 192.168.1.7".into())];
    let other = other.each_ref().map(|(k, v)| (*k, v.as_str()));
    assert_eq!(s.send("POST", "/api/login", &other, &format!("{{\"password\":\"{PASSWORD}\"}}")).status, 204);
}

const STREAM: &str = "/api/books/1/stream?w=1000&h=1500&fit=both&upscale=false&rtl=true&spread=false&shift=false&unit=0&forward=true";

#[test]
fn a_running_transfer_keeps_the_program_running_and_a_stopped_one_does_not() {
    let s = start(data(), &[], SHORT);
    let begin = Instant::now();
    let mut stream = s.open("GET", STREAM, &[], "");
    let mut part = vec![0; 200_000];
    while begin.elapsed() < SHORT * 5 / 2 {
        stream.read_exact(&mut part).unwrap();
    }
    // New connections are still accepted. This file does not count as activity.
    assert_eq!(s.get("/login/login.css", "").status, 200);
    // The connection stays open, but nothing is read any more.
    wait_until("the program ends", || s.thread.is_finished());
    drop(stream);
}

#[test]
fn a_request_that_takes_long_keeps_the_program_running() {
    // The first one waits before its answer begins, and the second one inside its answer.
    let servers = ["/api/books/1/units?spread=true&shift=false&have=1", STREAM].map(|path| {
        let source = Slow((0..4).map(|p| format!("{p}.jpg")).collect());
        let s = start_with(source, data(), &[], SHORT);
        let waiting = s.open("GET", path, &[], "");
        (path, s, waiting)
    });
    std::thread::sleep(SHORT * 5 / 2);
    for (path, s, _waiting) in &servers {
        assert!(TcpStream::connect(s.address).is_ok(), "the program ended during {path}");
    }
}

#[test]
fn an_open_tab_alone_does_not_keep_the_program_running() {
    let ask = |path: &str, longest: Duration| {
        let begin = Instant::now();
        let s = start(data(), &[], SHORT);
        while begin.elapsed() < longest && !s.thread.is_finished() {
            // The program can end between the two steps.
            if TcpStream::connect(s.address).is_ok() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| s.get(path, "").status));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        (s.thread.is_finished(), begin.elapsed())
    };
    let (ended, after) = ask("/api/scan", LONG);
    assert!(ended && after >= SHORT, "{ended} {after:?}");
    let (ended, after) = ask("/api/library", SHORT * 5 / 2);
    assert!(!ended, "{after:?}");
}

#[test]
fn quality_and_size_of_images_have_limits() {
    let s = start(data(), &[], LONG);
    let length = |more: &str| {
        let a = s.get(&format!("{STREAM}&count=1&{more}"), "");
        assert_eq!(a.status, 200, "{more}");
        assert_eq!(a.body.contains("\"reduced\":true"), !more.is_empty());
        assert!(a.body.contains("\"w\":1000,\"h\":1500"));
        a.body.len()
    };
    let (full, poor, small) = (length(""), length("quality=50"), length("scale=0.5"));
    assert!(poor * 3 < full * 2 && small * 2 < full, "{full} {poor} {small}");
    for bad in ["quality=10", "quality=91", "scale=0.1", "scale=2", "scale=NaN"] {
        assert_eq!(s.get(&format!("{STREAM}&count=1&{bad}"), "").status, 400, "{bad}");
    }
}

#[test]
fn a_logged_in_browser_gets_no_trash_and_no_commands_by_default() {
    let s = start(with_password(), &[], LONG);
    let cookie = s.log_in(PASSWORD).cookie();
    let post = |path: &str| s.ask("POST", path, &cookie, "").status;
    assert_eq!(s.get("/api/actions", &cookie).body, r#"{"trash":false,"open_with":false,"commands":[]}"#);
    assert_eq!(post("/api/books/1/trash"), 403);
    assert_eq!(post("/api/books/1/commands/0"), 403);
}

#[test]
fn a_browser_can_neither_see_nor_change_the_settings_file() {
    let s = start(data(), &[], LONG);
    let file = s.dir.path().join("settings.toml");
    for (method, path, body) in [
        ("GET", "/api/settings", ""),
        ("PUT", "/api/settings/library.allow_delete_from_web", "true"),
        ("DELETE", "/api/settings/view.fit", ""),
    ] {
        assert_eq!(s.ask(method, path, "", body).status, 403, "{method} {path}");
    }
    assert!(!file.exists());
    assert!(s.get("/api/library", "").body.contains(r#""can_change_settings":false"#));
}

#[test]
fn the_qr_code_leads_to_the_address() {
    let url = "http://192.168.100.200:58424/";
    let printed = qr_code(url).unwrap();
    // Two rows of the code per line, in black on white.
    let rows: Vec<Vec<bool>> = printed
        .lines()
        .flat_map(|l| {
            let l = l.strip_prefix("\x1b[38;5;16;48;5;231m").unwrap().strip_suffix("\x1b[0m").unwrap();
            ["▀█", "▄█"].map(|black| l.chars().map(|c| black.contains(c)).collect())
        })
        .collect();
    const DOT: usize = 4;
    let (w, h) = (rows[0].len() * DOT, rows.len() * DOT);
    let mut image =
        rqrr::PreparedImage::prepare_from_greyscale(
            w,
            h,
            |x, y| if rows[y / DOT][x / DOT] { 0 } else { 255 },
        );
    let found = image.detect_grids();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].decode().unwrap().1, url);
}
