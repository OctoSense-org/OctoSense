//! Shell-owned voice capture and speech-to-text (OpenAI `gpt-transcribe`)
//! for Assistant and live Studio app voice refinement.
//!
//! Coordinates microphone access through the process-wide [`AudioInputLease`]
//! shared with `audio_service` and camera video recording. Audio resampling
//! and WAV encoding reuse [`crate::audio_service::codec::Recorder`]; network
//! transcription runs off the UI thread via [`crate::ai_host::transcribe_audio`].
use crate::audio_service::codec::{self, Recorder};
use crossbeam_queue::ArrayQueue;
use makepad_widgets::{
    makepad_platform::{
        audio::{AudioDeviceId, AudioInputLease},
        permission::{Permission, PermissionStatus},
        thread::ThreadOptions,
        SignalToUI,
    },
    Cx, CxMediaApi, Event, Timer,
};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
    time::{Duration, Instant},
};

const CHUNK: usize = 1024;
const QUEUE_CAP: usize = 128;
const WAIT_DEVICE_TIMEOUT: Duration = Duration::from_secs(6);
const FEEDBACK_TTL: Duration = Duration::from_secs(6);
const FEEDBACK_SENT_TTL: Duration = Duration::from_secs(4);

/// Where the transcribed speech should go once transcription completes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VoiceTarget {
    /// Assistant ("Ask OctoSense") composer.
    SystemChat,
    /// "Ask <app>" composer.
    AppChat,
    /// Live Studio app overlay refinement while viewing a `dev.studio.*` app.
    StudioRefine { app_id: String, title: String },
    /// Speaking a new app idea inside OctoSense Studio (Step 1: Ideaing).
    StudioIdea,
    /// Speaking a refinement inside OctoSense Studio (Step 2: Developing).
    StudioProjectRefine { project_id: String, title: String },
    /// Speaking directly on a template preview to create a new customized app
    /// (e.g., "用这个模版做一个东京美食攻略 app" / "Make a Tokyo food trip app").
    StudioTemplateBuild {
        template_id: String,
        style_variant: Option<String>,
    },
}

/// Snapshot drawn by Assistant and the floating Studio Voice Refine bar.
#[derive(Clone, Debug, PartialEq)]
pub enum VoiceSnapshot {
    Idle,
    Preparing {
        target: VoiceTarget,
    },
    Recording {
        target: VoiceTarget,
        elapsed_ms: u64,
        level: f32,
    },
    Transcribing {
        target: VoiceTarget,
    },
    Feedback {
        target: VoiceTarget,
        text: String,
        is_error: bool,
    },
}

struct Chunk {
    rate: u32,
    len: usize,
    samples: [f32; CHUNK],
}

struct CaptureShared {
    queue: ArrayQueue<Chunk>,
    stop: AtomicBool,
    cancel: AtomicBool,
    auto_send: AtomicBool,
    overflow: AtomicBool,
    invalid: AtomicBool,
    level_bits: AtomicU32,
    frames: AtomicU64,
}

impl CaptureShared {
    fn new(default_auto_send: bool) -> Self {
        Self {
            queue: ArrayQueue::new(QUEUE_CAP),
            stop: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            auto_send: AtomicBool::new(default_auto_send),
            overflow: AtomicBool::new(false),
            invalid: AtomicBool::new(false),
            level_bits: AtomicU32::new(0.0f32.to_bits()),
            frames: AtomicU64::new(0),
        }
    }

    fn level(&self) -> f32 {
        f32::from_bits(self.level_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
    }
}

enum WorkerMsg {
    /// Capture hit the 30-second ceiling and transitioned straight into
    /// transcribing on the worker thread.
    AutoStopped,
    Finished {
        session_id: u64,
        target: VoiceTarget,
        auto_send: bool,
        result: Result<String, String>,
    },
}

enum Phase {
    Idle,
    CheckingPermission {
        session_id: u64,
        target: VoiceTarget,
        request_id: i32,
        asked: bool,
        lease: AudioInputLease,
    },
    WaitingDevice {
        session_id: u64,
        target: VoiceTarget,
        started: Instant,
        lease: AudioInputLease,
    },
    Recording {
        session_id: u64,
        target: VoiceTarget,
        started: Instant,
        device: AudioDeviceId,
        lease: AudioInputLease,
        shared: Arc<CaptureShared>,
        rx: Receiver<WorkerMsg>,
    },
    Transcribing {
        session_id: u64,
        target: VoiceTarget,
        rx: Receiver<WorkerMsg>,
    },
    Feedback {
        target: VoiceTarget,
        text: String,
        is_error: bool,
        since: Instant,
    },
}

struct State {
    phase: Phase,
    next_id: u64,
    generation: u64,
    default_input: Option<AudioDeviceId>,
    timer: Timer,
    /// Most recent live Studio app in front, updated by the shell on every event.
    active_studio: Option<(String, String)>,
    /// Delivered transcript waiting to be consumed by OctoSense Studio UI.
    studio_inbox: Option<(VoiceTarget, String)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            phase: Phase::Idle,
            next_id: 1,
            generation: 0,
            default_input: None,
            timer: Timer::default(),
            active_studio: None,
            studio_inbox: None,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Whether this platform can capture microphone audio for voice input.
pub fn supported() -> bool {
    cfg!(any(
        target_os = "macos",
        target_os = "android",
        target_env = "ohos"
    ))
}

/// Monotonic revision bumped on every visible voice state change.
pub fn generation() -> u64 {
    STATE.with(|s| s.borrow().generation)
}

/// Update the foreground Studio app (`(app_id, title)`) when one is visible.
pub fn set_active_studio(app: Option<(String, String)>) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        if s.active_studio != app {
            s.active_studio = app;
            s.generation = s.generation.wrapping_add(1);
        }
    });
}

/// Current foreground Studio app `(app_id, title)`, if any.
pub fn active_studio() -> Option<(String, String)> {
    STATE.with(|s| s.borrow().active_studio.clone())
}

/// Take the latest transcript delivered to OctoSense Studio (`StudioIdea` or
/// `StudioProjectRefine`), if any.
pub fn take_studio_transcript() -> Option<(VoiceTarget, String)> {
    STATE.with(|s| s.borrow_mut().studio_inbox.take())
}

/// Current UI snapshot for rendering the Assistant composer or floating Studio bar.
pub fn snapshot() -> VoiceSnapshot {
    STATE.with(|s| match &s.borrow().phase {
        Phase::Idle => VoiceSnapshot::Idle,
        Phase::CheckingPermission { target, .. } | Phase::WaitingDevice { target, .. } => {
            VoiceSnapshot::Preparing {
                target: target.clone(),
            }
        }
        Phase::Recording {
            target,
            started,
            shared,
            ..
        } => VoiceSnapshot::Recording {
            target: target.clone(),
            elapsed_ms: started.elapsed().as_millis() as u64,
            level: shared.level(),
        },
        Phase::Transcribing { target, .. } => VoiceSnapshot::Transcribing {
            target: target.clone(),
        },
        Phase::Feedback {
            target,
            text,
            is_error,
            ..
        } => VoiceSnapshot::Feedback {
            target: target.clone(),
            text: text.clone(),
            is_error: *is_error,
        },
    })
}

/// Whether voice capture or transcription is currently active for `target`.
pub fn is_busy_for(target: &VoiceTarget) -> bool {
    match snapshot() {
        VoiceSnapshot::Preparing { target: t }
        | VoiceSnapshot::Recording { target: t, .. }
        | VoiceSnapshot::Transcribing { target: t } => t == *target,
        _ => false,
    }
}

/// Whether any recording or transcription is currently in flight.
pub fn is_active() -> bool {
    !matches!(
        snapshot(),
        VoiceSnapshot::Idle | VoiceSnapshot::Feedback { .. }
    )
}

fn bump(state: &mut State) {
    state.generation = state.generation.wrapping_add(1);
    SignalToUI::set_ui_signal();
}

fn set_feedback(state: &mut State, target: VoiceTarget, text: impl Into<String>, is_error: bool) {
    state.phase = Phase::Feedback {
        target,
        text: text.into(),
        is_error,
        since: Instant::now(),
    };
    bump(state);
}

fn stop_native_capture(cx: &mut Cx) {
    cx.use_audio_inputs(&[]);
    cx.audio_input(0, |_, _| {});
}

fn sync_timer(cx: &mut Cx, state: &mut State) {
    let want_timer = matches!(
        state.phase,
        Phase::WaitingDevice { .. }
            | Phase::Recording { .. }
            | Phase::Transcribing { .. }
            | Phase::Feedback { .. }
    );
    if want_timer && state.timer.is_empty() {
        state.timer = cx.start_interval(0.1);
    } else if !want_timer && !state.timer.is_empty() {
        cx.stop_timer(state.timer);
        state.timer = Timer::default();
    }
}

pub(crate) fn asr_prompt(target: &VoiceTarget) -> String {
    match target {
        VoiceTarget::StudioRefine { app_id, title } => format!(
            "OctoSense App Studio voice refinement for mobile app \"{title}\" ({app_id}). \
             Common terms: layout, hero, header, button, card, icon, gradient, spacing, typography, \
             contrast, dark mode, light mode, font size, chart, list, padding, margin, color."
        ),
        VoiceTarget::StudioIdea
        | VoiceTarget::StudioProjectRefine { .. }
        | VoiceTarget::StudioTemplateBuild { .. } => {
            "OctoSense Studio mobile app creator voice input (English and Chinese). Common terms: \
             用这个模版做一个, 做一个, app, template, travel, wellness, weather, Paris, tech news, \
             Hydrate, orb, shader, liquid glass, animation, tracker, timer, notes, ledger, \
             color, colorful, dark mode, icon, card, layout, Makepad, graphics."
                .to_string()
        }
        VoiceTarget::SystemChat | VoiceTarget::AppChat => {
            "OctoSense AI assistant and App Studio voice request. Common terms: \
             App Studio, Splash, Makepad, layout, design, mockup, button, card, color, typography."
                .to_string()
        }
    }
}

pub(crate) fn studio_refine_note(app_id: &str, title: &str) -> String {
    studio_refine_note_with_path(app_id, title, None)
}

pub(crate) fn studio_refine_note_with_path(
    app_id: &str,
    title: &str,
    staged_rel: Option<&str>,
) -> String {
    let files_hint = match staged_rel {
        Some(rel) => format!(
            "The live bundle is staged in your workspace at `{rel}` (`{rel}/manifest.json` and `{rel}/main.splash`). \
             Read and edit `{rel}/manifest.json` (keep id `{app_id}`, update \"name\" if renamed) and `{rel}/main.splash` directly. \
             If `studio.bundle_check` / `studio.install` / `studio.open` / `studio.inspect` tools are available, use them to verify >= 95/100 UX and install `{rel}`; \
             otherwise simply save the edited `{rel}/manifest.json` and `{rel}/main.splash` — OctoSense Studio will automatically validate, reinstall, and hot-reload the open app on screen when your turn finishes."
        ),
        None => format!(
            "Inspect the current app with `studio.inspect` (or edit its `studio_projects/` folder holding `manifest.json` with id `{app_id}` and `main.splash`), \
             apply the requested visual, naming, language, or functional changes, verify >= 95/100 UX quality with zero layout findings, \
             and install via `studio.install` (or save `manifest.json` and `main.splash` for automatic Studio hot-reload)."
        ),
    };
    format!(
        "[Voice refinement for open Studio app \"{title}\" ({app_id})] \
         The user spoke this request while viewing the live app on screen. {files_hint}"
    )
}

/// Start microphone voice capture for `target`.
pub fn start(cx: &mut Cx, target: VoiceTarget) {
    if !supported() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            set_feedback(
                &mut s,
                target,
                "Voice input is not supported on this platform.",
                true,
            );
            sync_timer(cx, &mut s);
        });
        return;
    }
    if !crate::ai_host::can_transcribe() {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            set_feedback(
                &mut s,
                target,
                "Configure an OpenAI provider in AI Providers for voice ASR.",
                true,
            );
            sync_timer(cx, &mut s);
        });
        return;
    }
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        match &s.phase {
            Phase::Idle | Phase::Feedback { .. } => {}
            _ => return,
        }
        let Some(lease) = AudioInputLease::try_acquire() else {
            set_feedback(
                &mut s,
                target,
                "Microphone is busy (in use by another recorder).",
                true,
            );
            sync_timer(cx, &mut s);
            return;
        };
        let session_id = s.next_id;
        s.next_id = s.next_id.wrapping_add(1);
        let request_id = cx.check_permission(Permission::AudioInput);
        s.phase = Phase::CheckingPermission {
            session_id,
            target,
            request_id,
            asked: false,
            lease,
        };
        bump(&mut s);
        sync_timer(cx, &mut s);
    });
}

/// Stop recording and transcribe the captured audio.
/// `auto_send == true` sends the transcript immediately; `false` inserts it into the draft.
pub fn stop(cx: &mut Cx, auto_send: bool) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let prev = std::mem::replace(&mut s.phase, Phase::Idle);
        match prev {
            Phase::Recording {
                session_id,
                target,
                shared,
                rx,
                lease,
                ..
            } => {
                shared.auto_send.store(auto_send, Ordering::Release);
                shared.stop.store(true, Ordering::Release);
                stop_native_capture(cx);
                drop(lease);
                s.phase = Phase::Transcribing {
                    session_id,
                    target,
                    rx,
                };
                bump(&mut s);
            }
            other => {
                s.phase = other;
            }
        }
        sync_timer(cx, &mut s);
    });
}

/// Cancel an active recording, permission wait, or in-flight transcription.
pub fn cancel(cx: &mut Cx) {
    STATE.with(|s| {
        let mut s = s.borrow_mut();
        let prev = std::mem::replace(&mut s.phase, Phase::Idle);
        match prev {
            Phase::Recording { shared, lease, .. } => {
                shared.cancel.store(true, Ordering::Release);
                shared.stop.store(true, Ordering::Release);
                stop_native_capture(cx);
                drop(lease);
                bump(&mut s);
            }
            Phase::WaitingDevice { lease, .. } => {
                stop_native_capture(cx);
                drop(lease);
                bump(&mut s);
            }
            Phase::CheckingPermission { lease, .. } => {
                drop(lease);
                bump(&mut s);
            }
            Phase::Transcribing { .. } | Phase::Feedback { .. } => {
                bump(&mut s);
            }
            Phase::Idle => {}
        }
        sync_timer(cx, &mut s);
    });
}

fn begin_capture(
    cx: &mut Cx,
    state: &mut State,
    session_id: u64,
    target: VoiceTarget,
    lease: AudioInputLease,
) {
    let Some(device) = state.default_input else {
        // Trigger native device enumeration without opening hardware yet.
        cx.audio_input(0, |_, _| {});
        state.phase = Phase::WaitingDevice {
            session_id,
            target,
            started: Instant::now(),
            lease,
        };
        bump(state);
        return;
    };

    let default_auto_send = matches!(
        target,
        VoiceTarget::StudioRefine { .. } | VoiceTarget::StudioTemplateBuild { .. }
    );
    let shared = Arc::new(CaptureShared::new(default_auto_send));
    let cb_shared = shared.clone();
    cx.audio_input(0, move |info, buffer| {
        if cb_shared.stop.load(Ordering::Acquire) || cb_shared.cancel.load(Ordering::Acquire) {
            return;
        }
        let channels = buffer.channel_count();
        if !(1..=2).contains(&channels) || !info.sample_rate.is_finite() || info.sample_rate <= 0.0
        {
            cb_shared.invalid.store(true, Ordering::Release);
            return;
        }
        let frames = buffer.frame_count();
        let mut sum_sq = 0.0f64;
        for from in (0..frames).step_by(CHUNK) {
            let len = (frames - from).min(CHUNK);
            let mut chunk = Chunk {
                rate: info.sample_rate as u32,
                len,
                samples: [0.0; CHUNK],
            };
            for ch in 0..channels {
                let src = buffer.channel(ch);
                for n in 0..len {
                    chunk.samples[n] += src[from + n] / channels as f32;
                }
            }
            for n in 0..len {
                let v = chunk.samples[n] as f64;
                sum_sq += v * v;
            }
            if cb_shared.queue.push(chunk).is_err() {
                cb_shared.overflow.store(true, Ordering::Release);
                return;
            }
            cb_shared.frames.fetch_add(len as u64, Ordering::Relaxed);
        }
        if frames > 0 {
            let rms = (sum_sq / frames as f64).sqrt() as f32;
            let visual = (rms * 4.5).clamp(0.0, 1.0).sqrt();
            cb_shared
                .level_bits
                .store(visual.to_bits(), Ordering::Relaxed);
        }
    });

    let (tx, rx) = mpsc::sync_channel(4);
    let worker_shared = shared.clone();
    let worker_target = target.clone();
    let spawn = cx.thread_spawner().spawn_worker(
        ThreadOptions {
            name: Some("octosense-voice-asr".into()),
            ..Default::default()
        },
        move || run_capture_and_transcribe(session_id, worker_target, worker_shared, tx),
    );
    match spawn {
        Ok(handle) => {
            handle.detach();
            cx.use_audio_inputs(&[device]);
            state.phase = Phase::Recording {
                session_id,
                target,
                started: Instant::now(),
                device,
                lease,
                shared,
                rx,
            };
            bump(state);
        }
        Err(_) => {
            stop_native_capture(cx);
            drop(lease);
            set_feedback(state, target, "Could not start voice capture worker.", true);
        }
    }
}

fn run_capture_and_transcribe(
    session_id: u64,
    target: VoiceTarget,
    shared: Arc<CaptureShared>,
    tx: mpsc::SyncSender<WorkerMsg>,
) {
    let max_samples = codec::RATE * codec::MAX_RECORD_MS as usize / 1000;
    let mut recorder = Recorder::default();
    let mut failure: Option<String> = None;
    let mut hit_limit = false;

    loop {
        if shared.cancel.load(Ordering::Acquire) {
            return;
        }
        if shared.invalid.load(Ordering::Acquire) {
            failure = Some("Audio input returned an unsupported format.".to_string());
            break;
        }
        if shared.overflow.load(Ordering::Acquire) {
            failure = Some("Audio capture buffer overflowed; please try again.".to_string());
            break;
        }
        while let Some(chunk) = shared.queue.pop() {
            match recorder.push(chunk.rate, &chunk.samples[..chunk.len], max_samples) {
                Ok(true) => {
                    hit_limit = true;
                    shared.stop.store(true, Ordering::Release);
                    break;
                }
                Ok(false) => {}
                Err(err) => {
                    failure = Some(err);
                    shared.stop.store(true, Ordering::Release);
                    break;
                }
            }
        }
        if shared.stop.load(Ordering::Acquire) {
            // Drain any remaining queued audio chunks before encoding WAV.
            while let Some(chunk) = shared.queue.pop() {
                if let Err(err) = recorder.push(chunk.rate, &chunk.samples[..chunk.len], max_samples)
                {
                    if failure.is_none() {
                        failure = Some(err);
                    }
                    break;
                }
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(8));
    }

    if shared.cancel.load(Ordering::Acquire) {
        return;
    }
    if hit_limit {
        let _ = tx.try_send(WorkerMsg::AutoStopped);
        SignalToUI::set_ui_signal();
    }

    let auto_send = shared.auto_send.load(Ordering::Acquire);
    let result = match failure {
        Some(err) => Err(err),
        None => match recorder.finish() {
            Ok(wav) => {
                makepad_widgets::log!("voice_input: transcribing {} bytes WAV", wav.len());
                let prompt = asr_prompt(&target);
                let out = crate::ai_host::transcribe_audio(&wav, Some(&prompt));
                match &out {
                    Ok(text) => makepad_widgets::log!(
                        "voice_input: transcription succeeded ({} chars)",
                        text.chars().count()
                    ),
                    Err(err) => makepad_widgets::log!("voice_input: transcription error: {err}"),
                }
                out
            }
            Err(_) => Err("No audio was captured. Speak a bit longer and try again.".to_string()),
        },
    };
    if shared.cancel.load(Ordering::Acquire) {
        return;
    }
    let _ = tx.send(WorkerMsg::Finished {
        session_id,
        target,
        auto_send,
        result,
    });
    SignalToUI::set_ui_signal();
}

fn deliver_transcript(
    target: VoiceTarget,
    auto_send: bool,
    transcript: String,
) -> Option<(String, bool)> {
    let text = transcript.trim();
    if text.is_empty() {
        return None;
    }
    match target {
        VoiceTarget::SystemChat => {
            if auto_send {
                crate::system_chat::send(text);
            } else {
                crate::system_chat::edit_draft(|c| c.insert_text(text));
            }
            None
        }
        VoiceTarget::AppChat => {
            if auto_send {
                crate::app_chat::edit_draft(|c| c.insert_text(text));
                crate::app_chat::send_draft();
            } else {
                crate::app_chat::edit_draft(|c| c.insert_text(text));
            }
            None
        }
        VoiceTarget::StudioRefine { app_id, title } => {
            let outcome =
                crate::studio_app::store::refine_open_app_by_voice(&app_id, &title, text);
            if outcome.title != title {
                STATE.with(|s| {
                    let mut s = s.borrow_mut();
                    if let Some((active_id, active_title)) = s.active_studio.as_mut() {
                        if active_id == &app_id {
                            *active_title = outcome.title.clone();
                        }
                    }
                });
            }
            if crate::system_chat::is_turn_active() {
                if let Some(summary) = outcome.instant_summary {
                    return Some((format!("{summary} \u{2713}"), false));
                }
                return Some((
                    "Refinement already running \u{2014} tap View to check.".to_string(),
                    true,
                ));
            }
            let note = studio_refine_note_with_path(
                &app_id,
                &outcome.title,
                outcome.staged_rel.as_deref(),
            );
            crate::system_chat::send_with_note(text, &note);
            if let Some(summary) = outcome.instant_summary {
                return Some((format!("{summary} \u{00b7} AI refining\u{2026}"), false));
            }
            let preview: String = text.chars().take(48).collect();
            let ellipsis = if text.chars().count() > 48 { "\u{2026}" } else { "" };
            Some((
                format!("Sent to {}: \"{preview}{ellipsis}\"", outcome.title),
                false,
            ))
        }
        VoiceTarget::StudioIdea => {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.studio_inbox = Some((VoiceTarget::StudioIdea, text.to_string()));
                bump(&mut s);
            });
            None
        }
        VoiceTarget::StudioProjectRefine { project_id, title } => {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.studio_inbox = Some((
                    VoiceTarget::StudioProjectRefine { project_id, title },
                    text.to_string(),
                ));
                bump(&mut s);
            });
            None
        }
        VoiceTarget::StudioTemplateBuild {
            template_id,
            style_variant,
        } => {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.studio_inbox = Some((
                    VoiceTarget::StudioTemplateBuild {
                        template_id,
                        style_variant,
                    },
                    text.to_string(),
                ));
                bump(&mut s);
            });
            None
        }
    }
}

/// Process Makepad events on the UI thread (permissions, audio devices, timers,
/// background lifecycle, and worker completion). Returns `true` when visible
/// voice state changed and the shell should redraw.
pub fn handle_event(cx: &mut Cx, event: &Event) -> bool {
    let before = generation();
    let mut pending_deliveries: Vec<(VoiceTarget, bool, String)> = Vec::new();
    STATE.with(|s| {
        let mut s = s.borrow_mut();

        if let Event::AudioDevices(ev) = event {
            let default = ev.default_input().first().copied();
            if let Some(id) = default {
                s.default_input = Some(id);
            }
            let active_failed = match &s.phase {
                Phase::Recording { device, .. } => ev
                    .descs
                    .iter()
                    .any(|d| d.device_id == *device && d.has_failed),
                _ => false,
            };
            if active_failed {
                let prev = std::mem::replace(&mut s.phase, Phase::Idle);
                if let Phase::Recording {
                    target,
                    shared,
                    lease,
                    ..
                } = prev
                {
                    shared.cancel.store(true, Ordering::Release);
                    shared.stop.store(true, Ordering::Release);
                    stop_native_capture(cx);
                    drop(lease);
                    set_feedback(
                        &mut s,
                        target,
                        "Microphone capture stopped unexpectedly.",
                        true,
                    );
                }
            } else if matches!(s.phase, Phase::WaitingDevice { .. }) && s.default_input.is_some() {
                let prev = std::mem::replace(&mut s.phase, Phase::Idle);
                if let Phase::WaitingDevice {
                    session_id,
                    target,
                    lease,
                    ..
                } = prev
                {
                    begin_capture(cx, &mut s, session_id, target, lease);
                }
            }
        }

        if matches!(event, Event::Pause | Event::Shutdown)
            && matches!(
                s.phase,
                Phase::Recording { .. } | Phase::WaitingDevice { .. }
            )
        {
            let prev = std::mem::replace(&mut s.phase, Phase::Idle);
            match prev {
                Phase::Recording { shared, lease, .. } => {
                    shared.cancel.store(true, Ordering::Release);
                    shared.stop.store(true, Ordering::Release);
                    stop_native_capture(cx);
                    drop(lease);
                    bump(&mut s);
                }
                Phase::WaitingDevice { lease, .. } => {
                    stop_native_capture(cx);
                    drop(lease);
                    bump(&mut s);
                }
                _ => {}
            }
        }

        if let Event::PermissionResult(result) = event {
            let matches_req = matches!(
                &s.phase,
                Phase::CheckingPermission { request_id, .. }
                    if *request_id == result.request_id
                        && result.permission == Permission::AudioInput
            );
            if matches_req {
                let prev = std::mem::replace(&mut s.phase, Phase::Idle);
                if let Phase::CheckingPermission {
                    session_id,
                    target,
                    asked,
                    lease,
                    ..
                } = prev
                {
                    match result.status {
                        PermissionStatus::Granted => {
                            begin_capture(cx, &mut s, session_id, target, lease);
                        }
                        PermissionStatus::NotDetermined | PermissionStatus::DeniedCanRetry
                            if !asked =>
                        {
                            let request_id = cx.request_permission(Permission::AudioInput);
                            s.phase = Phase::CheckingPermission {
                                session_id,
                                target,
                                request_id,
                                asked: true,
                                lease,
                            };
                            bump(&mut s);
                        }
                        _ => {
                            drop(lease);
                            set_feedback(
                                &mut s,
                                target,
                                "Microphone permission denied. Enable it in Settings.",
                                true,
                            );
                        }
                    }
                }
            }
        }

        // Poll worker messages during Recording / Transcribing.
        let mut msgs = Vec::new();
        match &s.phase {
            Phase::Recording { rx, .. } | Phase::Transcribing { rx, .. } => loop {
                match rx.try_recv() {
                    Ok(msg) => msgs.push(msg),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        if !msgs.iter().any(|m| matches!(m, WorkerMsg::Finished { .. })) {
                            let target = match &s.phase {
                                Phase::Recording { target, .. }
                                | Phase::Transcribing { target, .. } => target.clone(),
                                _ => VoiceTarget::SystemChat,
                            };
                            msgs.push(WorkerMsg::Finished {
                                session_id: 0,
                                target,
                                auto_send: false,
                                result: Err("Voice transcription worker ended unexpectedly.".into()),
                            });
                        }
                        break;
                    }
                }
            },
            _ => {}
        }
        for msg in msgs {
            match msg {
                WorkerMsg::AutoStopped => {
                    let prev = std::mem::replace(&mut s.phase, Phase::Idle);
                    if let Phase::Recording {
                        session_id,
                        target,
                        rx,
                        lease,
                        ..
                    } = prev
                    {
                        stop_native_capture(cx);
                        drop(lease);
                        s.phase = Phase::Transcribing {
                            session_id,
                            target,
                            rx,
                        };
                        bump(&mut s);
                    } else {
                        s.phase = prev;
                    }
                }
                WorkerMsg::Finished {
                    session_id,
                    target,
                    auto_send,
                    result,
                } => {
                    let current_id = match &s.phase {
                        Phase::Recording { session_id, .. }
                        | Phase::Transcribing { session_id, .. } => Some(*session_id),
                        _ => None,
                    };
                    if session_id != 0 && current_id != Some(session_id) {
                        continue;
                    }
                    let prev = std::mem::replace(&mut s.phase, Phase::Idle);
                    if let Phase::Recording { lease, .. } = prev {
                        stop_native_capture(cx);
                        drop(lease);
                    }
                    match result {
                        Ok(transcript) => {
                            pending_deliveries.push((target, auto_send, transcript));
                            bump(&mut s);
                        }
                        Err(err) => {
                            set_feedback(&mut s, target, err, true);
                        }
                    }
                }
            }
        }

        // Timer updates: drive live waveform/duration redraws, device wait timeout,
        // and feedback auto-dismissal.
        if let Event::Timer(te) = event {
            if !s.timer.is_empty() && s.timer.is_timer(te).is_some() {
                match &s.phase {
                    Phase::WaitingDevice { started, .. }
                        if started.elapsed() >= WAIT_DEVICE_TIMEOUT =>
                    {
                        let prev = std::mem::replace(&mut s.phase, Phase::Idle);
                        if let Phase::WaitingDevice { target, lease, .. } = prev {
                            stop_native_capture(cx);
                            drop(lease);
                            set_feedback(
                                &mut s,
                                target,
                                "No microphone device available.",
                                true,
                            );
                        }
                    }
                    Phase::Recording { .. } | Phase::Transcribing { .. } => {
                        bump(&mut s);
                    }
                    Phase::Feedback {
                        is_error, since, ..
                    } => {
                        let ttl = if *is_error {
                            FEEDBACK_TTL
                        } else {
                            FEEDBACK_SENT_TTL
                        };
                        if since.elapsed() >= ttl {
                            s.phase = Phase::Idle;
                            bump(&mut s);
                        }
                    }
                    _ => {}
                }
            }
        }

        sync_timer(cx, &mut s);
    });
    for (target, auto_send, transcript) in pending_deliveries {
        if let Some((feedback, is_error)) = deliver_transcript(target.clone(), auto_send, transcript) {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                set_feedback(&mut s, target, feedback, is_error);
                sync_timer(cx, &mut s);
            });
        }
    }
    generation() != before
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_refine_prompt_and_note_carry_app_identity() {
        let target = VoiceTarget::StudioRefine {
            app_id: "dev.studio.hydrate".into(),
            title: "Hydrate".into(),
        };
        let prompt = asr_prompt(&target);
        assert!(prompt.contains("Hydrate"));
        assert!(prompt.contains("dev.studio.hydrate"));
        let note = studio_refine_note("dev.studio.hydrate", "Hydrate");
        assert!(note.contains("studio.inspect"));
        assert!(note.contains("95/100"));
        assert!(note.contains("dev.studio.hydrate"));
        let staged_note = studio_refine_note_with_path(
            "dev.studio.pulsewire-1719",
            "极客世界",
            Some("studio_projects/pulsewire-1719"),
        );
        assert!(staged_note.contains("studio_projects/pulsewire-1719/manifest.json"));
        assert!(staged_note.contains("hot-reload"));
        assert!(!staged_note.contains('\n'));
    }

    #[test]
    fn finished_message_before_channel_drop_is_not_overwritten_by_disconnect() {
        let (tx, rx) = mpsc::sync_channel(2);
        tx.send(WorkerMsg::Finished {
            session_id: 7,
            target: VoiceTarget::SystemChat,
            auto_send: false,
            result: Ok("Make the header taller".into()),
        })
        .unwrap();
        drop(tx);
        let mut msgs = Vec::new();
        loop {
            match rx.try_recv() {
                Ok(msg) => msgs.push(msg),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if !msgs.iter().any(|m| matches!(m, WorkerMsg::Finished { .. })) {
                        msgs.push(WorkerMsg::Finished {
                            session_id: 0,
                            target: VoiceTarget::SystemChat,
                            auto_send: false,
                            result: Err("disconnected".into()),
                        });
                    }
                    break;
                }
            }
        }
        assert_eq!(msgs.len(), 1);
        match &msgs[0] {
            WorkerMsg::Finished {
                session_id: 7,
                result: Ok(text),
                ..
            } => assert_eq!(text, "Make the header taller"),
            _ => panic!("expected preserved Finished message"),
        }
    }

    #[test]
    fn strip_note_removes_voice_refinement_and_agent_headers() {
        let voice = format!(
            "{}\n这界面太简单了，我要它长得精致一点。",
            studio_refine_note("dev.studio.hydrate", "Hydrate")
        );
        assert_eq!(
            crate::agents::strip_note(&voice),
            "这界面太简单了，我要它长得精致一点。"
        );

        let stacked = format!(
            "[OctoSense: apps with an agent: News [os.news]: off.]\n{}\nMake it more native",
            studio_refine_note("dev.studio.hydrate", "Hydrate")
        );
        assert_eq!(crate::agents::strip_note(&stacked), "Make it more native");
    }

    #[test]
    fn load_history_preserves_live_running_turn_before_persistence() {
        let mut model = crate::system_chat::model::ChatModel::new();
        model.start_turn("turn-live-1", "Make it colorful");
        let old_history = serde_json::json!([
            {"role": "user", "content": "Build Hydrate", "thread_id": "turn-old-0"},
            {"role": "assistant", "content": "Done.", "thread_id": "turn-old-0"}
        ]);
        model.load_history(&old_history);
        assert!(
            model.items.iter().any(|i| matches!(
                i,
                crate::system_chat::model::Item::Message {
                    role: crate::system_chat::model::Role::User,
                    text,
                    turn: Some(t),
                    ..
                } if text == "Make it colorful" && t == "turn-live-1"
            )),
            "pre-turn hydrate must keep the live turn prompt visible"
        );
    }

    #[test]
    fn tool_activity_labels_map_studio_steps() {
        assert_eq!(
            crate::system_chat::tool_activity_label("studio_inspect"),
            "Inspecting app\u{2026}"
        );
        assert_eq!(
            crate::system_chat::tool_activity_label("edit_file"),
            "Updating app\u{2026}"
        );
        assert_eq!(
            crate::system_chat::tool_activity_label("studio_install"),
            "Installing update\u{2026}"
        );
        assert_eq!(
            crate::system_chat::tool_activity_label("view_image"),
            "Reviewing visual UX\u{2026}"
        );
    }
}
