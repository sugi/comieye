//! Serves the same page as tauri-app over HTTP and starts a browser on it.
//! web-app BOOK.zip MODE NAME COMMAND...   (the URL is appended to COMMAND)
use std::{process::Command, sync::{Arc, Mutex}};

use bench_core::*;
use tiny_http::{Header, Method, Response, Server};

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
                            "jpeg" => ("image/jpeg", render_jpeg(&bytes, n(2), n(3)).unwrap()),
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
