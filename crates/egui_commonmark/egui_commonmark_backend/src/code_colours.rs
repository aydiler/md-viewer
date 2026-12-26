//! Colouring code blocks on threads of their own (md-viewer devlog 284).
//!
//! The first block of a language costs syntect tens of milliseconds, since it
//! compiles the language's expressions as it meets them. Done while the page
//! was drawn, each new block scrolled into view could hold up a frame. Blocks
//! are laid out long before they are reached, though: the measuring passes ask
//! for their colours here ([`CodeColours::ahead`]), and the page finds them
//! ready. One that is reached first is drawn in one colour until its own are
//! there, which moves nothing: colours do not change a block's size.

use egui::{text::LayoutJob, Color32, FontId};
use std::collections::{HashSet, VecDeque};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc, Condvar, LazyLock, Mutex, MutexGuard, PoisonError, Weak,
};
use std::time::{Duration, Instant};
use syntect::{easy::HighlightLines, highlighting::Theme, parsing::SyntaxSet};

/// How long a frame waits for the colours of the blocks it shows while the
/// page moves.
const MOVING_WAIT: Duration = Duration::from_millis(4);

/// The same while the page rests: nobody sees such a pause, but a block that
/// is edited or reloaded would flicker. Syntect is slow in a debug build.
const RESTING_WAIT: Duration =
    Duration::from_millis(if cfg!(debug_assertions) { 5_000 } else { 100 });

/// The most code coloured ahead of the reader, in bytes for each style: the
/// colours of a text take many times its room.
const AHEAD_MAX: usize = 512 * 1024;

/// What a block's colours depend on.
pub(crate) struct Paint {
    pub(crate) syntaxes: Arc<SyntaxSet>,
    pub(crate) theme: Arc<Theme>,
    pub(crate) font: FontId,
    pub(crate) line_height: Option<f32>,
    /// The ground the text has to be readable on, for themes whose comments
    /// are too pale. `None` leaves a theme as its author made it.
    pub(crate) readable_on: Option<Color32>,
}

/// `text` in the colours of `lang`, or `None` for a language syntect does not
/// know.
pub(crate) fn coloured(text: &str, lang: &str, paint: &Paint) -> Option<LayoutJob> {
    coloured_while(text, lang, paint, || true)
}

/// The same, given up with `None` before the first line at which nobody wants
/// it any more.
fn coloured_while(
    text: &str,
    lang: &str,
    paint: &Paint,
    wanted: impl Fn() -> bool,
) -> Option<LayoutJob> {
    let (syntax, syntaxes) = crate::code_languages::find(&paint.syntaxes, lang)?;
    let mut lines = HighlightLines::new(syntax, &paint.theme);
    let mut job = LayoutJob::default();
    for line in syntect::util::LinesWithEndings::from(text) {
        if !wanted() {
            return None;
        }
        for (style, piece) in lines.highlight_line(line, syntaxes).unwrap() {
            let front = style.foreground;
            let mut colour = Color32::from_rgb(front.r, front.g, front.b);
            if let Some(ground) = paint.readable_on {
                colour = crate::alerts::readable_on(colour, ground);
            }
            let mut format = egui::TextFormat::simple(paint.font.clone(), colour);
            format.line_height = paint.line_height;
            job.append(piece, 0.0, format);
        }
    }
    Some(job)
}

struct Request {
    key: u64,
    text: String,
    lang: String,
    paint: Arc<Paint>,
    done: mpsc::Sender<(u64, LayoutJob)>,
    /// A block is on screen without its colours.
    awaited: Arc<AtomicBool>,
    /// Gone with the cache that asked.
    wanted_by: Weak<()>,
    ctx: egui::Context,
}

impl Request {
    fn run(self) {
        // A long block of a document closed meanwhile holds up no other.
        let wanted = || self.wanted_by.strong_count() > 0;
        let Some(job) = coloured_while(&self.text, &self.lang, &self.paint, wanted) else {
            return;
        };
        let sent = self.done.send((self.key, job)).is_ok();
        if sent && self.awaited.swap(false, Ordering::SeqCst) {
            self.ctx.request_repaint();
        }
    }
}

#[derive(Default)]
struct Queues {
    /// Blocks on screen.
    shown: VecDeque<Request>,
    /// Blocks further on.
    ahead: VecDeque<Request>,
}

#[derive(Default)]
struct Pool {
    queues: Mutex<Queues>,
    added: Condvar,
}

impl Pool {
    fn queues(&self) -> MutexGuard<'_, Queues> {
        self.queues.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run requests as they come: the blocks on screen first, and those
    /// further on only with `ahead`.
    fn work(&self, ahead: bool) {
        loop {
            let mut queues = self.queues();
            let request = loop {
                let mut next = queues.shown.pop_front();
                if ahead && next.is_none() {
                    next = queues.ahead.pop_front();
                }
                match next {
                    Some(request) => break request,
                    None => {
                        queues = self
                            .added
                            .wait(queues)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                }
            };
            drop(queues);
            request.run();
        }
    }
}

/// The threads: one for all blocks, and one that only takes those on screen,
/// which then never wait for a long one further on. `None` if they could not
/// be started.
static POOL: LazyLock<Option<Arc<Pool>>> = LazyLock::new(|| {
    let pool = Arc::new(Pool::default());
    for (name, ahead) in [("code-colours", true), ("code-colours-shown", false)] {
        let pool = Arc::clone(&pool);
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || pool.work(ahead))
            .ok()?;
    }
    Some(pool)
});

/// One cache's side of it.
pub(crate) struct CodeColours {
    done: mpsc::Sender<(u64, LayoutJob)>,
    ready: mpsc::Receiver<(u64, LayoutJob)>,
    awaited: Arc<AtomicBool>,
    alive: Arc<()>,
    /// The style the blocks are asked for in, by its hash.
    paint: Option<(u64, Arc<Paint>)>,
    /// The blocks asked for in that style.
    asked: HashSet<u64>,
    ahead_bytes: usize,
    /// Blocks drawn without their colours: they are not waited for again.
    drawn_plain: HashSet<u64>,
    /// The frame, and until when it may wait.
    waiting: (u64, Option<Instant>),
    /// Where the page was in the frame before.
    last_offset: f32,
}

impl Default for CodeColours {
    fn default() -> Self {
        let (done, ready) = mpsc::channel();
        Self {
            done,
            ready,
            awaited: Arc::default(),
            alive: Arc::default(),
            paint: None,
            asked: HashSet::new(),
            ahead_bytes: 0,
            drawn_plain: HashSet::new(),
            waiting: (u64::MAX, None),
            last_offset: 0.0,
        }
    }
}

impl CodeColours {
    /// Before a pass of frame `frame`; the page was at `offset` in the last.
    pub(crate) fn begin(&mut self, frame: u64, offset: f32) {
        if self.waiting.0 != frame {
            self.waiting = (frame, None);
            self.last_offset = offset;
        }
    }

    /// The colours that are ready.
    pub(crate) fn take(&mut self) -> Option<(u64, LayoutJob)> {
        self.ready.try_recv().ok()
    }

    /// The paint for the style with hash `style`.
    pub(crate) fn paint(&mut self, style: u64, make: impl FnOnce() -> Paint) -> Arc<Paint> {
        match &self.paint {
            Some((of, paint)) if *of == style => Arc::clone(paint),
            _ => {
                let paint = Arc::new(make());
                self.paint = Some((style, Arc::clone(&paint)));
                self.asked.clear();
                self.drawn_plain.clear();
                self.ahead_bytes = 0;
                paint
            }
        }
    }

    fn request(
        &self,
        ctx: &egui::Context,
        key: u64,
        text: &str,
        lang: &str,
        paint: &Arc<Paint>,
    ) -> Request {
        Request {
            key,
            text: text.to_owned(),
            lang: lang.to_owned(),
            paint: Arc::clone(paint),
            done: self.done.clone(),
            awaited: Arc::clone(&self.awaited),
            wanted_by: Arc::downgrade(&self.alive),
            ctx: ctx.clone(),
        }
    }

    /// Ask for the colours of a block that is not on screen.
    pub(crate) fn ahead(
        &mut self,
        ctx: &egui::Context,
        key: u64,
        text: &str,
        lang: &str,
        paint: &Arc<Paint>,
    ) {
        if self.ahead_bytes + text.len() > AHEAD_MAX || self.asked.contains(&key) {
            return;
        }
        let Some(pool) = &*POOL else { return };
        self.asked.insert(key);
        self.ahead_bytes += text.len();
        let request = self.request(ctx, key, text, lang, paint);
        pool.queues().ahead.push_back(request);
        pool.added.notify_all();
    }

    /// The colours of a block on screen, with the page at `offset`, and those
    /// of others that came meanwhile. The block's own are missing if they take
    /// longer than the page can wait; a repaint follows when they are there.
    /// `None` without threads.
    pub(crate) fn shown(
        &mut self,
        ctx: &egui::Context,
        key: u64,
        text: &str,
        lang: &str,
        paint: &Arc<Paint>,
        offset: f32,
    ) -> Option<Vec<(u64, LayoutJob)>> {
        let pool = POOL.as_ref()?;
        let started = Instant::now();
        {
            let mut queues = pool.queues();
            let of_mine =
                |r: &Request| r.key == key && r.wanted_by.ptr_eq(&Arc::downgrade(&self.alive));
            let queued = queues.ahead.iter().position(of_mine);
            if let Some(request) = queued.and_then(|at| queues.ahead.remove(at)) {
                queues.shown.push_back(request);
            } else if self.asked.insert(key) {
                let request = self.request(ctx, key, text, lang, paint);
                queues.shown.push_back(request);
            }
        }
        pool.added.notify_all();
        // Before the wait, so that colours that come right after it still ask
        // for a repaint.
        self.awaited.store(true, Ordering::SeqCst);

        let moving = offset != self.last_offset || self.drawn_plain.contains(&key);
        let wait = if moving { MOVING_WAIT } else { RESTING_WAIT };
        let until = *self.waiting.1.get_or_insert(started + wait);
        let mut came = Vec::new();
        loop {
            let left = until.saturating_duration_since(Instant::now());
            match self.ready.recv_timeout(left) {
                Ok(job) => {
                    let mine = job.0 == key;
                    came.push(job);
                    if mine {
                        self.drawn_plain.remove(&key);
                        return Some(came);
                    }
                }
                Err(_) => {
                    self.drawn_plain.insert(key);
                    // One of those that came may have taken the flag.
                    self.awaited.store(true, Ordering::SeqCst);
                    // Mine may have come between the wait's end and the flag.
                    while let Some(job) = self.take() {
                        came.push(job);
                    }
                    return Some(came);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint() -> Paint {
        Paint {
            syntaxes: Arc::clone(&crate::code_languages::BUNDLED),
            theme: Arc::new(
                syntect::highlighting::ThemeSet::load_defaults().themes["base16-ocean.dark"]
                    .clone(),
            ),
            font: FontId::monospace(14.0),
            line_height: Some(20.0),
            readable_on: None,
        }
    }

    /// A block asked for ahead is there once it is on screen, in the colours
    /// it would have got on the spot.
    #[test]
    fn colours_come_from_the_threads() {
        let ctx = egui::Context::default();
        let mut colours = CodeColours::default();
        let paint = colours.paint(1, paint);
        colours.begin(1, 0.0);
        for (key, text) in [(1, "let a = 1;\n"), (2, "fn b() {}\n")] {
            colours.ahead(&ctx, key, text, "rust", &paint);
        }
        let mut came = Vec::new();
        while !came.iter().any(|(key, _)| *key == 2) {
            came.extend(
                colours
                    .shown(&ctx, 2, "fn b() {}\n", "rust", &paint, 0.0)
                    .expect("threads"),
            );
        }
        let (_, job) = came.into_iter().find(|(key, _)| *key == 2).unwrap();
        assert_eq!(job, coloured("fn b() {}\n", "rust", &paint).unwrap());
        assert!(job.sections.len() > 1);
    }

    /// Every block asked for ahead gets its colours, whether it comes on
    /// screen or not.
    #[test]
    fn no_block_ahead_is_forgotten() {
        let ctx = egui::Context::default();
        let mut colours = CodeColours::default();
        let paint = colours.paint(1, paint);
        for key in 0..50 {
            colours.ahead(&ctx, key, &format!("let a = {key};\n"), "rust", &paint);
        }
        let mut came = HashSet::new();
        while came.len() < 50 {
            let (key, _) = (colours.ready)
                .recv_timeout(Duration::from_secs(20))
                .expect("a block was forgotten");
            came.insert(key);
        }
    }

    /// Work on a block ends in the middle when its document is closed.
    #[test]
    fn a_closed_document_is_not_coloured_on() {
        let lines = std::cell::Cell::new(0);
        let job = coloured_while(&"let a = 1;\n".repeat(50), "rust", &paint(), || {
            lines.set(lines.get() + 1);
            lines.get() < 5
        });
        assert_eq!((job, lines.get()), (None, 5));
    }

    /// While the page moves, a long block does not hold up the frame.
    #[test]
    fn a_moving_page_does_not_wait() {
        let ctx = egui::Context::default();
        let mut colours = CodeColours::default();
        let paint = colours.paint(1, paint);
        colours.begin(1, 0.0);
        let long = "let a = vec![1, 2].iter().map(|b| b + 1); // text\n".repeat(20_000);
        let started = Instant::now();
        let came = colours.shown(&ctx, 1, &long, "rust", &paint, 300.0);
        assert!(came.expect("threads").is_empty());
        assert!(started.elapsed() < Duration::from_millis(500));
        // Nor does the next one, at rest: it is on screen in one colour.
        colours.begin(2, 300.0);
        let started = Instant::now();
        colours.shown(&ctx, 1, &long, "rust", &paint, 300.0);
        assert!(started.elapsed() < Duration::from_millis(500));
    }
}
