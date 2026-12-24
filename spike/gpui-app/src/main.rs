use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use bench_core::*;
use gpui::*;

struct Viewer {
    book: Arc<Book>,
    mode: String,
    opened: Instant,
    size: (u32, u32),
    stable_since: Instant,
    run: Option<Run>,
    page: Option<Arc<RenderImage>>,
}

struct Run {
    prefetch: Prefetch,
    t0: Instant,
    cpu0: f64,
    shown: Vec<f64>,
    ticks: Vec<f64>,
}

impl Viewer {
    fn tick(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let v = window.viewport_size();
        let k = window.scale_factor();
        let size = ((f32::from(v.width) * k).round() as u32, (f32::from(v.height) * k).round() as u32);

        let Some(run) = &mut self.run else {
            if size != self.size {
                self.size = size;
                self.stable_since = Instant::now();
            } else if self.stable_since.elapsed() > Duration::from_millis(700)
                && self.opened.elapsed() > Duration::from_millis(1500)
            {
                let cpu0 = usage().0;
                self.run = Some(Run {
                    prefetch: Prefetch::start(self.book.clone(), size, Order::Bgra, WORKERS, AHEAD),
                    t0: Instant::now(),
                    cpu0,
                    shown: vec![],
                    ticks: vec![],
                });
            }
            cx.notify();
            return;
        };

        let now = run.t0.elapsed().as_secs_f64() * 1000.0;
        run.ticks.push(now);
        let next = run.shown.len();
        if next == self.book.names.len() {
            let gpu = window.gpu_specs().map(|g| format!("{} sw={}", g.device_name, g.is_software_emulated));
            report("gpui", &self.mode, self.size, &gpu.unwrap_or_default(), &run.shown, &run.ticks, run.cpu0);
            // Skips teardown on purpose: some drivers are slow to release a window.
            std::process::exit(0);
        }
        let due = self.mode != "hold50" || next == 0 || now >= run.shown[0] + next as f64 * 20.0;
        if due {
            if let Some(f) = run.prefetch.get(next) {
                run.prefetch.advance(next + 1);
                run.shown.push(now);
                let f = Arc::try_unwrap(f).unwrap_or_else(|f| Frame { w: f.w, h: f.h, data: f.data.clone() });
                let buf = image::RgbaImage::from_raw(f.w, f.h, f.data).unwrap();
                let img = Arc::new(RenderImage::new(vec![image::Frame::new(buf)]));
                if let Some(old) = self.page.replace(img) {
                    cx.drop_image(old, Some(window));
                }
            }
        }
        cx.notify();
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity();
        window.on_next_frame(move |window, cx| this.update(cx, |v, cx| v.tick(window, cx)));
        let k = window.scale_factor();
        div().size_full().bg(black()).flex().items_center().justify_center().children(self.page.clone().map(|p| {
            let s = p.size(0);
            img(ImageSource::Render(p)).w(px(s.width.0 as f32 / k)).h(px(s.height.0 as f32 / k))
        }))
    }
}

fn main() {
    let (book, mode, _) = args();
    let mode = if mode.is_empty() { "max".into() } else { mode };
    gpui_platform::application().run(move |cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.), px(800.)), cx);
        let window_bounds = if std::env::var_os("BENCH_WINDOWED").is_some() {
            WindowBounds::Windowed(bounds)
        } else {
            WindowBounds::Fullscreen(bounds)
        };
        cx.open_window(WindowOptions { window_bounds: Some(window_bounds), ..Default::default() }, |_, cx| {
            cx.new(|_| Viewer {
                book,
                mode,
                opened: Instant::now(),
                size: (0, 0),
                stable_since: Instant::now(),
                run: None,
                page: None,
            })
        })
        .detach();
        cx.activate(true);
    });
}
