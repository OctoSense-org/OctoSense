//! The system chat pane, drawn by the shell like its other surfaces
//! (approvals/view.rs, glance_panel.rs): a medium pane at the left of the
//! desktop ([`default_pane`]), which the person can move and size; the
//! whole screen on a phone (or any narrow window).
//!
//! It shows the conversation ([`super::model`]): the person's messages,
//! the assistant's streamed text, each tool call with its status, the
//! approvals the shell's sheet holds (a note only: the sheet answers them),
//! notices, and the open question with its options. Below it the prompt,
//! Send (Stop while a turn runs); above it New conversation and Close.
//!
//! The shell gives it pointer events first while it is open
//! ([`ShellSystemChat::pointer`]), the keyboard (`super::key`) and text
//! input (`super::text_input`, [`ShellSystemChat::ime`]).
//!
//! - **Placing it** (a desktop, not the full-screen surface): the header
//!   (title and status) moves the pane, an edge or a corner sizes it, each
//!   with its cursor; a double-click on the header puts it back where it
//!   opens. The placement holds while the shell runs and stays on screen
//!   when the window shrinks ([`placed_pane`], [`dragged`]).
//! - **The caret** blinks at the end of the prompt while the pane holds
//!   the keyboard, and stays on while the person types.
//! - **The prompt** takes several lines: it grows with what is typed up to
//!   [`PROMPT_LINES`], then shows its last lines; Shift+Return breaks a
//!   line ([`super::composer`]). On a desktop it takes the keyboard when the
//!   pane opens, so an input method (Chinese, Japanese) composes in it at
//!   once, its candidates at the caret.
//! - **Replies are Markdown** ([`super::markdown`]): styled runs, lists,
//!   quotes, code and rules. Text wraps between CJK characters as well as
//!   at spaces. The laid-out transcript is kept until the conversation,
//!   the width or the font changes.
//! - **Colours** follow the shell's theme, light or dark, like its other
//!   surfaces ([`ShellSystemChat::set_material`]).
//! - **Scrolling**: the wheel, and a touch drag with its fling
//!   ([`TouchScroll`]): a phone sends no scroll events for a drag. A drag
//!   that starts on a button scrolls and presses nothing.
//! - **The keyboard of a phone**: a press in the prompt takes the key focus
//!   and asks for the input method, as makepad's `TextInput` does; taking
//!   the focus again is what brings back a keyboard the person dismissed
//!   (the platform ignores a request after a dismissal until then). While
//!   the prompt holds the focus, the pane answers the input method's state
//!   query with the prompt's text ([`super::composer`]).
//!
//! The same pane is the "Ask <app>" panel (`app_panel: true`,
//! [`crate::app_chat`]): an app agent's conversation, both lanes with their
//! speakers, and its composer. The two lanes are independent: Send shows
//! whenever the PERSON's lane is idle, even while the system agent's turn
//! runs, and Stop stops the person's own turn. The system agent's running
//! turn has its own row with "Stop the system agent's task". On a desktop
//! the panel stands right of the system chat when both are open, so the
//! two lanes show side by side; on a phone it is a full-screen sheet.

use makepad_widgets::*;

pub mod mac;

use super::composer::{Composer, LineLayout, Pane};
use super::markdown as md;
use super::model::{ApprovalState, ChatModel, Item, Phase, Role, ToolStatus};
use crate::approvals::view::Buttons;
use crate::shell::ui::{contains, rect, wrap_styled_spaced_between, DrawShellFill, HAlign, Ico, ShellDraw, Trace};
use crate::shell::ai_pane::DrawMacSpinner;
use crate::shell::{alpha, darker, MaterialTokens, ShellPalette, ShellTokens};
use mac::MacState;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

thread_local! {
    /// Each pane's prompt as last drawn (its lines, their characters' x):
    /// Up and Down from the keyboard move by them ([`prompt_layout`]).
    static PROMPT_LAYOUT: RefCell<[Vec<LineLayout>; 2]> = RefCell::new([Vec::new(), Vec::new()]);
}

/// A pane's prompt lines as last drawn.
pub fn prompt_layout(pane: Pane) -> Vec<LineLayout> {
    PROMPT_LAYOUT.with(|l| l.borrow()[pane as usize].clone())
}

/// Where the prompt's lines were drawn, for a click and a drag: the first
/// line shown, its top, the line height, the text's left edge and every
/// line's layout.
#[derive(Clone, Debug, Default)]
struct PromptGeom {
    first: usize,
    top: f64,
    line_h: f64,
    inner_x: f64,
    layout: Vec<LineLayout>,
}

/// Each drawn prompt line's start in the text and its character
/// boundaries' x, measured at `px` (the drawn size).
fn layout_prompt(d: &mut ShellDraw, cx: &mut Cx2d, text: &str, lines: &[String], px: f64) -> Vec<LineLayout> {
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    let mut out = Vec::with_capacity(lines.len());
    for line in lines {
        let mut xs = Vec::with_capacity(line.chars().count() + 1);
        xs.push(0.0);
        let mut w = 0.0;
        for c in line.chars() {
            let mut buf = [0u8; 4];
            w += d.measure(cx, false, px, c.encode_utf8(&mut buf));
            xs.push(w);
        }
        let n = xs.len() - 1;
        out.push(LineLayout { start: at, xs });
        at += n;
        if chars.get(at) == Some(&'\n') {
            at += 1;
        }
    }
    out
}

script_mod! {
    use mod.prelude.widgets_internal.*
    use mod.widgets.*

    mod.widgets.ShellSystemChatBase = #(ShellSystemChat::register_widget(vm))
    mod.widgets.ShellSystemChat = set_type_default() do mod.widgets.ShellSystemChatBase {
        width: Fill
        height: Fill
        draw_bg +: {}
        d +: {}
        draw_compose +: {svg: crate_resource("self:resources/icons/compose.svg")}
    }
}

/// The desktop column's width.
pub const PANE_W: f64 = 440.0;
/// Narrower than this, the pane takes the whole screen (the phone surface).
pub const FULL_SCREEN_BELOW: f64 = 720.0;
const PAD: f64 = 16.0;
const FIELD_H: f64 = 36.0;
/// The desktop pane's default height, as a share of the screen's, and the
/// most it takes by default.
const DEFAULT_HEIGHT: f64 = 0.6;
const DEFAULT_MAX_H: f64 = 640.0;
/// The smallest the person may size the desktop pane.
pub const MIN_W: f64 = 320.0;
pub const MIN_H: f64 = 240.0;
/// The resize band along the pane's edges, and its corners' reach.
const EDGE: f64 = 6.0;
const CORNER: f64 = 14.0;
/// The header the pane is moved by: the padding, the title and the status.
const HEADER_H: f64 = PAD + 30.0 + 22.0;
/// Two presses on the header this close (seconds) put the pane back.
const DOUBLE_PRESS_S: f64 = 0.4;
/// The caret's half period (seconds), as makepad's `TextInput` blinks.
const BLINK_S: f64 = 0.5;
/// The most lines the prompt grows to; past them its last lines show.
pub const PROMPT_LINES: usize = 8;
/// A list's nesting step, a quote's and a code line's inset.
const LIST_INDENT: f64 = 16.0;
const QUOTE_INDENT: f64 = 12.0;
const CODE_PAD: f64 = 8.0;

/// What a press on the desktop pane's frame drags: the header moves it; an
/// edge or a corner (by compass point) sizes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Move,
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
}

impl Grip {
    fn cursor(self) -> MouseCursor {
        match self {
            Grip::Move => MouseCursor::Move,
            Grip::N | Grip::S => MouseCursor::NsResize,
            Grip::E | Grip::W => MouseCursor::EwResize,
            Grip::NE | Grip::SW => MouseCursor::NeswResize,
            Grip::NW | Grip::SE => MouseCursor::NwseResize,
        }
    }
}

/// `v` within `lo..=hi`, `lo` winning when the range is empty (a screen
/// smaller than the pane's minimum).
fn between(v: f64, lo: f64, hi: f64) -> f64 {
    v.min(hi).max(lo)
}

/// The part of the surface `r` inside the window `pass` (its size; zero
/// when unknown): the surface starts under the bar yet is the window's
/// height, so its bottom would hang past the window, and with it the
/// pane's bottom edge and padding.
pub fn visible(r: Rect, pass: Vec2d) -> Rect {
    if pass.x <= 0.0 || pass.y <= 0.0 {
        return r;
    }
    rect(r.pos.x, r.pos.y, r.size.x.min((pass.x - r.pos.x).max(0.0)), r.size.y.min((pass.y - r.pos.y).max(0.0)))
}

/// Where the desktop pane opens: a medium pane at the left (the column's
/// width, [`DEFAULT_HEIGHT`] of the screen up to [`DEFAULT_MAX_H`]),
/// centred top to bottom; `beside` (the "Ask <app>" panel while the system
/// chat is open) right of the system chat's.
pub fn default_pane(screen: Rect, gap: f64, beside: bool) -> Rect {
    let h = between(screen.size.y * DEFAULT_HEIGHT, MIN_H, DEFAULT_MAX_H).min((screen.size.y - gap * 2.0).max(0.0));
    let x = screen.pos.x + gap + if beside { PANE_W + gap } else { 0.0 };
    placed_pane(rect(x, screen.pos.y + (screen.size.y - h) * 0.5, PANE_W, h), screen)
}

/// A placement kept on `screen`: no smaller than the minimum (unless the
/// screen is), no larger than the screen, wholly on it.
pub fn placed_pane(r: Rect, screen: Rect) -> Rect {
    let w = between(r.size.x, MIN_W.min(screen.size.x), screen.size.x);
    let h = between(r.size.y, MIN_H.min(screen.size.y), screen.size.y);
    let x = between(r.pos.x, screen.pos.x, screen.pos.x + screen.size.x - w);
    let y = between(r.pos.y, screen.pos.y, screen.pos.y + screen.size.y - h);
    rect(x, y, w, h)
}

/// The pane `from`, dragged by `grip` through `d`: moved, or one or two of
/// its edges moved, never past the minimum size or off `screen`.
pub fn dragged(grip: Grip, from: Rect, d: Vec2d, screen: Rect) -> Rect {
    if grip == Grip::Move {
        return placed_pane(rect(from.pos.x + d.x, from.pos.y + d.y, from.size.x, from.size.y), screen);
    }
    let (mut l, mut t) = (from.pos.x, from.pos.y);
    let (mut r, mut b) = (l + from.size.x, t + from.size.y);
    let (sr, sb) = (screen.pos.x + screen.size.x, screen.pos.y + screen.size.y);
    if matches!(grip, Grip::W | Grip::NW | Grip::SW) {
        l = between(l + d.x, screen.pos.x, r - MIN_W);
    }
    if matches!(grip, Grip::E | Grip::NE | Grip::SE) {
        r = between(r + d.x, l + MIN_W, sr);
    }
    if matches!(grip, Grip::N | Grip::NW | Grip::NE) {
        t = between(t + d.y, screen.pos.y, b - MIN_H);
    }
    if matches!(grip, Grip::S | Grip::SW | Grip::SE) {
        b = between(b + d.y, t + MIN_H, sb);
    }
    placed_pane(rect(l, t, r - l, b - t), screen)
}

/// The desktop pane's frame, as hits: corners, then edges, then the header,
/// so an edge wins over the header it crosses. Pushed after the controls,
/// which win over all of them.
fn grips(pane: Rect) -> Vec<(Rect, Hit)> {
    let (x, y, w, h) = (pane.pos.x, pane.pos.y, pane.size.x, pane.size.y);
    vec![
        (rect(x, y, CORNER, CORNER), Hit::Grip(Grip::NW)),
        (rect(x + w - CORNER, y, CORNER, CORNER), Hit::Grip(Grip::NE)),
        (rect(x, y + h - CORNER, CORNER, CORNER), Hit::Grip(Grip::SW)),
        (rect(x + w - CORNER, y + h - CORNER, CORNER, CORNER), Hit::Grip(Grip::SE)),
        (rect(x, y, w, EDGE), Hit::Grip(Grip::N)),
        (rect(x, y + h - EDGE, w, EDGE), Hit::Grip(Grip::S)),
        (rect(x, y, EDGE, h), Hit::Grip(Grip::W)),
        (rect(x + w - EDGE, y, EDGE, h), Hit::Grip(Grip::E)),
        (rect(x, y, w, HEADER_H.min(h)), Hit::Grip(Grip::Move)),
    ]
}

/// A drag of the pane's frame under way: by what, from where, and the pane
/// it started from.
#[derive(Clone, Copy, Debug)]
struct PaneDrag {
    grip: Grip,
    start: Vec2d,
    from: Rect,
}

#[derive(Clone, Debug, PartialEq)]
enum Hit {
    Close,
    New,
    Send,
    Stop,
    /// Voice capture & transcription controls in the composer.
    VoiceStart,
    VoiceCancel,
    VoiceInsert,
    VoiceSend,
    /// "Ask <app>": stop the system agent's turn in this conversation.
    StopSystemAgent,
    Option { question: String, count: usize, label: String },
    OpenProviders,
    /// A reply's Copy button (its item).
    Copy(usize),
    StudioNotes(String),
    Field,
    Pane,
    /// The desktop pane's frame ([`Grip`]).
    Grip(Grip),
    /// A Mac: try the connection again, or ask for the app's consent again.
    Retry,
    /// A Mac: Settings' list of assistants.
    OpenSettings,
    /// A Mac: the overlay scroller's knob.
    Knob,
}

/// What a pointer event did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Not the pane's.
    Ignored,
    Taken,
    /// "Open AI Providers": the shell launches it.
    OpenProviders,
}

/// The line of text the header shows for a phase.
pub fn phase_text(phase: &Phase) -> String {
    match phase {
        Phase::Idle | Phase::Connecting => "Connecting to the assistant\u{2026}".into(),
        Phase::NoKernel(why) => format!("The assistant isn't available on this device: {why}."),
        Phase::NoProvider => "No model provider is set up yet. Add one in AI Providers.".into(),
        Phase::Ready => "The system agent \u{00b7} ready".into(),
        Phase::Running { .. } => "Working\u{2026}".into(),
        Phase::Reconnecting(why) => format!("{why}; reconnecting\u{2026}"),
    }
}

/// The composer's button: Send, or Stop while the person's own turn runs.
/// `person_running`: the turn the person started (in "Ask <app>" the
/// person's lane only; the system agent's lane never turns Send into Stop).
/// The label, what a press does, and whether it is enabled.
fn composer_button(person_running: bool, usable: bool, draft: &str) -> (&'static str, Hit, bool) {
    if person_running {
        ("Stop", Hit::Stop, usable)
    } else {
        ("Send", Hit::Send, usable && !draft.trim().is_empty())
    }
}

/// A finger's width around a button that still counts as on it.
const FINGER: f64 = 8.0;

fn grown(r: Rect) -> Rect {
    rect(r.pos.x - FINGER, r.pos.y - FINGER, r.size.x + FINGER * 2.0, r.size.y + FINGER * 2.0)
}

/// Whether a target gets a finger's width of slop: buttons do; the pane,
/// the prompt and an answer option (an answer must be meant) do not.
fn has_slop(hit: &Hit) -> bool {
    !matches!(hit, Hit::Pane | Hit::Field | Hit::Option { .. } | Hit::Grip(_))
}

/// What a press at `p` hits: a control first (a button's finger's width
/// around it counts, for touch), else the pane itself.
fn hit_in(hits: &[(Rect, Hit)], p: Vec2d) -> Option<Hit> {
    hits.iter()
        .find(|(r, h)| *h != Hit::Pane && contains(*r, p))
        .or_else(|| hits.iter().find(|(r, h)| has_slop(h) && contains(grown(*r), p)))
        .or_else(|| hits.iter().find(|(r, _)| contains(*r, p)))
        .map(|(_, h)| h.clone())
}

/// A lift at `p` still on what was pressed (`hit` at `r`).
fn lifted_on(hit: &Hit, r: Rect, p: Vec2d) -> bool {
    contains(if has_slop(hit) { grown(r) } else { r }, p)
}

/// The label of the system agent's running row's control.
pub const STOP_SYSTEM_AGENT: &str = "Stop the system agent's task";

/// Touch scrolling: a drag past a small slop scrolls, and a lift while
/// moving flings, slowing down. Positions in pixels, times in seconds;
/// deltas in the pane's units (positive: back, toward older lines: a finger
/// moving down).
#[derive(Clone, Debug, Default)]
pub struct TouchScroll {
    /// The finger (uid), where it went down, its last y and time.
    touch: Option<(u64, Vec2d, f64, f64)>,
    dragging: bool,
    /// Pixels per second, smoothed over the drag.
    velocity: f64,
    /// The fling's speed and the time of its last step.
    fling: Option<(f64, f64)>,
}

impl TouchScroll {
    /// How far a finger moves before a press becomes a drag.
    pub const SLOP: f64 = 8.0;
    /// Slower than this, a fling stops.
    const MIN_SPEED: f64 = 30.0;
    /// The fling's speed halves about every 0.17 s.
    const DECAY: f64 = 4.0;

    pub fn start(&mut self, uid: u64, at: Vec2d, time: f64) {
        self.touch = Some((uid, at, at.y, time));
        self.dragging = false;
        self.velocity = 0.0;
        self.fling = None;
    }

    pub fn is_dragging(&self) -> bool {
        self.dragging
    }

    /// The finger moved: the scroll delta, once it is a drag.
    pub fn moved(&mut self, uid: u64, at: Vec2d, time: f64) -> Option<f64> {
        let (id, start, last_y, last_t) = self.touch?;
        if id != uid {
            return None;
        }
        if !self.dragging && (at - start).length() < Self::SLOP {
            return None;
        }
        let first = !self.dragging;
        self.dragging = true;
        // The first step of a drag starts where the slop ended, so the
        // content does not jump by the slop.
        let dy = if first { 0.0 } else { at.y - last_y };
        let dt = time - last_t;
        if dt > 0.0 && !first {
            self.velocity = self.velocity * 0.3 + (dy / dt) * 0.7;
        }
        self.touch = Some((id, start, at.y, time));
        Some(dy)
    }

    /// The finger lifted: true when it was a drag (so no press). A drag
    /// still moving starts a fling.
    pub fn stop(&mut self, uid: u64, time: f64) -> bool {
        let Some((id, _, _, last_t)) = self.touch else { return false };
        if id != uid {
            return false;
        }
        self.touch = None;
        let dragged = std::mem::take(&mut self.dragging);
        // A finger that rested before lifting does not fling.
        if dragged && time - last_t < 0.1 && self.velocity.abs() > Self::MIN_SPEED {
            self.fling = Some((self.velocity, time));
        }
        dragged
    }

    pub fn is_flinging(&self) -> bool {
        self.fling.is_some()
    }

    pub fn cancel_fling(&mut self) {
        self.fling = None;
    }

    /// One frame of a fling at `time`: the delta to scroll by.
    pub fn fling_step(&mut self, time: f64) -> Option<f64> {
        let (speed, last) = self.fling?;
        // A frame's time from another clock, or a long pause: one frame.
        let dt = if time > last && time - last <= 0.05 { time - last } else { 1.0 / 60.0 };
        let next = speed * (-Self::DECAY * dt).exp();
        if next.abs() < Self::MIN_SPEED {
            self.fling = None;
        } else {
            self.fling = Some((next, time));
        }
        Some(speed * dt)
    }
}

/// One drawn line of the transcript.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    /// The line as plain text (what a hidden-window run logs).
    text: String,
    /// Its styled runs (a reply's Markdown), drawn instead of `text`.
    runs: md::Runs,
    bold: bool,
    small: bool,
    dim: bool,
    accent: bool,
    gap_before: f64,
    /// How far right of the transcript's edge it starts (lists, quotes).
    indent: f64,
    /// A heading's size over the body's; 1 for any other line.
    scale: f64,
    kind: LineKind,
    /// What a copy puts between the line before and this one: a line
    /// break, the space its wrap took, or nothing ([`joint`]).
    joint: &'static str,
    /// The conversation item the line shows.
    item: usize,
}

/// What a transcript line is drawn as, besides its text.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum LineKind {
    #[default]
    Text,
    /// A line of a code block or a table, on a tint.
    Code,
    /// A quoted line, with a bar to its left.
    Quote,
    Rule,
    /// Under a finished reply: its Copy button.
    Actions,
    /// A Mac: a line of the person's own message, in a bubble.
    Person,
    /// A Mac: a tool's or an approval's line, with its glyph.
    Status(mac::StatusGlyph),
}

/// The height of a reply's row of actions.
const ACTIONS_H: f64 = 22.0;
/// How long Copy says "Copied".
const COPIED_S: f64 = 1.5;
/// How far a selecting drag past the transcript's top or bottom scrolls it
/// at each move.
const SELECT_SCROLL: f64 = 12.0;

impl Line {
    fn plain(text: String, bold: bool, small: bool, dim: bool, accent: bool, gap_before: f64) -> Line {
        Line { text, runs: Vec::new(), bold, small, dim, accent, gap_before, indent: 0.0, scale: 1.0, kind: LineKind::Text, joint: "\n", item: 0 }
    }

    fn height(&self, body: f64, small: f64) -> f64 {
        let px = if self.small { small } else { body } * self.scale;
        self.gap_before
            + match self.kind {
                LineKind::Rule => 12.0,
                LineKind::Actions => ACTIONS_H,
                _ => px * 1.45,
            }
    }
}

/// The joint before a wrapped line: a line break before a block's first
/// line, else the space the wrap took, if it took one.
fn joint(first: bool, spaced: bool) -> &'static str {
    if first {
        "\n"
    } else if spaced {
        " "
    } else {
        ""
    }
}

/// The transcript as laid out: its lines, and their text as one string
/// (what a selection copies), each line's start in it.
struct Laid {
    lines: Vec<Line>,
    starts: Vec<usize>,
    text: String,
}

fn joined(lines: Vec<Line>) -> Laid {
    let mut text = String::new();
    let mut starts = Vec::with_capacity(lines.len());
    for (i, line) in lines.iter().enumerate() {
        if i > 0 {
            text.push_str(line.joint);
        }
        starts.push(text.len());
        text.push_str(&line.text);
    }
    Laid { lines, starts, text }
}

/// `i` moved back to a character boundary of `s`.
fn floor_boundary(s: &str, i: usize) -> usize {
    let mut i = i.min(s.len());
    while !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// The text between two offsets in either order, without the streaming
/// caret; None when they meet.
fn copy_of(text: &str, a: usize, b: usize) -> Option<String> {
    let (a, b) = (floor_boundary(text, a.min(b)), floor_boundary(text, a.max(b)));
    let out: String = text[a..b].chars().filter(|c| *c != '\u{258d}').collect();
    (!out.is_empty()).then_some(out)
}

/// A selection in the transcript, kept as makepad's `TextFlow` keeps one:
/// an anchor and a cursor (offsets into [`Laid::text`]), found from the
/// runs drawn last frame by a [`SelectionTracker`] ([`ShellDraw::label_traced`]).
#[derive(Default)]
struct TranscriptSelection {
    tracker: SelectionTracker,
    anchor: usize,
    cursor: usize,
    /// A drag is selecting.
    dragging: bool,
    /// The last press: when, and where (a second soon after on the same
    /// place takes the word).
    press: (f64, usize),
    /// The transcript's area: a press in it selects.
    region: Rect,
    /// What the offsets are for: the measure (a new width wraps the lines
    /// anew) and how many items there were (fewer: a new conversation).
    measure: (f64, f64, f64, f64),
    items: usize,
}

impl TranscriptSelection {
    fn range(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }

    fn clear(&mut self) {
        self.anchor = 0;
        self.cursor = 0;
        self.dragging = false;
    }

    /// A run just drawn at `text_start` in the transcript's text.
    fn push(&mut self, trace: Option<Trace>, text_start: usize) {
        if let Some(t) = trace {
            self.tracker.segments.push(SelectionSegment::Text { laidout_text: t.laidout, origin: t.origin, font_scale: t.font_scale, text_start });
        }
    }
}

/// What a laid-out transcript depends on: its items, whether a turn runs
/// (the streaming caret), the width, the two font sizes and the text
/// scale. Never the prompt: typing does not lay the transcript out again.
#[derive(Clone, Debug, PartialEq)]
struct TranscriptKey {
    items: Vec<Item>,
    running: bool,
    width: f64,
    body: f64,
    small: f64,
    scale: f64,
}

/// The room an inline code chip has on each side of its words, beside the
/// words around it rather than over their spaces.
const CHIP_PAD: f64 = 3.0;

/// Styled runs wrapped to `width`, each run measured in its weight at `px`
/// (the drawn size), each line with whether its break took a space.
fn wrap_runs(d: &mut ShellDraw, cx: &mut Cx2d, runs: &md::Runs, width: f64, px: f64, bold: bool) -> Vec<(md::Runs, bool)> {
    let runs: Vec<(&str, md::Style)> = runs.iter().map(|(t, s)| (t.as_str(), *s)).collect();
    // Code runs in the theme's code face with their chip's room, the rest in its regular or bold.
    // The space after code is the words' own, as the one before it is: the chip has the same
    // room on each side.
    let between = |before: md::Style, after: md::Style| if before.code && !after.code { after } else { before };
    wrap_styled_spaced_between(&runs, width, |t, s| {
        if s.code {
            d.with_code(|d| d.measure(cx, false, px, t)) + if t.trim().is_empty() { 0.0 } else { CHIP_PAD * 2.0 }
        } else {
            d.measure(cx, bold || s.bold, px, t)
        }
    }, between)
}

/// A code line wrapped to `width` between characters, its spaces kept (a
/// tab as four).
fn wrap_code(d: &mut ShellDraw, cx: &mut Cx2d, text: &str, width: f64, px: f64) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut w = 0.0;
    for c in text.chars() {
        let piece = if c == '\t' { "    ".to_string() } else { c.to_string() };
        let cw = d.with_code(|d| d.measure(cx, false, px, &piece));
        if !line.is_empty() && w + cw > width {
            lines.push(std::mem::take(&mut line));
            w = 0.0;
        }
        line.push_str(&piece);
        w += cw;
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// An agent's reply as transcript lines ([`md::blocks`]): each block
/// wrapped to `width`, the first line `gap` below the speaker.
fn markdown_lines(d: &mut ShellDraw, cx: &mut Cx2d, lines: &mut Vec<Line>, text: &str, width: f64, body: f64, gap: f64) {
    let ts = d.text_scale();
    let first = lines.len();
    let mut gap_next = gap;
    for block in md::blocks(text) {
        let base = Line::plain(String::new(), false, false, false, false, 0.0);
        let mut out: Vec<Line> = Vec::new();
        match block {
            md::Block::Blank => {
                gap_next = gap_next.max(6.0);
                continue;
            }
            md::Block::Rule => out.push(Line { kind: LineKind::Rule, dim: true, ..base }),
            md::Block::Code(code) => {
                let wrapped = wrap_code(d, cx, &code, (width - CODE_PAD * 2.0).max(1.0), body * ts);
                let wrapped = if wrapped.is_empty() { vec![String::new()] } else { wrapped };
                out.extend(wrapped.into_iter().enumerate().map(|(i, l)| Line { text: l, kind: LineKind::Code, indent: CODE_PAD, joint: joint(i == 0, false), ..base.clone() }));
            }
            md::Block::Heading(level, runs) => {
                let scale = match level {
                    1 => 1.3,
                    2 => 1.15,
                    _ => 1.0,
                };
                if lines.len() > first {
                    gap_next = gap_next.max(8.0);
                }
                out.extend(wrap_runs(d, cx, &runs, width, body * scale * ts, true).into_iter().enumerate().map(|(i, (r, sp))| Line { runs: r, bold: true, scale, joint: joint(i == 0, sp), ..base.clone() }));
            }
            md::Block::Item { depth, marker, runs } => {
                let indent = depth as f64 * LIST_INDENT;
                let marker = format!("{marker} ");
                let mw = d.measure(cx, false, body * ts, &marker);
                let wrapped = wrap_runs(d, cx, &runs, (width - indent - mw).max(1.0), body * ts, false);
                let wrapped = if wrapped.is_empty() { vec![(Vec::new(), false)] } else { wrapped };
                for (i, (mut r, sp)) in wrapped.into_iter().enumerate() {
                    let at = if i == 0 {
                        r.insert(0, (marker.clone(), md::Style::default()));
                        indent
                    } else {
                        indent + mw
                    };
                    out.push(Line { runs: r, indent: at, joint: joint(i == 0, sp), ..base.clone() });
                }
            }
            md::Block::Quote(runs) => {
                out.extend(wrap_runs(d, cx, &runs, (width - QUOTE_INDENT).max(1.0), body * ts, false).into_iter().enumerate().map(|(i, (r, sp))| Line { runs: r, dim: true, indent: QUOTE_INDENT, kind: LineKind::Quote, joint: joint(i == 0, sp), ..base.clone() }));
            }
            md::Block::Para(runs) => {
                out.extend(wrap_runs(d, cx, &runs, width, body * ts, false).into_iter().enumerate().map(|(i, (r, sp))| Line { runs: r, joint: joint(i == 0, sp), ..base.clone() }));
            }
        }
        for mut line in out {
            if !line.runs.is_empty() {
                line.text = line.runs.iter().map(|(t, _)| t.as_str()).collect();
            }
            line.gap_before = std::mem::take(&mut gap_next);
            lines.push(line);
        }
    }
}

#[derive(Script, ScriptHook, Widget)]
pub struct ShellSystemChat {
    #[uid]
    uid: WidgetUid,
    #[source]
    source: ScriptObjectRef,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    #[redraw]
    #[live]
    draw_bg: DrawShellFill,
    #[live]
    d: ShellDraw,
    #[live]
    tokens: ShellTokens,
    /// The "Ask <app>" panel ([`crate::app_chat`]) instead of the system chat.
    #[live]
    app_panel: bool,
    /// A Mac: the New Conversation tool and the spinner ([`mac`]).
    #[live]
    draw_compose: DrawSvg,
    #[live]
    spinner: DrawMacSpinner,
    /// The pane's own area: what `redraw` repaints (`draw_bg` draws
    /// nothing, so its area alone would repaint nothing).
    #[redraw]
    #[rust]
    area: Area,
    #[rust]
    hits: Vec<(Rect, Hit)>,
    #[rust]
    pane: Rect,
    #[rust]
    down: Option<Hit>,
    #[rust]
    hover: Option<Rect>,
    /// How far the transcript can scroll back.
    #[rust]
    max_scroll: f64,
    #[rust]
    touch: TouchScroll,
    #[rust]
    fling_frame: NextFrame,
    /// The prompt's rect (the input method's anchor).
    #[rust]
    field: Rect,
    /// The prompt's text the input method was last told.
    #[rust]
    ime_text: Option<String>,
    /// The prompt could be typed into at the last frame.
    #[rust]
    usable: bool,
    /// The rect of what the press went down on (a tap acts on it if the
    /// finger lifts within it, give or take a finger's width).
    #[rust]
    down_rect: Option<Rect>,
    /// What the last frame showed, one string per line (for tests and the
    /// hidden-window runs' logs).
    #[rust]
    pub shown: Vec<String>,
    /// Where the person put the desktop pane (None: where it opens).
    #[rust]
    placed: Option<Rect>,
    /// The surface the pane was last drawn on (a drag stays on it).
    #[rust]
    screen: Rect,
    /// The pane's frame being dragged.
    #[rust]
    drag: Option<PaneDrag>,
    /// The grip under the pointer (its cursor is worn).
    #[rust]
    grip_hover: Option<Grip>,
    /// When the header was last pressed (a second press soon after puts
    /// the pane back).
    #[rust]
    header_pressed: f64,
    /// The caret's blink: its timer, whether it is in its off half, and
    /// the prompt it last saw (typing keeps it on).
    #[rust]
    blink_timer: Timer,
    #[rust]
    blink_off: bool,
    #[rust]
    blink_draft: (String, usize, usize, usize),
    /// The transcript last laid out, and what it was laid out for.
    #[rust]
    laid_out: Option<(TranscriptKey, Rc<Laid>)>,
    /// What is selected in the transcript, and the pointer over its text
    /// (the text cursor shows).
    #[rust]
    select: TranscriptSelection,
    #[rust]
    text_hover: bool,
    /// The reply whose Copy says "Copied", until its timer.
    #[rust]
    copied: Option<usize>,
    #[rust]
    expanded_studio: Option<String>,
    #[rust]
    studio_notes: HashMap<usize, String>,
    #[rust]
    copied_timer: Timer,
    /// The prompt as last drawn, the first of its lines shown, a drag in it
    /// selecting, and the last press in it (a second soon after on the
    /// same place takes the word).
    #[rust]
    prompt: PromptGeom,
    #[rust]
    prompt_first: usize,
    #[rust]
    field_drag: bool,
    #[rust]
    field_press: (f64, usize),
    /// The Mac's panel ([`mac`]).
    #[rust]
    mac: MacState,
}

/// The conversation a pane shows: the system chat's or an app's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    System,
    App,
}

impl Source {
    fn is_open(self) -> bool {
        match self {
            Source::System => super::is_open(),
            Source::App => crate::app_chat::is_open(),
        }
    }
    fn snapshot(self) -> ChatModel {
        match self {
            Source::System => super::snapshot(),
            Source::App => crate::app_chat::snapshot(),
        }
    }
    fn draft(self) -> String {
        match self {
            Source::System => super::draft(),
            Source::App => crate::app_chat::draft(),
        }
    }
    fn composer(self) -> Composer {
        match self {
            Source::System => super::composer(),
            Source::App => crate::app_chat::composer(),
        }
    }
    fn edit(self, f: impl FnOnce(&mut Composer)) {
        match self {
            Source::System => super::edit_draft(f),
            Source::App => crate::app_chat::edit_draft(f),
        }
    }
    fn pane(self) -> Pane {
        match self {
            Source::System => Pane::System,
            Source::App => Pane::App,
        }
    }
    fn draft_state(self) -> makepad_widgets::makepad_platform::event::FullTextState {
        match self {
            Source::System => super::draft_state(),
            Source::App => crate::app_chat::draft_state(),
        }
    }
    fn text_input(self, event: &makepad_widgets::makepad_platform::event::TextInputEvent) -> bool {
        match self {
            Source::System => super::text_input(event),
            Source::App => crate::app_chat::text_input(event),
        }
    }
    /// The person's own turn runs (Stop instead of Send).
    fn person_running(self, model: &ChatModel) -> bool {
        match self {
            Source::System => model.phase().running_turn().is_some(),
            Source::App => crate::app_chat::person_running(),
        }
    }
    fn scroll(self) -> f64 {
        match self {
            Source::System => super::scroll(),
            Source::App => crate::app_chat::scroll(),
        }
    }
    fn scroll_by(self, dy: f64, max: f64) {
        match self {
            Source::System => super::scroll_by(dy, max),
            Source::App => crate::app_chat::scroll_by(dy, max),
        }
    }
    fn title(self) -> String {
        match self {
            Source::System => "Assistant".into(),
            Source::App => format!("Ask {}", crate::app_chat::app().map(|a| a.name).unwrap_or_default()),
        }
    }
    fn status(self, model: &ChatModel) -> String {
        match self {
            Source::System => phase_text(model.phase()),
            Source::App => crate::app_chat::status_text(),
        }
    }
    fn placeholder(self, question: bool) -> String {
        if question {
            return "Answer the question\u{2026}".into();
        }
        match self {
            Source::System => "Ask the system agent\u{2026}".into(),
            Source::App => format!("Ask {}\u{2026}", crate::app_chat::app().map(|a| a.name).unwrap_or_default()),
        }
    }
    fn hint(self) -> String {
        match self {
            Source::System => "Ask the system agent anything: it can read and write its own workspace, search the web and brief your apps' agents. It asks you before anything outward.".into(),
            Source::App => {
                let name = crate::app_chat::app().map(|a| a.name).unwrap_or_default();
                format!("Talk to {name}'s agent. The system agent can ask it things too: both show here, each with who spoke, and each side sees the other's recent turns. You can send while the system agent works; Stop stops your own request.")
            }
        }
    }
    fn assistant_label(self) -> &'static str {
        "Assistant"
    }
    /// The composer is usable.
    fn usable(self, model: &ChatModel) -> bool {
        match self {
            Source::System => matches!(model.phase(), Phase::Ready | Phase::Running { .. }),
            Source::App => crate::app_chat::status() == crate::app_chat::Status::Ready,
        }
    }
}

impl ShellSystemChat {
    fn source(&self) -> Source {
        if self.app_panel {
            Source::App
        } else {
            Source::System
        }
    }

    fn hit_at(&self, p: Vec2d) -> Option<Hit> {
        if self.mac.active {
            return mac::hit_exact(&self.hits, p);
        }
        hit_in(&self.hits, p)
    }

    /// A grip's cursor; a Mac's title keeps the arrow.
    fn grip_cursor(&self, grip: Grip) -> MouseCursor {
        if self.mac.active && grip == Grip::Move {
            MouseCursor::Default
        } else {
            grip.cursor()
        }
    }

    /// The prompt's character boundary under `p`: where a click puts the
    /// caret.
    fn prompt_index(&self, p: Vec2d) -> usize {
        let g = &self.prompt;
        if g.layout.is_empty() || g.line_h <= 0.0 {
            return 0;
        }
        let row = ((p.y - g.top) / g.line_h).floor().max(0.0) as usize;
        let line = (g.first + row).min(g.layout.len() - 1);
        Composer::index_at(&g.layout, line, p.x - g.inner_x)
    }

    /// The frame's grip at `p`, if a control is not there first.
    fn grip_at(&self, p: Vec2d) -> Option<Grip> {
        match self.hit_at(p) {
            Some(Hit::Grip(g)) => Some(g),
            _ => None,
        }
    }

    /// The shell's pointer hook: the pane's own rect is its own while open.
    pub fn pointer(&mut self, cx: &mut Cx, event: &Event) -> Outcome {
        let source = self.source();
        if !source.is_open() || self.pane.size.x <= 0.0 {
            self.drag = None;
            return Outcome::Ignored;
        }
        if self.mac.active {
            if let Some(outcome) = self.mac_pointer(cx, source, event) {
                return outcome;
            }
        }
        // A drag in the prompt selects, wherever it goes, until the button
        // comes up.
        if self.field_drag {
            match event {
                Event::MouseMove(e) => {
                    let i = self.prompt_index(e.abs);
                    source.edit(|c| c.move_to(i, true));
                    self.redraw(cx);
                    return Outcome::Taken;
                }
                Event::MouseUp(_) => self.field_drag = false,
                _ => {}
            }
        }
        // A drag in the transcript selects, as in makepad's `TextFlow`; past
        // its top or bottom it scrolls that way.
        if self.select.dragging {
            match event {
                Event::MouseMove(e) => {
                    let r = self.select.region;
                    if e.abs.y < r.pos.y {
                        source.scroll_by(SELECT_SCROLL, self.max_scroll);
                    } else if e.abs.y > r.pos.y + r.size.y {
                        source.scroll_by(-SELECT_SCROLL, self.max_scroll);
                    }
                    if let Some(i) = self.select.tracker.point_to_index(cx, e.abs) {
                        self.select.cursor = i;
                    }
                    cx.set_cursor(MouseCursor::Text);
                    self.redraw(cx);
                    return Outcome::Taken;
                }
                Event::MouseUp(_) => self.select.dragging = false,
                _ => {}
            }
        }
        // A drag of the frame has the pointer until the button comes up,
        // wherever it goes.
        if let Some(drag) = self.drag {
            match event {
                Event::MouseMove(e) => {
                    self.placed = Some(dragged(drag.grip, drag.from, e.abs - drag.start, self.screen));
                    cx.set_cursor(self.grip_cursor(drag.grip));
                    self.redraw(cx);
                    return Outcome::Taken;
                }
                Event::MouseUp(_) => {
                    self.drag = None;
                    return Outcome::Taken;
                }
                Event::MouseDown(_) => return Outcome::Taken,
                _ => {}
            }
        }
        match event {
            Event::Scroll(e) if contains(self.pane, e.abs) => {
                self.touch.cancel_fling();
                source.scroll_by(e.scroll.y, self.max_scroll);
                self.redraw(cx);
                return Outcome::Taken;
            }
            Event::MouseMove(e) => {
                let hover = self.hits.iter().find(|(r, h)| *h != Hit::Pane && !matches!(h, Hit::Grip(_)) && contains(*r, e.abs)).map(|(r, _)| *r);
                if hover != self.hover {
                    self.hover = hover;
                    self.redraw(cx);
                }
                let grip = self.grip_at(e.abs);
                // Over the transcript's text (not a button): the text cursor.
                // A Mac's field wears it too, and its buttons the arrow.
                let in_field = self.mac.active && self.hit_at(e.abs) == Some(Hit::Field);
                let text = in_field || (grip.is_none() && hover.is_none() && contains(self.select.region, e.abs));
                if let Some(g) = grip {
                    cx.set_cursor(self.grip_cursor(g));
                } else if text {
                    cx.set_cursor(MouseCursor::Text);
                } else if self.grip_hover.is_some() || self.text_hover {
                    cx.set_cursor(MouseCursor::Default);
                }
                self.grip_hover = grip;
                self.text_hover = text;
                return if contains(self.pane, e.abs) { Outcome::Taken } else { Outcome::Ignored };
            }
            Event::MouseDown(e) => {
                if let Some(grip) = self.grip_at(e.abs) {
                    if grip == Grip::Move && e.time - self.header_pressed < DOUBLE_PRESS_S {
                        // A double-click on the header: back where it opens.
                        self.placed = None;
                        self.header_pressed = 0.0;
                        self.redraw(cx);
                        return Outcome::Taken;
                    }
                    if grip == Grip::Move {
                        self.header_pressed = e.time;
                    }
                    self.down = None;
                    self.drag = Some(PaneDrag { grip, start: e.abs, from: self.pane });
                    cx.set_cursor(self.grip_cursor(grip));
                    return Outcome::Taken;
                }
                // In the prompt: the caret goes where pressed (Shift: the
                // selection grows to there), a drag selects, a second press
                // on the same place takes the word.
                if self.hit_at(e.abs) == Some(Hit::Field) {
                    let i = self.prompt_index(e.abs);
                    let double = e.time - self.field_press.0 < DOUBLE_PRESS_S && self.field_press.1 == i;
                    self.field_press = (e.time, i);
                    if double {
                        let word = source.composer().word_at(i);
                        source.edit(|c| c.select(word.start, word.end));
                    } else {
                        let extend = e.modifiers.shift;
                        source.edit(|c| c.move_to(i, extend));
                        self.field_drag = true;
                    }
                    // One selection at a time: the transcript's goes.
                    self.select.clear();
                    self.redraw(cx);
                }
                // In the transcript's text: the selection starts there (Shift:
                // it grows to there), a drag selects, a second press on the
                // same place takes the word. The prompt keeps the keyboard,
                // so Cmd+C finds the selection and typing goes on.
                if self.hit_at(e.abs) == Some(Hit::Pane) && contains(self.select.region, e.abs) {
                    if let Some(i) = self.select.tracker.point_to_index(cx, e.abs) {
                        let double = e.time - self.select.press.0 < DOUBLE_PRESS_S && self.select.press.1 == i;
                        self.select.press = (e.time, i);
                        if double {
                            (self.select.anchor, self.select.cursor) = self.word_around(i);
                        } else if e.modifiers.shift {
                            self.select.cursor = i;
                        } else {
                            self.select.anchor = i;
                            self.select.cursor = i;
                            self.select.dragging = true;
                        }
                        source.edit(|c| {
                            let at = c.cursor();
                            c.move_to(at, false);
                        });
                        self.take_keyboard(cx);
                        self.redraw(cx);
                    }
                }
                return self.press(cx, source, e.abs);
            }
            Event::MouseUp(e) => return self.release(cx, source, e.abs),
            Event::TouchUpdate(e) => {
                use makepad_widgets::makepad_platform::event::TouchState;
                let mut outcome = Outcome::Ignored;
                for t in &e.touches {
                    let this = match t.state {
                        TouchState::Start => {
                            let taken = self.press(cx, source, t.abs);
                            if taken != Outcome::Ignored {
                                self.touch.start(t.uid, t.abs, t.time);
                            }
                            taken
                        }
                        TouchState::Move => match self.touch.moved(t.uid, t.abs, t.time) {
                            Some(dy) => {
                                // A drag presses nothing.
                                self.down = None;
                                source.scroll_by(dy, self.max_scroll);
                                self.redraw(cx);
                                Outcome::Taken
                            }
                            None if contains(self.pane, t.abs) => Outcome::Taken,
                            None => Outcome::Ignored,
                        },
                        TouchState::Stop => {
                            if self.touch.stop(t.uid, t.time) {
                                self.down = None;
                                if self.touch.is_flinging() {
                                    self.fling_frame = cx.new_next_frame();
                                }
                                Outcome::Taken
                            } else {
                                // A tap: what the finger went down on, even
                                // if the layout moved under it before the
                                // lift (the keyboard's suggestion bar, a
                                // keyboard rising or settling).
                                self.tap(cx, source, t.abs)
                            }
                        }
                        _ => Outcome::Ignored,
                    };
                    if outcome == Outcome::Ignored {
                        outcome = this;
                    }
                }
                return outcome;
            }
            _ => {}
        }
        Outcome::Ignored
    }

    /// A press (mouse down, a finger's start).
    fn press(&mut self, cx: &mut Cx, source: Source, p: Vec2d) -> Outcome {
        if !contains(self.pane, p) {
            return Outcome::Ignored;
        }
        self.touch.cancel_fling();
        self.down = self.hit_at(p);
        self.down_rect = self.down.as_ref().and_then(|d| self.hits.iter().find(|(_, h)| h == d).map(|(r, _)| *r));
        // A press in a pane gives it the keyboard.
        crate::app_chat::focus(source == Source::App);
        if self.down == Some(Hit::Field) {
            self.take_keyboard(cx);
        }
        Outcome::Taken
    }

    /// A finger lifted without dragging: what it went down on acts, if
    /// the lift is still on it (give or take a finger's width; an answer
    /// option must be hit exactly). Sliding off cancels.
    fn tap(&mut self, cx: &mut Cx, source: Source, p: Vec2d) -> Outcome {
        let (Some(hit), Some(r)) = (self.down.take(), self.down_rect.take()) else {
            return if contains(self.pane, p) { Outcome::Taken } else { Outcome::Ignored };
        };
        if !lifted_on(&hit, r, p) {
            return if contains(self.pane, p) { Outcome::Taken } else { Outcome::Ignored };
        }
        self.act_on(cx, source, hit)
    }

    /// A release (mouse up).
    fn release(&mut self, cx: &mut Cx, source: Source, p: Vec2d) -> Outcome {
        let hit = self.hit_at(p);
        let pressed = self.down.take();
        match hit {
            Some(hit) if Some(&hit) == pressed.as_ref() => self.act_on(cx, source, hit),
            _ if contains(self.pane, p) => Outcome::Taken,
            _ => Outcome::Ignored,
        }
    }

    fn act_on(&mut self, cx: &mut Cx, source: Source, hit: Hit) -> Outcome {
        if let Hit::Copy(item) = hit {
            self.copy_item(cx, item);
            return Outcome::Taken;
        }
        if let Hit::StudioNotes(turn) = hit {
            self.expanded_studio = (self.expanded_studio.as_ref() != Some(&turn)).then_some(turn);
            self.copied = None;
            self.select.clear();
            self.redraw(cx);
            return Outcome::Taken;
        }
        let voice_target = match source {
            Source::System => crate::voice_input::VoiceTarget::SystemChat,
            Source::App => crate::voice_input::VoiceTarget::AppChat,
        };
        match hit {
            Hit::VoiceStart => {
                self.dismiss_keyboard(cx);
                crate::voice_input::start(cx, voice_target);
                self.redraw(cx);
                return Outcome::Taken;
            }
            Hit::VoiceCancel => {
                crate::voice_input::cancel(cx);
                self.redraw(cx);
                return Outcome::Taken;
            }
            Hit::VoiceInsert => {
                crate::voice_input::stop(cx, false);
                self.redraw(cx);
                return Outcome::Taken;
            }
            Hit::VoiceSend => {
                self.dismiss_keyboard(cx);
                crate::voice_input::stop(cx, true);
                self.redraw(cx);
                return Outcome::Taken;
            }
            Hit::Close => {
                if crate::voice_input::is_busy_for(&voice_target) {
                    crate::voice_input::cancel(cx);
                }
            }
            _ => {}
        }
        let release_ime = matches!(hit, Hit::Close | Hit::OpenProviders | Hit::OpenSettings)
            || (hit == Hit::Send && !self.mac.active && self.screen.size.x < FULL_SCREEN_BELOW);
        if release_ime {
            self.dismiss_keyboard(cx);
        }
        let outcome = act(source, hit);
        self.redraw(cx);
        outcome
    }

    /// The prompt takes the key focus and the input method, as makepad's
    /// `TextInput` does on a press: the new focus also clears a dismissal,
    /// so a keyboard the person put away comes back on this tap.
    fn take_keyboard(&mut self, cx: &mut Cx) {
        if self.area.is_empty() {
            return;
        }
        if self.mac.active && !cx.has_key_focus(self.area) {
            mac::note_keys_before(cx);
        }
        cx.set_key_focus(self.area);
        self.ime_text = None;
        self.show_ime(cx);
    }

    fn show_ime(&mut self, cx: &mut Cx) {
        use makepad_widgets::makepad_platform::ime::{ReturnKeyType, SoftKeyboardConfig, TextInputConfig};
        let config = TextInputConfig {
            soft_keyboard: SoftKeyboardConfig { return_key_type: ReturnKeyType::Send, ..SoftKeyboardConfig::default() },
            submit_on_enter: true,
            // Android drops a single-line field's Enter key (hardware, or a
            // keyboard that sends the key instead of its action): as
            // multi-line, Enter commits a line break, which the prompt
            // turns into Send (`Composer::take_submit`).
            is_multiline: true,
            ..TextInputConfig::default()
        };
        cx.show_text_ime_with_config(self.area, self.field, config);
    }

    /// This is the "Ask <app>" panel.
    /// Whether what the person types lands in this prompt now: the pane is
    /// open and takes text, and its prompt holds the key focus, or nothing
    /// does and the shell hands typed text to this pane (F8 opened it
    /// without a press; lib.rs `chat_text_input`).
    fn typing(&self, cx: &Cx) -> bool {
        if !self.usable || !self.source().is_open() {
            return false;
        }
        if self.has_keyboard(cx) {
            return true;
        }
        let pane = match self.source() {
            Source::System => super::composer::Pane::System,
            Source::App => super::composer::Pane::App,
        };
        cx.key_focus().is_empty() && super::composer::text_target(true, crate::app_chat::is_focused(), super::is_open()) == Some(pane)
    }

    /// The caret's blink: on again (and its half period restarted) when the
    /// prompt changed, so it never hides while the person types; started
    /// when the prompt takes the keyboard; dropped when it lets go.
    fn keep_blinking(&mut self, cx: &mut Cx) {
        if !self.typing(cx) {
            self.blink_off = false;
            if !self.blink_timer.is_empty() {
                cx.stop_timer(self.blink_timer);
                self.blink_timer = Timer::empty();
            }
            return;
        }
        let c = self.source().composer();
        let sel = c.selection();
        let now = (c.text().to_string(), c.cursor(), sel.start, sel.end);
        if now != self.blink_draft || self.blink_timer.is_empty() {
            self.blink_draft = now;
            self.blink_off = false;
            cx.stop_timer(self.blink_timer);
            self.blink_timer = cx.start_timeout(BLINK_S);
        }
    }

    /// The shell's theme (light or dark) and material, as its other
    /// surfaces take them (desktop_app.rs `apply_material_to_chrome`).
    pub fn set_material(&mut self, m: MaterialTokens, palette: Option<ShellPalette>) {
        self.d.set_material(m);
        self.d.set_palette(palette);
        self.laid_out = None;
    }

    /// The pane just opened on a desktop: its prompt takes the keyboard
    /// unless a field already holds it, so typing (and an input method's
    /// composing) lands in it at once.
    pub fn focus_prompt(&mut self, cx: &mut Cx) {
        if self.source().is_open() && cx.key_focus().is_empty() {
            self.take_keyboard(cx);
        }
    }

    pub fn is_app_panel(&self) -> bool {
        self.app_panel
    }

    /// The prompt holds the key focus.
    pub fn has_keyboard(&self, cx: &Cx) -> bool {
        !self.area.is_empty() && self.source().is_open() && cx.has_key_focus(self.area)
    }

    /// Text input and the input method's state query, while the prompt
    /// holds the key focus. True when the event was the pane's.
    pub fn ime(&mut self, cx: &mut Cx, event: &Event) -> bool {
        if !self.has_keyboard(cx) {
            return false;
        }
        match event {
            Event::TextInputStateQuery(response) => {
                *response.borrow_mut() = Some((self.uid.0, self.source().draft_state()));
                true
            }
            Event::TextInput(t) => {
                let taken = self.source().text_input(t);
                // What the input method sent is what it holds already.
                let draft = self.source().draft();
                if taken
                    && !self.mac.active
                    && self.screen.size.x < FULL_SCREEN_BELOW
                    && t.input.contains('\n')
                    && draft.is_empty()
                {
                    self.dismiss_keyboard(cx);
                } else {
                    self.ime_text = Some(draft);
                }
                self.redraw(cx);
                taken
            }
            _ => false,
        }
    }

    /// The prompt holds the key focus, the pane open or not.
    pub fn held_keyboard(&self, cx: &Cx) -> bool {
        !self.area.is_empty() && cx.has_key_focus(self.area)
    }

    /// Give up the key focus (the pane closed). Guarded by focus ownership so
    /// passive closed redraws never dismiss another app's keyboard.
    pub fn release_keyboard(&mut self, cx: &mut Cx) {
        if !self.area.is_empty() && cx.has_key_focus(self.area) {
            cx.set_key_focus(Area::Empty);
            cx.hide_text_ime();
            cx.text_ime_was_dismissed();
        }
        self.ime_text = None;
    }

    /// Explicitly dismiss the soft keyboard on an active pane transition
    /// (`Close`, `OpenProviders`, `OpenSettings`, or mobile submit) even if
    /// another surface (such as a Studio preview) took key focus while the
    /// platform IME stayed visible.
    fn dismiss_keyboard(&mut self, cx: &mut Cx) {
        if !self.area.is_empty() && cx.has_key_focus(self.area) {
            cx.set_key_focus(Area::Empty);
        }
        cx.hide_text_ime();
        cx.text_ime_was_dismissed();
        self.ime_text = None;
    }

    fn transcript(&mut self, cx: &mut Cx2d, model: &ChatModel, width: f64, tok: &ShellTokens) -> Vec<Line> {
        let body = tok.font.body;
        let small = tok.font.body_small;
        let mut lines: Vec<Line> = Vec::new();
        let running = model.phase().running_turn().is_some();
        let last = model.items.len().saturating_sub(1);
        let push_wrapped = |d: &mut ShellDraw, cx: &mut Cx2d, lines: &mut Vec<Line>, text: &str, small_text: bool, dim: bool, accent: bool, gap: f64| {
            let px = if small_text { small } else { body };
            let mut first = true;
            for para in text.split('\n') {
                let runs = vec![(para.to_string(), md::Style::default())];
                let wrapped = if para.trim().is_empty() { vec![(Vec::new(), false)] } else { wrap_runs(d, cx, &runs, width, px, false) };
                for (i, (r, sp)) in wrapped.into_iter().enumerate() {
                    let text = r.into_iter().map(|(t, _)| t).collect();
                    lines.push(Line { joint: joint(i == 0, sp), ..Line::plain(text, false, small_text, dim, accent, if first { gap } else { 0.0 }) });
                    first = false;
                }
            }
        };
        for (i, item) in model.items.iter().enumerate() {
            let from = lines.len();
            match item {
                Item::Message { role, text, speaker, .. } => {
                    let who = match (speaker, role) {
                        (Some(name), _) => name.as_str(),
                        (None, Role::User) => "You",
                        (None, Role::Assistant) => self.source().assistant_label(),
                    };
                    lines.push(Line::plain(who.into(), true, true, *role == Role::User, false, 12.0));
                    let mut text = text.clone();
                    if running && i == last && *role == Role::Assistant {
                        text.push('\u{258d}');
                    }
                    // A reply is Markdown; what the person typed is shown as typed.
                    if *role == Role::Assistant {
                        markdown_lines(&mut self.d, cx, &mut lines, &text, width, body, 2.0);
                        // A finished reply gets its Copy button.
                        if !(running && i == last) && !text.trim().is_empty() {
                            lines.push(Line { kind: LineKind::Actions, joint: "", ..Line::plain(String::new(), false, true, true, false, 2.0) });
                        }
                    } else {
                        push_wrapped(&mut self.d, cx, &mut lines, &text, false, false, false, 2.0);
                    }
                }
                Item::Tool { name, status, detail, .. } => {
                    let state = match status {
                        ToolStatus::Running => "running\u{2026}",
                        ToolStatus::Done => "done",
                        ToolStatus::Failed => "failed",
                        ToolStatus::Cancelled => "cancelled",
                        ToolStatus::Unknown => "result unknown",
                    };
                    let mut text = format!("\u{2699} {name} \u{00b7} {state}");
                    if !detail.is_empty() {
                        text.push_str(&format!(" \u{00b7} {detail}"));
                    }
                    push_wrapped(&mut self.d, cx, &mut lines, &text, true, true, false, 6.0);
                }
                Item::Approval { tool, title, state, .. } => {
                    let state = match state {
                        ApprovalState::Waiting => "waiting for you on the approval sheet",
                        ApprovalState::Approved => "approved",
                        ApprovalState::Denied => "denied",
                        ApprovalState::Cancelled => "withdrawn",
                        ApprovalState::External => "asked by an outside client; that client answers it",
                    };
                    let what = if title.is_empty() { tool.clone() } else { format!("{tool}: {title}") };
                    push_wrapped(&mut self.d, cx, &mut lines, &format!("\u{2691} Approval \u{00b7} {what} \u{00b7} {state}"), true, false, true, 6.0);
                }
                Item::Question { title, body: q, answered, .. } => {
                    let head = if title.is_empty() { "Question".to_string() } else { title.clone() };
                    push_wrapped(&mut self.d, cx, &mut lines, &format!("? {head}: {q}"), false, false, true, 10.0);
                    if let Some(a) = answered {
                        push_wrapped(&mut self.d, cx, &mut lines, &format!("You answered: {a}"), true, true, false, 2.0);
                    }
                }
                Item::Notice(text) => push_wrapped(&mut self.d, cx, &mut lines, text, true, true, false, 8.0),
            }
            for line in &mut lines[from..] {
                line.item = i;
            }
        }
        lines
    }

    /// The text selected in the transcript, if any (what Cmd+C copies;
    /// lib.rs `chat_clipboard`).
    pub fn selected_text(&self) -> Option<String> {
        let (a, z) = self.select.range();
        let (_, laid) = self.laid_out.as_ref()?;
        if a >= z || !self.source().is_open() {
            return None;
        }
        copy_of(&laid.text, a, z)
    }

    fn display_snapshot(&mut self, source: Source) -> ChatModel {
        let mut model = source.snapshot();
        self.studio_notes = model.present_studio_checks(self.expanded_studio.as_deref());
        model
    }

    fn notes_label(&self, turn: &str) -> &'static str {
        if self.expanded_studio.as_deref() == Some(turn) { "Hide AI notes" } else { "Show AI notes" }
    }

    /// Use the displayed reply. A fresh snapshot can have different indices
    /// after a history refresh or when Studio collapses a turn's AI notes.
    fn displayed_message(&self, item: usize) -> Option<&str> {
        match self.laid_out.as_ref()?.0.items.get(item)? {
            Item::Message { text, .. } => Some(text),
            _ => None,
        }
    }

    fn copy_item(&mut self, cx: &mut Cx, item: usize) {
        if let Some(text) = self.displayed_message(item) {
            cx.copy_to_clipboard(text);
            self.copied = Some(item);
            cx.stop_timer(self.copied_timer);
            self.copied_timer = cx.start_timeout(COPIED_S);
            self.redraw(cx);
        }
    }

    /// The transcript's offset of the word at `i`.
    fn word_around(&self, i: usize) -> (usize, usize) {
        let Some((_, laid)) = self.laid_out.as_ref() else { return (i, i) };
        let text = &laid.text;
        let i = floor_boundary(text, i);
        let words = super::composer::word_range(text, text[..i].chars().count());
        let byte = |c: usize| text.char_indices().nth(c).map_or(text.len(), |(b, _)| b);
        (byte(words.start), byte(words.end))
    }

    fn draw_pane(&mut self, cx: &mut Cx2d, screen: Rect) {
        self.hits.clear();
        self.shown.clear();
        let source = self.source();
        if !source.is_open() {
            self.pane = Rect::default();
            self.select.clear();
            return;
        }
        let tok = self.d.tokens(self.tokens);
        let full = screen.size.x < FULL_SCREEN_BELOW;
        self.screen = screen;
        let pane = if full {
            screen
        } else if let Some(placed) = self.placed {
            // Where the person put it, kept on screen.
            let kept = placed_pane(placed, screen);
            self.placed = Some(kept);
            kept
        } else {
            // "Ask <app>" stands right of the system chat when both are open.
            default_pane(screen, tok.spacing.gaps_out, source == Source::App && super::is_open())
        };
        self.pane = pane;
        self.d.card(cx, pane, &tok.popups);
        self.hits.push((pane, Hit::Pane));
        let ink = tok.popups.text;
        let dim = alpha(ink, 0.62);
        let accent = tok.notifications.countdown;
        let x = pane.pos.x + PAD;
        let cw = pane.size.x - PAD * 2.0;
        let mut hits = Vec::new();
        let mut shown = Vec::new();
        let model = self.display_snapshot(source);
        let draft = source.draft();
        let hover = self.hover;

        // Header (below the status-bar safe area on edge-to-edge mobile displays).
        let top_inset = if full { cx.display_context.safe_area_insets.top } else { 0.0 };
        let mut y = pane.pos.y + top_inset + PAD;
        {
            let mut b = Buttons { d: &mut self.d, tok, hover };
            let close_w = b.width(cx, "Close");
            let close = b.draw(cx, x + cw - close_w, y, close_w, "Close", false);
            hits.push((close, Hit::Close));
            let mut left = close.pos.x;
            if source == Source::System {
                let new_w = b.width(cx, "New conversation");
                let new = b.draw(cx, close.pos.x - 8.0 - new_w, y, new_w, "New conversation", false);
                hits.push((new, Hit::New));
                left = new.pos.x;
            }
            b.d.label_elided(cx, rect(x, y, left - x - 8.0, 24.0), true, tok.font.heading, ink, HAlign::Left, &source.title());
        }
        shown.push(source.title());
        y += 30.0;
        let status = source.status(&model);
        self.d.label_elided(cx, rect(x, y, cw, 16.0), false, tok.font.body_small, dim, HAlign::Left, &status);
        shown.push(status);
        y += 22.0;
        self.d.separator(cx, rect(x, y, cw, 1.0), ink, 0.12);
        let top = y + 6.0;

        // Composer at the bottom: as tall as its lines, clear of the bottom
        // developer banner on full-screen mobile displays.
        let dev_pad = if full && crate::dev_mode::is_on() { crate::shell::dev_banner::HEIGHT } else { 0.0 };
        let bottom = pane.pos.y + pane.size.y - PAD - dev_pad;
        let field_y;
        let usable = source.usable(&model);
        self.usable = usable;
        let voice_target = match source {
            Source::System => crate::voice_input::VoiceTarget::SystemChat,
            Source::App => crate::voice_input::VoiceTarget::AppChat,
        };
        let voice_snap = crate::voice_input::snapshot();
        let voice_here = match &voice_snap {
            crate::voice_input::VoiceSnapshot::Preparing { target }
            | crate::voice_input::VoiceSnapshot::Recording { target, .. }
            | crate::voice_input::VoiceSnapshot::Transcribing { target } => *target == voice_target,
            _ => false,
        };
        let person_running = source.person_running(&model);
        let (label, hit, enabled) = composer_button(person_running, usable, &draft);
        let caret_on = self.typing(cx) && !self.blink_off;
        let composer = source.composer();
        if voice_here {
            let mut b = Buttons { d: &mut self.d, tok, hover };
            let bar_h = FIELD_H + 4.0;
            field_y = bottom - bar_h;
            let bar = rect(x, field_y, cw, bar_h);
            b.d.rounded(cx, bar, 12.0, alpha(ink, 0.08));
            let btn_y = field_y + (bar_h - 28.0) * 0.5;
            let cancel_w = b.width(cx, "Cancel");
            let cancel_r = b.draw(cx, x + 6.0, btn_y, cancel_w, "Cancel", false);
            hits.push((cancel_r, Hit::VoiceCancel));
            shown.push("button: Cancel".into());
            match &voice_snap {
                crate::voice_input::VoiceSnapshot::Preparing { .. } => {
                    let tx = cancel_r.pos.x + cancel_r.size.x + 10.0;
                    b.d.label_elided(
                        cx,
                        rect(tx, field_y, (x + cw - tx - 8.0).max(0.0), bar_h),
                        false,
                        tok.font.body,
                        dim,
                        HAlign::Left,
                        "Starting mic\u{2026}",
                    );
                    shown.push("voice: starting".into());
                }
                crate::voice_input::VoiceSnapshot::Recording { elapsed_ms, level, .. } => {
                    let send_w = b.width(cx, "Send");
                    let text_w = b.width(cx, "Text");
                    let send_r = b.draw(cx, x + cw - send_w - 6.0, btn_y, send_w, "Send", true);
                    let text_r = b.draw(cx, send_r.pos.x - 6.0 - text_w, btn_y, text_w, "Text", false);
                    hits.push((send_r, Hit::VoiceSend));
                    hits.push((text_r, Hit::VoiceInsert));
                    shown.push("button: Text".into());
                    shown.push("button: Send".into());

                    // Pulsing recording dot + elapsed timer + live 5-bar waveform meter.
                    let mut mx = cancel_r.pos.x + cancel_r.size.x + 10.0;
                    let pulse = ((*elapsed_ms / 500) % 2) == 0;
                    let dot_color = if pulse {
                        crate::shell::rgb(0xEF, 0x44, 0x44)
                    } else {
                        alpha(crate::shell::rgb(0xEF, 0x44, 0x44), 0.45)
                    };
                    b.d.rounded(cx, rect(mx, field_y + (bar_h - 8.0) * 0.5, 8.0, 8.0), 4.0, dot_color);
                    mx += 13.0;
                    let secs = *elapsed_ms / 1000;
                    let timer = format!("{}:{:02}", secs / 60, secs % 60);
                    let tw = b.d.measure(cx, true, tok.font.body_small, &timer).max(32.0);
                    b.d.label(cx, rect(mx, field_y, tw + 4.0, bar_h), true, tok.font.body_small, ink, HAlign::Left, &timer);
                    mx += tw + 8.0;
                    let max_x = text_r.pos.x - 8.0;
                    let weights = [0.45f32, 0.85, 1.0, 0.72, 0.52];
                    for (i, w_scale) in weights.iter().enumerate() {
                        if mx + 4.0 > max_x {
                            break;
                        }
                        let wobble = ((*elapsed_ms as f32) * 0.012 + i as f32 * 1.4).sin() * 0.25 + 0.75;
                        let h = (4.0 + (*level * *w_scale * wobble) * 18.0).clamp(4.0, 22.0) as f64;
                        b.d.rounded(
                            cx,
                            rect(mx, field_y + (bar_h - h) * 0.5, 3.0, h),
                            1.5,
                            accent,
                        );
                        mx += 6.0;
                    }
                    shown.push(format!("voice: recording {timer}"));
                }
                crate::voice_input::VoiceSnapshot::Transcribing { .. } => {
                    let tx = cancel_r.pos.x + cancel_r.size.x + 10.0;
                    b.d.label_elided(
                        cx,
                        rect(tx, field_y, (x + cw - tx - 8.0).max(0.0), bar_h),
                        false,
                        tok.font.body,
                        accent,
                        HAlign::Left,
                        "Transcribing voice\u{2026}",
                    );
                    shown.push("voice: transcribing".into());
                }
                _ => {}
            }
        } else {
            let mut b = Buttons { d: &mut self.d, tok, hover };
            let show_mic = usable && !person_running && crate::voice_input::supported();
            let bw = b.width(cx, label);
            let mic_w = if show_mic { b.width(cx, "Mic") } else { 0.0 };
            let right_w = bw + if show_mic { mic_w + 6.0 } else { 0.0 };
            let field_w = (cw - right_w - 8.0).max(40.0);
            let inner_w = (field_w - tok.spacing.control_padding_x * 2.0).max(1.0);
            let ts = b.d.text_scale();
            let px = tok.font.body * ts;
            let lines = b.d.wrap_input(cx, px, &draft, inner_w);
            let layout = layout_prompt(b.d, cx, &draft, &lines, px);
            // The lines shown: up to PROMPT_LINES, the caret's always among them.
            let caret_line = layout.iter().rposition(|l| l.start <= composer.cursor()).unwrap_or(0);
            let n = lines.len().clamp(1, PROMPT_LINES);
            let mut first = self.prompt_first.min(lines.len().saturating_sub(n));
            if caret_line < first {
                first = caret_line;
            } else if caret_line >= first + n {
                first = caret_line + 1 - n;
            }
            self.prompt_first = first;
            let line_h = (px * 1.45).ceil();
            let field_h = FIELD_H.max(n as f64 * line_h + (FIELD_H - line_h));
            field_y = bottom - field_h;
            let btn_y = bottom - FIELD_H + (FIELD_H - 28.0) * 0.5;
            let button = b.draw(cx, x + cw - bw, btn_y, bw, label, enabled);
            hits.push((button, hit));
            shown.push(format!("button: {label}"));
            if show_mic {
                let mic = b.draw(cx, button.pos.x - 6.0 - mic_w, btn_y, mic_w, "Mic", false);
                hits.push((mic, Hit::VoiceStart));
                shown.push("button: Mic".into());
            }
            let field = rect(x, field_y, field_w, field_h);
            b.d.field_frame(cx, field, &tok, true, hover == Some(field));
            let inner_x = x + tok.spacing.control_padding_x;
            let top = field_y + (field_h - n as f64 * line_h) * 0.5;
            // The selection behind the text; a line break in it shows as a
            // sliver past its line's end.
            let sel = composer.selection();
            if !sel.is_empty() {
                for (i, l) in layout.iter().enumerate().skip(first).take(n) {
                    let len = l.xs.len() - 1;
                    let (a, z) = (sel.start.max(l.start), sel.end.min(l.start + len));
                    let past = sel.end > l.start + len && sel.start <= l.start + len && i + 1 < layout.len();
                    if a < z || past {
                        let x1 = l.xs[a.saturating_sub(l.start).min(len)];
                        let x2 = if z > a { l.xs[(z - l.start).min(len)] } else { x1 } + if past { 5.0 } else { 0.0 };
                        let y = top + (i - first) as f64 * line_h;
                        b.d.solid(cx, rect(inner_x + x1, y, (x2 - x1).max(1.0), line_h), alpha(accent, 0.3));
                    }
                }
            }
            if draft.is_empty() {
                let placeholder = source.placeholder(model.open_question().is_some());
                b.d.label_elided(cx, rect(inner_x, top, inner_w, line_h), false, tok.font.body, crate::shell::darker(ink, 1.6), HAlign::Left, &placeholder);
            } else {
                for (i, line) in lines.iter().enumerate().skip(first).take(n) {
                    // A line's trailing spaces hang past its end: not drawn.
                    b.d.label_elided(cx, rect(inner_x, top + (i - first) as f64 * line_h, inner_w, line_h), false, tok.font.body, ink, HAlign::Left, line.trim_end());
                }
            }
            // The caret where it is (none over a selection); the input
            // method's candidates go by it.
            let caret_x = layout.get(caret_line).map_or(0.0, |l| l.xs[(composer.cursor() - l.start).min(l.xs.len() - 1)]).min(inner_w);
            let caret = rect(inner_x + caret_x + 1.0, top + (caret_line.saturating_sub(first)) as f64 * line_h + (line_h - px * 1.1) * 0.5, 1.0, px * 1.1);
            if caret_on && sel.is_empty() {
                b.d.solid(cx, caret, ink);
            }
            self.field = caret;
            PROMPT_LAYOUT.with(|l| l.borrow_mut()[source.pane() as usize] = layout.clone());
            self.prompt = PromptGeom { first, top, line_h, inner_x, layout };
            hits.push((field, Hit::Field));
        }
        shown.push(format!("prompt: {draft}"));
        let mut list_bottom = field_y - 10.0;

        // Voice status / error feedback strip above the composer when present.
        if let crate::voice_input::VoiceSnapshot::Feedback { target, text, is_error } = &voice_snap {
            if *target == voice_target {
                let row_y = list_bottom - 22.0;
                let color = if *is_error { crate::shell::rgb(0xEF, 0x44, 0x44) } else { accent };
                self.d.label_elided(cx, rect(x, row_y, cw, 18.0), false, tok.font.body_small, color, HAlign::Left, text);
                shown.push(format!("voice_note: {text}"));
                list_bottom = row_y - 6.0;
            }
        }

        // The open question's options, over the composer.
        if let Some(Item::Question { id, options, count, answered: None, .. }) = model.items.iter().rev().find(|i| matches!(i, Item::Question { answered: None, .. })) {
            if !options.is_empty() {
                let mut b = Buttons { d: &mut self.d, tok, hover };
                let row_y = list_bottom - 30.0;
                let mut ox = x;
                for label in options {
                    let w = b.width(cx, label).min(cw);
                    if ox + w > x + cw {
                        break;
                    }
                    let r = b.draw(cx, ox, row_y, w, label, false);
                    hits.push((r, Hit::Option { question: id.clone(), count: *count, label: label.clone() }));
                    shown.push(format!("option: {label}"));
                    ox += w + 8.0;
                }
                list_bottom = row_y - 8.0;
            }
        }

        // "Ask <app>": the system agent's running turn, on its own row with
        // its own Stop (never in the Send button's place).
        if source == Source::App && crate::app_chat::system_agent_running() {
            let mut b = Buttons { d: &mut self.d, tok, hover };
            let row_y = list_bottom - 30.0;
            let w = b.width(cx, STOP_SYSTEM_AGENT).min(cw);
            let r = b.draw(cx, x + cw - w, row_y, w, STOP_SYSTEM_AGENT, false);
            hits.push((r, Hit::StopSystemAgent));
            let note = "The system agent is working here\u{2026}";
            b.d.label_elided(cx, rect(x, row_y + 5.0, (cw - w - 8.0).max(0.0), 18.0), false, tok.font.body_small, dim, HAlign::Left, note);
            shown.push(format!("{note} [{STOP_SYSTEM_AGENT}]"));
            list_bottom = row_y - 8.0;
        }

        // No provider: say so, with the way to fix it.
        if source == Source::System && model.phase() == &Phase::NoProvider {
            let mut b = Buttons { d: &mut self.d, tok, hover };
            let w = b.width(cx, "Open AI Providers");
            let r = b.draw(cx, x, top + 12.0, w, "Open AI Providers", true);
            hits.push((r, Hit::OpenProviders));
            shown.push("Open AI Providers".into());
        }

        // The transcript, newest at the bottom, scrolled back by `scroll`;
        // laid out again only when it or its measure changed.
        let key = TranscriptKey {
            items: model.items.clone(),
            running: model.phase().running_turn().is_some(),
            width: cw,
            body: tok.font.body,
            small: tok.font.body_small,
            scale: self.d.text_scale(),
        };
        let laid = match &self.laid_out {
            Some((k, laid)) if *k == key => laid.clone(),
            _ => {
                let laid = Rc::new(joined(self.transcript(cx, &model, cw, &tok)));
                self.laid_out = Some((key, laid.clone()));
                laid
            }
        };
        // A selection holds for this wrapping of this conversation: a new
        // width, font or text size wraps the lines anew, and a new
        // conversation has other text.
        let measure = (cw, tok.font.body, tok.font.body_small, self.d.text_scale());
        if self.select.measure != measure || model.items.len() < self.select.items {
            self.select.clear();
        }
        self.select.measure = measure;
        self.select.items = model.items.len();
        self.select.tracker.clear();
        self.select.region = rect(x, top, cw, (list_bottom - top).max(0.0));
        let lines = &laid.lines;
        let heights: Vec<f64> = lines.iter().map(|l| l.height(tok.font.body, tok.font.body_small)).collect();
        let total: f64 = heights.iter().sum();
        let room = (list_bottom - top).max(0.0);
        self.max_scroll = (total - room).max(0.0);
        let scroll = source.scroll().min(self.max_scroll);
        let mut ly = list_bottom - total + scroll;
        let ts = self.d.text_scale();
        for (i, (line, h)) in lines.iter().zip(&heights).enumerate() {
            let line_top = ly + line.gap_before;
            ly += h;
            if line_top < top || ly > list_bottom + 0.5 {
                continue;
            }
            let lh = h - line.gap_before;
            let px = if line.small { tok.font.body_small } else { tok.font.body } * line.scale;
            let color = if line.accent { accent } else if line.dim { dim } else { ink };
            match line.kind {
                LineKind::Rule => {
                    self.d.separator(cx, rect(x, line_top + lh * 0.5, cw, 1.0), ink, 0.18);
                    continue;
                }
                LineKind::Actions => {
                    // Copy, then "Copied" for a moment.
                    let done = self.copied == Some(line.item);
                    let (ico, label, tint) = if done { (Ico::Check, "Copied", accent) } else { (Ico::Copy, "Copy", dim) };
                    let lw = self.d.measure(cx, false, tok.font.body_small * ts, label);
                    let r = rect(x - 4.0, line_top, 4.0 + 14.0 + 5.0 + lw + 6.0, lh);
                    if hover == Some(r) {
                        self.d.solid(cx, r, alpha(ink, 0.08));
                    }
                    self.d.icon(cx, ico, rect(x, line_top + (lh - 14.0) * 0.5, 14.0, 14.0), tint);
                    self.d.label(cx, rect(x + 19.0, line_top, lw + 2.0, lh), false, tok.font.body_small, tint, HAlign::Left, label);
                    hits.push((r, Hit::Copy(line.item)));
                    if let Some(turn) = self.studio_notes.get(&line.item) {
                        let label = self.notes_label(turn);
                        let left = r.pos.x + r.size.x + 10.0;
                        let width = self.d.measure(cx, false, tok.font.body_small * ts, label) + 6.0;
                        let button = rect(left, line_top, width.min((x + cw - left).max(0.0)), lh);
                        self.d.label_elided(cx, button, false, tok.font.body_small, accent, HAlign::Left, label);
                        hits.push((button, Hit::StudioNotes(turn.clone())));
                        shown.push(format!("button: {label}"));
                    }
                    continue;
                }
                LineKind::Code => self.d.solid(cx, rect(x, line_top, cw, lh), alpha(ink, 0.07)),
                LineKind::Quote => self.d.solid(cx, rect(x + 3.0, line_top, 2.0, lh), alpha(ink, 0.35)),
                LineKind::Text | LineKind::Person | LineKind::Status(_) => {}
            }
            let lx = x + line.indent;
            // Each run drawn goes to the selection's tracker at its place in
            // the transcript's text.
            let start = laid.starts[i];
            if line.runs.is_empty() {
                let r = rect(lx, line_top, (cw - line.indent).max(0.0), lh);
                let trace = if line.kind == LineKind::Code {
                    self.d.with_code(|d| d.label_traced(cx, r, false, px, color, HAlign::Left, &line.text))
                } else {
                    self.d.label_traced(cx, r, line.bold, px, color, HAlign::Left, &line.text)
                };
                self.select.push(trace, start);
                continue;
            }
            // Styled runs side by side, measured as they are drawn.
            let mut rx = lx;
            let mut at = start;
            for (text, style) in &line.runs {
                let bold = line.bold || style.bold;
                let r = rect(rx, line_top, (x + cw - rx).max(0.0) + 2.0, lh);
                let run_color = if style.link { accent } else { color };
                let (w, trace) = if style.code {
                    let w = self.d.with_code(|d| d.measure(cx, false, px * ts, text));
                    self.d.solid(cx, rect(rx - 1.0, line_top + lh * 0.1, w + 2.0, lh * 0.8), alpha(ink, 0.1));
                    (w, self.d.with_code(|d| d.label_traced(cx, r, false, px, run_color, HAlign::Left, text)))
                } else {
                    let w = self.d.measure(cx, bold, px * ts, text);
                    (w, self.d.label_traced(cx, r, bold, px, run_color, HAlign::Left, text))
                };
                self.select.push(trace, at);
                at += text.len();
                rx += w;
            }
        }
        // The selection: drawn after the text, it still goes under it (the
        // fill's draw call, the pane's card, came first).
        let (a, z) = self.select.range();
        if a < z {
            for r in self.select.tracker.selection_rects(a, z) {
                self.d.solid(cx, r, alpha(accent, 0.3));
            }
        }
        if model.items.is_empty() && usable {
            let hint = source.hint();
            let wrapped = self.d.wrap(cx, false, tok.font.body_small, &hint, cw, 6);
            let mut hy = top + 12.0;
            for l in wrapped {
                self.d.label_elided(cx, rect(x, hy, cw, 18.0), false, tok.font.body_small, dim, HAlign::Left, &l);
                hy += 18.0;
            }
        }
        shown.extend(lines.iter().filter(|l| l.kind != LineKind::Actions).map(|l| l.text.clone()));
        self.hits.extend(hits);
        // The frame last: the controls win over it.
        if !full {
            self.hits.extend(grips(pane));
        }
        self.shown = shown;
    }
}

/// What a press does.
fn act(source: Source, hit: Hit) -> Outcome {
    if source == Source::App {
        match hit {
            Hit::Close => crate::app_chat::close(),
            Hit::Send => crate::app_chat::send_draft(),
            Hit::Stop => crate::app_chat::stop(),
            Hit::StopSystemAgent => crate::app_chat::stop_system_agent(),
            Hit::Option { question, count, label } => crate::app_chat::answer_option(&question, count, &label),
            // A Mac: its panel's states with a fix.
            Hit::OpenProviders => return Outcome::OpenProviders,
            Hit::Retry => {
                if let Some(app) = crate::app_chat::app() {
                    crate::app_chat::open_app(app);
                }
            }
            Hit::OpenSettings => crate::approvals::open_settings(),
            Hit::New | Hit::Copy(_) | Hit::StudioNotes(_) | Hit::Field | Hit::Pane | Hit::Grip(_) | Hit::Knob | Hit::VoiceStart | Hit::VoiceCancel | Hit::VoiceInsert | Hit::VoiceSend => {}
        }
        return Outcome::Taken;
    }
    match hit {
        Hit::Close => super::close(),
        Hit::New => super::new_conversation(),
        Hit::Send => super::send_draft(),
        Hit::Stop => super::interrupt(),
        Hit::StopSystemAgent => {}
        Hit::Option { question, count, label } => super::answer_option(&question, count, &label),
        Hit::OpenProviders => return Outcome::OpenProviders,
        // A Mac: connect again now, not at the next retry.
        Hit::Retry => super::open(),
        Hit::OpenSettings => crate::approvals::open_settings(),
        // Copy needs the clipboard: `ShellSystemChat::copy_item`.
        Hit::Copy(_) | Hit::StudioNotes(_) | Hit::Field | Hit::Pane | Hit::Grip(_) | Hit::Knob | Hit::VoiceStart | Hit::VoiceCancel | Hit::VoiceInsert | Hit::VoiceSend => {}
    }
    Outcome::Taken
}

impl Widget for ShellSystemChat {
    fn draw_walk(&mut self, cx: &mut Cx2d, _scope: &mut Scope, walk: Walk) -> DrawStep {
        if !self.source().is_open() {
            // Closed with the keyboard: release BEFORE end_turtle_with_area
            // replaces `self.area` with an empty/new turtle area.
            self.release_keyboard(cx);
        }
        self.keep_blinking(cx);
        cx.begin_turtle(walk, self.layout);
        let mut screen = visible(cx.turtle().rect(), cx.current_pass_size());
        // The developer-mode banner holds the bottom strip while it shows:
        // the pane (and its prompt) stays above it.
        if crate::dev_mode::status().is_some() {
            screen.size.y = (screen.size.y - crate::shell::dev_banner::HEIGHT).max(0.0);
        }
        self.d.begin_surface(cx);
        self.mac.active = mac::active();
        if self.mac.active {
            self.draw_mac(cx, screen);
        } else {
            self.draw_pane(cx, screen);
        }
        self.d.end_surface(cx);
        // A message's menu, over both panels (view/mac.rs).
        if self.mac.active {
            self.mac_draw_menu(cx);
        }
        cx.end_turtle_with_area(&mut self.area);
        if self.mac.active {
            self.mac_after_draw(cx);
        }
        // While the prompt holds the key focus, keep the input method up
        // (the platform dedups the request, and ignores it after the
        // person dismissed the keyboard until the next press) and tell it
        // about text it did not type (Backspace, Send's clearing).
        if self.has_keyboard(cx) {
            if self.usable {
                self.show_ime(cx);
                let state = self.source().draft_state();
                if self.ime_text.as_deref() != Some(state.text.as_str()) {
                    self.ime_text = Some(state.text.clone());
                    cx.sync_ime_state(state.text, state.selection, state.composition);
                }
            }
        } else if !self.source().is_open() {
            // Closed with the keyboard: it goes with the pane.
            self.release_keyboard(cx);
        }
        DrawStep::done()
    }

    /// A Mac: what the panel shows and where its controls are, for the
    /// widget tree (a test's eyes). Other styles keep theirs empty.
    fn text(&self) -> String {
        if self.mac.active {
            self.mac_tree_text()
        } else {
            String::new()
        }
    }

    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _scope: &mut Scope) {
        if self.mac.active && self.mac_event(cx, event) {
            self.redraw(cx);
        }
        // "Copied" goes back to Copy.
        if self.copied_timer.is_event(event).is_some() {
            self.copied_timer = Timer::empty();
            self.copied = None;
            self.redraw(cx);
        }
        // The caret's blink, while the prompt holds the keyboard.
        if self.blink_timer.is_event(event).is_some() {
            self.blink_timer = Timer::empty();
            if self.typing(cx) {
                self.blink_off = !self.blink_off;
                self.blink_timer = cx.start_timeout(BLINK_S);
            } else {
                // The keyboard went elsewhere: the caret goes too.
                self.blink_off = false;
            }
            self.redraw(cx);
        }
        // A fling goes on frame by frame.
        if let Some(ne) = self.fling_frame.is_event(event) {
            if let Some(dy) = self.touch.fling_step(ne.time) {
                self.source().scroll_by(dy, self.max_scroll);
                self.redraw(cx);
                if self.touch.is_flinging() {
                    self.fling_frame = cx.new_next_frame();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, joint: &'static str) -> Line {
        Line { joint, ..Line::plain(text.into(), false, false, false, false, 0.0) }
    }

    /// What a selection copies is the text as read: a wrapped line's space
    /// comes back, CJK and a long word's breaks add nothing, blocks and
    /// speakers go on new lines, and a reply's Copy row adds nothing.
    #[test]
    fn the_transcripts_text_puts_back_what_its_wrapping_took() {
        let laid = joined(vec![
            line("You", "\n"),
            line("what is", "\n"),
            line("this?", " "),
            line("Assistant", "\n"),
            line("你好世", "\n"),
            line("界", ""),
            line("let x = 1;", "\n"),
            Line { kind: LineKind::Actions, ..line("", "") },
            line("You", "\n"),
        ]);
        assert_eq!(laid.text, "You\nwhat is this?\nAssistant\n你好世界\nlet x = 1;\nYou");
        assert_eq!(laid.starts[2], "You\nwhat is ".len());
        assert_eq!(laid.starts[5], "You\nwhat is this?\nAssistant\n你好世".len());
        // The Copy row starts where the line before ended.
        assert_eq!(laid.starts[7], laid.starts[6] + "let x = 1;".len());
    }

    /// A selection copies between its ends in either order, never splits
    /// a character, and leaves out the streaming caret.
    #[test]
    fn a_selection_copies_its_text() {
        let text = "Assistant\n你好 world\u{258d}";
        let a = text.find('你').unwrap();
        let z = text.len();
        assert_eq!(copy_of(text, a, z).as_deref(), Some("你好 world"));
        assert_eq!(copy_of(text, z, a).as_deref(), Some("你好 world"), "dragged backwards");
        // Inside "你": back to its start.
        assert_eq!(copy_of(text, a + 1, a + 4).as_deref(), Some("你"));
        assert_eq!(copy_of(text, 3, 3), None, "the ends meet");
        assert_eq!(copy_of(text, text.len() - 3, text.len()), None, "only the caret");
    }

    /// "Ask <app>" while the system agent's turn runs: the person's lane is
    /// idle, so the button is Send (enabled once there is text), never Stop.
    #[test]
    fn send_shows_whenever_the_persons_lane_is_idle() {
        assert_eq!(composer_button(false, true, ""), ("Send", Hit::Send, false));
        assert_eq!(composer_button(false, true, "why?"), ("Send", Hit::Send, true));
        assert_eq!(composer_button(false, false, "why?"), ("Send", Hit::Send, false), "not before the conversation is ready");
        assert_eq!(composer_button(true, true, "why?"), ("Stop", Hit::Stop, true), "the person's own turn");
    }

    /// The device: Send tapped while the soft keyboard was up missed. A
    /// finger slightly off a button still hits it; the prompt and answer
    /// options get no slop; a lift off the target cancels.
    #[test]
    fn a_tap_near_a_button_hits_it_and_sliding_off_cancels() {
        let pane = rect(0.0, 0.0, 400.0, 800.0);
        let field = rect(16.0, 700.0, 300.0, 36.0);
        let send = rect(324.0, 704.0, 60.0, 28.0);
        let option = Hit::Option { question: "q".into(), count: 1, label: "Yes".into() };
        let yes = rect(16.0, 650.0, 60.0, 28.0);
        let hits = vec![(pane, Hit::Pane), (send, Hit::Send), (field, Hit::Field), (yes, option.clone())];
        assert_eq!(hit_in(&hits, dvec2(350.0, 715.0)), Some(Hit::Send));
        assert_eq!(hit_in(&hits, dvec2(350.0, 738.0)), Some(Hit::Send), "a finger's width below it");
        assert_eq!(hit_in(&hits, dvec2(310.0, 715.0)), Some(Hit::Field), "the prompt itself first");
        assert_eq!(hit_in(&hits, dvec2(200.0, 300.0)), Some(Hit::Pane));
        assert_eq!(hit_in(&hits, dvec2(40.0, 664.0)), Some(option.clone()));
        assert_eq!(hit_in(&hits, dvec2(40.0, 682.0)), Some(Hit::Pane), "no slop for an answer");
        // The lift.
        assert!(lifted_on(&Hit::Send, send, dvec2(350.0, 739.0)), "within a finger's width");
        assert!(!lifted_on(&Hit::Send, send, dvec2(350.0, 790.0)), "slid off: cancelled");
        assert!(lifted_on(&option, yes, dvec2(40.0, 664.0)));
        assert!(!lifted_on(&option, yes, dvec2(40.0, 682.0)), "an answer is exact");
    }

    /// The desktop pane's frame: the header's buttons win over the header
    /// they sit in, an edge wins over the header it crosses, and the inside
    /// is still the pane's.
    #[test]
    fn the_frame_moves_and_sizes_the_pane_but_never_takes_a_button() {
        let pane = rect(100.0, 50.0, 440.0, 700.0);
        let close = rect(470.0, 66.0, 54.0, 28.0);
        let mut hits = vec![(pane, Hit::Pane), (close, Hit::Close)];
        hits.extend(grips(pane));
        assert_eq!(hit_in(&hits, dvec2(490.0, 80.0)), Some(Hit::Close), "a button in the header is a button");
        assert_eq!(hit_in(&hits, dvec2(250.0, 80.0)), Some(Hit::Grip(Grip::Move)), "the header moves it");
        assert_eq!(hit_in(&hits, dvec2(250.0, 52.0)), Some(Hit::Grip(Grip::N)), "its top edge sizes it");
        assert_eq!(hit_in(&hits, dvec2(102.0, 400.0)), Some(Hit::Grip(Grip::W)));
        assert_eq!(hit_in(&hits, dvec2(537.0, 747.0)), Some(Hit::Grip(Grip::SE)));
        assert_eq!(hit_in(&hits, dvec2(300.0, 400.0)), Some(Hit::Pane), "the transcript stays the pane's");
    }

    /// The pane opens at the left, medium and centred; "Ask <app>" beside
    /// it; a short screen gives it its minimum height.
    #[test]
    fn the_pane_opens_medium_at_the_left() {
        let screen = rect(0.0, 31.0, 1400.0, 832.0);
        let pane = default_pane(screen, 5.0, false);
        assert_eq!((pane.pos.x, pane.size.x), (5.0, PANE_W));
        assert!((pane.size.y - 832.0 * DEFAULT_HEIGHT).abs() < 1e-9);
        assert!((pane.pos.y + pane.size.y * 0.5 - (31.0 + 416.0)).abs() < 1e-9, "centred top to bottom");
        assert_eq!(default_pane(screen, 5.0, true).pos.x, 5.0 + PANE_W + 5.0, "Ask <app> right of it");
        assert_eq!(default_pane(rect(0.0, 0.0, 1400.0, 2000.0), 5.0, false).size.y, DEFAULT_MAX_H);
        assert_eq!(default_pane(rect(0.0, 0.0, 800.0, 300.0), 5.0, false).size.y, MIN_H);
    }

    /// Moving keeps the pane on screen; sizing moves only the dragged edges,
    /// never below the minimum; a placement shrinks with the window.
    #[test]
    fn a_dragged_pane_stays_on_screen_and_above_its_minimum() {
        let screen = rect(0.0, 30.0, 1400.0, 860.0);
        let pane = rect(944.0, 40.0, 440.0, 840.0);
        assert_eq!(dragged(Grip::Move, pane, dvec2(-300.0, 0.0), screen), rect(644.0, 40.0, 440.0, 840.0));
        assert_eq!(dragged(Grip::Move, pane, dvec2(500.0, -100.0), screen), rect(960.0, 30.0, 440.0, 840.0), "never off screen");
        assert_eq!(dragged(Grip::W, pane, dvec2(-200.0, 0.0), screen), rect(744.0, 40.0, 640.0, 840.0), "the left edge only");
        assert_eq!(dragged(Grip::W, pane, dvec2(400.0, 0.0), screen), rect(1064.0, 40.0, MIN_W, 840.0), "no narrower than the minimum");
        assert_eq!(dragged(Grip::SE, pane, dvec2(-100.0, -500.0), screen), rect(944.0, 40.0, 340.0, 340.0));
        assert_eq!(dragged(Grip::N, pane, dvec2(0.0, 700.0), screen), rect(944.0, 640.0, 440.0, MIN_H));
        let small = rect(0.0, 0.0, 800.0, 500.0);
        assert_eq!(placed_pane(rect(600.0, 300.0, 440.0, 840.0), small), rect(360.0, 0.0, 440.0, 500.0), "a window that shrank keeps it whole");
        let tiny = rect(0.0, 0.0, 200.0, 100.0);
        assert_eq!(placed_pane(pane, tiny), tiny, "a screen smaller than the minimum: the whole screen");
        // A surface under a 33 px bar, as tall as the window: cut to it.
        assert_eq!(visible(rect(0.0, 33.0, 1400.0, 894.0), dvec2(1400.0, 894.0)), rect(0.0, 33.0, 1400.0, 861.0));
        assert_eq!(visible(rect(0.0, 33.0, 1400.0, 894.0), dvec2(0.0, 0.0)), rect(0.0, 33.0, 1400.0, 894.0), "no window size known");
    }

    #[test]
    fn a_touch_drag_scrolls_and_presses_nothing() {
        let mut t = TouchScroll::default();
        t.start(1, dvec2(100.0, 400.0), 0.0);
        assert_eq!(t.moved(1, dvec2(101.0, 404.0), 0.01), None, "within the slop: still a press");
        assert_eq!(t.moved(2, dvec2(100.0, 500.0), 0.02), None, "another finger");
        assert_eq!(t.moved(1, dvec2(100.0, 420.0), 0.02), Some(0.0), "the drag starts where the slop ended");
        assert_eq!(t.moved(1, dvec2(100.0, 450.0), 0.03), Some(30.0), "a finger moving down scrolls back");
        assert_eq!(t.moved(1, dvec2(100.0, 440.0), 0.04), Some(-10.0));
        assert!(t.is_dragging());
        assert!(t.stop(1, 0.2), "a drag's lift presses nothing");
        assert!(!t.is_flinging(), "a finger that rested does not fling");
        // A tap is a press.
        t.start(1, dvec2(100.0, 400.0), 1.0);
        assert!(!t.stop(1, 1.05));
    }

    #[test]
    fn a_quick_lift_flings_and_slows_down() {
        let mut t = TouchScroll::default();
        t.start(7, dvec2(0.0, 400.0), 0.0);
        let mut y = 400.0;
        let mut time = 0.0;
        for _ in 0..8 {
            y -= 20.0;
            time += 0.016;
            t.moved(7, dvec2(0.0, y), time);
        }
        assert!(t.stop(7, time + 0.01));
        assert!(t.is_flinging());
        let first = t.fling_step(time + 0.026).unwrap();
        assert!(first < 0.0, "on toward the newest lines: {first}");
        let mut last = first;
        let mut frames = 0;
        while let Some(dy) = t.fling_step(time + 0.026 + frames as f64 * 0.016) {
            assert!(dy.abs() <= last.abs() + 1e-9, "slows down");
            last = dy;
            frames += 1;
            assert!(frames < 400, "a fling ends");
        }
        assert!(!t.is_flinging());
        // A press stops a fling.
        t.start(8, dvec2(0.0, 0.0), 10.0);
        assert!(!t.is_flinging());
    }

    /// A frame clock that is not the touch clock still ends the fling.
    #[test]
    fn a_fling_ends_whatever_the_frame_clock() {
        let mut t = TouchScroll::default();
        t.start(1, dvec2(0.0, 0.0), 100.0);
        t.moved(1, dvec2(0.0, 20.0), 100.01);
        t.moved(1, dvec2(0.0, 60.0), 100.02);
        assert!(t.stop(1, 100.03));
        let mut frames = 0;
        while t.fling_step(0.0).is_some() {
            frames += 1;
            assert!(frames < 1000);
        }
    }
}
