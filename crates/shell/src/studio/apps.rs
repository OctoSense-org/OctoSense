//! Developer app runner. Real visible Splash widgets, private app storage, and
//! Makepad's in-process instrument; no global widget-tree or remote server swap.
use super::{rgba, MAX_PNG};
use crate::dev_mode::{self, DevTag};
use makepad_widgets::makepad_platform::event::{
    ScrollEvent, TouchPoint, TouchState, TouchUpdateEvent,
};
use makepad_widgets::splash::SPLASH_PREFIX_LINES;
use makepad_widgets::widget_async::{
    contain_isolate_panic, gc_dead_splash_isolates, CxSplashVmExt, MAIN_SPLASH_VM_ID,
};
use makepad_widgets::{widget_tree::WidgetTree, *};
use serde_json::{json, Value};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    fs::File,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
        Arc, Mutex, OnceLock,
    },
    time::{Duration, Instant},
};

const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_REQUESTS: usize = 16;
const MAX_INSTANCES: usize = 4;
const MAX_RUNTIME_ERRORS: usize = 8;
static FOREGROUND: AtomicBool = AtomicBool::new(true);
static SHELL_UI_READY: AtomicBool = AtomicBool::new(false);

pub fn mark_shell_ui_ready() {
    SHELL_UI_READY.store(true, Ordering::Release);
}

pub fn is_ui_ready() -> bool {
    SHELL_UI_READY.load(Ordering::Acquire)
}

/// Constructed only by the host's admitted, immutable bundle staging path.
#[derive(Clone)]
pub struct OpenSpec {
    pub instance_id: String,
    /// Creator proposal (app id, request id). Never grants an installed identity.
    pub review: Option<(String, String)>,
    pub app_id: Option<String>,
    pub owner: String,
    pub dev_tag: DevTag,
    pub source: String,
    pub jail: PathBuf,
    pub persistent: bool,
    pub title: String,
    pub storage_quota: u64,
    pub instruction_budget: u64,
    pub memory_bytes: u64,
}
impl OpenSpec {
    fn limits(&self) -> IsolateLimits {
        IsolateLimits {
            storage_quota: self.storage_quota,
            instruction_budget: self.instruction_budget,
            memory_bytes: self.memory_bytes,
        }
    }
}
/// What a contained Studio isolate may use. The preview takes these from the
/// admitted bundle, and the VM check runs the same source under the same ones.
#[derive(Clone, Copy, Debug)]
pub struct IsolateLimits {
    pub storage_quota: u64,
    pub instruction_budget: u64,
    pub memory_bytes: u64,
}
/// A VM check that did not pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CheckError {
    /// The source failed. The text names `main.splash` lines for its author.
    Source(String),
    /// The check did not run, so the source was not judged.
    Unavailable(String),
}
pub enum Action {
    Ready,
    Input {
        widget_id: String,
        kind: String,
        text: Option<String>,
        delta_y: Option<f64>,
    },
    Inspect {
        output: File,
    },
    Close,
}
pub struct Request {
    pub id: String,
    pub preview_live: Option<Arc<AtomicBool>>,
    pub owner: String,
    pub dev_tag: DevTag,
    pub instance_id: String,
    pub action: Action,
    pub reply: Sender<Result<Value, String>>,
}
struct Pending {
    request: Request,
    started: Instant,
    cancelled: Arc<AtomicBool>,
}
struct PendingValidate {
    source: String,
    limits: IsolateLimits,
    reply: Sender<Result<(), CheckError>>,
    started: Instant,
    cancelled: Arc<AtomicBool>,
}
#[derive(Default)]
struct Queue {
    specs: HashMap<String, OpenSpec>,
    order: VecDeque<String>,
    launches: VecDeque<String>,
    closes: VecDeque<String>,
    requests: VecDeque<Pending>,
    validations: VecDeque<PendingValidate>,
    tokens: HashMap<String, Arc<AtomicBool>>,
    request_instances: HashMap<String, String>,
    failures: HashMap<String, (String, DevTag, String)>,
}
fn queue() -> &'static Mutex<Queue> {
    static QUEUE: OnceLock<Mutex<Queue>> = OnceLock::new();
    QUEUE.get_or_init(Default::default)
}
const GRANT_CACHE_TTL: Duration = Duration::from_secs(2);
/// Whether `owner` still holds a developer grant under `tag`. Developer mode
/// is asked once per grant per generation (and at most every two seconds),
/// so the UI thread rarely takes its lock.
fn granted(owner: &str, tag: &DevTag) -> bool {
    if tag.profile_id == crate::host_tools::studio_bundles::CREATOR_TAG_PROFILE {
        return true;
    }
    type Cache = (u64, Instant, HashMap<(String, String, u64), bool>);
    static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
    let generation = dev_mode::generation_relaxed();
    let key = (owner.to_owned(), tag.profile_id.clone(), tag.since);
    {
        let cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached, filled, answers)) = cache.as_ref() {
            if *cached == generation && filled.elapsed() < GRANT_CACHE_TTL {
                if let Some(answer) = answers.get(&key) {
                    return *answer;
                }
            }
        }
    }
    let identity: Option<Value> = serde_json::from_str(owner).ok();
    let app = identity
        .as_ref()
        .and_then(|v| v["app"].as_str())
        .unwrap_or(owner);
    let answer =
        dev_mode::tag_valid(tag) && dev_mode::grants_all(crate::host_tools::app_of_peer(app));
    let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    match cache.as_mut() {
        Some((cached, filled, answers))
            if *cached == generation && filled.elapsed() < GRANT_CACHE_TTL =>
        {
            answers.insert(key, answer);
        }
        _ => *cache = Some((generation, Instant::now(), HashMap::from([(key, answer)]))),
    }
    answer
}
/// Whether an instance of the installed app `app_id` is open or launching.
pub fn app_is_open(app_id: &str) -> bool {
    queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .specs
        .values()
        .any(|s| s.app_id.as_deref() == Some(app_id))
}
fn valid(p: &Pending) -> Result<(), String> {
    if !FOREGROUND.load(Ordering::Acquire) {
        return Err("not_foreground".into());
    }
    if p.cancelled.load(Ordering::Acquire) {
        return Err("studio_cancelled".into());
    }
    if p.request.preview_live.as_ref().is_some_and(|live| !live.load(Ordering::Acquire))
        || !granted(&p.request.owner, &p.request.dev_tag)
    {
        return Err("studio_grant_expired".into());
    }
    if p.started.elapsed() >= REQUEST_TIMEOUT {
        return Err("studio_timeout".into());
    }
    Ok(())
}
fn finish(p: Pending, result: Result<Value, String>) {
    let id = p.request.id.clone();
    let _ = p.request.reply.send(result);
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    release_request(&mut q, &id);
}
fn release_request(q: &mut Queue, id: &str) {
    q.tokens.remove(id);
    if let Some(instance) = q.request_instances.remove(id) {
        if q.closes.contains(&instance) {
            SignalToUI::set_ui_signal();
        }
    }
}
/// A close acknowledgement is a cleanup barrier for a caller reopening the app.
fn finish_after_cleanup(p: Pending, cleanup: impl FnOnce()) {
    cleanup();
    finish(p, Ok(json!({"closed":true})));
}
pub fn stage_open(spec: OpenSpec) -> Result<(), String> {
    if !FOREGROUND.load(Ordering::Acquire) {
        return Err("not_foreground".into());
    }
    if !granted(&spec.owner, &spec.dev_tag) {
        return Err("studio_grant_expired".into());
    }
    if spec.source.len() > 256 * 1024 || spec.source.trim().is_empty() {
        return Err("studio_source_size".into());
    }
    if spec.storage_quota > 1024 * 1024
        || spec.instruction_budget == 0
        || spec.instruction_budget > 5_000_000
        || spec.memory_bytes == 0
        || spec.memory_bytes > 16 * 1024 * 1024
    {
        return Err("studio_resource_limits".into());
    }
    // Initial script-app support deliberately has no external resource route.
    // This is also enforced by the isolate; this check makes refusal explicit.
    if spec.source.contains("{{assets}}") || spec.source.contains("http_resource(") {
        return Err("studio_bundle_assets_unsupported".into());
    }
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    admit(&mut q, spec)?;
    SignalToUI::set_ui_signal();
    Ok(())
}
fn admit(q: &mut Queue, spec: OpenSpec) -> Result<(), String> {
    if q.specs.len() >= MAX_INSTANCES || q.specs.contains_key(&spec.instance_id) {
        return Err("studio_busy".into());
    }
    if spec.app_id.as_ref().is_some_and(|id| {
        q.specs
            .values()
            .any(|open| open.app_id.as_ref() == Some(id))
    }) {
        return Err("studio_app_already_open".into());
    }
    q.launches.push_back(spec.instance_id.clone());
    q.order.push_back(spec.instance_id.clone());
    q.specs.insert(spec.instance_id.clone(), spec);
    Ok(())
}

/// Whether this owner already has an open disposable preview whose source
/// differs from `new_source`, meaning `studio.open` must reload it before
/// `studio.inspect` reflects the latest edits.
pub(crate) fn preview_needs_reload(owner: &str, tag: &DevTag, new_source: &str) -> bool {
    let q = queue().lock().unwrap_or_else(|e| e.into_inner());
    queue_preview_needs_reload(&q, owner, tag, new_source)
}

fn queue_preview_needs_reload(q: &Queue, owner: &str, tag: &DevTag, new_source: &str) -> bool {
    q.specs.iter().any(|(id, spec)| {
        !spec.persistent
            && spec.app_id.is_none()
            && spec.owner == owner
            && &spec.dev_tag == tag
            && !q.closes.contains(id)
            && spec.source != new_source
    })
}

fn reclaim_for_reopen(q: &mut Queue, owner: &str, tag: &DevTag) -> (Vec<String>, Vec<PathBuf>) {
    let mut targets: Vec<String> = q
        .specs
        .iter()
        .filter(|(_, spec)| {
            !spec.persistent
                && spec.app_id.is_none()
                && spec.owner == owner
                && &spec.dev_tag == tag
        })
        .map(|(id, _)| id.clone())
        .collect();
    // If earlier Studio turns left abandoned disposable Creator previews filling
    // all slots, reclaim the oldest idle ones so iterative builds never wedge on
    // `studio_busy`. Never touch persistent installed apps or active requests.
    if tag.profile_id == crate::host_tools::studio_bundles::CREATOR_TAG_PROFILE {
        let same_owner_count = targets.len();
        let remaining_after_same_owner = q.specs.len().saturating_sub(same_owner_count);
        if remaining_after_same_owner >= MAX_INSTANCES {
            let need = remaining_after_same_owner + 1 - MAX_INSTANCES;
            for id in &q.order {
                if targets.len() >= same_owner_count + need {
                    break;
                }
                if targets.contains(id) {
                    continue;
                }
                let Some(spec) = q.specs.get(id) else {
                    continue;
                };
                if !spec.persistent
                    && spec.app_id.is_none()
                    && spec.dev_tag.profile_id == crate::host_tools::studio_bundles::CREATOR_TAG_PROFILE
                    && !q.request_instances.values().any(|active| active == id)
                {
                    targets.push(id.clone());
                }
            }
        }
    }
    let mut waiting = Vec::new();
    let mut jails_to_remove = Vec::new();
    for id in targets {
        if q.launches.iter().any(|queued| queued == &id) {
            if let Some(spec) = q.specs.remove(&id) {
                jails_to_remove.push(spec.jail);
            }
            q.launches.retain(|queued| queued != &id);
            q.order.retain(|queued| queued != &id);
        } else {
            if !q.closes.iter().any(|closing| closing == &id) {
                q.closes.push_back(id.clone());
            }
            for (req_id, inst) in &q.request_instances {
                if inst == &id {
                    if let Some(token) = q.tokens.get(req_id) {
                        token.store(true, Ordering::Release);
                    }
                }
            }
            waiting.push(id);
        }
    }
    (waiting, jails_to_remove)
}

/// Close any prior disposable preview owned by the same Studio turn (and
/// reclaim the oldest idle disposable Creator preview if all slots are full)
/// so reopening after an edit replaces instead of stacking into `studio_busy`.
pub(crate) fn close_disposable_previews_for_reopen(owner: &str, tag: &DevTag) -> Vec<String> {
    let (waiting, jails) = {
        let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
        reclaim_for_reopen(&mut q, owner, tag)
    };
    for jail in jails {
        let _ = std::fs::remove_dir_all(jail);
    }
    if !waiting.is_empty() {
        SignalToUI::set_ui_signal();
    }
    waiting
}

/// Wait briefly for UI shutdown to release previously queued preview slots.
pub(crate) fn wait_closed(
    ids: &[String],
    timeout: Duration,
    stopped: impl Fn() -> bool,
) -> bool {
    if ids.is_empty() {
        return true;
    }
    let deadline = Instant::now() + timeout;
    loop {
        let all_gone = {
            let q = queue().lock().unwrap_or_else(|e| e.into_inner());
            ids.iter().all(|id| !q.specs.contains_key(id))
        };
        if all_gone {
            return true;
        }
        if stopped() || Instant::now() >= deadline {
            return false;
        }
        SignalToUI::set_ui_signal();
        std::thread::sleep(Duration::from_millis(15));
    }
}

/// Called by the host only after it has validated a proposal or its Review token.
/// A manual review has its own owner, distinct from the Assistant's turn.
pub(crate) fn bind_review(instance: &str, app_id: &str, request: &str) {
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(spec) = q.specs.get_mut(instance) {
        if !spec.persistent && spec.app_id.is_none()
            && spec.dev_tag.profile_id == crate::host_tools::studio_bundles::CREATOR_TAG_PROFILE
        {
            spec.review = Some((app_id.into(), request.into()));
        }
    }
}

fn finish_review(q: &mut Queue, app_id: &str, request: &str) {
    for (id, spec) in &q.specs {
        if spec.review.as_ref().is_some_and(|(a, r)| a == app_id && r == request)
            && !spec.persistent
            && !q.closes.contains(id)
        {
            q.closes.push_back(id.clone());
        }
    }
}

/// Run regular window shutdown on the UI thread. It owns the isolate, scratch
/// storage and slot until cleanup completes. Never evict an unrelated window.
pub(crate) fn close_reviews(app_id: &str, request: &str) {
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    finish_review(&mut q, app_id, request);
    drop(q);
    SignalToUI::set_ui_signal();
}

pub fn take_launches() -> Vec<String> {
    queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .launches
        .drain(..)
        .collect()
}
fn ready_closes(q: &mut Queue) -> Vec<String> {
    // A final snapshot can outlive the Assistant turn. Keep the review's
    // scratch folder alive until its last request releases it.
    let mut ready = Vec::new();
    q.closes.retain(|id| {
        if q.specs.get(id).is_some_and(|s| s.review.is_some())
            && q.request_instances.values().any(|active| active == id)
        {
            return true;
        }
        ready.push(id.clone());
        false
    });
    ready
}
pub fn take_closes() -> Vec<String> {
    ready_closes(&mut queue().lock().unwrap_or_else(|e| e.into_inner()))
}
pub fn launch_info(instance_id: &str) -> Option<(Option<String>, String)> {
    queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .specs
        .get(instance_id)
        .map(|s| (s.app_id.clone(), s.title.clone()))
}
pub fn submit(request: Request) -> Result<(), String> {
    if !FOREGROUND.load(Ordering::Acquire) {
        return Err("not_foreground".into());
    }
    if !granted(&request.owner, &request.dev_tag) {
        return Err("studio_grant_expired".into());
    }
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    if !q.specs.contains_key(&request.instance_id) {
        if let Some((owner, tag, message)) = q.failures.get(&request.instance_id) {
            if owner == &request.owner && tag == &request.dev_tag {
                return Err(message.clone());
            }
        }
        return Err("studio_instance_not_found".into());
    }
    let spec = &q.specs[&request.instance_id];
    if spec.owner != request.owner || spec.dev_tag != request.dev_tag {
        return Err("studio_instance_scope".into());
    }
    if q.closes.contains(&request.instance_id) {
        return Err("studio_closed".into());
    }
    if q.tokens.len() >= MAX_REQUESTS || q.tokens.contains_key(&request.id) {
        return Err("studio_busy".into());
    }
    let token = Arc::new(AtomicBool::new(false));
    q.tokens.insert(request.id.clone(), token.clone());
    q.request_instances
        .insert(request.id.clone(), request.instance_id.clone());
    q.requests.push_back(Pending {
        request,
        started: Instant::now(),
        cancelled: token,
    });
    SignalToUI::set_ui_signal();
    Ok(())
}
/// Roll back an open that never reached its caller. Cleanup does not require a
/// still-valid grant, but the original owner and generation must match.
pub fn abandon(instance_id: &str, owner: &str, tag: &DevTag) -> Result<(), String> {
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    let Some(spec) = q.specs.get(instance_id) else {
        return Ok(());
    };
    if spec.owner != owner || &spec.dev_tag != tag {
        return Err("studio_instance_scope".into());
    }
    if q.launches.iter().any(|id| id == instance_id) {
        let spec = q.specs.remove(instance_id).unwrap();
        q.launches.retain(|id| id != instance_id);
        q.order.retain(|id| id != instance_id);
        drop(q);
        if !spec.persistent {
            let _ = std::fs::remove_dir_all(&spec.jail);
        }
    } else {
        if !q.closes.iter().any(|id| id == instance_id) {
            q.closes.push_back(instance_id.into());
        }
        for (id, instance) in &q.request_instances {
            if instance == instance_id {
                if let Some(token) = q.tokens.get(id) {
                    token.store(true, Ordering::Release);
                }
            }
        }
    }
    SignalToUI::set_ui_signal();
    Ok(())
}
pub fn cancel(id: &str) {
    if let Some(token) = queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .tokens
        .get(id)
    {
        token.store(true, Ordering::Release);
    }
    SignalToUI::set_ui_signal();
}

/// Queue a VM check for the UI thread. The returned flag withdraws it: a
/// caller that stops waiting sets it, and the check is then never run.
pub fn submit_validate(
    source: String,
    limits: IsolateLimits,
    reply: Sender<Result<(), CheckError>>,
) -> Result<Arc<AtomicBool>, String> {
    if source.len() > 256 * 1024 || source.trim().is_empty() {
        return Err("studio_source_size".into());
    }
    // Like a preview request, a check needs the UI thread to be turning.
    if !FOREGROUND.load(Ordering::Acquire) {
        return Err("not_foreground".into());
    }
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    if q.validations.len() >= MAX_REQUESTS {
        return Err("studio_busy".into());
    }
    let cancelled = Arc::new(AtomicBool::new(false));
    q.validations.push_back(PendingValidate {
        source,
        limits,
        reply,
        started: Instant::now(),
        cancelled: cancelled.clone(),
    });
    drop(q);
    SignalToUI::set_ui_signal();
    Ok(cancelled)
}

/// The wrapper `Splash` puts in front of an app body before evaluating it
/// (`SPLASH_PREFIX` in Makepad's `widgets/src/splash.rs`, private there). The
/// VM check evaluates in an isolate the shell seats itself, so it repeats the
/// wrapper; `vm_check_agrees_with_the_runtime_validator` fails if they drift.
const BODY_PREFIX: &str =
    "use mod.prelude.widgets.*\nlet fs = mod.fs\nlet host = mod.host\nView{height:Fit, ";
/// The cap `Splash` puts on one evaluation of a body
/// (`SPLASH_EVAL_INSTRUCTION_LIMIT` there).
const BODY_EVAL_INSTRUCTIONS: usize = 200_000;
/// Lines the wrapper adds, and the columns it puts before the body's first line.
const BODY_PREFIX_SHAPE: (u32, u32) = {
    let bytes = BODY_PREFIX.as_bytes();
    let (mut i, mut lines, mut columns) = (0, 0, 0);
    while i < bytes.len() {
        if bytes[i] == b'\n' {
            lines += 1;
            columns = 0;
        } else {
            columns += 1;
        }
        i += 1;
    }
    (lines, columns)
};
const _: () = assert!(BODY_PREFIX_SHAPE.0 == SPLASH_PREFIX_LINES);

/// Makepad appends every name in scope to a failed lookup ("Did you mean: E(2.718)
/// or P(obj1820), ... (+702 more)"). A short list names a likely typo; a long one
/// is the whole prelude, so it is dropped.
fn without_scope_dump(message: &str) -> &str {
    let Some((head, suggestion)) = message.split_once(". Did you mean") else {
        return message;
    };
    let dumped = suggestion
        .rsplit_once("(+")
        .and_then(|(_, tail)| tail.strip_suffix(" more)"))
        .and_then(|n| n.parse::<u32>().ok())
        .is_some_and(|more| more > 8);
    if dumped {
        head
    } else {
        message
    }
}

/// One VM error as the app's author reads it: a 1-based `main.splash` line and
/// column, the message, and none of the interpreter's own source paths.
pub(crate) fn describe_error(record: &ScriptErrorRecord) -> String {
    let message = without_scope_dump(record.message.trim());
    let Some(loc) = &record.loc else {
        return format!("main.splash: {message}");
    };
    // A location is zero-based and counts the wrapper's lines, for a parse
    // error and a runtime error alike. The body's first line also starts
    // after the wrapper's last one.
    let (prefix_lines, prefix_columns) = BODY_PREFIX_SHAPE;
    let line = loc.line.saturating_sub(prefix_lines);
    let column = if loc.line <= prefix_lines {
        loc.col.saturating_sub(prefix_columns)
    } else {
        loc.col
    };
    format!("main.splash:{}:{}: {message}", line + 1, column + 1)
}

fn format_vm_errors(errors: &[ScriptErrorRecord], header: &str) -> String {
    let mut unique = Vec::new();
    for record in errors {
        let described = describe_error(record);
        if !unique.contains(&described) {
            unique.push(described);
            if unique.len() == 3 {
                break;
            }
        }
    }
    let joined = unique.join("; ");
    let mut out = format!("{header}: {joined}");
    if out.len() > 480 {
        let mut cut = 477;
        while !out.is_char_boundary(cut) {
            cut -= 1;
        }
        out.truncate(cut);
        out.push_str("...");
    }
    out
}

/// Seat a card as a contained Studio app: no network runtime, its own storage
/// jail and quota, device consent required, no host identity or prompts, an
/// empty policy and a heap cap. The preview and the VM check both use it, so
/// a source is checked under the limits it will run under.
fn seat_contained(cx: &mut Cx, card: &SplashRef, debug_name: &str, jail: &Path, limits: IsolateLimits) {
    if let Some(mut s) = card.borrow_mut() {
        s.set_allow_net(false);
        s.set_debug_name(debug_name);
    }
    card.set_sandbox_dir(cx, Some(jail.to_path_buf()));
    card.set_storage_quota(cx, Some(limits.storage_quota));
    // Fail closed on the device and carry no host identity, as a seated
    // contained app does (`glance_card::seat`).
    card.set_device_consent(cx, true);
    card.set_host_tag(cx, None);
    card.set_host_caps(cx, Vec::new());
    card.set_host_prompts(cx, false);
    // The admitted budget is a declaration since the ruling of 8 October
    // 2026; the jail, quota and memory cap are what is enforced.
    card.set_policy(cx, Some(Vec::new()), Some(limits.instruction_budget));
    card.set_memory_bytes(cx, Some(limits.memory_bytes as usize));
}

/// Evaluate `source` once in a disposable isolate and return what the VM
/// reported. `Err` means no isolate could be seated.
fn check_in_isolate(
    cx: &mut Cx,
    source: &str,
    jail: &Path,
    limits: IsolateLimits,
) -> Result<Vec<ScriptErrorRecord>, String> {
    // Makepad's own `validate_splash_body` makes an isolate nobody can seat:
    // it has no policy, consent requirement, quota or heap cap. A `Splash`
    // the shell seats itself gives the check the preview's boundaries, and
    // dropping it reclaims the isolate with its timers and its jail binding.
    let card = cx.with_vm(|vm| {
        let value = script_eval!(vm, { use mod.prelude.widgets.* Splash{} });
        WidgetRef::script_from_value(vm, value)
    });
    let splash = card.as_splash();
    seat_contained(cx, &splash, "studio/check/main.splash", jail, limits);
    // An empty root makes the isolate and gives it a view to be found by.
    splash.set_text(cx, "View{}");
    let vm_id = splash
        .borrow()
        .and_then(|s| cx.script_ref_vm_id(&s.view.source))
        .filter(|id| *id != MAIN_SPLASH_VM_ID);
    let Some(vm_id) = vm_id else {
        drop(splash);
        drop(card);
        gc_dead_splash_isolates(cx);
        return Err("no isolate for the check".into());
    };
    let code = format!("{BODY_PREFIX}{source}");
    let script_mod = ScriptMod {
        cargo_manifest_path: String::new(),
        module_path: format!("studio-check#{}", vm_id.0),
        // Named, and not through `line`: the location is shown to the author.
        file: "main.splash".to_string(),
        line: 0,
        column: 0,
        code: String::new(),
        values: vec![],
    };
    let mut records = vec![ScriptErrorRecord::plain(
        "the script crashed its isolate during the check".to_string(),
    )];
    contain_isolate_panic("studio check eval", || {
        records = cx.with_script_vm_id(vm_id, |vm| {
            // A body's first evaluation has no `ui` yet; the empty root gave
            // this isolate one.
            vm.set_injected_global(id!(ui), NIL.into());
            // Errors raised mid-evaluation go to the log unless captured.
            vm.bx.captured_errors = Some(Vec::new());
            let value = vm.with_instruction_limit(BODY_EVAL_INSTRUCTIONS, |vm| {
                vm.eval_with_append_source(script_mod, &code, NIL.into())
            });
            let mut records = vm.take_error_records();
            if records.is_empty() {
                if value.is_err() {
                    records.push(ScriptErrorRecord::plain(
                        "the script evaluated to an error".to_string(),
                    ));
                } else if value.as_object().is_none() {
                    records.push(ScriptErrorRecord::plain(
                        "the script has no root widget (for example View{...}) as its final expression"
                            .to_string(),
                    ));
                }
            }
            records
        });
    });
    drop(splash);
    drop(card);
    // Reclaim now: this stops timers the source started at top level.
    gc_dead_splash_isolates(cx);
    Ok(records)
}

/// Dry-run `source` in a disposable isolate seated like a preview's, so syntax
/// and top-level evaluation failures surface with exact `main.splash` lines
/// before the app is shown. The source's top-level code runs once, in its own
/// scratch storage.
pub fn validate_source(cx: &mut Cx, source: &str, limits: IsolateLimits) -> Result<(), CheckError> {
    crate::glance_card::ensure_vocabulary(cx);
    let jail = crate::host_tools::studio_bundles::check_scratch()
        .map_err(|e| CheckError::Unavailable(format!("no scratch storage for the VM check: {e}")))?;
    let records = check_in_isolate(cx, source, &jail, limits);
    let _ = std::fs::remove_dir_all(&jail);
    match records {
        Ok(records) if records.is_empty() => Ok(()),
        Ok(records) => Err(CheckError::Source(format_vm_errors(
            &records,
            "main.splash VM check failed",
        ))),
        Err(reason) => Err(CheckError::Unavailable(reason)),
    }
}
thread_local! {
    static ROOTS: RefCell<HashMap<String,WidgetRef>> = RefCell::new(HashMap::new());
    static CAPTURES: RefCell<Vec<Capture>> = const { RefCell::new(Vec::new()) };
}
struct Capture {
    pending: Pending,
    snapshot: Value,
    frozen: makepad_widgets::view::ViewTextureSnapshot,
    ticket: ReadbackTicket,
}

script_mod! {
    use mod.prelude.widgets.*
    mod.widgets.StudioApp = set_type_default() do #(StudioApp::register_widget(vm)) {
        width: Fill height: Fill flow: Overlay
        capture := CachedView {
            width: Fill height: Fill flow: Overlay
            card := Splash { width: Fill height: Fill }
        }
    }
}
#[derive(Script, ScriptHook, Widget)]
pub struct StudioApp {
    #[deref]
    view: View,
    #[rust]
    spec: Option<OpenSpec>,
    #[rust]
    started: bool,
    #[rust]
    draws: usize,
    #[rust]
    timer: Timer,
    #[rust]
    pending: Option<Pending>,
    #[rust]
    input_reply_pending: Option<(Pending, Vec<String>)>,
    #[rust]
    input_draw_pending: bool,
    #[rust]
    runtime_errors: VecDeque<String>,
}
pub fn create(vm: &mut ScriptVm, instance_id: &str) -> WidgetRef {
    let spec = queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .specs
        .get(instance_id)
        .cloned();
    let value = script_eval!(vm,{use mod.widgets.* StudioApp{}});
    let root = WidgetRef::script_from_value(vm, value);
    if let Some(mut app) = root.borrow_mut::<StudioApp>() {
        app.spec = spec;
    }
    ROOTS.with(|roots| roots.borrow_mut().insert(instance_id.into(), root.clone()));
    root
}
pub fn shutdown(cx: &mut Cx, instance_id: &str) {
    let root = ROOTS.with(|roots| roots.borrow_mut().remove(instance_id));
    if let Some(root) = root {
        if let Some(mut app) = root.borrow_mut::<StudioApp>() {
            app.stop(cx);
        }
    }
    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(spec) = q.specs.remove(instance_id) {
        // A preview that never got its widget (an expired launch) still has a
        // folder; a widget removes its own in `stop`.
        if !spec.persistent {
            let _ = std::fs::remove_dir_all(&spec.jail);
        }
    }
    q.launches.retain(|id| id != instance_id);
    q.order.retain(|id| id != instance_id);
    let mut rejected = Vec::new();
    let mut keep = VecDeque::new();
    for p in q.requests.drain(..) {
        if p.request.instance_id == instance_id {
            rejected.push(p)
        } else {
            keep.push_back(p)
        }
    }
    q.requests = keep;
    drop(q);
    for p in rejected {
        finish(p, Err("studio_closed".into()));
    }
    CAPTURES.with(|captures| {
        for c in captures
            .borrow()
            .iter()
            .filter(|c| c.pending.request.instance_id == instance_id)
        {
            c.pending.cancelled.store(true, Ordering::Release);
            cx.cancel_texture_readback(c.ticket);
        }
    });
}
/// Answer one queued VM check. A check its caller withdrew is not run, and
/// neither is one that waited too long or that Home left the foreground on:
/// those are answered as not judged, never as a failed source.
fn answer_validation(cx: &mut Cx, v: PendingValidate, background: bool) {
    if v.cancelled.load(Ordering::Acquire) {
        return;
    }
    let res = if background {
        Err(CheckError::Unavailable("not_foreground".into()))
    } else if v.started.elapsed() >= REQUEST_TIMEOUT {
        Err(CheckError::Unavailable("studio_timeout".into()))
    } else {
        validate_source(cx, &v.source, v.limits)
    };
    let _ = v.reply.send(res);
}
/// Called before shell event routes. Readback workers also keep this token.
pub fn tick(cx: &mut Cx, event: &Event) {
    match event {
        Event::Pause | Event::Background => FOREGROUND.store(false, Ordering::Release),
        Event::Resume | Event::Foreground => FOREGROUND.store(true, Ordering::Release),
        _ => {}
    }
    // Only these events change a queue or a grant's standing. Input and draw
    // events take neither the queue lock nor developer mode on the UI thread.
    if !matches!(
        event,
        Event::Signal
            | Event::Timer(_)
            | Event::Pause
            | Event::Background
            | Event::Resume
            | Event::Foreground
    ) {
        return;
    }
    let background = matches!(event, Event::Pause | Event::Background);
    if background {
        for token in queue()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .tokens
            .values()
        {
            token.store(true, Ordering::Release);
        }
    }
    // The grant checks run after the lock is released: developer mode has
    // its own lock, which an executor thread may hold while it waits for us.
    let grants: Vec<(String, String, DevTag)> = queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .specs
        .iter()
        .map(|(id, s)| (id.clone(), s.owner.clone(), s.dev_tag.clone()))
        .collect();
    for (id, owner, tag) in grants {
        if !granted(&owner, &tag) {
            shutdown(cx, &id);
        }
    }
    let mut expired_requests = Vec::new();
    let waiting: Vec<Pending> = queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .requests
        .drain(..)
        .collect();
    let mut keep = VecDeque::new();
    for p in waiting {
        if let Err(error) = valid(&p) {
            expired_requests.push((p, error));
        } else {
            keep.push_back(p);
        }
    }
    {
        // Requests submitted meanwhile queue behind the ones that waited.
        let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
        let newer: Vec<Pending> = q.requests.drain(..).collect();
        q.requests = keep;
        q.requests.extend(newer);
    }
    for (p, error) in expired_requests {
        finish(p, Err(error));
    }
    let validations: Vec<PendingValidate> = queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .validations
        .drain(..)
        .collect();
    for v in validations {
        answer_validation(cx, v, background);
    }
    CAPTURES.with(|captures| {
        for c in captures.borrow().iter() {
            if valid(&c.pending).is_err() {
                cx.cancel_texture_readback(c.ticket);
            }
        }
    });
}
impl StudioApp {
    fn stop(&mut self, cx: &mut Cx) {
        let card = self.view.splash(cx, ids!(card));
        super::release_isolate(cx, &card);
        card.set_text(cx, "");
        cx.stop_timer(self.timer);
        if let Some(p) = self.pending.take() {
            finish(p, Err("studio_closed".into()));
        }
        if let Some((p, _)) = self.input_reply_pending.take() {
            finish(p, Err("studio_closed".into()));
        }
        if let Some(spec) = self.spec.take() {
            if !spec.persistent {
                let _ = std::fs::remove_dir_all(&spec.jail);
            }
            let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
            q.specs.remove(&spec.instance_id);
            for (id, instance) in &q.request_instances {
                if instance == &spec.instance_id {
                    if let Some(token) = q.tokens.get(id) {
                        token.store(true, Ordering::Release);
                    }
                }
            }
            if !q.closes.contains(&spec.instance_id) {
                q.closes.push_back(spec.instance_id.clone());
            }
            let mut rejected = Vec::new();
            let mut keep = VecDeque::new();
            for p in q.requests.drain(..) {
                if p.request.instance_id == spec.instance_id {
                    rejected.push(p);
                } else {
                    keep.push_back(p);
                }
            }
            q.requests = keep;
            drop(q);
            for p in rejected {
                let error = queue()
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .failures
                    .get(&spec.instance_id)
                    .map(|(_, _, e)| e.clone())
                    .unwrap_or_else(|| "studio_closed".into());
                finish(p, Err(error));
            }
            SignalToUI::set_ui_signal();
        }
        self.view.visible = false;
        self.view.redraw(cx);
    }
    fn start(&mut self, cx: &mut Cx) -> Result<(), String> {
        let spec = self.spec.as_ref().ok_or("studio_instance_not_found")?;
        if !granted(&spec.owner, &spec.dev_tag) {
            return Err("studio_grant_expired".into());
        }
        if !spec.jail.is_dir() {
            return Err("studio_storage_missing".into());
        }
        crate::glance_card::ensure_vocabulary(cx);
        let card = self.view.splash(cx, ids!(card));
        let limits = spec.limits();
        seat_contained(
            cx,
            &card,
            &format!("studio/{}/main.splash", spec.instance_id),
            &spec.jail,
            limits,
        );
        card.set_text(cx, &spec.source);
        let mut children = 0;
        if let Some(s) = card.borrow() {
            s.children(&mut |_, _| children += 1);
        }
        if children == 0 {
            // The card keeps no errors from a body that failed. Evaluate it
            // again, in scratch storage, to say where it failed.
            if let Err(CheckError::Source(detail)) = validate_source(cx, &spec.source, limits) {
                return Err(format!("studio_eval_failed: {detail}"));
            }
            return Err(format!(
                "studio_eval_failed: {}/main.splash produced no root content; main.splash is Splash (declarations, then one root widget), not Swift, Kotlin or JavaScript: see the app-studio skill's reference.md",
                spec.instance_id
            ));
        }
        self.enable_runtime_error_capture(cx);
        self.timer = cx.start_interval(0.08);
        Ok(())
    }
    fn enable_runtime_error_capture(&self, cx: &mut Cx) {
        let card = self.view.splash(cx, ids!(card));
        let vm = card
            .borrow()
            .and_then(|s| cx.script_ref_vm_id(&s.view.source));
        if let Some(vm) = vm {
            cx.with_script_vm_id(vm, |vm| {
                if vm.bx.captured_errors.is_none() {
                    vm.bx.captured_errors = Some(Vec::new());
                }
            });
        }
    }
    fn drain_runtime_errors(&mut self, cx: &mut Cx) -> Vec<String> {
        let card = self.view.splash(cx, ids!(card));
        let vm = card
            .borrow()
            .and_then(|s| cx.script_ref_vm_id(&s.view.source));
        if let Some(vm) = vm {
            let errs = cx.with_script_vm_id(vm, |vm| {
                let e = vm.take_error_records();
                vm.bx.captured_errors = Some(Vec::new());
                e
            });
            return self.record_runtime_errors(errs);
        }
        Vec::new()
    }
    fn record_runtime_errors(&mut self, raw: Vec<ScriptErrorRecord>) -> Vec<String> {
        let mut added = Vec::new();
        for err in raw {
            let norm = describe_error(&err);
            if norm.is_empty() {
                continue;
            }
            if !added.contains(&norm) {
                added.push(norm.clone());
            }
            if self.runtime_errors.back().map(String::as_str) != Some(norm.as_str()) {
                if self.runtime_errors.len() >= MAX_RUNTIME_ERRORS {
                    self.runtime_errors.pop_front();
                }
                self.runtime_errors.push_back(norm);
            }
        }
        added
    }
    fn dispatch(&mut self, cx: &mut Cx, event: &Event) {
        let card = self.view.splash(cx, ids!(card));
        let vm = card
            .borrow()
            .and_then(|s| cx.script_ref_vm_id(&s.view.source));
        if let Some(vm) = vm {
            widget_async::with_isolate(cx, vm, |cx| {
                self.view.handle_event(cx, event, &mut Scope::empty())
            });
        }
    }
    fn snapshot_widgets(cx: &Cx, tree: &WidgetTree) -> Vec<Value> {
        let mut names: HashMap<String, usize> = HashMap::new();
        tree.snapshot(cx)
            .into_iter()
            .map(|w| {
                let occurrence = names.entry(w.id.clone()).or_default();
                let selector = format!("{}@{}", w.id, *occurrence);
                *occurrence += 1;
                // Splash.text() is source code, not painted UI text. Never
                // let source literals satisfy a functional visible-text check.
                let text = if w.widget_type == "Splash" {
                    None
                } else {
                    w.text
                };
                let value = if w.widget_type == "Splash" {
                    None
                } else {
                    w.value
                };
                json!({
            "id":w.id,"selector":selector,"type":w.widget_type,"rect":[w.x,w.y,w.width,w.height],
            "visible":w.visible,"enabled":w.enabled,"text":text,"value":value,
            "checked":w.checked,"selected":w.selected})
            })
            .collect()
    }
    fn instrument(&self, cx: &mut Cx) -> Value {
        let tree = WidgetTree::default();
        let card = self.view.widget(cx, ids!(card));
        tree.set_root_widget(card.clone());
        let widgets = Self::snapshot_widgets(cx, &tree);
        let mut geometry: Value =
            serde_json::from_str(&tree.geometry_json(cx)).unwrap_or(Value::Null);
        // The scroll views are View templates, so the Rust type alone cannot
        // tell intentional viewport clipping from a layout bug. Read the
        // inherited scroll_bars setting in the app's own VM without
        // evaluating any app code.
        let rows = tree.flat_tree(cx);
        let vm = card
            .borrow::<Splash>()
            .and_then(|s| cx.script_ref_vm_id(&s.view.source));
        // What the layout checks need to know about a container. It is found
        // again in the geometry by kind, name and rectangle: most containers
        // have no name, and geometry nodes carry no widget id.
        let mut containers: Vec<Container> = Vec::new();
        let mut control_candidates: Vec<(String, String, ScriptObject, [i64; 4])> = Vec::new();
        let mut control_colors: Vec<(String, String, [i64; 4], Option<String>, Option<String>)> =
            Vec::new();
        let mut zero_size_nodes: Vec<Value> = Vec::new();
        let script_color_argb = |vm: &ScriptVm, obj: ScriptObject, field: LiveId| -> Option<String> {
            let draw = vm.bx.heap.value(obj, field.into(), NoTrap).as_object()?;
            let c = vm.bx.heap.value(draw, id!(color).into(), NoTrap).as_color()?;
            let v = Vec4f::from_u32(c);
            let b = |f: f32| (f.clamp(0.0, 1.0) * 255.0).round() as u32;
            Some(format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                b(v.w),
                b(v.x),
                b(v.y),
                b(v.z)
            ))
        };
        // Containers the app declares with no width or no height: a closed
        // drawer. What is inside was put out of sight on purpose. A container
        // that asked for `Fill` or `Fit` and got nothing is a layout failure,
        // and what it hides is still reported.
        let shut: std::collections::HashSet<u64> = rows
            .iter()
            .filter(|row| {
                let widget = tree.widget(WidgetUid(row.uid));
                let walk = match row.ty.as_str() {
                    "View" => widget.borrow::<makepad_widgets::view::View>().map(|v| v.walk),
                    "GestureView" => widget
                        .borrow::<makepad_widgets::gesture_view::GestureView>()
                        .map(|v| v.walk),
                    _ => None,
                };
                walk.is_some_and(|walk| {
                    [walk.width, walk.height]
                        .iter()
                        .any(|size| matches!(size, Size::Fixed(v) if *v <= 0.0))
                })
            })
            .map(|row| row.uid)
            .collect();
        let in_shut_container = |uid: u64| {
            let mut at = tree.parent_of(WidgetUid(uid));
            for _ in 0..64 {
                let Some(parent) = at else {
                    return false;
                };
                if shut.contains(&parent.0) {
                    return true;
                }
                at = tree.parent_of(parent);
            }
            false
        };
        // Found again in the geometry the way containers are.
        let mut put_away: Vec<(String, String, [i64; 4])> = Vec::new();
        for row in &rows {
            if row.ty == "Splash" {
                continue;
            }
            let widget = tree.widget(WidgetUid(row.uid));
            let area = widget.area();
            if area.is_valid(cx) {
                let r = area.rect_union(cx, false);
                if in_shut_container(row.uid) {
                    put_away.push((
                        row.ty.clone(),
                        row.name.clone(),
                        [
                            r.pos.x.round() as i64,
                            r.pos.y.round() as i64,
                            r.size.x.round() as i64,
                            r.size.y.round() as i64,
                        ],
                    ));
                    continue;
                }
                // `View` is also SolidView, RoundedView and the scroll views;
                // a GestureView lays its children out the same way.
                let stacks = match row.ty.as_str() {
                    "View" => widget
                        .borrow::<makepad_widgets::view::View>()
                        .is_some_and(|v| matches!(v.layout.flow, Flow::Overlay)),
                    "GestureView" => widget
                        .borrow::<makepad_widgets::gesture_view::GestureView>()
                        .is_some_and(|v| matches!(v.layout.flow, Flow::Overlay)),
                    _ => false,
                };
                if matches!(row.ty.as_str(), "View" | "GestureView") {
                    containers.push(Container {
                        kind: row.ty.clone(),
                        name: row.name.clone(),
                        rect: [
                            r.pos.x.round() as i64,
                            r.pos.y.round() as i64,
                            r.size.x.round() as i64,
                            r.size.y.round() as i64,
                        ],
                        source: widget.script_source(),
                        overlay: stacks,
                        scroll_x: false,
                        scroll_y: false,
                    });
                }
                if (r.size.x <= 0.0 || r.size.y <= 0.0)
                    && (matches!(
                        row.ty.as_str(),
                        "Button" | "TextInput" | "GestureView" | "CheckBox"
                    ) || (row.ty == "Label" && !widget.text().trim().is_empty()))
                {
                    zero_size_nodes.push(json!({
                        "i": -1,
                        "parent": -1,
                        "id": row.name,
                        "kind": row.ty,
                        "x": r.pos.x.round() as i64,
                        "y": r.pos.y.round() as i64,
                        "w": r.size.x.round() as i64,
                        "h": r.size.y.round() as i64,
                        "cw": 0,
                        "ch": 0,
                        "text": widget.text().trim()
                    }));
                } else if r.size.x > 0.0
                    && r.size.y > 0.0
                    && matches!(row.ty.as_str(), "Button" | "TextInput")
                {
                    let source = widget.script_source();
                    if source != ScriptObject::ZERO {
                        let rect = [
                            r.pos.x.round() as i64,
                            r.pos.y.round() as i64,
                            r.size.x.round() as i64,
                            r.size.y.round() as i64,
                        ];
                        control_candidates.push((row.ty.clone(), row.name.clone(), source, rect));
                    }
                }
            }
        }
        if let Some(vm) = vm {
            widget_async::with_isolate(cx, vm, |cx| {
                cx.with_vm(|vm| {
                    for container in &mut containers {
                        if container.source == ScriptObject::ZERO {
                            continue;
                        }
                        let Some(bars) = vm
                            .bx
                            .heap
                            .value(container.source, id!(scroll_bars).into(), NoTrap)
                            .as_object()
                        else {
                            continue;
                        };
                        let shows = |axis: LiveId| {
                            vm.bx.heap.value(bars, axis.into(), NoTrap).as_bool() == Some(true)
                        };
                        container.scroll_x = shows(id!(show_scroll_x));
                        container.scroll_y = shows(id!(show_scroll_y));
                    }
                    for (ty, name, source, rect) in &control_candidates {
                        let fg = script_color_argb(vm, *source, id!(draw_text));
                        let bg = script_color_argb(vm, *source, id!(draw_bg));
                        if fg.is_some() || bg.is_some() {
                            control_colors.push((ty.clone(), name.clone(), *rect, fg, bg));
                        }
                    }
                })
            });
        }
        if let Some(nodes) = geometry["widgets"].as_array_mut() {
            let mut matched = vec![false; control_colors.len()];
            for node in nodes.iter_mut() {
                let (Some(kind), Some(id), Some(x), Some(y), Some(w), Some(h)) = (
                    node["kind"].as_str(),
                    node["id"].as_str(),
                    node["x"].as_i64(),
                    node["y"].as_i64(),
                    node["w"].as_i64(),
                    node["h"].as_i64(),
                ) else {
                    continue;
                };
                let rect = [x, y, w, h];
                // Two containers with one kind, name and rectangle are a
                // parent and the child that fills it. Marking both errs
                // toward not reporting text that is stacked or scrolled on
                // purpose.
                let mut flags = [("overlay", false), ("scroll_x", false), ("scroll_y", false)];
                for container in containers
                    .iter()
                    .filter(|c| c.kind == kind && c.name == id && c.rect == rect)
                {
                    flags[0].1 |= container.overlay;
                    flags[1].1 |= container.scroll_x;
                    flags[2].1 |= container.scroll_y;
                }
                let colors = control_colors
                    .iter()
                    .enumerate()
                    .find(|(idx, (ty, name, at, _, _))| {
                        !matched[*idx] && ty == kind && name == id && *at == rect
                    })
                    .map(|(idx, (_, _, _, fg, bg))| (idx, fg.clone(), bg.clone()));
                let put_away = put_away
                    .iter()
                    .any(|(ty, name, at)| ty == kind && name == id && *at == rect);
                for (flag, set) in flags.into_iter().chain([("put_away", put_away)]) {
                    if set {
                        node[flag] = json!(true);
                    }
                }
                if let Some((idx, fg, bg)) = colors {
                    matched[idx] = true;
                    for (key, color) in [("fg", fg), ("bg", bg)] {
                        if node.get(key).is_none() {
                            if let Some(color) = color {
                                node[key] = json!(color);
                            }
                        }
                    }
                }
            }
            nodes.extend(zero_size_nodes);
        }
        let mut checks = check_geometry(&geometry);
        if !self.runtime_errors.is_empty() {
            checks["runtime_errors"] = json!(self.runtime_errors);
        }
        // Put `checks` first so reading the prefix of snapshot_path sees layout
        // and contrast findings immediately within the model's read budget.
        json!({"checks":checks,"widgets":widgets,"geometry":geometry,"tree":tree.compact_dump(cx)})
    }
    fn target(&self, cx: &mut Cx, id: &str) -> Result<DVec2, String> {
        // Only the widget rows: the checks in `instrument` are not needed to
        // aim a tap, and this runs for every tap and scroll.
        let tree = WidgetTree::default();
        tree.set_root_widget(self.view.widget(cx, ids!(card)));
        let widgets = Self::snapshot_widgets(cx, &tree);
        let candidate = select_widget(&widgets, id)?;
        let r = candidate["rect"].as_array().ok_or("studio_widget_rect")?;
        let n = |i: usize| r[i].as_f64().unwrap_or(0.0);
        if n(2) <= 0.0 || n(3) <= 0.0 {
            return Err("studio_widget_not_drawn".into());
        }
        let abs = dvec2(n(0) + n(2) * 0.5, n(1) + n(3) * 0.5);
        Ok(abs)
    }
    fn redraw_after_input(&mut self, cx: &mut Cx) {
        // A redraw request only queues Draw; the old cache can still be clean.
        // Inspect must wait until the changed widget state has been recorded.
        self.input_draw_pending = true;
        self.view.redraw(cx);
    }
    fn enter_text(&mut self, cx: &mut Cx, id: &str, text: &str) -> Result<(), String> {
        use makepad_widgets::makepad_platform::ime::TextInputContentType;

        // A touch requests the system keyboard on the next draw. It can also
        // let the previous field clear focus before a delayed paste arrives.
        // Address the inspected field directly, without taking keyboard focus.
        let card = self.view.widget(cx, ids!(card));
        let vm = card
            .borrow::<Splash>()
            .and_then(|s| cx.script_ref_vm_id(&s.view.source))
            .ok_or("studio_closed")?;
        let tree = WidgetTree::default();
        tree.set_root_widget(card);
        let widgets = Self::snapshot_widgets(cx, &tree);
        let target = select_widget(&widgets, id)?;
        if target["type"] != "TextInput" {
            return Err("studio_input_not_editable".into());
        }
        // The snapshot has selectors but no widget handles. Resolve the
        // same name and clipped rectangle in this card only. Never guess
        // the order of repeated controls or fall back to a focused field.
        let mut fields = tree
            .flat_tree(cx)
            .into_iter()
            .filter(|row| row.name == target["id"] && row.ty == "TextInput")
            .map(|row| tree.widget(WidgetUid(row.uid)))
            .filter(|widget| {
                let area = widget.area();
                if !area.is_valid(cx) {
                    return false;
                }
                let r = area.clipped_rect(cx);
                let rect = [r.pos.x, r.pos.y, r.size.x, r.size.y].map(|v| v.round() as i64);
                target["rect"] == json!(rect)
            });
        let field = fields.next().ok_or("studio_widget_missing_or_ambiguous")?;
        if fields.next().is_some() {
            return Err("studio_widget_missing_or_ambiguous".into());
        }
        let mut input = field
            .borrow_mut::<TextInput>()
            .ok_or("studio_input_not_editable")?;
        // Match the contained TextInput event policy even for a native edit.
        let config = input.ime_config();
        if config.is_read_only
            || config.is_secure
            || input.is_composing()
            || matches!(
                config.content_type,
                TextInputContentType::Password
                    | TextInputContentType::NewPassword
                    | TextInputContentType::OneTimeCode
            )
        {
            return Err("studio_input_not_editable".into());
        }
        let current_len = input.text().len();
        if !text.is_empty() || current_len > 0 {
            // Replace the entire field contents (including clearing on "") while
            // keeping the native input filter, undo history and on_change handler.
            widget_async::with_isolate(cx, vm, |cx| {
                input.replace_range(cx, 0..current_len, text, UndoGroup::New)
            })
            .map_err(|_| "studio_input_text_rejected")?;
        }
        drop(input);
        self.redraw_after_input(cx);
        Ok(())
    }
    fn scroll(&mut self, cx: &mut Cx, id: &str, dy: f64) -> Result<(), String> {
        let abs = self.target(cx, id)?;
        let window_id = cx.windows.id_iter().next().ok_or("studio_no_window")?;
        self.dispatch(
            cx,
            &Event::Scroll(ScrollEvent {
                window_id,
                abs,
                scroll: dvec2(0., dy),
                modifiers: Default::default(),
                is_mouse: false,
                time: cx.seconds_since_app_start(),
                handled_x: Default::default(),
                handled_y: Default::default(),
                phase: Default::default(),
            }),
        );
        self.redraw_after_input(cx);
        Ok(())
    }
    fn tap(&mut self, cx: &mut Cx, id: &str) -> Result<(), String> {
        let abs = self.target(cx, id)?;
        let window_id = cx.windows.id_iter().next().ok_or("studio_no_window")?;
        // Same TouchUpdate hit/handler path as physical input, scoped to this
        // visible app. Keep synthetic pointer capture out of the live fingers.
        let fingers = std::mem::take(&mut cx.fingers);
        for (offset, state) in [(0.0, TouchState::Start), (0.03, TouchState::Stop)] {
            let time = cx.seconds_since_app_start() + offset;
            self.dispatch(
                cx,
                &Event::TouchUpdate(TouchUpdateEvent {
                    time,
                    window_id,
                    modifiers: Default::default(),
                    touches: vec![TouchPoint {
                        uid: 0x53545544,
                        state,
                        abs,
                        time,
                        rotation_angle: 0.0,
                        force: 1.0,
                        radius: dvec2(1., 1.),
                        handled: Default::default(),
                        sweep_lock: Default::default(),
                    }],
                }),
            );
        }
        cx.fingers = fingers;
        self.redraw_after_input(cx);
        Ok(())
    }
    fn pump(&mut self, cx: &mut Cx, event: &Event) {
        let Some(instance_id) = self.spec.as_ref().map(|s| s.instance_id.clone()) else {
            return;
        };
        let drained = self.drain_runtime_errors(cx);
        if let Some((p, mut errs)) = self.input_reply_pending.take() {
            for e in drained {
                if !errs.contains(&e) {
                    errs.push(e);
                }
            }
            if let Err(e) = valid(&p) {
                finish(p, Err(e));
            } else if matches!(event, Event::Signal | Event::Timer(_)) {
                // Top-level Signal/Timer only fires after cx.handle_script_tasks()
                // has finished running queued on_click/on_change callbacks.
                let reply = if errs.is_empty() {
                    json!({"ok":true})
                } else {
                    json!({"ok":true,"runtime_errors":errs})
                };
                finish(p, Ok(reply));
            } else {
                self.input_reply_pending = Some((p, errs));
                return;
            }
        }
        if self.pending.is_none() {
            let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
            if let Some(i) = q
                .requests
                .iter()
                .position(|p| p.request.instance_id == instance_id)
            {
                self.pending = q.requests.remove(i);
            }
        }
        let Some(p) = self.pending.take() else { return };
        if let Err(e) = valid(&p) {
            finish(p, Err(e));
            return;
        }
        if self.draws < 2 {
            self.pending = Some(p);
            self.view.redraw(cx);
            return;
        }
        match &p.request.action {
            Action::Ready => finish(p, Ok(json!({"instance_id":instance_id,"ready":true}))),
            Action::Input {
                widget_id,
                kind,
                text,
                delta_y,
            } => {
                let result = match kind.as_str() {
                    "tap" => self.tap(cx, widget_id),
                    "text" => match text {
                        Some(text) if text.len() <= 4096 => self.enter_text(cx, widget_id, text),
                        _ => Err("studio_input_text".into()),
                    },
                    "scroll" => match delta_y {
                        Some(dy) if dy.is_finite() && dy.abs() <= 2000.0 => {
                            self.scroll(cx, widget_id, *dy)
                        }
                        _ => Err("studio_input_scroll".into()),
                    },
                    _ => Err("studio_input_kind".into()),
                };
                match result {
                    Ok(()) => {
                        // Wait for the next top-level Signal/Timer after
                        // cx.handle_script_tasks() executes queued handlers so
                        // runtime_errors from on_click/on_change are returned.
                        let sync_errs = self.drain_runtime_errors(cx);
                        self.input_reply_pending = Some((p, sync_errs));
                        SignalToUI::set_ui_signal();
                    }
                    Err(e) => finish(p, Err(e)),
                }
            }
            Action::Inspect { .. } => {
                if self.input_draw_pending {
                    // Keep the original request/deadline. The UI remains free
                    // to draw; valid() above cancels a stalled/background app.
                    self.pending = Some(p);
                    self.view.redraw(cx);
                    return;
                }
                let snapshot = self.instrument(cx);
                if snapshot.to_string().len() > 1024 * 1024 {
                    finish(p, Err("studio_snapshot_too_large".into()));
                    return;
                }
                let frozen = self
                    .view
                    .view(cx, ids!(capture))
                    .borrow_mut()
                    .and_then(|mut view| view.take_texture_snapshot(cx));
                if let Some(frozen) = frozen {
                    match frozen
                        .texture()
                        .read_back(cx, ReadbackRequest { next_render: false })
                    {
                        Ok(ticket) => CAPTURES.with(|c| {
                            c.borrow_mut().push(Capture {
                                pending: p,
                                snapshot,
                                frozen,
                                ticket,
                            })
                        }),
                        Err(e) => finish(p, Err(format!("studio_readback: {e}"))),
                    }
                    self.view.redraw(cx);
                } else {
                    self.pending = Some(p);
                    self.view.redraw(cx);
                }
            }
            Action::Close => {
                finish_after_cleanup(p, || self.stop(cx));
            }
        }
    }
}
impl Widget for StudioApp {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _scope: &mut Scope) {
        if !self.started {
            self.started = true;
            if let Err(e) = self.start(cx) {
                let id = self
                    .spec
                    .as_ref()
                    .map(|s| s.instance_id.clone())
                    .unwrap_or_default();
                error!("studio app {id}: {e}");
                if let Some(spec) = self.spec.as_ref() {
                    let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
                    if q.failures.len() >= MAX_REQUESTS {
                        if let Some(old) = q.failures.keys().next().cloned() {
                            q.failures.remove(&old);
                        }
                    }
                    q.failures
                        .insert(id, (spec.owner.clone(), spec.dev_tag.clone(), e));
                }
                self.stop(cx);
                return;
            }
        }
        if self.spec.is_none() {
            return;
        }
        super::refuse_host_requests(cx, &self.view.splash(cx, ids!(card)));
        self.dispatch(cx, event);
        self.pump(cx, event);
    }
    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let card = self.view.splash(cx, ids!(card));
        let vm = card
            .borrow()
            .and_then(|s| cx.script_ref_vm_id(&s.view.source));
        let result = if let Some(vm) = vm {
            widget_async::with_isolate(cx, vm, |cx| self.view.draw_walk(cx, scope, walk))
        } else {
            self.view.draw_walk(cx, scope, walk)
        };
        if result.is_done() {
            self.draws += 1;
            self.input_draw_pending = false;
        }
        result
    }
}
fn select_widget<'a>(widgets: &'a [Value], id: &str) -> Result<&'a Value, String> {
    let mut matches = widgets.iter().filter(|w| {
        (w["id"].as_str() == Some(id) || w["selector"].as_str() == Some(id))
            && w["visible"] == true
            && w["enabled"] == true
    });
    let first = matches.next().ok_or("studio_widget_missing_or_ambiguous")?;
    if matches.next().is_some() {
        return Err("studio_widget_missing_or_ambiguous".into());
    }
    Ok(first)
}
mod contrast;
#[cfg(test)]
mod eval_suite;

/// Pure measured checks on Makepad's actual ink/clip rectangles; no model score.
/// A `View` or `GestureView` as the layout checks see it.
struct Container {
    kind: String,
    name: String,
    rect: [i64; 4],
    source: ScriptObject,
    overlay: bool,
    scroll_x: bool,
    scroll_y: bool,
}

/// Says where a finding is: most widgets in a generated app have no name, so
/// the id alone is `-`. The index lets a reader attach the widget's text.
fn located(mut finding: Value, node: &Value) -> Value {
    match node["i"].as_i64().filter(|&i| i >= 0) {
        Some(i) => finding["i"] = json!(i),
        // A widget drawn with no size has no geometry node to look up.
        None => {
            if let Some(text) = node["text"].as_str().filter(|s| !s.is_empty()) {
                finding["text"] = json!(text.chars().take(40).collect::<String>());
            }
        }
    }
    for key in ["x", "y"] {
        if node[key].is_number() {
            finding[key] = node[key].clone();
        }
    }
    finding
}

fn check_geometry(geometry: &Value) -> Value {
    let mut findings = Vec::new();
    if geometry["widgets"]
        .as_array()
        .is_none_or(|nodes| nodes.is_empty())
    {
        findings.push(json!({"code":"empty_app","severity":"error"}));
    }
    if let Some(nodes) = geometry["widgets"].as_array() {
        let by_index: HashMap<i64, &Value> = nodes
            .iter()
            .filter_map(|node| node["i"].as_i64().filter(|&i| i >= 0).map(|i| (i, node)))
            .collect();
        let mut by_parent: HashMap<i64, Vec<&Value>> = HashMap::new();
        for node in nodes {
            // Inside a container the app declares with no size.
            if node["put_away"] == true {
                continue;
            }
            let n = |key: &str| node[key].as_f64().unwrap_or(0.0);
            let kind = node["kind"].as_str().unwrap_or("");
            let is_text_or_interactive = matches!(kind, "Button" | "TextInput" | "GestureView" | "CheckBox")
                || kind.contains("Button")
                || kind.contains("TextInput")
                || kind.contains("GestureView")
                || (kind.contains("Label")
                    && node["text"].as_str().is_some_and(|s| !s.trim().is_empty()));
            if is_text_or_interactive && (n("w") <= 0. || n("h") <= 0.) {
                findings.push(located(
                    json!({
                        "code":"zero_size_widget","severity":"error",
                        "id":node["id"],"kind":kind,
                        "w":n("w").round() as i64,"h":n("h").round() as i64
                    }),
                    node,
                ));
                continue;
            }
            if (kind.contains("Label") || kind.contains("TextInput") || kind.contains("Button"))
                && node["text"].as_str().is_some_and(|s| !s.is_empty())
                && (n("cw") + 1. < n("w") || n("ch") + 1. < n("h"))
                && !scroll_explains_clip(node, &by_index)
            {
                findings.push(located(
                    json!({
                        "code":"text_clipped","severity":"error",
                        "id":node["id"],"kind":kind,
                        "w":n("w").round() as i64,"h":n("h").round() as i64,
                        "cw":n("cw").round() as i64,"ch":n("ch").round() as i64
                    }),
                    node,
                ));
            }
            if (kind.contains("Button")
                || kind.contains("TextInput")
                || kind.contains("GestureView"))
                && (n("w") < 44. || n("h") < 44.)
            {
                findings.push(located(
                    json!({
                        "code":"small_tap_target","severity":"warning",
                        "id":node["id"],"kind":kind,
                        "w":n("w").round() as i64,"h":n("h").round() as i64
                    }),
                    node,
                ));
            }
            if (kind.contains("Label") || kind.contains("Button") || kind.contains("TextInput"))
                && node.get("cx").and_then(Value::as_f64).is_some()
                && node.get("cy").and_then(Value::as_f64).is_some()
                && n("cw") > 0.
                && n("ch") > 0.
            {
                if let Some(parent) = node["parent"].as_i64().filter(|&p| p >= 0) {
                    if !by_index
                        .get(&parent)
                        .is_some_and(|p| p["overlay"] == true)
                    {
                        by_parent.entry(parent).or_default().push(node);
                    }
                }
            }
        }
        // Text and controls that share a parent and cover each other. The
        // rectangles are read once and swept top to bottom, so a long list
        // costs one pass and not one comparison for every pair.
        let mut overlaps = 0usize;
        let mut parent_ids: Vec<i64> = by_parent.keys().copied().collect();
        parent_ids.sort_unstable();
        'outer: for parent in parent_ids {
            let mut siblings: Vec<(usize, [f64; 4], &Value)> = by_parent[&parent]
                .iter()
                .enumerate()
                .map(|(order, node)| {
                    let n = |key: &str| node[key].as_f64().unwrap_or(0.0);
                    (order, [n("cx"), n("cy"), n("cx") + n("cw"), n("cy") + n("ch")], *node)
                })
                .collect();
            siblings.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]).then(a.0.cmp(&b.0)));
            for i in 0..siblings.len() {
                let (a_order, a, _) = siblings[i];
                for &(b_order, b, _) in &siblings[i + 1..] {
                    // Sorted by top edge: nothing later starts higher.
                    if a[3] - b[1] < 4.0 {
                        break;
                    }
                    let ow = a[2].min(b[2]) - a[0].max(b[0]);
                    let oh = a[3].min(b[3]) - a[1].max(b[1]);
                    if ow >= 4.0 && oh >= 4.0 {
                        // Name the pair in the order the app declares them.
                        let (first, second) = if a_order < b_order {
                            (by_parent[&parent][a_order], by_parent[&parent][b_order])
                        } else {
                            (by_parent[&parent][b_order], by_parent[&parent][a_order])
                        };
                        let mut finding = located(
                            json!({
                                "code":"sibling_overlap","severity":"warning",
                                "id":first["id"],"other_id":second["id"],
                                "overlap_w":ow.round() as i64,"overlap_h":oh.round() as i64
                            }),
                            first,
                        );
                        if let Some(i) = second["i"].as_i64().filter(|&i| i >= 0) {
                            finding["other_i"] = json!(i);
                        }
                        findings.push(finding);
                        overlaps += 1;
                        if overlaps >= 8 {
                            break 'outer;
                        }
                    }
                }
            }
        }
    }
    json!({"pass":!findings.iter().any(|f|f["severity"]=="error"),"findings":findings,"instrument":"makepad_widget_tree"})
}
/// Whether everything a widget lost to clipping was lost to a scroll view's
/// viewport, on the axis that view scrolls.
fn scroll_explains_clip(node: &Value, by_index: &HashMap<i64, &Value>) -> bool {
    const AXES: [(&str, &str, &str, &str, &str); 2] = [
        ("scroll_x", "x", "w", "cx", "cw"),
        ("scroll_y", "y", "h", "cy", "ch"),
    ];
    let n = |key: &str| node[key].as_f64().unwrap_or(0.0);
    // Scrolled out of view altogether, the clipped rectangle is empty on both
    // axes whichever one moved it out.
    let gone = n("cw") <= 0.0 || n("ch") <= 0.0;
    let cut = [n("cw") + 1.0 < n("w"), n("ch") + 1.0 < n("h")];
    let mut explained = [false, false];
    let mut at = node["parent"].as_i64();
    for _ in 0..64 {
        let Some(parent) = at.and_then(|i| by_index.get(&i).copied()) else {
            break;
        };
        for (axis, (flag, pos, size, clip_pos, clip_size)) in AXES.into_iter().enumerate() {
            if parent[flag] != true {
                continue;
            }
            let start = parent[clip_pos].as_f64().unwrap_or(0.0);
            let end = start + parent[clip_size].as_f64().unwrap_or(0.0);
            let seen_start = n(pos).max(start);
            let seen = ((n(pos) + n(size)).min(end) - seen_start).max(0.0);
            if seen == 0.0 {
                if gone {
                    return true;
                }
            } else if (seen - n(clip_size)).abs() <= 1.0 && (seen_start - n(clip_pos)).abs() <= 1.0
            {
                explained[axis] = true;
            }
        }
        at = parent["parent"].as_i64();
    }
    !gone && (0..2).all(|axis| !cut[axis] || explained[axis])
}
pub fn readback(cx: &mut Cx, result: TextureReadback) -> Option<TextureReadback> {
    let capture = CAPTURES.with(|all| {
        let mut all = all.borrow_mut();
        all.iter()
            .position(|c| c.ticket == result.ticket)
            .map(|i| all.remove(i))
    });
    let Some(capture) = capture else {
        return Some(result);
    };
    let bytes = match valid(&capture.pending).and_then(|_| rgba(&result, false)) {
        Ok(bytes) => bytes,
        Err(e) => {
            finish(capture.pending, Err(e));
            return None;
        }
    };
    let reply = capture.pending.request.reply.clone();
    let id = capture.pending.request.id.clone();
    // `frozen` pins the exact app framebuffer until readback completion above.
    drop(capture.frozen);
    let task=cx.task_pool().submit(Lane::Heavy,move||{
        let mut p=capture.pending;
        let mut snapshot = capture.snapshot;
        let outcome=(||{
            valid(&p)?;
            contrast::inspect(&mut snapshot, result.width, result.height, &bytes);
            let png=Cx::encode_rgba_as_png(result.width as u32,result.height as u32,&bytes).map_err(|e|format!("studio_png: {e:?}"))?;
            if png.len()>MAX_PNG{return Err("studio_png_too_large".into());}
            valid(&p)?;
            let Action::Inspect{output}=&mut p.request.action else{return Err("studio_capture_kind".into());};
            output.write_all(&png).and_then(|_|output.flush()).map_err(|e|e.to_string())?;
            valid(&p)?;
            Ok(json!({"instance_id":p.request.instance_id,"width":result.width,"height":result.height,"settled":false,"snapshot":snapshot}))
        })();finish(p,outcome);
    });
    match task {
        Ok(task) => task.detach(),
        Err(e) => {
            let _ = reply.send(Err(format!("studio_worker: {e}")));
            let mut q = queue().lock().unwrap_or_else(|e| e.into_inner());
            release_request(&mut q, &id);
        }
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    fn review_spec(id: &str, app: &str, request: &str) -> OpenSpec {
        OpenSpec {
            instance_id: id.into(),
            review: Some((app.into(), request.into())),
            app_id: None,
            owner: "system".into(),
            dev_tag: DevTag {
                profile_id: crate::host_tools::studio_bundles::CREATOR_TAG_PROFILE.into(),
                since: 0,
            },
            source: String::new(),
            jail: PathBuf::new(),
            persistent: false,
            title: "test".into(),
            storage_quota: 0,
            instruction_budget: 5_000_000,
            memory_bytes: 16 * 1024 * 1024,
        }
    }

    #[test]
    fn review_cleanup_waits_for_active_requests_and_skips_saved_or_installed_apps() {
        let mut q = Queue::default();
        let mut saved = review_spec("saved", "planner", "review");
        saved.review = None;
        let mut installed = review_spec("home", "planner", "review");
        installed.persistent = true;
        installed.app_id = Some("planner".into());
        for spec in [saved, installed, review_spec("active", "planner", "review")] {
            admit(&mut q, spec).unwrap();
        }
        q.request_instances.insert("input".into(), "active".into());
        finish_review(&mut q, "planner", "review");
        assert!(ready_closes(&mut q).is_empty());
        release_request(&mut q, "input");
        assert_eq!(ready_closes(&mut q), ["active"]);
        assert!(ready_closes(&mut q).is_empty());
    }

    #[test]
    fn resolved_reviews_make_room_for_install_without_evicting_other_work() {
        let mut q = Queue::default();
        let mut installed = review_spec("home", "planner", "review");
        installed.review = None;
        installed.persistent = true;
        installed.app_id = Some("planner".into());
        for spec in [
            review_spec("auto", "planner", "review"),
            review_spec("manual", "planner", "review"),
            review_spec("another", "planner", "newer"),
            review_spec("other", "notes", "review"),
        ] {
            admit(&mut q, spec).unwrap();
        }
        q.launches.clear();
        assert_eq!(admit(&mut q, installed.clone()).unwrap_err(), "studio_busy");
        finish_review(&mut q, "planner", "review");
        finish_review(&mut q, "planner", "review");
        let mut closes = ready_closes(&mut q);
        closes.sort();
        assert_eq!(closes, ["auto", "manual"]);
        // Slots stay occupied until the UI thread finishes closing.
        assert_eq!(admit(&mut q, installed.clone()).unwrap_err(), "studio_busy");
        for id in closes {
            q.specs.remove(&id);
        }
        admit(&mut q, installed).unwrap();
        assert!(q.specs.contains_key("other") && q.specs.contains_key("another"));
    }

    #[test]
    fn reopen_replaces_same_turn_preview_and_reclaims_oldest_idle_creator_slot() {
        let mut q = Queue::default();
        let mut installed = review_spec("installed-app", "notes", "r0");
        installed.persistent = true;
        installed.app_id = Some("dev.studio.notes".into());
        installed.review = None;

        let mut old1 = review_spec("old-1", "a", "r1");
        old1.owner = "creator-preview-turn-1".into();
        let mut old2 = review_spec("old-2", "b", "r2");
        old2.owner = "creator-preview-turn-2".into();
        let mut cur = review_spec("cur-1", "c", "r3");
        cur.owner = "creator-preview-turn-3".into();
        cur.source = "View{Label{text: \"v1\"}}".into();

        for spec in [installed.clone(), old1, old2, cur.clone()] {
            admit(&mut q, spec).unwrap();
        }
        q.launches.clear();

        // Reload hint fires only when the checked source differs from the open preview.
        assert!(!queue_preview_needs_reload(&q, "creator-preview-turn-3", &cur.dev_tag, &cur.source));
        assert!(queue_preview_needs_reload(
            &q,
            "creator-preview-turn-3",
            &cur.dev_tag,
            "View{Label{text: \"v2\"}}"
        ));

        // Reopening within turn-3 closes only turn-3's prior preview.
        let (waiting, _) = reclaim_for_reopen(&mut q, "creator-preview-turn-3", &cur.dev_tag);
        assert_eq!(waiting, ["cur-1"]);
        assert!(q.closes.contains(&"cur-1".to_string()));
        q.specs.remove("cur-1");
        q.order.retain(|id| id != "cur-1");
        q.closes.retain(|id| id != "cur-1");

        // Now fill turn-3 back to MAX_INSTANCES and open a brand-new turn-4:
        // oldest idle Creator preview ("old-1") should be reclaimed without touching installed-app.
        let mut cur2 = review_spec("cur-2", "c", "r3");
        cur2.owner = "creator-preview-turn-3".into();
        admit(&mut q, cur2).unwrap();
        q.launches.clear();
        let (waiting2, _) = reclaim_for_reopen(&mut q, "creator-preview-turn-4", &cur.dev_tag);
        assert_eq!(waiting2, ["old-1"]);
        assert!(!q.closes.contains(&"installed-app".to_string()));
    }

    #[test]
    fn resolved_review_before_first_draw_releases_launch_and_scratch() {
        let id = format!("queued-review-{}", uuid::Uuid::new_v4());
        let jail = std::env::temp_dir().join(&id);
        std::fs::create_dir(&jail).unwrap();
        let mut spec = review_spec(&id, "planner", &id);
        spec.review = None;
        spec.jail = jail.clone();
        {
            let mut q = queue().lock().unwrap();
            q.specs.insert(id.clone(), spec);
            q.launches.push_back(id.clone());
        }
        bind_review(&id, "planner", &id);
        close_reviews("planner", &id);
        {
            let mut q = queue().lock().unwrap();
            assert!(q.closes.contains(&id));
            q.closes.retain(|pending| pending != &id);
        }
        let mut cx = Cx::new(Box::new(|_, _| {}));
        shutdown(&mut cx, &id);
        assert!(launch_info(&id).is_none());
        assert!(!queue().lock().unwrap().launches.contains(&id));
        assert!(!jail.exists());
    }

    /// Records the actual StudioApp widget through its cached-view draw path.
    /// This catches incompatible View flags and stack imbalance; GPU pixels
    /// remain the separate device acceptance test.
    #[test]
    fn studio_widget_records_a_cached_frame_without_background_or_stack_conflicts() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let root = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            super::script_mod(vm);
            let value = script_eval!(vm,{use mod.widgets.* StudioApp{}});
            WidgetRef::script_from_value(vm, value)
        });
        root.splash(&mut cx, ids!(card))
            .set_text(&mut cx, "Label{text: \"Studio render regression\"}");
        let cache = root.view(&mut cx, ids!(capture));
        assert!(cache.borrow().unwrap().texture_caching);
        assert!(!cache.borrow().unwrap().show_bg);
        record_frame(&mut cx, &root);
    }
    #[test]
    fn preview_text_edits_visible_fields_without_requesting_keyboard_focus() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let root = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            super::script_mod(vm);
            let value = script_eval!(vm,{use mod.widgets.* StudioApp{}});
            WidgetRef::script_from_value(vm, value)
        });
        root.splash(&mut cx, ids!(card)).set_text(&mut cx, r#"
            View{width: Fill height: Fill flow: Down
                expense := TextInput{width: Fill height: 48}
                amount := TextInput{width: Fill height: 48 is_numeric_only: true}
                category := TextInput{width: Fill height: 48}
                submitButton := Button{width: Fill height: 48 text: "Add"}
                View{visible: false hidden := TextInput{width: Fill height: 48}}
                locked := TextInput{width: Fill height: 48 is_read_only: true}
                secret := TextInput{width: Fill height: 48 is_password: true}
                code := TextInput{width: Fill height: 48 content_type: TextInputContentType.OneTimeCode}
                View{width: Fill height: 48 row := TextInput{width: Fill height: 40}}
                View{width: Fill height: 48 row := TextInput{width: Fill height: 40}}
                View{width: Fill height: 650}
                below := TextInput{width: Fill height: 48}
            }
        "#);
        record_frame(&mut cx, &root);
        record_frame(&mut cx, &root);
        let spec = review_spec("expense-preview", "expenses", "review");
        let mut app = root.borrow_mut::<StudioApp>().unwrap();
        app.spec = Some(spec.clone());
        let mut enter = |widget: &str, text: &str| {
            let (tx, rx) = std::sync::mpsc::channel();
            app.pending = Some(Pending {
                request: Request {
                    id: uuid::Uuid::new_v4().to_string(),
                    preview_live: Some(Arc::new(AtomicBool::new(true))),
                    instance_id: spec.instance_id.clone(),
                    owner: spec.owner.clone(),
                    dev_tag: spec.dev_tag.clone(),
                    action: Action::Input {
                        widget_id: widget.into(),
                        kind: "text".into(),
                        text: Some(text.into()),
                        delta_y: None,
                    },
                    reply: tx,
                },
                started: Instant::now(),
                cancelled: Arc::new(AtomicBool::new(false)),
            });
            let actions = cx.capture_actions(|cx| app.pump(cx, &Event::Signal));
            assert!(
                cx.next_key_focus().is_empty(),
                "{widget} requested keyboard focus"
            );
            if app.input_reply_pending.is_some() {
                app.pump(&mut cx, &Event::Signal);
            }
            rx.try_recv().unwrap().map(|_| actions)
        };
        for (id, text) in [
            ("expense@0", "Coffee"),
            ("amount", "5.10"),
            ("category", "Food"),
        ] {
            let actions = enter(id, text).unwrap();
            assert!(actions.iter().any(|action| matches!(
                action.as_widget_action().cast(),
                TextInputAction::Changed(value) if value == text
            )));
        }
        assert!(enter("amount", "invalid").is_err());
        assert!(enter("submitButton@0", "invalid").is_err());
        for id in ["hidden", "below", "locked", "secret", "code", "row"] {
            assert!(enter(id, "invalid").is_err(), "{id}");
        }
        enter("row@1", "second").unwrap();
        assert!(app.input_draw_pending);
        drop(app);
        record_frame(&mut cx, &root);
        let snapshot = root.borrow::<StudioApp>().unwrap().instrument(&mut cx);
        let rows = snapshot["widgets"].as_array().unwrap();
        for (id, text) in [
            ("expense", "Coffee"),
            ("amount", "5.10"),
            ("category", "Food"),
        ] {
            assert_eq!(select_widget(rows, id).unwrap()["value"], text);
        }
        assert!(select_widget(rows, "submitButton@0").is_ok());
        assert_eq!(select_widget(rows, "row@0").unwrap()["value"], "");
        assert_eq!(select_widget(rows, "row@1").unwrap()["value"], "second");
        assert!(!cx.hosted_ime_state().visible);
    }
    #[test]
    fn input_redraw_cannot_reuse_the_previous_completed_frame() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let root = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            super::script_mod(vm);
            let value = script_eval!(vm,{use mod.widgets.* StudioApp{}});
            WidgetRef::script_from_value(vm, value)
        });
        root.splash(&mut cx, ids!(card))
            .set_text(&mut cx, "Label{text: \"Before input\"}");
        record_frame(&mut cx, &root);
        let previous_draws = root.borrow::<StudioApp>().unwrap().draws;
        {
            let mut app = root.borrow_mut::<StudioApp>().unwrap();
            // Tap, scroll and text all use this invalidation. A queued
            // redraw is not a frame.
            app.redraw_after_input(&mut cx);
            assert!(app.input_draw_pending);
            assert_eq!(app.draws, previous_draws);
            app.redraw_after_input(&mut cx);
            assert!(app.input_draw_pending);
        }
        record_frame(&mut cx, &root);
        let app = root.borrow::<StudioApp>().unwrap();
        assert!(app.draws > previous_draws);
        assert!(!app.input_draw_pending);
        // GPU completion is still checked separately by take_texture_snapshot;
        // this CPU test does not claim the recorded frame has been painted.
    }
    #[test]
    fn close_acknowledgement_is_sent_only_after_cleanup() {
        let (tx, rx) = std::sync::mpsc::channel();
        let pending = Pending {
            request: Request {
                id: format!("close-order-{}", uuid::Uuid::new_v4()),
                preview_live: None,
                instance_id: "test-instance".into(),
                owner: "system".into(),
                dev_tag: DevTag {
                    profile_id: "test-only".into(),
                    since: 0,
                },
                action: Action::Close,
                reply: tx,
            },
            started: Instant::now(),
            cancelled: Arc::new(AtomicBool::new(false)),
        };
        let mut disposed = false;
        finish_after_cleanup(pending, || {
            assert!(matches!(
                rx.try_recv(),
                Err(std::sync::mpsc::TryRecvError::Empty)
            ));
            disposed = true;
        });
        assert!(disposed);
        assert_eq!(rx.try_recv().unwrap().unwrap(), json!({"closed":true}));
    }
    #[test]
    fn shrinking_scrolled_list_requests_one_corrective_draw() {
        // The list draws its children before it can measure their new size.
        // Removing the last item must bring the first one back without a tap.
        for (template, flow) in [("ScrollYView", "Down"), ("ScrollXView", "Right")] {
            let mut cx = Cx::new(Box::new(|_, _| {}));
            let root = cx.with_vm(|vm| {
                makepad_widgets::script_mod(vm);
                let value = script_eval!(vm, {use mod.prelude.widgets.* View{
                    card := Splash{width: Fill height: Fill}
                }});
                WidgetRef::script_from_value(vm, value)
            });
            let source = format!(
                "View{{width: Fill height: Fill
                    list := {template}{{width: 100 height: 100 flow: {flow}
                        first := View{{width: 100 height: 100}}
                        last := View{{width: 100 height: 100}}
                    }}
                }}"
            );
            root.splash(&cx, ids!(card)).set_text(&mut cx, &source);
            record_frame(&mut cx, &root);
            let list = root.view(&cx, ids!(list));
            list.set_scroll_pos(&mut cx, dvec2(100., 100.));
            record_frame(&mut cx, &root);
            assert_ne!(list.scroll_pos(), dvec2(0., 0.));
            let first = root.widget(&cx, ids!(first));
            let visible = |cx: &Cx| {
                let size = first.area().clipped_rect(cx).size;
                size.x > 0. && size.y > 0.
            };
            assert!(!visible(&cx));
            root.widget(&cx, ids!(last)).set_visible(&mut cx, false);
            cx.new_draw_event = DrawEvent::default();
            record_frame(&mut cx, &root);
            assert_eq!(list.scroll_pos(), dvec2(0., 0.));
            let owner = first.area().draw_list_id().unwrap();
            assert!(cx.new_draw_event.draw_lists.contains(&owner), "{template}");
            cx.new_draw_event = DrawEvent::default();
            record_frame(&mut cx, &root);
            assert!(visible(&cx));
            assert!(!cx.new_draw_event.will_redraw(), "redraw loop on {template}");
        }
    }

    fn record_frame(cx: &mut Cx, root: &WidgetRef) {
        let pass = DrawPass::new(cx);
        pass.set_size(cx, dvec2(390., 600.));
        let mut list = DrawList2d::new(cx);
        let event = DrawEvent::default();
        let mut draw = CxDraw::new(cx, &event);
        let mut cx = Cx2d::new(&mut draw);
        cx.begin_pass(&pass, Some(1.));
        list.begin_always(&mut cx);
        cx.begin_root_turtle(dvec2(390., 600.), Layout::flow_overlay());
        let mark = cx.unwind_mark();
        root.draw_walk_all(&mut cx, &mut Scope::empty(), Walk::fixed(390., 600.));
        assert!(cx.unwind_mark().is_balanced_with(&mark));
        cx.end_pass_sized_turtle();
        list.end(&mut cx);
        cx.end_pass(&pass);
    }
    #[test]
    fn production_shutdown_parks_the_vm_reclaims_scratch_and_allows_next_app_draw() {
        use makepad_app_module::{
            AppModule, InstanceHandles, InstanceScope, ModuleWindows, ReplySink, Viewport,
        };
        let instance = format!("shutdown-test-{}", uuid::Uuid::new_v4());
        let jail = std::env::temp_dir().join(&instance);
        std::fs::create_dir(&jail).unwrap();
        let spec = OpenSpec {
            instance_id: instance.clone(),
            review: None,
            app_id: None,
            owner: "system".into(),
            dev_tag: DevTag {
                profile_id: "test-only".into(),
                since: 0,
            },
            source: String::new(),
            jail: jail.clone(),
            persistent: false,
            title: "test".into(),
            storage_quota: 0,
            instruction_budget: 5_000_000,
            memory_bytes: 16 * 1024 * 1024,
        };
        // No grant is minted: the test seats an internal spec solely to exercise
        // the production factory/shutdown boundary and disposal of its jail.
        queue().lock().unwrap().specs.insert(instance.clone(), spec);
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let storage = cx.storage(&instance);
        let parts = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            let module = &super::super::module::STUDIO_MODULE;
            module.register(vm);
            let open = module
                .open_schema()
                .validate(&json!({"instance_id":instance}).to_string(), &[])
                .unwrap();
            module.create(
                vm,
                open,
                InstanceHandles {
                    scope: InstanceScope::new(1, 1),
                    storage,
                    viewport: Viewport {
                        size: dvec2(390., 600.),
                    },
                    replies: ReplySink::pair().0,
                    windows: ModuleWindows::new(false),
                },
            )
        });
        let card = parts.root.splash(&mut cx, ids!(card));
        card.set_sandbox_dir(&mut cx, Some(jail.clone()));
        card.set_text(&mut cx, "Label{text: \"Before shutdown\"}");
        record_frame(&mut cx, &parts.root);
        let shutdown = parts.shutdown;
        // Invoke the actual FnOnce while Cx's VM is taken, exactly the boundary
        // that used to panic. No ModuleHost catch can turn a panic into success.
        cx.with_vm(|vm| shutdown(vm));
        assert!(!jail.exists());
        assert!(!ROOTS.with(|roots| roots.borrow().contains_key(&instance)));
        assert!(!queue().lock().unwrap().specs.contains_key(&instance));
        assert!(parts.root.borrow::<StudioApp>().unwrap().spec.is_none());
        let next = cx.with_vm(|vm| {
            let value = script_eval!(vm,{use mod.widgets.* StudioApp{}});
            WidgetRef::script_from_value(vm, value)
        });
        next.splash(&mut cx, ids!(card))
            .set_text(&mut cx, "Label{text: \"After shutdown\"}");
        record_frame(&mut cx, &next);
        queue().lock().unwrap().closes.retain(|id| id != &instance);
    }
    #[test]
    fn scoped_selectors_refuse_ambiguous_hidden_and_disabled_targets() {
        let rows = vec![
            json!({"id":"complete","selector":"complete@0","visible":true,"enabled":true}),
            json!({"id":"complete","selector":"complete@1","visible":true,"enabled":true}),
            json!({"id":"delete","selector":"delete@0","visible":false,"enabled":true}),
            json!({"id":"blocked","selector":"blocked@0","visible":true,"enabled":false}),
        ];
        assert!(select_widget(&rows, "complete").is_err());
        assert_eq!(select_widget(&rows, "complete@1").unwrap(), &rows[1]);
        assert!(select_widget(&rows, "delete@0").is_err());
        assert!(select_widget(&rows, "blocked@0").is_err());
        assert!(select_widget(&rows, "outside_instance").is_err());
    }
    #[test]
    fn missing_geometry_never_passes_inspection() {
        assert_eq!(check_geometry(&json!({"widgets":[]}))["pass"], false);
    }
    #[test]
    fn scroll_viewport_clipping_is_distinct_from_a_short_row_or_horizontal_overflow() {
        let mut report = json!({"widgets":[
            {"i":0,"parent":-1,"id":"list","kind":"View","scroll_y":true,"cy":0,"ch":100},
            {"i":1,"parent":0,"id":"row","kind":"Label","text":"task","y":90,"w":100,"h":20,"cy":90,"cw":100,"ch":10}]});
        assert_eq!(check_geometry(&report)["pass"], true);
        report["widgets"][1]["ch"] = json!(5);
        assert_eq!(check_geometry(&report)["pass"], false);
        report["widgets"][1]["ch"] = json!(10);
        report["widgets"][1]["cw"] = json!(50);
        assert_eq!(check_geometry(&report)["pass"], false);
    }
    #[test]
    fn instrument_checks_report_real_clipping_and_small_controls() {
        let report = check_geometry(&json!({"widgets":[
            {"id":"title","kind":"Label","text":"Tasks","w":100,"h":20,"cw":40,"ch":20},
            {"id":"add","kind":"Button","w":30,"h":30,"cw":30,"ch":30}]}));
        assert_eq!(report["pass"], false);
        assert_eq!(report["findings"].as_array().unwrap().len(), 2);
    }
    #[test]
    fn empty_or_complete_text_is_not_clipped() {
        assert_eq!(
            check_geometry(
                &json!({"widgets":[{"id":"title","kind":"Label","text":"Tasks","w":100,"h":20,"cw":100,"ch":20}]})
            )["pass"],
            true
        );
    }

    fn test_limits() -> IsolateLimits {
        IsolateLimits {
            storage_quota: 1024 * 1024,
            instruction_budget: 5_000_000,
            memory_bytes: 16 * 1024 * 1024,
        }
    }

    fn vm_check_cx() -> Cx {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
        });
        cx
    }

    fn source_error(cx: &mut Cx, source: &str) -> String {
        match validate_source(cx, source, test_limits()) {
            Err(CheckError::Source(text)) => text,
            other => panic!("expected a source error, got {other:?} for:\n{source}"),
        }
    }

    const TEMPLATES: [(&str, &str); 6] = [
        ("starter", include_str!("../host_tools/studio_skill/template/main.splash")),
        ("auraflow", include_str!("../studio_app/bundles/auraflow.splash")),
        ("parislumiere", include_str!("../studio_app/bundles/parislumiere.splash")),
        ("pulsewire", include_str!("../studio_app/bundles/pulsewire.splash")),
        ("skypulse", include_str!("../studio_app/bundles/skypulse.splash")),
        ("wanderatlas", include_str!("../studio_app/bundles/wanderatlas.splash")),
    ];

    #[test]
    fn vm_check_accepts_studio_templates_and_reports_errors_without_rust_paths() {
        let mut cx = vm_check_cx();
        for (name, src) in TEMPLATES {
            validate_source(&mut cx, src, test_limits())
                .unwrap_or_else(|e| panic!("template {name} failed the VM check: {e:?}"));
        }
        let err = source_error(
            &mut cx,
            "let a = 1\nlet b = missing_ident + a\nView{Label{text: \"hi\"}}",
        );
        assert!(err.starts_with("main.splash VM check failed: main.splash:2:"), "{err}");
        assert!(err.contains("missing_ident not found"), "{err}");
        assert!(!err.contains(".rs"), "must not leak the interpreter's paths: {err}");
        // The whole prelude is not a suggestion.
        assert!(!err.contains("Did you mean"), "{err}");
    }

    #[test]
    fn vm_check_reports_parse_and_runtime_errors_on_their_own_lines() {
        let mut cx = vm_check_cx();
        let root = "View{Label{text: \"hi\"}}";
        // Parse errors: the parser counts from one, a runtime location from
        // zero. Both must name the line the author wrote.
        for (line, source) in [
            (1, format!("let x = if a else b\n{root}")),
            (2, format!("let a = 1\nlet 5 = 3\n{root}")),
            (3, format!("let a = 1\nlet b = 2\nlet c = [1, 2)\n{root}")),
            (4, format!("let a = 1\nlet b = 2\nlet c = 3\nlet d = if a else b\n{root}")),
            (6, format!("let a = 1\nlet b = 2\nlet c = 3\nlet d = 4\nlet e = 5\nfn f(x: ){{ x }}\n{root}")),
        ] {
            let err = source_error(&mut cx, &source);
            assert!(
                err.starts_with(&format!("main.splash VM check failed: main.splash:{line}:")),
                "parse error on line {line} reported as: {err}"
            );
        }
        // Runtime errors, on the first line and on a later one.
        let err = source_error(&mut cx, &format!("let x = 1 + * 2\n{root}"));
        assert!(err.starts_with("main.splash VM check failed: main.splash:1:"), "{err}");
        let err = source_error(&mut cx, &format!("let a = 1\nlet b = 2\nlet c = nope + a\n{root}"));
        assert!(err.starts_with("main.splash VM check failed: main.splash:3:"), "{err}");
        // A column on the first line is the author's, not the wrapper's.
        let first_line = "let x = if a else b";
        let err = source_error(&mut cx, &format!("{first_line}\n{root}"));
        let column: usize = err
            .strip_prefix("main.splash VM check failed: main.splash:1:")
            .and_then(|rest| rest.split(':').next())
            .and_then(|c| c.parse().ok())
            .unwrap_or_else(|| panic!("no column in: {err}"));
        assert!((1..=first_line.len() + 1).contains(&column), "{err}");
    }

    /// The check repeats Makepad's private body wrapper. If the wrapper there
    /// changes, sources stop agreeing with the runtime's own validator here.
    #[test]
    fn vm_check_agrees_with_the_runtime_validator() {
        use makepad_widgets::splash::validate_splash_body;
        let mut cx = vm_check_cx();
        for (name, src) in TEMPLATES {
            assert_eq!(
                validate_splash_body(&mut cx, src, false),
                Vec::<String>::new(),
                "{name}"
            );
            assert_eq!(validate_source(&mut cx, src, test_limits()), Ok(()), "{name}");
        }
        // `fs` and `host` come from the wrapper.
        let stores = "fs.write(\"probe.txt\", \"x\")\nlet back = fs.read(\"probe.txt\")\nlet h = host\nView{Label{text: back}}";
        assert_eq!(validate_splash_body(&mut cx, stores, false), Vec::<String>::new());
        assert_eq!(validate_source(&mut cx, stores, test_limits()), Ok(()));
        // A runtime error sits on the same line for both. The runtime's text
        // counts the wrapper's lines from zero.
        for (line, source) in [
            (1u32, "let b = nope + 1\nView{Label{text: \"hi\"}}"),
            (3, "let a = 1\nlet b = 2\nlet c = nope + a\nView{Label{text: \"hi\"}}"),
        ] {
            let theirs = validate_splash_body(&mut cx, source, false);
            let raw: u32 = theirs
                .first()
                .and_then(|e| e.strip_prefix("splash:validating:"))
                .and_then(|rest| rest.split(':').next())
                .and_then(|l| l.parse().ok())
                .unwrap_or_else(|| panic!("unexpected runtime validator text: {theirs:?}"));
            assert_eq!(raw - SPLASH_PREFIX_LINES + 1, line, "{theirs:?}");
            let ours = source_error(&mut cx, source);
            assert!(
                ours.starts_with(&format!("main.splash VM check failed: main.splash:{line}:")),
                "{ours}"
            );
        }
    }

    #[test]
    fn vm_check_runs_under_the_preview_limits() {
        use makepad_widgets::splash_policy;
        let mut cx = vm_check_cx();
        // What the preview and the check both seat: a policy with no grants,
        // so the runtime refuses the device and the person's data, and reads
        // files only inside the jail.
        let jail = std::env::temp_dir().join(format!("octo-seat-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&jail).unwrap();
        let card = cx.with_vm(|vm| {
            let value = script_eval!(vm, { use mod.prelude.widgets.* Splash{} });
            WidgetRef::script_from_value(vm, value)
        });
        let splash = card.as_splash();
        seat_contained(&mut cx, &splash, "studio/test/main.splash", &jail, test_limits());
        splash.set_text(&mut cx, "View{}");
        let heap = splash.isolate_heap_key(&mut cx).expect("a seated isolate");
        assert!(splash_policy::is_enforced(heap));
        assert!(splash_policy::service_allowed(heap, "location.get").is_err());
        assert!(splash_policy::service_allowed(heap, "profile.read").is_err());
        assert!(splash_policy::service_allowed(heap, "agent.notify").is_err());
        // A path a widget is told to read resolves inside the jail or not at all.
        let jail_real = jail.canonicalize().unwrap();
        for path in ["/etc/hosts", "../outside.txt"] {
            if let Some(resolved) = splash_policy::local_path_for_heap(heap, path) {
                let resolved = std::path::PathBuf::from(resolved);
                assert!(
                    resolved.starts_with(&jail) || resolved.starts_with(&jail_real),
                    "{path} resolved outside the jail: {resolved:?}"
                );
            }
        }
        drop(splash);
        drop(card);
        gc_dead_splash_isolates(&mut cx);
        let _ = std::fs::remove_dir_all(&jail);

        // The check's own isolate has the heap cap: the same source passes
        // under a roomy limit and fails under the one a bundle is admitted with.
        let hog = "let s = \"0123456789abcdef\"\nfor i in 0..20 { s = s + s }\nView{Label{text: \"hi\"}}";
        let roomy = IsolateLimits { memory_bytes: 64 * 1024 * 1024, ..test_limits() };
        assert_eq!(validate_source(&mut cx, hog, roomy), Ok(()));
        let err = source_error(&mut cx, hog);
        assert!(err.contains("main.splash:2:") && err.contains("heap allocation limit"), "{err}");

        // A body's first evaluation has no `ui`; the check must not offer one.
        let err = source_error(&mut cx, "ui.lbl.set_text(\"x\")\nView{lbl := Label{text: \"hi\"}}");
        assert!(err.contains("main.splash:1:"), "{err}");

        // What top-level code stores goes to scratch storage that is gone afterwards.
        let stores = "fs.write(\"probe.txt\", \"x\")\nView{Label{text: \"hi\"}}";
        assert_eq!(validate_source(&mut cx, stores, test_limits()), Ok(()));
        let checks = crate::octosense::paths::private_dir("studio").unwrap().join("checks");
        let left: Vec<_> = std::fs::read_dir(&checks)
            .map(|entries| entries.flatten().map(|e| e.path()).collect())
            .unwrap_or_default();
        assert!(
            left.iter().all(|dir| !dir.join("probe.txt").exists()),
            "the check left its storage behind: {left:?}"
        );
    }

    #[test]
    fn queued_vm_checks_are_answered_without_running_what_nobody_waits_for() {
        let mut cx = vm_check_cx();
        let entry = |source: &str| {
            let (reply, answer) = std::sync::mpsc::channel();
            let cancelled = Arc::new(AtomicBool::new(false));
            let pending = PendingValidate {
                source: source.into(),
                limits: test_limits(),
                reply,
                started: Instant::now(),
                cancelled: cancelled.clone(),
            };
            (pending, answer, cancelled)
        };
        let bad = "let b = nope + 1\nView{Label{text: \"hi\"}}";

        // In front: the source is judged.
        let (pending, answer, _) = entry(bad);
        answer_validation(&mut cx, pending, false);
        assert!(matches!(answer.try_recv(), Ok(Err(CheckError::Source(_)))));

        // Withdrawn by a caller that stopped waiting: nothing runs, nothing is sent.
        let (pending, answer, cancelled) = entry(bad);
        cancelled.store(true, Ordering::Release);
        answer_validation(&mut cx, pending, false);
        assert!(matches!(
            answer.try_recv(),
            Err(std::sync::mpsc::TryRecvError::Disconnected)
        ));

        // Home left the foreground, or the entry waited too long: not judged.
        let (pending, answer, _) = entry(bad);
        answer_validation(&mut cx, pending, true);
        assert_eq!(
            answer.try_recv().unwrap(),
            Err(CheckError::Unavailable("not_foreground".into()))
        );
        let (mut pending, answer, _) = entry(bad);
        pending.started = Instant::now() - REQUEST_TIMEOUT;
        answer_validation(&mut cx, pending, false);
        assert_eq!(
            answer.try_recv().unwrap(),
            Err(CheckError::Unavailable("studio_timeout".into()))
        );

        // Through the queue, as `studio.bundle_check` uses it.
        let (tx_ok, rx_ok) = std::sync::mpsc::channel();
        submit_validate("View{Label{text: \"ok\"}}".into(), test_limits(), tx_ok).unwrap();
        let (tx_err, rx_err) = std::sync::mpsc::channel();
        submit_validate(bad.into(), test_limits(), tx_err).unwrap();
        tick(&mut cx, &Event::Signal);
        assert_eq!(rx_ok.recv().unwrap(), Ok(()));
        match rx_err.recv().unwrap() {
            Err(CheckError::Source(text)) => assert!(text.contains("main.splash:1:"), "{text}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn studio_app_captures_runtime_handler_errors_on_tap() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let root = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            super::script_mod(vm);
            let value = script_eval!(vm, { use mod.widgets.* StudioApp{} });
            WidgetRef::script_from_value(vm, value)
        });
        let win = WindowHandle::new(&mut cx);
        let win_id = win.window_id();
        cx.windows[win_id].is_created = true;
        cx.windows[win_id].window_geom.inner_size = dvec2(390., 600.);
        cx.windows[win_id].window_geom.dpi_factor = 1.0;

        let src = r#"
fn boom(){
    let x = undefined_runtime_var + 1
    ui.lbl.set_text("" + x)
}
fn on_edit(t){
    let y = undefined_edit_var + 1
    ui.lbl.set_text(t + y)
}
SolidView{width: Fill height: Fill flow: Down padding: 16
    lbl := Label{text: "Before" draw_text.color: #x111111}
    inp := TextInput{width: 200 height: 48 empty_text: "Type" on_change: |t| on_edit(t)}
    go := ButtonFlat{width: 120 height: 48 text: "Run" on_click: || boom()}
}
"#;
        let card = root.splash(&mut cx, ids!(card));
        if let Some(mut s) = card.borrow_mut() {
            s.set_debug_name("studio/test-inst/main.splash");
        }
        card.set_text(&mut cx, src);
        record_frame(&mut cx, &root);

        {
            let mut app = root.borrow_mut::<StudioApp>().unwrap();
            app.enable_runtime_error_capture(&mut cx);
            let abs = app.target(&mut cx, "go").unwrap();
            for (time, state) in [(0.0, TouchState::Start), (0.03, TouchState::Stop)] {
                app.dispatch(
                    &mut cx,
                    &Event::TouchUpdate(TouchUpdateEvent {
                        time,
                        window_id: win_id,
                        modifiers: Default::default(),
                        touches: vec![TouchPoint {
                            uid: 0x53545544,
                            state,
                            abs,
                            time,
                            rotation_angle: 0.0,
                            force: 1.0,
                            radius: dvec2(1., 1.),
                            handled: Default::default(),
                            sweep_lock: Default::default(),
                        }],
                    }),
                );
            }
            app.enter_text(&mut cx, "inp", "hi").unwrap();
        }
        // Widget callbacks (on_click, on_change) run when Makepad drains the
        // widget->script queue at the end of the event cycle.
        makepad_widgets::makepad_platform::makepad_script_std::handle_script_tasks(&mut cx);
        {
            let mut app = root.borrow_mut::<StudioApp>().unwrap();
            let drained = app.drain_runtime_errors(&mut cx);
            assert!(
                drained.len() >= 2 && app.runtime_errors.len() >= 2,
                "expected both tap and text-edit runtime errors: drained={drained:?} stored={:?}",
                app.runtime_errors
            );
            let joined = app.runtime_errors.iter().cloned().collect::<Vec<_>>().join(" | ");
            assert!(joined.contains("main.splash:3:") && joined.contains("undefined_runtime_var"), "{joined}");
            assert!(joined.contains("main.splash:7:") && joined.contains("undefined_edit_var"), "{joined}");
            assert!(!joined.contains(".rs:"), "must not leak internal Rust paths: {joined}");
            let snap = app.instrument(&mut cx);
            assert!(snap["checks"]["runtime_errors"].as_array().is_some_and(|a| a.len() >= 2));
        }
    }

    /// What the skill tells an author about `fs.*` (`debugging.md`): a call
    /// that fails stops its handler there and is reported with its line; a
    /// guarded call lets the handler finish and reports nothing. The same
    /// holds in a `start_timeout` callback, where the skill's deferred load
    /// runs.
    #[test]
    fn a_failed_file_call_stops_its_handler_and_is_reported() {
        for (by_timer, handler, quota, label, error) in [
            (false, "fs.write(\"state.json\", \"{}\")", 0, "reached the call", Some("main.splash:4:14: write failed")),
            (false, "fs.read(\"missing.json\")", 4096, "reached the call", Some("main.splash:4:13: file not found")),
            (false, "fs.append(\"../x.json\", \"{}\")", 4096, "reached the call", Some("main.splash:4:15: path escapes the app's storage")),
            (false, "let v = try { fs.read(\"missing.json\") } catch { nil }", 4096, "after", None),
            (false, "if fs.exists(\"missing.json\") { fs.read(\"missing.json\") }", 4096, "after", None),
            (true, "fs.read(\"missing.json\")", 4096, "reached the call", Some("main.splash:4:13: file not found")),
            (true, "if fs.exists(\"missing.json\") { fs.read(\"missing.json\") }", 4096, "after", None),
        ] {
            let mut cx = Cx::new(Box::new(|_, _| {}));
            let root = cx.with_vm(|vm| {
                makepad_widgets::script_mod(vm);
                super::script_mod(vm);
                let value = script_eval!(vm, { use mod.widgets.* StudioApp{} });
                WidgetRef::script_from_value(vm, value)
            });
            let win = WindowHandle::new(&mut cx);
            let win_id = win.window_id();
            cx.windows[win_id].is_created = true;
            cx.windows[win_id].window_geom.inner_size = dvec2(390., 600.);
            cx.windows[win_id].window_geom.dpi_factor = 1.0;
            let jail = std::env::temp_dir().join(format!("octosense-fs-rule-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&jail).unwrap();
            let source = format!(
                r#"
fn go(){{
    ui.lbl.set_text("reached the call")
    {handler}
    ui.lbl.set_text("after")
}}
{deferred}
SolidView{{width: Fill height: Fill flow: Down padding: 16
    lbl := Label{{text: "Before" draw_text.color: #x111111}}
    go := ButtonFlat{{width: 120 height: 48 text: "Run" on_click: || go()}}
}}
"#,
                deferred = if by_timer { "start_timeout(0.05, || go())" } else { "" },
            );
            let card = root.splash(&mut cx, ids!(card));
            let limits = IsolateLimits { storage_quota: quota, instruction_budget: 5_000_000, memory_bytes: 16 << 20 };
            seat_contained(&mut cx, &card, "studio/test-inst/main.splash", &jail, limits);
            card.set_text(&mut cx, &source);
            record_frame(&mut cx, &root);
            root.borrow_mut::<StudioApp>().unwrap().enable_runtime_error_capture(&mut cx);
            if by_timer {
                // The test has no clock: the timeout the body started is
                // taken off the list and its callback run, as the platform
                // does when it comes due.
                let hooks = cx.script_data.timers.dispatch_hooks.clone();
                let due: Vec<_> = std::mem::take(&mut cx.script_data.timers.timers);
                assert_eq!(due.len(), 1, "{handler}");
                for timer in &due {
                    let _ = hooks.iter().any(|hook| hook(&mut cx, timer, ScriptValue::NIL));
                }
            } else {
                let mut app = root.borrow_mut::<StudioApp>().unwrap();
                let abs = app.target(&mut cx, "go").unwrap();
                for (time, state) in [(0.0, TouchState::Start), (0.03, TouchState::Stop)] {
                    app.dispatch(
                        &mut cx,
                        &Event::TouchUpdate(TouchUpdateEvent {
                            time,
                            window_id: win_id,
                            modifiers: Default::default(),
                            touches: vec![TouchPoint {
                                uid: 0x53545544,
                                state,
                                abs,
                                time,
                                rotation_angle: 0.0,
                                force: 1.0,
                                radius: dvec2(1., 1.),
                                handled: Default::default(),
                                sweep_lock: Default::default(),
                            }],
                        }),
                    );
                }
            }
            makepad_widgets::makepad_platform::makepad_script_std::handle_script_tasks(&mut cx);
            record_frame(&mut cx, &root);
            let mut app = root.borrow_mut::<StudioApp>().unwrap();
            let errors = app.drain_runtime_errors(&mut cx);
            let snapshot = app.instrument(&mut cx);
            let _ = std::fs::remove_dir_all(&jail);
            let shown: Vec<&str> = snapshot["widgets"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|w| w["type"] == "Label")
                .filter_map(|w| w["text"].as_str())
                .collect();
            assert_eq!(shown, [label], "{handler} (by timer: {by_timer})");
            assert_eq!(errors, error.into_iter().collect::<Vec<_>>(), "{handler} (by timer: {by_timer})");
        }
    }

    #[test]
    fn check_geometry_detects_button_clipping_zero_size_small_inputs_and_sibling_overlap() {
        let report = check_geometry(&json!({"widgets":[
            {"i":1,"parent":0,"id":"row","kind":"View","x":0,"y":0,"w":300,"h":100,"cx":0,"cy":0,"cw":300,"ch":100},
            {"i":2,"parent":1,"id":"save","kind":"Button","text":"Save Changes","x":0,"y":0,"w":120,"h":48,"cx":0,"cy":0,"cw":60,"ch":48},
            {"i":3,"parent":1,"id":"ghost","kind":"TextInput","text":"","x":0,"y":50,"w":0,"h":44,"cx":0,"cy":50,"cw":0,"ch":0},
            {"i":4,"parent":1,"id":"search","kind":"TextInput","text":"ok","x":10,"y":10,"w":100,"h":32,"cx":10,"cy":10,"cw":100,"ch":32},
            {"i":5,"parent":1,"id":"cardTap","kind":"GestureView","x":120,"y":10,"w":40,"h":40,"cx":120,"cy":10,"cw":40,"ch":40}
        ]}));
        assert_eq!(report["pass"], false);
        let findings = report["findings"].as_array().unwrap();
        assert!(findings.iter().any(|f| f["code"] == "text_clipped" && f["id"] == "save"));
        assert!(findings.iter().any(|f| f["code"] == "zero_size_widget" && f["id"] == "ghost"));
        assert!(findings.iter().any(|f| f["code"] == "small_tap_target" && f["id"] == "search"));
        assert!(findings.iter().any(|f| f["code"] == "small_tap_target" && f["id"] == "cardTap"));
        assert!(findings.iter().any(|f| f["code"] == "sibling_overlap" && f["id"] == "save" && f["other_id"] == "search"));

        // Intentional flow: Overlay parents suppress sibling_overlap warnings.
        let overlay = check_geometry(&json!({"widgets":[
            {"i":1,"parent":0,"id":"hero","kind":"View","overlay":true,"x":0,"y":0,"w":200,"h":100,"cx":0,"cy":0,"cw":200,"ch":100},
            {"i":2,"parent":1,"id":"a","kind":"Label","text":"A","x":0,"y":0,"w":80,"h":48,"cx":0,"cy":0,"cw":80,"ch":48},
            {"i":3,"parent":1,"id":"b","kind":"Label","text":"B","x":10,"y":10,"w":80,"h":48,"cx":10,"cy":10,"cw":80,"ch":48}
        ]}));
        assert_eq!(overlay["pass"], true);
        assert!(overlay["findings"].as_array().unwrap().is_empty());
    }

    #[test]
    fn enter_text_replaces_existing_content_and_clears_on_empty_string() {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let root = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            super::script_mod(vm);
            let value = script_eval!(vm, { use mod.widgets.* StudioApp{} });
            WidgetRef::script_from_value(vm, value)
        });
        let card = root.splash(&mut cx, ids!(card));
        card.set_text(
            &mut cx,
            r#"
SolidView{width: Fill height: Fill flow: Down padding: 16 spacing: 12
    note := TextInput{width: 240 height: 48 empty_text: "Note"}
    amt := TextInput{width: 240 height: 48 is_numeric_only: true empty_text: "0"}
}
"#,
        );
        record_frame(&mut cx, &root);

        {
            let mut app = root.borrow_mut::<StudioApp>().unwrap();
            app.enter_text(&mut cx, "note", "Coffee").unwrap();
            app.enter_text(&mut cx, "note", "Matcha").unwrap();
            app.enter_text(&mut cx, "amt", "12.50").unwrap();
            assert!(app.enter_text(&mut cx, "amt", "abc").is_err());
        }
        record_frame(&mut cx, &root);
        let snap1 = root.borrow::<StudioApp>().unwrap().instrument(&mut cx);
        let text_of = |snap: &Value, id: &str| {
            snap["widgets"]
                .as_array()
                .unwrap()
                .iter()
                .find(|w| w["id"] == id)
                .and_then(|w| w["text"].as_str())
                .unwrap_or("")
                .to_string()
        };
        assert_eq!(text_of(&snap1, "note"), "Matcha");
        assert_eq!(text_of(&snap1, "amt"), "12.50");

        // Clearing with "" wipes the existing value cleanly.
        {
            let mut app = root.borrow_mut::<StudioApp>().unwrap();
            let actions = cx.capture_actions(|cx| app.enter_text(cx, "note", "").unwrap());
            assert!(actions.iter().any(|a| matches!(
                a.as_widget_action().cast(),
                TextInputAction::Changed(v) if v.is_empty()
            )));
            // Clearing an already-empty field succeeds cleanly as a no-op.
            app.enter_text(&mut cx, "note", "").unwrap();
        }
        record_frame(&mut cx, &root);
        let snap2 = root.borrow::<StudioApp>().unwrap().instrument(&mut cx);
        let note_row = snap2["widgets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|w| w["id"] == "note")
            .unwrap();
        assert_eq!(note_row["value"], "");
        assert_eq!(note_row["text"], "Note");
        // Snapshot serializes checks first so read_file offset 0 sees findings.
        let serialized = serde_json::to_string(&snap2).unwrap();
        let checks_pos = serialized.find("\"checks\":").unwrap();
        let widgets_pos = serialized.find("\"widgets\":").unwrap();
        assert!(checks_pos < widgets_pos, "expected checks before widgets: {serialized}");
    }

    fn studio_cx() -> Cx {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            super::script_mod(vm);
        });
        cx
    }

    /// What `studio.inspect` would report for an app whose body is `source`,
    /// drawn once at 390 by 600.
    fn inspected(cx: &mut Cx, source: &str) -> Value {
        let root = cx.with_vm(|vm| {
            let value = script_eval!(vm, { use mod.widgets.* StudioApp{} });
            WidgetRef::script_from_value(vm, value)
        });
        root.splash(cx, ids!(card)).set_text(cx, source);
        record_frame(cx, &root);
        let snapshot = root.borrow::<StudioApp>().unwrap().instrument(cx);
        snapshot
    }

    fn codes(snapshot: &Value) -> Vec<&str> {
        snapshot["checks"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|f| f["code"].as_str())
            .collect()
    }

    #[test]
    fn text_stacked_on_purpose_is_not_reported_as_overlapping() {
        let mut cx = studio_cx();
        // Most overlay containers in an app have no name, and a card that
        // takes taps or has a rounded face stacks text the same way.
        for container in ["View", "badge := View", "GestureView", "RoundedView", "SolidView"] {
            let source = format!(
                r#"
SolidView{{width: Fill height: Fill flow: Down padding: 16
    {container}{{width: 220 height: 60 flow: Overlay
        Label{{text: "Monday morning"}}
        Label{{text: "Tuesday night"}}
    }}
}}
"#
            );
            let snapshot = inspected(&mut cx, &source);
            assert!(
                !codes(&snapshot).contains(&"sibling_overlap"),
                "{container}: {}",
                snapshot["checks"]
            );
        }
        // The same two labels pulled over each other in a row are a defect.
        let snapshot = inspected(
            &mut cx,
            r#"
SolidView{width: Fill height: Fill flow: Down padding: 16
    View{width: 300 height: 60 flow: Right
        Label{text: "Monday morning"}
        Label{margin: Inset{left: -60} text: "Tuesday night"}
    }
}
"#,
        );
        let overlap = snapshot["checks"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["code"] == "sibling_overlap")
            .unwrap_or_else(|| panic!("expected an overlap: {}", snapshot["checks"]));
        // Neither label has a name; the indexes are what locate them.
        assert_eq!(overlap["id"], "-");
        assert!(overlap["i"].as_i64().is_some() && overlap["other_i"].as_i64().is_some());
        assert_ne!(overlap["i"], overlap["other_i"]);
    }

    #[test]
    fn a_control_in_a_closed_drawer_is_not_reported_as_lost() {
        let mut cx = studio_cx();
        let snapshot = inspected(
            &mut cx,
            r#"
SolidView{width: Fill height: Fill flow: Down padding: 16 spacing: 12
    Label{text: "Expenses"}
    View{width: Fill height: 0 flow: Down
        TextInput{width: 240 height: 48 empty_text: "Search"}
        TextInput{width: 240 height: Fill empty_text: "Tag"}
        Label{text: "Filters"}
        Button{width: 0 height: 48 text: "Apply"}
    }
}
"#,
        );
        // The second field takes its height from the drawer, so it is drawn
        // with none: the fixture holds a control the old check called lost.
        let widgets = snapshot["widgets"].as_array().unwrap();
        assert!(
            widgets.iter().any(|w| w["type"] == "TextInput" && w["rect"][3].as_f64() == Some(0.0)),
            "{widgets:?}"
        );
        assert_eq!(snapshot["checks"]["findings"], json!([]), "{}", snapshot["checks"]);
        assert_eq!(snapshot["checks"]["pass"], true);

        // A container that asked for the space left over and got none is a
        // layout failure: what it hides is still reported.
        let snapshot = inspected(
            &mut cx,
            r#"
SolidView{width: Fill height: Fill flow: Down padding: 16 spacing: 12
    Label{text: "Expenses"}
    View{width: Fill height: 600 flow: Down}
    View{width: Fill height: Fill flow: Down
        Label{text: "Filters"}
    }
}
"#,
        );
        assert_eq!(snapshot["checks"]["pass"], false, "{}", snapshot["checks"]);

        // A control that has no size of its own, in a container that has
        // one, was lost by the layout.
        let snapshot = inspected(
            &mut cx,
            r#"
SolidView{width: Fill height: Fill flow: Down padding: 16 spacing: 12
    Label{text: "Expenses"}
    View{width: Fill height: 60 flow: Right
        Button{width: 0 height: 48 text: "Save"}
    }
}
"#,
        );
        let lost = snapshot["checks"]["findings"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["code"] == "zero_size_widget")
            .unwrap_or_else(|| panic!("expected a lost control: {}", snapshot["checks"]));
        assert_eq!(lost["kind"], "Button");
        assert_eq!(lost["text"], "Save");
        assert_eq!(snapshot["checks"]["pass"], false);
    }

    #[test]
    fn what_a_scroll_view_cuts_is_not_reported_as_clipped_text() {
        let mut cx = studio_cx();
        let snapshot = inspected(
            &mut cx,
            r#"
SolidView{width: Fill height: Fill flow: Down spacing: 12
    ScrollXView{width: Fill height: 80 flow: Right spacing: 12
        Button{width: 160 height: 48 text: "First"}
        Button{width: 160 height: 48 text: "Second"}
        Button{width: 160 height: 48 text: "Third"}
    }
    ScrollYView{width: Fill height: 100 flow: Down spacing: 8
        Label{height: 30 text: "One"}
        Label{height: 30 text: "Two"}
        Label{height: 30 text: "Three"}
        Label{height: 30 text: "Four"}
    }
}
"#,
        );
        let nodes = snapshot["geometry"]["widgets"].as_array().unwrap();
        let cut = |kind: &str, size: &str, seen: &str| {
            nodes.iter().any(|n| {
                n["kind"] == kind && n[seen].as_i64().unwrap_or(0) < n[size].as_i64().unwrap_or(0)
            })
        };
        // The fixture is only worth something if the viewports cut content.
        assert!(cut("Button", "w", "cw"), "no button is cut: {nodes:?}");
        assert!(cut("Label", "h", "ch"), "no label is cut: {nodes:?}");
        assert!(nodes.iter().any(|n| n["scroll_x"] == true), "{nodes:?}");
        assert!(nodes.iter().any(|n| n["scroll_y"] == true), "{nodes:?}");
        assert!(!codes(&snapshot).contains(&"text_clipped"), "{}", snapshot["checks"]);
    }

    #[test]
    fn a_scroll_view_excuses_only_the_axis_it_scrolls() {
        let button = |parent_flag: &str| {
            json!({"widgets":[
                {"i":1,"parent":0,"id":"-","kind":"View",parent_flag:true,
                 "x":0,"y":0,"w":390,"h":80,"cx":0,"cy":0,"cw":390,"ch":80},
                {"i":2,"parent":1,"id":"-","kind":"Button","text":"Third",
                 "x":344,"y":0,"w":160,"h":48,"cx":344,"cy":0,"cw":46,"ch":48}
            ]})
        };
        let clipped = |geometry: &Value| {
            check_geometry(geometry)["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "text_clipped")
        };
        assert!(!clipped(&button("scroll_x")));
        assert!(clipped(&button("scroll_y")));
        assert!(clipped(&button("overlay")));
        // Scrolled out of view altogether, on either axis.
        let gone = json!({"widgets":[
            {"i":1,"parent":0,"id":"-","kind":"View","scroll_x":true,
             "x":0,"y":0,"w":390,"h":80,"cx":0,"cy":0,"cw":390,"ch":80},
            {"i":2,"parent":1,"id":"-","kind":"Button","text":"Ninth",
             "x":900,"y":0,"w":160,"h":48,"cx":0,"cy":0,"cw":0,"ch":0}
        ]});
        assert!(!clipped(&gone));
    }

    #[test]
    fn overlap_findings_name_the_pair_as_declared_and_long_lists_are_swept_once() {
        let row = |i: i64, y: i64, text: &str| {
            json!({"i":i,"parent":1,"id":"-","kind":"Label","text":text,
                   "x":0,"y":y,"w":200,"h":20,"cx":0,"cy":y,"cw":200,"ch":20})
        };
        // The later label sits higher on the screen and covers the earlier.
        let report = check_geometry(&json!({"widgets":[
            {"i":1,"parent":0,"id":"-","kind":"View","x":0,"y":0,"w":300,"h":400,"cx":0,"cy":0,"cw":300,"ch":400},
            row(2, 100, "below"),
            row(3, 90, "above"),
        ]}));
        let findings = report["findings"].as_array().unwrap();
        assert_eq!(findings.len(), 1, "{report}");
        assert_eq!((&findings[0]["i"], &findings[0]["other_i"]), (&json!(2), &json!(3)));
        assert_eq!(findings[0]["overlap_h"], 10);

        // A long list whose rows touch but do not cover each other.
        let mut nodes = vec![json!({"i":1,"parent":0,"id":"-","kind":"View",
            "x":0,"y":0,"w":300,"h":60000,"cx":0,"cy":0,"cw":300,"ch":60000})];
        nodes.extend((0..3000).map(|n| row(n + 2, n * 20, "row")));
        let started = Instant::now();
        let report = check_geometry(&json!({ "widgets": nodes }));
        assert_eq!(report["findings"].as_array().unwrap().len(), 0, "{report}");
        // Comparing every pair is 4.5 million comparisons of JSON fields.
        assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
    }

    #[test]
    fn the_templates_an_app_starts_from_draw_without_findings() {
        let mut cx = studio_cx();
        for (name, source) in TEMPLATES {
            let snapshot = inspected(&mut cx, source);
            assert_eq!(snapshot["checks"]["findings"], json!([]), "{name}");
        }
    }
}
