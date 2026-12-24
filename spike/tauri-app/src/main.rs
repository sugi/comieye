use std::sync::{mpsc, Arc, Mutex};

use bench_core::*;
use tauri::{http::Response, WebviewUrl, WebviewWindowBuilder};

type Job = Box<dyn FnOnce(&mut Reader) + Send>;

struct Start(Mutex<f64>);

#[tauri::command]
fn started(s: tauri::State<Start>) {
    *s.0.lock().unwrap() = usage().0;
}

#[tauri::command]
fn finished(s: tauri::State<Start>, mode: String, w: u32, h: u32, renderer: String, shown: Vec<f64>, ticks: Vec<f64>) {
    report("tauri", &mode, (w, h), &renderer, &shown, &ticks, *s.0.lock().unwrap());
    std::process::exit(0);
}

#[tauri::command]
fn failed(message: String) {
    eprintln!("tauri page error: {message}");
    std::process::exit(1);
}

fn main() {
    let (book, mode, _) = args();
    let mode = if mode.is_empty() { "raw-max".into() } else { mode };
    let (tx, rx) = mpsc::channel::<Job>();
    let rx = Arc::new(Mutex::new(rx));
    for _ in 0..WORKERS {
        let (rx, book) = (rx.clone(), book.clone());
        std::thread::spawn(move || {
            let mut r = book.reader().unwrap();
            loop {
                let job = rx.lock().unwrap().recv();
                let Ok(job) = job else { return };
                job(&mut r);
            }
        });
    }
    let pages = book.names.len();
    let windowed = std::env::var_os("BENCH_WINDOWED").is_some();

    tauri::Builder::default()
        .manage(Start(Mutex::new(0.0)))
        .register_asynchronous_uri_scheme_protocol("bench", move |_, req, responder| {
            // Path: /kind/page/width/height
            let path = req.uri().path().to_string();
            let book = book.clone();
            let _ = tx.send(Box::new(move |r| {
                let p: Vec<&str> = path.trim_matches('/').split('/').collect();
                let n = |i: usize| p[i].parse::<u32>().unwrap();
                let bytes = r.bytes(&book.names[n(1) as usize]).unwrap();
                let (ty, body) = match p[0] {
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
                };
                responder.respond(
                    Response::builder()
                        .header("Content-Type", ty)
                        .header("Access-Control-Allow-Origin", "*")
                        .body(body)
                        .unwrap(),
                );
            }));
        })
        .invoke_handler(tauri::generate_handler![started, finished, failed])
        .setup(move |app| {
            let init = format!("window.BENCH={{mode:{mode:?},pages:{pages},workers:{WORKERS},ahead:{AHEAD}}};");
            WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .initialization_script(&init)
                .inner_size(1280.0, 800.0)
                .fullscreen(!windowed)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .unwrap();
}
