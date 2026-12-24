//! Serves the same page as tauri-app over HTTP and starts a browser on it.
//! web-app BOOK.zip MODE NAME COMMAND...   (the URL is appended to COMMAND)
use std::{collections::HashMap, io::Read, process::Command, sync::{atomic::{AtomicUsize, Ordering::SeqCst}, Arc, Condvar, Mutex}};

use bench_core::*;
use tiny_http::{Header, Method, Response, Server};

static BUSY: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static PAGES: AtomicUsize = AtomicUsize::new(0);
static MICROS: AtomicUsize = AtomicUsize::new(0);

fn timed(bytes: &[u8], w: u32, h: u32) -> Vec<u8> {
    PEAK.fetch_max(BUSY.fetch_add(1, SeqCst) + 1, SeqCst);
    let t = std::time::Instant::now();
    let out = render_jpeg(bytes, w, h).unwrap();
    MICROS.fetch_add(t.elapsed().as_micros() as usize, SeqCst);
    PAGES.fetch_add(1, SeqCst);
    BUSY.fetch_sub(1, SeqCst);
    out
}

type Shared = Arc<(Mutex<(usize, usize, HashMap<usize, Vec<u8>>)>, Condvar)>;

/// All pages in order on one connection, each with a 4-byte length in front.
struct Stream { shared: Shared, pages: usize, buf: std::io::Cursor<Vec<u8>> }

impl Stream {
    fn new(book: Arc<Book>, w: u32, h: u32, ahead: usize) -> Self {
        let shared: Shared = Default::default();
        let pages = book.names.len();
        for _ in 0..WORKERS {
            let (shared, book) = (shared.clone(), book.clone());
            std::thread::spawn(move || {
                let mut r = book.reader().unwrap();
                loop {
                    let i = {
                        let mut s = shared.0.lock().unwrap();
                        while s.0 < pages && s.0 >= s.1 + ahead { s = shared.1.wait(s).unwrap(); }
                        if s.0 >= pages { return; }
                        s.0 += 1;
                        s.0 - 1
                    };
                    let j = timed(&r.bytes(&book.names[i]).unwrap(), w, h);
                    shared.0.lock().unwrap().2.insert(i, j);
                    shared.1.notify_all();
                }
            });
        }
        Self { shared, pages, buf: Default::default() }
    }
}

impl Read for Stream {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let n = self.buf.read(out)?;
        if n > 0 { return Ok(n); }
        let mut s = self.shared.0.lock().unwrap();
        if s.1 >= self.pages { return Ok(0); }
        let j = loop {
            let i = s.1;
            if let Some(j) = s.2.remove(&i) { break j; }
            s = self.shared.1.wait(s).unwrap();
        };
        s.1 += 1;
        drop(s);
        self.shared.1.notify_all();
        let mut b = (j.len() as u32).to_le_bytes().to_vec();
        b.extend(j);
        self.buf = std::io::Cursor::new(b);
        self.buf.read(out)
    }
}

fn main() {
    let (book, mode, _) = args();
    let a: Vec<String> = std::env::args().skip(3).collect();
    let (name, cmd) = (a[0].clone(), &a[1..]);
    let server = Arc::new(Server::http("127.0.0.1:0").unwrap());
    let url = format!("http://127.0.0.1:{}/", server.server_addr().to_ip().unwrap().port());
    let mut child = Command::new(&cmd[0]).args(&cmd[1..]).arg(&url).spawn().expect("start browser");
    let (tx, rx) = std::sync::mpsc::channel::<i32>();
    let cpu0 = Arc::new(Mutex::new(0.0));
    for _ in 0..WORKERS {
        let (server, book, mode, name, tx, cpu0) =
            (server.clone(), book.clone(), mode.clone(), name.clone(), tx.clone(), cpu0.clone());
        std::thread::spawn(move || {
            let mut r = book.reader().unwrap();
            loop {
                let mut req = server.recv().unwrap();
                let path = req.url().to_string();
                let mut post = String::new();
                if *req.method() == Method::Post {
                    let _ = req.as_reader().read_to_string(&mut post);
                }
                if let Some(p) = path.strip_prefix("/stream/") {
                    let q: Vec<u32> = p.split('/').map(|x| x.parse().unwrap()).collect();
                    let st = Stream::new(book.clone(), q[0], q[1], q[2] as usize);
                    std::thread::spawn(move || req.respond(Response::new(200.into(), vec![], st, None, None)));
                    continue;
                }
                let (ty, body): (&str, Vec<u8>) = match path.as_str() {
                    "/" => {
                        let init = format!(
                            "<script>window.BENCH={{mode:{mode:?},pages:{},workers:{WORKERS},ahead:{AHEAD}}};</script>",
                            book.names.len()
                        );
                        let html = include_str!("../../tauri-app/ui/index.html");
                        ("text/html", html.replace("<div id=\"v\">", &format!("{init}<div id=\"v\">")).into())
                    }
                    "/main.js" => ("text/javascript", include_str!("../../tauri-app/ui/main.js").into()),
                    "/started" => {
                        *cpu0.lock().unwrap() = usage().0;
                        ("text/plain", vec![])
                    }
                    "/finished" => {
                        let v: serde_json::Value = serde_json::from_str(&post).unwrap();
                        let f = |k: &str| v[k].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect::<Vec<_>>();
                        let n = |k: &str| v[k].as_u64().unwrap() as u32;
                        let gl = v["renderer"].as_str().unwrap_or("");
                        report(&name, &mode, (n("w"), n("h")), gl, &f("shown"), &f("ticks"), *cpu0.lock().unwrap());
                        let mut by = String::new();
                        for e in std::fs::read_dir("/proc").unwrap().flatten() {
                            if e.file_name().to_string_lossy().parse::<u32>().is_err() { continue; }
                            let c = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
                            let c = String::from_utf8_lossy(&c).replace('\0', " ");
                            if !c.contains("--type=") && !c.contains("--headless") && !c.contains("electron-app") && !c.contains("web-") { continue; }
                            let Ok(m) = std::fs::read_to_string(e.path().join("smaps_rollup")) else { continue };
                            let g = |k: &str| m.lines().find(|l| l.starts_with(k)).and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok()).unwrap_or(0) / 1024;
                            let t = c.split_whitespace().find(|w| w.starts_with("--type=")).unwrap_or("main").to_string();
                            if g("Pss:") > 40 { by += &format!(" {t}={}(shm {})", g("Pss:"), g("Pss_Shmem:")); }
                        }
                        eprintln!("mem{by}");
                        eprintln!("server peak={} render_ms={:.1}", PEAK.load(SeqCst), MICROS.load(SeqCst) as f64 / 1e3 / PAGES.load(SeqCst) as f64);
                        tx.send(0).unwrap();
                        ("text/plain", vec![])
                    }
                    "/failed" => {
                        eprintln!("page error: {post}");
                        tx.send(1).unwrap();
                        ("text/plain", vec![])
                    }
                    p => {
                        let p: Vec<&str> = p.trim_matches('/').split('/').collect();
                        if p.len() != 4 {
                            let _ = req.respond(Response::empty(404));
                            continue;
                        }
                        let n = |i: usize| p[i].parse::<u32>().unwrap();
                        let bytes = r.bytes(&book.names[n(1) as usize]).unwrap();
                        match p[0] {
                            "orig" => ("image/jpeg", bytes),
                            "jpeg" => ("image/jpeg", timed(&bytes, n(2), n(3))),
                            _ => {
                                let f = render(&bytes, n(2), n(3), Order::Rgba).unwrap();
                                let mut b = Vec::with_capacity(f.data.len() + 8);
                                b.extend(f.w.to_le_bytes());
                                b.extend(f.h.to_le_bytes());
                                b.extend(f.data);
                                ("application/octet-stream", b)
                            }
                        }
                    }
                };
                let h = |k: &str, v: &str| Header::from_bytes(k, v).unwrap();
                let _ = req.respond(
                    Response::from_data(body)
                        .with_header(h("Content-Type", ty))
                        .with_header(h("Cache-Control", "no-store")),
                );
            }
        });
    }
    let code = rx.recv_timeout(std::time::Duration::from_secs(40)).unwrap_or_else(|_| {
        eprintln!("no result within 40 s");
        1
    });
    let _ = child.kill();
    let _ = child.wait();
    std::process::exit(code);
}
