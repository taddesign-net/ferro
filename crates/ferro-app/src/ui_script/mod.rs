//! UI script driver (ADR 0023, dev and QA only): with `FERRO_UI_SCRIPT` set,
//! the app replays a JSON list of steps by injecting egui input events, takes
//! real screenshots of the composited window into `FERRO_UI_OUT` and checks
//! app state. The process exits 0 only when every step passed.

pub mod exercise;
pub mod hold;
pub mod step;

#[cfg(test)]
mod tests;

use crate::app::FerroApp;
use eframe::egui::{self, Event, Vec2};
use std::collections::VecDeque;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use step::{Check, Step};

/// Frames left after an input step before the next step starts.
const SETTLE_FRAMES: u32 = 2;
/// Frames a wheel event's smooth scrolling is given to finish.
const SCROLL_FRAMES: u32 = 30;
/// Frames `wait_idle` and a screenshot may wait before failing.
const MAX_WAIT_FRAMES: u32 = 600;
/// `wait_idle` also waits at least this long before failing: frames can
/// be well under a millisecond when the window is not shown (no vsync).
const MIN_IDLE_WAIT: Duration = Duration::from_secs(10);
/// Consecutive quiet frames that count as idle.
const IDLE_FRAMES: u32 = 3;
/// Seconds a hover rests past egui's tooltip delay.
const TOOLTIP_MARGIN_S: f32 = 0.3;
/// Frames a window resize is given to reach the layout.
const RESIZE_FRAMES: u32 = 15;

/// The screenshot image once the integration has delivered it.
type ShotSlot = Arc<Mutex<Option<Arc<egui::ColorImage>>>>;

/// A screenshot asked for and not yet saved.
struct PendingShot {
    name: String,
    slot: ShotSlot,
    frames: u32,
}

/// A running UI script.
pub struct ScriptRun {
    steps: Vec<Step>,
    dir: PathBuf,
    out: PathBuf,
    next: usize,
    input: VecDeque<Vec<Event>>,
    settle: u32,
    shot: Option<PendingShot>,
    /// `wait_idle`: frames waited, quiet frames, start, optional deadline.
    idle: Option<(u32, u32, Instant, Option<Instant>)>,
    failed: usize,
    finished: bool,
    exit: Arc<AtomicI32>,
    crashes_at_start: usize,
    started: Instant,
    timeout: Duration,
    log: Option<std::fs::File>,
    perf: Perf,
    /// Seconds added to the frame clock (s).
    clock: f64,
    /// The registry entry the latest click ran (the `invoked` check).
    invoked: Option<String>,
    /// No next step before this instant: a hover rests for the tooltip
    /// delay in real time, however fast frames run (a hidden window does
    /// not wait for vsync).
    hold_until: Option<Instant>,
    /// `open` steps run so far: each gets its own copy of the fixture.
    opens: u32,
    /// The pointer and the button held across steps.
    hold: hold::Hold,
    /// The folded Ribbon group (`group:<caption>`) a `click_registry` step
    /// opened to reach its entry; the step runs again once it is open.
    unfolded: Option<String>,
}

/// Frame times recorded between `perf_start` and `perf_report`.
#[derive(Default)]
struct Perf {
    /// Start of the current frame (raw input hook).
    frame_start: Option<Instant>,
    recording: bool,
    /// Build ms of each recorded frame.
    build: Vec<f64>,
    /// Frame interval ms of each recorded frame.
    interval: Vec<f64>,
}

/// Mean, 95th percentile and maximum of `v` (ms); zeros when empty.
pub fn stats(v: &[f64]) -> (f64, f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let mean = s.iter().sum::<f64>() / s.len() as f64;
    let i = ((s.len() as f64 * 0.95).ceil() as usize).clamp(1, s.len()) - 1;
    (mean, s[i], s[s.len() - 1])
}

/// Clock jump before each step that presses a button (s): longer than egui's
/// double-click delay, since script frames are about 1 ms apart and clicks
/// of separate steps would otherwise count as one double or triple click.
const CLICK_GAP: f64 = 1.0;

/// The exit code main returns: 1 until the script ends with every step passed.
pub type ExitCode = Arc<AtomicI32>;

impl ScriptRun {
    /// The script named by `FERRO_UI_SCRIPT`, if set. A script that cannot be
    /// read or parsed is reported on stderr and ends the process with code 2.
    pub fn from_env(exit: ExitCode) -> Option<ScriptRun> {
        let path = PathBuf::from(std::env::var_os("FERRO_UI_SCRIPT")?);
        let out = std::env::var_os("FERRO_UI_OUT")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("ui-out"));
        let timeout = std::env::var("FERRO_UI_TIMEOUT")
            .ok()
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(180);
        let steps = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| step::parse(&t));
        let steps = match steps {
            Ok(s) => s,
            Err(e) => {
                eprintln!("FERRO_UI_SCRIPT {}: {e}", path.display());
                std::process::exit(2);
            }
        };
        if let Err(e) = std::fs::create_dir_all(&out) {
            eprintln!("FERRO_UI_OUT {}: {e}", out.display());
            std::process::exit(2);
        }
        let log = std::fs::File::create(out.join("log.txt")).ok();
        exit.store(1, Ordering::SeqCst);
        let dir = path
            .parent()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        let mut run = ScriptRun::new(steps, dir, out, Duration::from_secs(timeout), exit, log);
        run.write(&format!(
            "script {} ({} steps)",
            path.display(),
            run.steps.len()
        ));
        Some(run)
    }

    /// A run of `steps` (fixtures under `dir`, output in `out`), not started.
    fn new(
        steps: Vec<Step>,
        dir: PathBuf,
        out: PathBuf,
        timeout: Duration,
        exit: ExitCode,
        log: Option<std::fs::File>,
    ) -> ScriptRun {
        ScriptRun {
            steps,
            dir,
            out,
            next: 0,
            input: VecDeque::new(),
            settle: SETTLE_FRAMES,
            shot: None,
            idle: None,
            failed: 0,
            finished: false,
            exit,
            crashes_at_start: crate::report::pending_crashes().len(),
            started: Instant::now(),
            timeout,
            log,
            perf: Perf::default(),
            clock: 0.0,
            invoked: None,
            hold_until: None,
            opens: 0,
            hold: hold::Hold::default(),
            unfolded: None,
        }
    }

    /// Registry entry `id` ran from a click (`registry::invoke`).
    pub fn note_invoked(&mut self, id: &str) {
        self.invoked = Some(id.to_string());
    }

    /// Put `steps` next, before the rest of the script.
    fn insert_next(&mut self, steps: Vec<Step>) {
        let at = self.next.min(self.steps.len());
        self.steps.splice(at..at, steps);
    }

    fn write(&mut self, line: &str) {
        eprintln!("[ui-script] {line}");
        if let Some(f) = &mut self.log {
            let _ = writeln!(f, "{line}");
            let _ = f.flush();
        }
    }

    fn result(&mut self, i: usize, what: &str, r: Result<String, String>) {
        let line = match r {
            Ok(m) if m.is_empty() => format!("[{i:03}] {what}: ok"),
            Ok(m) => format!("[{i:03}] {what}: ok ({m})"),
            Err(m) => {
                self.failed += 1;
                format!("[{i:03}] {what}: FAIL {m}")
            }
        };
        self.write(&line);
    }

    /// Replace the OS's user input of this frame with the script's.
    pub fn raw_input(&mut self, raw: &mut egui::RawInput) {
        // The clock offset stays after the end: egui's time must never go back.
        raw.time = raw.time.map(|t| t + self.clock);
        if self.finished {
            return;
        }
        let now = Instant::now();
        if self.perf.recording {
            if let Some(last) = self.perf.frame_start {
                self.perf
                    .interval
                    .push(now.duration_since(last).as_secs_f64() * 1000.0);
            }
        }
        self.perf.frame_start = Some(now);
        raw.events.retain(|e| !step::is_user_input(e));
        raw.focused = true;
        if let Some(batch) = self.input.pop_front() {
            raw.events.extend(batch);
        }
    }

    /// Advance the script after the frame was laid out.
    pub fn after_frame(&mut self, app: &mut FerroApp, ctx: &egui::Context) {
        if self.finished {
            return;
        }
        ctx.request_repaint();
        crate::ui::drawn::enable(ctx);
        if let (true, Some(t)) = (self.perf.recording, self.perf.frame_start) {
            self.perf.build.push(t.elapsed().as_secs_f64() * 1000.0);
        }
        if self.started.elapsed() > self.timeout {
            let i = self.next.saturating_sub(1);
            let t = self.timeout.as_secs();
            self.result(
                i,
                "timeout",
                Err(format!("script still running after {t} s")),
            );
            self.finish(ctx);
            return;
        }
        if !self.input.is_empty() {
            return;
        }
        if self.shot.is_some() {
            self.poll_shot();
            return;
        }
        if self.settle > 0 {
            self.settle -= 1;
            return;
        }
        if let Some(t) = self.hold_until {
            if Instant::now() < t {
                return;
            }
            self.hold_until = None;
        }
        if let Some((waited, quiet, since, max)) = self.idle {
            let busy = app.python.is_some()
                || app.chat.busy
                || app.console.setup.busy()
                || app.console.detecting
                || app.console.local_starting
                || (ctx.dragged_id().is_some() && self.hold.held().is_none())
                || crate::ui::view_cube::animating(ctx)
                || ctx.input(|i| i.smooth_scroll_delta != Vec2::ZERO);
            let quiet = if busy { 0 } else { quiet + 1 };
            let i = self.next - 1;
            if quiet >= IDLE_FRAMES {
                self.idle = None;
                self.result(i, "wait_idle", Ok(format!("{waited} frames")));
            } else if max.map_or(
                waited >= MAX_WAIT_FRAMES && since.elapsed() > MIN_IDLE_WAIT,
                |d| Instant::now() >= d,
            ) {
                self.idle = None;
                self.result(i, "wait_idle", Err("still busy".into()));
            } else {
                self.idle = Some((waited + 1, quiet, since, max));
                return;
            }
        }
        while let Some(s) = self.steps.get(self.next).cloned() {
            let i = self.next;
            self.next += 1;
            if !self.exec(i, &s, app, ctx) {
                return;
            }
        }
        if !self.finished && self.idle.is_none() && self.shot.is_none() {
            self.finish(ctx);
        }
    }

    fn push(&mut self, frames: step::Frames, settle: u32) {
        let press = frames
            .iter()
            .flatten()
            .any(|e| matches!(e, Event::PointerButton { pressed: true, .. }));
        if press {
            self.clock += CLICK_GAP;
        }
        let frames = self.hold.with_keys(frames);
        self.hold.note(&frames);
        self.input.extend(frames);
        self.settle = settle;
    }

    /// Run step `s`; `true` when the next step may run in the same frame.
    fn exec(&mut self, i: usize, s: &Step, app: &mut FerroApp, ctx: &egui::Context) -> bool {
        let kind = s.kind();
        let vp = app.viewport_rect;
        let mac = cfg!(target_os = "macos");
        let mods = |m: &[String]| step::modifiers(m, mac);
        let drawn = |id: &str| crate::ui::drawn::rect_of(ctx, id);
        let mut via = None;
        if let Some(e) = self.hold.blocks(kind) {
            self.result(i, kind, Err(e));
            return false;
        }
        let r: Result<step::Frames, String> = match s {
            Step::WaitFrames { n } => {
                self.settle = *n;
                self.result(i, kind, Ok(format!("{n}")));
                return false;
            }
            Step::WaitIdle { timeout_s } => {
                let deadline = timeout_s.map(|s| Instant::now() + Duration::from_secs(s));
                self.idle = Some((0, 0, Instant::now(), deadline));
                return false;
            }
            Step::Move { at, frames } => at
                .resolve(vp, &drawn)
                .map(|p| self.hold.move_to(p, *frames)),
            Step::Press {
                at,
                button,
                mods: m,
            } => at
                .resolve(vp, &drawn)
                .and_then(|p| self.hold.press(i, p, button.egui(), mods(m)?)),
            Step::Release { at, button } => match at {
                Some(a) => a
                    .resolve(vp, &drawn)
                    .and_then(|p| self.hold.release(button.egui(), Some(p))),
                None => self.hold.release(button.egui(), None),
            },
            Step::Click {
                at,
                button,
                mods: m,
            } => at
                .resolve(vp, &drawn)
                .and_then(|p| Ok(step::click(p, button.egui(), mods(m)?))),
            Step::DoubleClick { at, mods: m } => at
                .resolve(vp, &drawn)
                .and_then(|p| Ok(step::double_click(p, mods(m)?))),
            Step::Drag {
                from,
                to,
                button,
                mods: m,
            } => from.resolve(vp, &drawn).and_then(|a| {
                let z = to.resolve(vp, &drawn)?;
                Ok(step::drag(a, z, button.egui(), mods(m)?))
            }),
            Step::Scroll {
                dx,
                dy,
                at,
                mods: m,
                trackpad,
                frames,
                ..
            } => at.resolve(vp, &drawn).and_then(|p| {
                let d = Vec2::new(*dx, *dy);
                Ok(if *trackpad {
                    step::trackpad_scroll(p, d, frames.unwrap_or(1), mods(m)?)
                } else {
                    step::scroll(p, d, mods(m)?)
                })
            }),
            Step::Pinch {
                factor, at, frames, ..
            } => at
                .resolve(vp, &drawn)
                .map(|p| step::pinch(p, *factor, frames.unwrap_or(6))),
            Step::PerfStart => {
                self.perf.recording = true;
                self.perf.build.clear();
                self.perf.interval.clear();
                self.result(i, kind, Ok(String::new()));
                return true;
            }
            Step::PerfReport { label, max_ms } => {
                let r = self.perf_report(label, *max_ms);
                self.result(i, kind, r);
                return true;
            }
            Step::Key { name, mods: m } => {
                step::key(name).and_then(|k| Ok(self.hold.keep_mods(step::key_press(k, mods(m)?))))
            }
            Step::Hold { mods: m } => mods(m).and_then(|m| self.hold.hold_keys(i, m)),
            Step::Unhold {} => self.hold.unhold_keys(),
            Step::Text { text } => Ok(step::text(text)),
            Step::ClickRegistry { id, unless_shown } => {
                let shown = unless_shown
                    .as_deref()
                    // A slide-out fading out after a close is still drawn, but
                    // clicks reach the layer under it.
                    .filter(|u| {
                        crate::ui::drawn::rect_of(ctx, u).is_some()
                            && crate::ui::drawn::covered_by(ctx, u).is_none()
                    })
                    .map(str::to_string);
                if let Some(u) = shown {
                    self.result(i, kind, Ok(format!("{id} skipped: `{u}` is shown")));
                    return true;
                }
                self.invoked = None;
                let click = |r: egui::Rect| {
                    step::click(r.center(), egui::PointerButton::Primary, Default::default())
                };
                let opened = self.unfolded.take();
                match (crate::ui::drawn::covered_by(ctx, id), drawn(id)) {
                    (Some(over), _) => Err(format!("`{id}` is covered by window {over:?}")),
                    (None, Some(r)) => {
                        via = opened;
                        Ok(click(r))
                    }
                    (None, None) => match (opened, folded_group(app, ctx, id)) {
                        (Some(g), _) => Err(format!("`{id}` is not on screen after opening `{g}`")),
                        (None, Some((g, r))) => {
                            self.push(click(r), SETTLE_FRAMES);
                            self.unfolded = Some(g);
                            self.next = i;
                            return false;
                        }
                        (None, None) => Err(format!("`{id}` is not on screen")),
                    },
                }
            }
            Step::Hover { id } => crate::ui::drawn::rect_of(ctx, id)
                .map(|r| {
                    let delay = ctx.global_style().interaction.tooltip_delay;
                    let rest = Duration::from_secs_f32(delay + TOOLTIP_MARGIN_S);
                    self.hold_until = Some(Instant::now() + rest);
                    vec![vec![Event::PointerMoved(r.center())]]
                })
                .ok_or_else(|| format!("`{id}` is not on screen")),
            Step::Exercise {
                place,
                skip,
                select,
                shots,
            } => {
                let r = exercise::expand(app, place, skip, select.as_deref(), *shots).map(
                    |(steps, said)| {
                        self.insert_next(steps);
                        format!("{place}: {said}")
                    },
                );
                self.result(i, kind, r);
                return true;
            }
            Step::Entry(leaf) => {
                let (steps, said) = exercise::entry_steps(app, ctx, leaf);
                self.insert_next(steps);
                self.result(i, kind, Ok(said));
                return true;
            }
            Step::Select { category } => {
                let r = select_category(app, category);
                self.result(i, kind, r);
                self.settle = SETTLE_FRAMES;
                return false;
            }
            Step::Resize { size: [w, h] } => {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(Vec2::new(*w, *h)));
                self.result(i, kind, Ok(format!("{w}x{h}")));
                self.settle = RESIZE_FRAMES;
                return false;
            }
            Step::ClickLabel { label } => match crate::ui::drawn::find_label(ctx, label) {
                Ok((_, r)) => Ok(step::click(
                    r.center(),
                    egui::PointerButton::Primary,
                    Default::default(),
                )),
                Err(ids) if ids.is_empty() => Err(format!("no widget labelled `{label}`")),
                Err(ids) => Err(format!("`{label}` is ambiguous: {}", ids.join(", "))),
            },
            Step::RunCommand { command } => {
                let r = match serde_json::from_value::<ferro_core::AnyCommand>(command.clone()) {
                    Ok(c) => {
                        let name = c.name();
                        if app.run(c) {
                            Ok(name.to_string())
                        } else {
                            Err(format!("{name}: {}", last_message(app)))
                        }
                    }
                    Err(e) => Err(format!("bad command: {e}")),
                };
                self.result(i, kind, r);
                self.settle = SETTLE_FRAMES;
                return false;
            }
            Step::Open { path } => {
                self.opens += 1;
                let r = self.copy_fixture(path).and_then(|p| {
                    app.open_path(p.clone());
                    let said = last_message(app);
                    if said.starts_with("Opened") {
                        Ok(p.display().to_string())
                    } else {
                        Err(said)
                    }
                });
                self.result(i, kind, r);
                self.settle = SETTLE_FRAMES + 3;
                return false;
            }
            Step::Screenshot { name } => {
                let slot: ShotSlot = Arc::default();
                let put = slot.clone();
                let wake = ctx.clone();
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::ScreenshotCallback::new(move |img| {
                        if let Ok(mut s) = put.lock() {
                            *s = Some(img);
                        }
                        wake.request_repaint();
                    }),
                ));
                self.shot = Some(PendingShot {
                    name: name.clone(),
                    slot,
                    frames: 0,
                });
                return false;
            }
            Step::Assert(checks) => {
                for c in checks.list() {
                    let r = self.check(app, &c);
                    self.result(i, kind, r);
                }
                return true;
            }
            Step::Quit => {
                self.result(i, kind, Ok(String::new()));
                self.finish(ctx);
                return false;
            }
        };
        match r {
            Ok(frames) => {
                let settle = match s {
                    Step::Scroll { settle, .. } => settle.unwrap_or(SCROLL_FRAMES),
                    Step::Pinch { settle, .. } => settle.unwrap_or(SETTLE_FRAMES),
                    _ => SETTLE_FRAMES,
                };
                let what = match via {
                    Some(g) => format!("{} via {g}", describe(s)),
                    None => describe(s),
                };
                self.push(frames, settle);
                self.result(i, kind, Ok(what));
            }
            Err(e) => self.result(i, kind, Err(e)),
        }
        false
    }

    /// Summarise and stop the frame-time recording; append it to
    /// `<out>/perf.txt`.
    fn perf_report(&mut self, label: &str, max_ms: Option<f32>) -> Result<String, String> {
        self.perf.recording = false;
        let (bm, bp, bx) = stats(&self.perf.build);
        let (im, ip, ix) = stats(&self.perf.interval);
        let line = format!(
            "{label}: {} frames, build ms mean {bm:.2} p95 {bp:.2} max {bx:.2}, \
             interval ms mean {im:.2} p95 {ip:.2} max {ix:.2}",
            self.perf.build.len()
        );
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.out.join("perf.txt"))
        {
            let _ = writeln!(f, "{line}");
        }
        match max_ms {
            Some(m) if bp > f64::from(m) => Err(format!("{line} (p95 above {m} ms)")),
            _ => Ok(line),
        }
    }

    /// Copy project `path` (relative to the script) into the out folder, so
    /// autosave never writes the fixture; the copy's path. A new name per
    /// `open`: copying over the project the app has open fails as "database
    /// is locked".
    fn copy_fixture(&self, path: &str) -> Result<PathBuf, String> {
        let src = self.dir.join(path);
        let name = src
            .file_name()
            .ok_or_else(|| format!("{} is not a file", src.display()))?;
        let dst = self.out.join(copy_name(Path::new(name), self.opens));
        std::fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        Ok(dst)
    }

    fn poll_shot(&mut self) {
        let Some(shot) = &mut self.shot else {
            return;
        };
        shot.frames += 1;
        let img = shot.slot.lock().ok().and_then(|mut s| s.take());
        let name = shot.name.clone();
        let waited = shot.frames;
        let i = self.next - 1;
        if let Some(img) = img {
            self.shot = None;
            let path = self.out.join(format!("{name}.png"));
            let r = save_png(&img, &path)
                .map(|()| format!("{} ({}x{} px)", path.display(), img.size[0], img.size[1]));
            self.result(i, "screenshot", r);
        } else if waited > MAX_WAIT_FRAMES {
            self.shot = None;
            self.result(i, "screenshot", Err(format!("no image for `{name}`")));
        }
    }

    fn check(&self, app: &FerroApp, c: &Check) -> Result<String, String> {
        let same = |what: &str, want: String, got: String| {
            if want == got {
                Ok(format!("{what} = {got}"))
            } else {
                Err(format!("{what}: expected {want:?}, got {got:?}"))
            }
        };
        match c {
            Check::SelectionCount(n) => same(
                "selection_count",
                n.to_string(),
                app.interaction.selection().len().to_string(),
            ),
            Check::ElementCount(n) => same(
                "element_count",
                n.to_string(),
                app.doc().elements().count().to_string(),
            ),
            Check::UndoLabel(s) => same(
                "undo_label",
                s.clone(),
                crate::app::history::step_label(app.session.undo_name().unwrap_or("")),
            ),
            Check::RedoLabel(s) => same(
                "redo_label",
                s.clone(),
                crate::app::history::step_label(app.session.redo_name().unwrap_or("")),
            ),
            Check::ToolActive(s) => {
                let k = app.interaction.tool().kind;
                let id = crate::ui::registry::of_target(crate::keymap::Target::from_tool(k))
                    .map(|e| e.id)
                    .unwrap_or("");
                if s.eq_ignore_ascii_case(id) || s.eq_ignore_ascii_case(k.label()) {
                    Ok(format!("tool_active = {id}"))
                } else {
                    Err(format!(
                        "tool_active: expected {s:?}, got {id:?} ({})",
                        k.label()
                    ))
                }
            }
            Check::EditState(s) => {
                use crate::ui::type_edit::EditState;
                let got = match app.interaction.editing() {
                    None => "none",
                    Some(EditState::Form(_)) => "form",
                    Some(EditState::Type { .. }) => "type",
                    Some(EditState::Element(_)) => "element",
                };
                same("edit_state", s.to_lowercase(), got.to_string())
            }
            Check::Invoked(s) => same(
                "invoked",
                s.clone(),
                self.invoked.clone().unwrap_or_default(),
            ),
            Check::AnnotationText(s) => {
                let texts: Vec<String> = ferro_scene::annotation::annotation_records(app.doc())
                    .into_iter()
                    .flat_map(|r| r.texts.into_iter().flat_map(|t| t.lines))
                    .collect();
                if texts.iter().any(|t| t == s) {
                    Ok(format!("annotation_text = {s}"))
                } else {
                    Err(format!("annotation_text: no {s:?} in {texts:?}"))
                }
            }
            Check::NoPanic => {
                let now = crate::report::pending_crashes().len();
                if now > self.crashes_at_start {
                    Err(format!(
                        "{} new crash report(s)",
                        now - self.crashes_at_start
                    ))
                } else {
                    Ok("no_panic".into())
                }
            }
        }
    }

    fn finish(&mut self, ctx: &egui::Context) {
        if let Some(m) = self.hold.left_held() {
            let i = self.hold.held().map_or(0, |h| h.step);
            self.result(i, "press", Err(m));
        }
        if let Some((m, i)) = self.hold.left_keys() {
            self.result(i, "hold", Err(m));
        }
        self.finished = true;
        self.input.clear();
        let total = self.steps.len();
        let ok = self.failed == 0 && self.next >= total;
        let line = if ok {
            format!("PASS ({} steps)", self.next)
        } else if self.next < total {
            format!(
                "FAIL ({} failed, stopped at step {} of {total})",
                self.failed, self.next
            )
        } else {
            format!("FAIL ({} failed)", self.failed)
        };
        self.write(&line);
        self.exit.store(if ok { 0 } else { 1 }, Ordering::SeqCst);
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// The window is closing: a script that did not finish fails.
    pub fn on_exit(&mut self) {
        if !self.finished {
            self.finished = true;
            self.failed += 1;
            self.write("FAIL (the window closed before the script finished)");
            self.exit.store(1, Ordering::SeqCst);
        }
    }
}

/// A short description of an input step for the log.
fn describe(s: &Step) -> String {
    match s {
        Step::Key { name, mods } if !mods.is_empty() => format!("{}+{name}", mods.join("+")),
        Step::Key { name, .. } => name.clone(),
        Step::Hold { mods } => mods.join("+"),
        Step::Text { text } => format!("{text:?}"),
        Step::ClickRegistry { id, .. } | Step::Hover { id } => id.clone(),
        Step::ClickLabel { label } => label.clone(),
        _ => String::new(),
    }
}

/// Select every placed element of category `name` (stable name; `""`
/// clears); its types are left out, as a click in the model would.
fn select_category(app: &mut FerroApp, name: &str) -> Result<String, String> {
    if name.is_empty() {
        app.interaction.selection_mut().clear();
        return Ok("cleared".into());
    }
    let c: ferro_core::model::Category = serde_json::from_value(serde_json::json!(name))
        .map_err(|_| format!("unknown category `{name}`"))?;
    let ids: Vec<ferro_core::ElementId> = app
        .doc()
        .elements()
        .filter(|e| e.category == c && !e.is_definition())
        .map(|e| e.id)
        .collect();
    if ids.is_empty() {
        return Err(format!("no {name} in the document"));
    }
    *app.interaction.selection_mut() = ids.iter().copied().collect();
    Ok(format!("{} selected", ids.len()))
}

/// The file name of the `n`-th opened copy (from 1) of fixture `name`:
/// `name` itself first, then `<stem>-<n>.<ext>`.
pub fn copy_name(name: &Path, n: u32) -> PathBuf {
    if n <= 1 {
        return name.to_path_buf();
    }
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    match name.extension() {
        Some(e) => PathBuf::from(format!("{stem}-{n}.{}", e.to_string_lossy())),
        None => PathBuf::from(format!("{stem}-{n}")),
    }
}

/// The latest status message, for a failed command or open.
/// The folded group of the shown Ribbon tab that holds entry `id`: its
/// drawn key (`group:<caption>`) and rect, when it is on screen and clear.
fn folded_group(app: &FerroApp, ctx: &egui::Context, id: &str) -> Option<(String, egui::Rect)> {
    crate::ui::registry::groups_of(app.ribbon.tab)
        .iter()
        .filter(|g| g.slots.iter().any(|s| s.ids().contains(&id)))
        .map(|g| crate::ui::drawn::group_key(g.caption))
        .find_map(|k| {
            let r = crate::ui::drawn::rect_of(ctx, &k)?;
            crate::ui::drawn::covered_by(ctx, &k)
                .is_none()
                .then_some((k, r))
        })
}

fn last_message(app: &FerroApp) -> String {
    app.messages
        .last()
        .map(|m| m.text.clone())
        .unwrap_or_else(|| "failed".into())
}

/// Write `img` as an RGBA PNG.
pub fn save_png(img: &egui::ColorImage, path: &Path) -> Result<(), String> {
    let [w, h] = img.size;
    let bytes: Vec<u8> = img
        .pixels
        .iter()
        .flat_map(|c| c.to_srgba_unmultiplied())
        .collect();
    let buf = image::RgbaImage::from_raw(w as u32, h as u32, bytes)
        .ok_or("image size does not match its pixels")?;
    buf.save(path).map_err(|e| e.to_string())
}
