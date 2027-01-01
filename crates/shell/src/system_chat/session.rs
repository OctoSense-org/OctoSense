//! The system chat's session driver: one kernel connection, the system
//! agent's session, requests and their replies, reconnect and resume.
//!
//! It speaks OUP over a [`Link`], which is the shell's EXISTING host
//! connection to its one kernel (`octosense_kernel::connect()`: stdio, or
//! the host-token WebSocket while Talk to Octos is on; see `link.rs`). It
//! never starts a second kernel and never holds an external token. Tests
//! drive it with a scripted link.
//!
//! - **Open**: `session/open {session_id: SYSTEM_SESSION, profile_id:
//!   "_main"}`, then `session/hydrate {include: ["messages"]}` for the
//!   history (the `session/messages_page` fallback when hydrate is
//!   refused). Every reopen of the pane loads the history again.
//! - **Send**: `turn/start` with a fresh turn id; **Stop**:
//!   `turn/interrupt`; **New conversation**: the kernel's `/new` (it clears
//!   the conversation without calling the model), then the history again.
//! - **Questions**: `user_question/respond`. **Approvals**: the driver
//!   never decides one: it answers `approval/respond` only with what the
//!   shell's approval router decided ([`Command::Approval`]).
//! - **The kernel restarts** (a provider change, Settings' restart, a
//!   crash): the link ends, the driver reconnects with a back-off and
//!   reopens the same session, so the conversation resumes; a turn that
//!   was running is reported as stopped.
//! - **Host tools** (octos UPCR-2026-035, host session target): once the
//!   session is open, and after every reconnect, the driver registers the
//!   system agent's granted host tools on THIS link (`peer/tools/register`
//!   without `peer`, `generic_tools` omitted; `terminal.run` while Setup's
//!   command-execution switch is on, an empty set to withdraw it), with no
//!   token: the host's own connection needs none (octos#2657, #146). The
//!   kernel then
//!   sends their calls here (`peer/tool/call`, `caller.kind: "system"`):
//!   each becomes an [`Effect::ToolCall`] for the shell's relay, answered
//!   once on this link (`peer/tool/result` without `peer`); a cancel, an
//!   interrupt or the link's end closes it, and a call of a turn the person
//!   stopped is refused (octos follow-up N1).

use super::model::{ChatModel, ContextRecovery, Effect, Phase};
use crate::ai_host::app_peers::host_tools::{self, HostToolCall, ToolOutcome, ToolReply};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The system agent's conversation (octosense-kernel `SYSTEM_SESSION`).
pub const SYSTEM_SESSION: &str = "_main:api:octosense#system";
pub const STUDIO_SESSION_PREFIX: &str = "_main:api:octosense#studio-";
pub const SYSTEM_PROFILE: &str = "_main";

/// Deterministic isolated OUP session ID for one App Studio project (`app_id`).
/// Keeps Studio builds free of unrelated chat/project history and avoids
/// polluting the user's primary `_main:api:octosense#system` conversation.
pub fn studio_session_id(app_id: &str) -> String {
    let hex = format!("{:x}", Sha256::digest(app_id.as_bytes()));
    format!("{STUDIO_SESSION_PREFIX}{}", &hex[..16])
}

/// Whether `session_id` is a shell-managed isolated Studio project session.
pub fn is_studio_session(session_id: &str) -> bool {
    session_id
        .strip_prefix(STUDIO_SESSION_PREFIX)
        .is_some_and(|suffix| {
            suffix.len() == 16 && suffix.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        })
}

/// Narrow kernel tool set for isolated Studio preview sessions: workspace file
/// operations + `view_image` only (matching `octosense_kernel::SYSTEM_AGENT_TOOLS`
/// file/image names, avoiding ~20 unrelated peer/memory/web tools).
const STUDIO_KERNEL_TOOLS: &[&str] = &[
    "read_file",
    "write_file",
    "edit_file",
    "diff_edit",
    "apply_patch",
    "list_dir",
    "glob",
    "grep",
    "view_image",
];

/// How a link ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closed {
    /// The kernel was restarted on purpose (reconnect at once).
    pub restarted: bool,
    pub why: String,
}

/// One frame, nothing yet, or the end.
#[derive(Debug)]
pub enum Recv {
    Frame(String),
    Idle,
    Closed(Closed),
}

/// A connection to the kernel.
pub trait Link: Send {
    fn send(&mut self, frame: String) -> Result<(), Closed>;
    /// The next frame, waiting at most `wait`.
    fn recv(&mut self, wait: Duration) -> Recv;
}

/// Why no link could be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unavailable {
    /// No kernel on this shell at all (no binary, iOS): nothing to retry
    /// until something changes.
    NoKernel(String),
    /// No model provider is configured.
    NoProvider,
    /// It failed to start; retry.
    Failed(String),
}

/// Makes links to the shell's kernel.
pub trait Connector: Send {
    fn connect(&mut self) -> Result<Box<dyn Link>, Unavailable>;
}

/// What the host actually prepared in the working folder for this turn.
pub enum PreviewSource {
    New,
    Saved,
}

/// What the system session is granted.
pub trait SystemHost: Send {
    /// The host tools to register on the system session now (empty: none
    /// granted, or the grant was withdrawn).
    fn declarations(&self) -> Vec<Value>;
    /// Workspace confirmed by this connection, never a model-supplied path.
    fn workspace_opened(&self, _workspace: Option<&str>) {}
    fn prepare_preview(&self, _folder: &str) -> Result<PreviewSource, String> {
        Err("No Studio workspace is available.".into())
    }
}

/// The shell's: Setup's grants and the app peers' host state.
pub struct ShellSystemHost;

impl SystemHost for ShellSystemHost {
    fn declarations(&self) -> Vec<Value> {
        #[cfg(any(feature = "app-hub", native_mobile))]
        crate::host_tools::ensure_loaded("card.os.calendar");
        let granted: Vec<Value> = super::grants::host_tools()
            .into_iter()
            .filter_map(|tool| {
                let owner = crate::host_tools::owner_of(&tool)?;
                crate::host_tools::declaration(&owner, &tool)
            })
            .collect();
        // Which apps have an agent, and asking the person to allow one
        // (ADR 0004 §4; answered by the chat itself, `crate::agents`).
        let mut agents = crate::agents::declarations();
        // octos apply_turn_host_tool_rosters applies the kernel allowlist
        // BEFORE adding this connection-owned host set. No baseline kernel
        // tool grant is needed, and external turns cannot inherit this set.
        if crate::host_tools::studio::SUPPORTED && crate::dev_mode::grants_all(crate::host_tools::SYSTEM) {
            agents.extend(crate::host_tools::studio::declarations(crate::host_tools::SYSTEM));
        }
        session_set(granted, agents)
    }
    fn workspace_opened(&self, workspace: Option<&str>) {
        crate::host_tools::studio::system_workspace_opened(workspace);
    }
    #[cfg(unix)]
    fn prepare_preview(&self, folder: &str) -> Result<PreviewSource, String> {
        crate::host_tools::studio::prepare_system_preview(folder)
    }
}

/// The system session's host tools: the declarations of its grants, then
/// the agents' own tools, with the engines' tools (ADR 0013) moved last and
/// cut first when the set would pass the kernel's cap
/// ([`super::grants::MAX_SESSION_TOOLS`]), which refuses a larger set whole
/// and would leave the system agent with none.
pub(crate) fn session_set(granted: Vec<Value>, agents: Vec<Value>) -> Vec<Value> {
    let (engines, mut set): (Vec<Value>, Vec<Value>) =
        granted.into_iter().partition(|decl| decl["name"].as_str().is_some_and(super::grants::is_engine_tool));
    set.extend(agents);
    set.extend(engines);
    let cap = super::grants::MAX_SESSION_TOOLS;
    if set.len() > cap {
        let dropped: Vec<&str> = set[cap..].iter().filter_map(|d| d["name"].as_str()).collect();
        makepad_widgets::log!("system chat: {} host tools pass the kernel's cap of {cap}; not offered: {dropped:?}", set.len());
        set.truncate(cap);
    }
    set
}

/// The origin is set by the shell. Even an identical prompt typed into
/// Assistant is an ordinary chat request.
#[derive(Clone, Debug, PartialEq)]
pub enum TurnNote {
    Chat(String),
    StudioPreview { folder: String, app_id: String, style: String },
}

#[derive(Clone)]
enum PreviewReply {
    Check(String),
    Open(String),
}

struct HostResult {
    session_id: String,
    preview: Option<PreviewReply>,
    fields: Value,
}

/// What the UI asks of the driver.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    /// Connect (the pane opened from Home / menu: show the main system chat).
    Open,
    /// Connect and show the most recent Studio project's isolated session
    /// (opened from Studio's "Assistant ›" button).
    OpenStudio,
    /// Let the connection go when nothing runs (the pane closed).
    Close,
    Send(String),
    /// The person's message, with the shell's note for the system agent
    /// in front of it (`crate::agents::system_note`): the kernel gets both,
    /// the pane shows the person's words.
    SendNoted { text: String, note: TurnNote, turn: String },
    Interrupt,
    NewConversation,
    /// One explicit request for this Studio failure. Never starts another turn.
    CompactContext { turn: String },
    /// Answer the open question with one option or free text.
    Answer { question: String, count: usize, text: String, option: bool },
    /// The approval router's decision for one approval (never the pane's).
    Approval { approval_id: String, approve: bool },
    /// The system agent's granted host tools changed: register them again.
    SyncTools,
}

/// Preview tools have the same names across turns but different path schemas.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ToolSet {
    names: Vec<String>,
    preview_folder: Option<String>,
}

/// Compact the shared system session proactively after this many consecutive
/// Studio preview turns on the same project so long refinement loops do not
/// silently grow into a context-window overflow.
const STUDIO_AUTO_COMPACT_EVERY: u32 = 6;

/// What a Studio preview turn changes in the per-project tracking once the
/// kernel has accepted it. A turn that is stopped, refused or lost before
/// that changes nothing, so its retry is still the project's first turn.
#[derive(Clone, Debug)]
struct StudioTurn {
    session_id: String,
    /// This turn asked for the project session to be compacted before it.
    compacts: bool,
}

struct WaitingTurn {
    turn: String,
    session_id: String,
    params: Value,
    studio: Option<StudioTurn>,
}

#[derive(Clone, Debug)]
enum Pending {
    Open,
    OpenStudio { session_id: String },
    History { session_id: String, fallback: bool },
    Turn { turn: String, studio: Option<StudioTurn> },
    CompactContext { turn: String, session_id: String },
    StudioAutoCompact { session_id: String },
    NewConversation,
    Register { session_id: String, tools: ToolSet },
    Other(&'static str),
}

/// A successful RPC can still report an unsafe boundary, a rejected
/// compaction, or a summary no shorter than the input.
fn compaction_result(result: &Value, expected_session: &str) -> ContextRecovery {
    use ContextRecovery::{Failed, Reduced, Unchanged};
    if result["session_id"] != expected_session { return Failed; }
    if result["compacted"] == false { return Unchanged; }
    if result["compacted"] != true || result["status"] != "installed" { return Failed; }
    match (result["token_estimate_before"].as_u64(), result["token_estimate_after"].as_u64()) {
        (Some(before), Some(after)) if after > 0 && after < before => Reduced,
        (Some(_), Some(after)) if after > 0 => Unchanged,
        _ => Failed,
    }
}

/// The driver. [`Driver::step`] does one round: it is what the chat's
/// thread loops on, and what tests call.
pub struct Driver {
    connector: Box<dyn Connector>,
    link: Option<Box<dyn Link>>,
    pub model: ChatModel,
    /// Approvals to hand to the router (drained by the shell).
    pub effects: Vec<Effect>,
    pending: HashMap<String, Pending>,
    next_id: u64,
    /// The pane wants a connection.
    wanted: bool,
    retry_at: Option<Instant>,
    backoff: Duration,
    /// Commands that wait for the session to open.
    queued: Vec<Command>,
    opened: bool,
    /// Which session the Assistant pane is currently showing (`SYSTEM_SESSION`
    /// for ordinary chat, or `_main:api:octosense#studio-<hash>` during/after
    /// a Studio preview build).
    view_session: String,
    /// The exact session of the currently running turn, if any.
    active_turn_session: Option<String>,
    /// Most recent Studio project session started in this run.
    last_studio_session: Option<String>,
    /// Studio project sessions already opened on this kernel link.
    opened_studio_sessions: HashSet<String>,
    /// A Studio `session/open` currently in flight.
    opening_studio_session: Option<String>,
    system_host: Box<dyn SystemHost>,
    /// The host tools registered on `SYSTEM_SESSION` over this link.
    registered: Option<ToolSet>,
    /// The host tools registered on each isolated Studio session over this link.
    studio_registered: HashMap<String, ToolSet>,
    /// A registration is on its way.
    registering: bool,
    /// Wait for the kernel to open the target session and acknowledge its
    /// restricted preview tool set before sending the turn.
    waiting_for_tools: Option<WaitingTurn>,
    /// Studio preview turns accepted per isolated project session since it was
    /// last compacted.
    studio_turns_per_session: HashMap<String, u32>,
    /// Studio sessions whose pre-turn compaction failed or lost its reply.
    studio_compact_due_sessions: HashSet<String>,
    /// The set the kernel refused on `SYSTEM_SESSION` on this link.
    refused: Option<ToolSet>,
    /// Refused tool sets per isolated Studio session on this link.
    studio_refused: HashMap<String, ToolSet>,
    /// `peer/tool/result` fields from the relay's answers, for this link.
    outbox: Arc<Mutex<Vec<HostResult>>>,
    waker: Option<std::thread::Thread>,
    /// The system agent's calls not answered yet.
    calls: HashMap<String, ToolReply>,
    /// Turns the person stopped: their late calls are refused.
    interrupted: VecDeque<String>,
}

impl Driver {
    pub fn new(connector: Box<dyn Connector>) -> Self {
        Driver {
            connector,
            link: None,
            model: ChatModel::new(),
            effects: Vec::new(),
            pending: HashMap::new(),
            next_id: 0,
            wanted: false,
            retry_at: None,
            backoff: Duration::from_millis(500),
            queued: Vec::new(),
            opened: false,
            view_session: SYSTEM_SESSION.to_string(),
            active_turn_session: None,
            last_studio_session: None,
            opened_studio_sessions: HashSet::new(),
            opening_studio_session: None,
            system_host: Box::new(ShellSystemHost),
            registered: None,
            studio_registered: HashMap::new(),
            registering: false,
            waiting_for_tools: None,
            studio_turns_per_session: HashMap::new(),
            studio_compact_due_sessions: HashSet::new(),
            refused: None,
            studio_refused: HashMap::new(),
            outbox: Arc::new(Mutex::new(Vec::new())),
            waker: None,
            calls: HashMap::new(),
            interrupted: VecDeque::new(),
        }
    }

    /// A driver whose grants come from `host` (tests).
    pub fn with_system_host(connector: Box<dyn Connector>, host: Box<dyn SystemHost>) -> Self {
        let mut driver = Driver::new(connector);
        driver.system_host = host;
        driver
    }

    /// The thread to wake when the relay answers a call.
    pub fn set_waker(&mut self, thread: std::thread::Thread) {
        self.waker = Some(thread);
    }

    /// The host tools registered on the active session now (the Studio project
    /// session while a Studio preview is active, otherwise `SYSTEM_SESSION`).
    pub fn registered_tools(&self) -> Option<&[String]> {
        if let Some(sid) = self.active_studio_session() {
            return self.studio_registered.get(sid).map(|tools| tools.names.as_slice());
        }
        self.registered.as_ref().map(|tools| tools.names.as_slice())
    }

    fn active_studio_session(&self) -> Option<&str> {
        self.active_turn_session
            .as_deref()
            .filter(|sid| is_studio_session(sid))
    }

    fn current_control_session(&self) -> &str {
        self.active_turn_session
            .as_deref()
            .unwrap_or(self.view_session.as_str())
    }

    fn ensure_waiting_session_open(&mut self) -> bool {
        let Some(sid) = self
            .waiting_for_tools
            .as_ref()
            .map(|w| w.session_id.clone())
            .filter(|sid| is_studio_session(sid))
        else {
            return true;
        };
        if self.opened_studio_sessions.contains(&sid) {
            return true;
        }
        if self.opening_studio_session.as_deref() != Some(sid.as_str()) {
            self.opening_studio_session = Some(sid.clone());
            if !self.request(
                "session/open",
                json!({"session_id": sid, "profile_id": SYSTEM_PROFILE}),
                Pending::OpenStudio { session_id: sid },
            ) {
                self.opening_studio_session = None;
            }
        }
        false
    }

    /// Register the granted host tools on this link when they differ from
    /// what it holds. Needs the session open; no credential (octos#2657).
    fn sync_tools(&mut self) {
        if !self.opened || self.registering || self.link.is_none() {
            return;
        }
        let preview_folder = self.model.active_preview_folder();
        if let (Some(folder), Some(studio_sid)) = (preview_folder, self.active_studio_session().map(str::to_owned)) {
            if !self.opened_studio_sessions.contains(&studio_sid) {
                return;
            }
            let decls = crate::host_tools::studio::preview_declarations(folder);
            let tools = ToolSet {
                names: decls.iter().filter_map(|d| d["name"].as_str().map(str::to_string)).collect(),
                preview_folder: Some(folder.to_owned()),
            };
            if self.studio_refused.get(&studio_sid) == Some(&tools) {
                return;
            }
            if self.studio_registered.get(&studio_sid) == Some(&tools) {
                return;
            }
            self.registering = true;
            let params = json!({"session_id": studio_sid, "profile_id": SYSTEM_PROFILE, "tools": decls});
            if !self.request(host_tools::REGISTER, params, Pending::Register { session_id: studio_sid, tools }) {
                self.registering = false;
            }
            return;
        }
        let decls = if let Some(folder) = preview_folder {
            crate::host_tools::studio::preview_declarations(folder)
        } else {
            self.system_host.declarations()
        };
        let tools = ToolSet {
            names: decls.iter().filter_map(|d| d["name"].as_str().map(str::to_string)).collect(),
            preview_folder: preview_folder.map(str::to_owned),
        };
        if self.refused.as_ref() == Some(&tools) {
            return;
        }
        match &self.registered {
            Some(held) if *held == tools => return,
            // Nothing registered and nothing to register.
            None if tools.names.is_empty() => return,
            _ => {}
        }
        self.registering = true;
        // `generic_tools` omitted: the system agent keeps its kernel tools.
        // No `host_token`: this is the host's own connection (octos#2657).
        let params = json!({"session_id": SYSTEM_SESSION, "profile_id": SYSTEM_PROFILE, "tools": decls});
        if !self.request(
            host_tools::REGISTER,
            params,
            Pending::Register { session_id: SYSTEM_SESSION.to_string(), tools },
        ) {
            self.registering = false;
        }
    }

    fn start_registered_turn(&mut self) {
        if self.registering { return; }
        if !self.ensure_waiting_session_open() { return; }
        let Some(waiting) = self.waiting_for_tools.take() else { return };
        if self.model.phase().running_turn() != Some(waiting.turn.as_str()) { return; }
        let held = if is_studio_session(&waiting.session_id) {
            self.studio_registered.get(&waiting.session_id)
        } else {
            self.registered.as_ref()
        };
        let preview_set = held.is_some_and(|t| t.names == crate::host_tools::studio::PREVIEW_TOOLS);
        let registered_folder = held.and_then(|tools| tools.preview_folder.as_deref());
        let folder = self.model.active_preview_folder();
        if preview_set != folder.is_some() || registered_folder != folder {
            self.active_turn_session = None;
            self.model.start_rejected(&waiting.turn, "The assistant could not switch tools. Try again.");
            self.sync_tools();
            return;
        }
        if let Some(studio) = waiting.studio.as_ref().filter(|s| s.compacts) {
            let compact = json!({"session_id": studio.session_id, "profile_id": SYSTEM_PROFILE});
            if !self.request(
                "session/compact",
                compact,
                Pending::StudioAutoCompact { session_id: studio.session_id.clone() },
            ) {
                self.studio_compact_due_sessions.insert(studio.session_id.clone());
            }
        }
        self.request("turn/start", waiting.params, Pending::Turn { turn: waiting.turn, studio: waiting.studio });
    }

    /// Send the relay's answers on this link.
    fn flush_results(&mut self) {
        let results = std::mem::take(&mut *self.outbox.lock().unwrap_or_else(|e| e.into_inner()));
        for HostResult { session_id, preview, fields } in results {
            match preview {
                Some(PreviewReply::Check(turn)) => self.model.preview_check_result(&turn, &fields),
                Some(PreviewReply::Open(turn)) => self.model.preview_result(&turn, &fields),
                None => {}
            }
            let mut params = json!({"session_id": session_id, "profile_id": SYSTEM_PROFILE});
            for (k, v) in fields.as_object().into_iter().flatten() {
                params[k] = v.clone();
            }
            self.request(host_tools::TOOL_RESULT, params, Pending::Other("peer/tool/result"));
        }
        self.calls.retain(|_, r| r.is_open());
    }

    /// A `peer/tool/call` for the system session or an active isolated Studio session.
    fn tool_call(&mut self, params: &Value) {
        let call = match HostToolCall::parse(params) {
            Ok(call) => call,
            Err(_) => return,
        };
        let is_ours = call.peer.is_none()
            && (call.session_id == SYSTEM_SESSION
                || self.active_turn_session.as_deref() == Some(call.session_id.as_str()));
        let not_ours = !is_ours;
        let preview = if !not_ours && self.model.preview_target(&call.turn_id, &call.name, &call.args).is_some() {
            match call.name.as_str() {
                "studio.bundle_check" => Some(PreviewReply::Check(call.turn_id.clone())),
                "studio.open" => Some(PreviewReply::Open(call.turn_id.clone())),
                _ => None,
            }
        } else {
            None
        };
        let outbox = self.outbox.clone();
        let waker = self.waker.clone();
        let reply_session = call.session_id.clone();
        let reply = ToolReply::new(call.call_id.clone(), move |fields| {
            outbox.lock().unwrap_or_else(|e| e.into_inner()).push(HostResult {
                session_id: reply_session.clone(),
                preview: preview.clone(),
                fields,
            });
            if let Some(thread) = &waker {
                thread.unpark();
            }
        });
        // Only this host's session set is relayed here (ADR 0004 §8); any
        // other session's, or an app peer's, is refused at once rather than
        // left to time out.
        if not_ours {
            reply.finish(ToolOutcome::error("not_this_hosts_session", "the system chat relays tool calls of the system session only"));
            return;
        }
        if self.interrupted.contains(&call.turn_id) {
            reply.finish(ToolOutcome::error("turn_interrupted", "the person stopped that answer"));
            return;
        }
        // Stop attempts to delegate before they can trigger an app consent sheet.
        if let Some(reason) = self.model.preview_refusal(&call.turn_id, &call.name, &call.args) {
            reply.finish(ToolOutcome::error("studio_preview_only", reason));
            return;
        }
        // Whose turn (ADR 0004 §8). octos routes a host-session call only
        // for a turn THIS connection drove (`apply_session_owned_host_tools`:
        // never a kernel continuation, a Talk to Octos client or another
        // device's connection, which get no host-session tools), so every
        // call here is this host's. A turn the chat started itself is the
        // person's (G1, G2); one it did not record is still its connection's
        // own work, relayed as the system agent's, never the person's.
        let mut call = call;
        call.trigger = if self.model.is_own_turn(&call.turn_id) {
            crate::ai_host::app_peers::TurnTrigger::Person
        } else {
            crate::ai_host::app_peers::TurnTrigger::SystemAgent
        };
        self.calls.insert(call.call_id.clone(), reply.clone());
        self.effects.push(Effect::ToolCall { call, reply });
    }

    fn tool_cancel(&mut self, call_id: &str) {
        if let Some(reply) = self.calls.remove(call_id) {
            if reply.cancel() {
                self.effects.push(Effect::ToolCancel(call_id.to_string()));
            }
        }
    }

    /// Every call still open ends (the link that carried it is gone, or the
    /// person stopped the turn; one turn runs at a time).
    fn end_calls(&mut self) {
        let ids: Vec<String> = self.calls.keys().cloned().collect();
        for id in ids {
            self.tool_cancel(&id);
        }
    }

    pub fn is_connected(&self) -> bool {
        self.link.is_some()
    }

    /// How long until the next connection attempt (tests).
    #[cfg(test)]
    pub fn retry_in(&self) -> Option<Duration> {
        self.retry_at.map(|t| t.saturating_duration_since(Instant::now()))
    }

    /// Make a waiting connection attempt due now (tests).
    #[cfg(test)]
    pub fn retry_now(&mut self) {
        if self.retry_at.is_some() {
            self.retry_at = Some(Instant::now());
        }
    }

    fn request(&mut self, method: &str, params: Value, pending: Pending) -> bool {
        self.next_id += 1;
        let id = format!("syschat-{}", self.next_id);
        let frame = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
        let Some(link) = self.link.as_mut() else { return false };
        match link.send(frame) {
            Ok(()) => {
                self.pending.insert(id, pending);
                true
            }
            Err(closed) => {
                self.lost(closed);
                false
            }
        }
    }

    /// One command from the UI.
    pub fn command(&mut self, cmd: Command) {
        match cmd {
            Command::Open => {
                self.wanted = true;
                if self.model.phase().running_turn().is_none() {
                    self.view_session = SYSTEM_SESSION.to_string();
                }
                if self.link.is_none() {
                    self.retry_at = None;
                    self.try_connect();
                } else if self.opened && self.model.phase().running_turn().is_none() {
                    // Reopened on a connection a running turn kept: reload
                    // the main system conversation so ordinary Assistant chat
                    // stays separate from Studio project sessions.
                    self.load_history();
                }
            }
            Command::OpenStudio => {
                self.wanted = true;
                if self.model.phase().running_turn().is_none() {
                    self.view_session = self
                        .last_studio_session
                        .clone()
                        .unwrap_or_else(|| SYSTEM_SESSION.to_string());
                }
                if self.link.is_none() {
                    self.retry_at = None;
                    self.try_connect();
                } else if self.opened && self.model.phase().running_turn().is_none() {
                    self.open_or_load_view_session();
                }
            }
            Command::Close => {
                self.wanted = false;
                if self.model.phase().running_turn().is_none() {
                    self.drop_link();
                    self.model.set_phase(Phase::Idle);
                }
            }
            // A tap is valid only on the same open, idle conversation. Never
            // queue it for replay when a connection becomes available.
            Command::CompactContext { turn } => {
                if !self.opened || self.link.is_none() || self.model.clearing()
                    || self.pending.values().any(|p| matches!(
                        p,
                        Pending::CompactContext { .. } | Pending::History { .. } | Pending::OpenStudio { .. }
                    ))
                {
                    return;
                }
                if !self.model.begin_compaction(&turn) { return; }
                let session_id = self
                    .last_studio_session
                    .clone()
                    .unwrap_or_else(|| self.view_session.clone());
                let params = json!({"session_id": session_id, "profile_id": SYSTEM_PROFILE});
                if !self.request("session/compact", params, Pending::CompactContext { turn: turn.clone(), session_id }) {
                    self.model.finish_compaction(&turn, ContextRecovery::Failed);
                }
            }
            other if !self.opened => {
                // Not open yet: connect, and do it once the session is open.
                self.wanted = true;
                self.queued.push(other);
                if self.link.is_none() {
                    self.try_connect();
                }
            }
            Command::Send(text) => self.command(Command::SendNoted { text, note: TurnNote::Chat(String::new()), turn: new_turn_id() }),
            Command::SendNoted { text, note, turn } => {
                let text = text.trim().to_string();
                if text.is_empty() {
                    return;
                }
                if let Some(turn) = self.model.phase().running_turn() {
                    let _ = turn;
                    self.model.notice("Wait for the current answer, or stop it first.");
                    return;
                }
                if matches!(&note, TurnNote::Chat(_)) {
                    crate::studio_app::store::follow_up(self.model.last_prompt_turn(), &turn);
                }
                self.model.start_turn(&turn, &text);
                let mut studio = None;
                let target_session;
                let note = match note {
                    TurnNote::Chat(note) => {
                        target_session = SYSTEM_SESSION.to_string();
                        self.view_session = target_session.clone();
                        note
                    }
                    TurnNote::StudioPreview { folder, app_id, style } => {
                        let task = match self.system_host.prepare_preview(&folder) {
                            Err(why) => {
                                self.model.start_rejected(&turn, &why);
                                return;
                            }
                            Ok(PreviewSource::New) =>
                                "This new app starts in an empty folder. First read SKILL.md, recipes.md, \
                                 storage.md, and template/main.splash from that same app-studio skill \
                                 directory shown in <skills> with read_file before writing code — \
                                 main.splash is Splash, not SwiftUI or JavaScript. Use the app-studio \
                                 template as a reference. Then create manifest.json and main.splash here \
                                 with write_file before reading or editing those destination files. If an \
                                 initial read returns File not found, create the missing file in this same folder.",
                            Ok(PreviewSource::Saved) =>
                                "Studio copied the saved revision of this same app into this folder. \
                                 Read both files here first. Use the app-studio skill to edit the copy in place, \
                                 keeping the app ID and all behavior outside the requested change.",
                        };
                        target_session = studio_session_id(&app_id);
                        let turns_so_far = self
                            .studio_turns_per_session
                            .get(&target_session)
                            .copied()
                            .unwrap_or(0);
                        let compacts = self.studio_compact_due_sessions.contains(&target_session)
                            || turns_so_far >= STUDIO_AUTO_COMPACT_EVERY;
                        studio = Some(StudioTurn {
                            session_id: target_session.clone(),
                            compacts,
                        });
                        let note = format!(
                            "{} \
                             Studio prepares a fresh working folder for each build of an app. Earlier folder \
                             assignments ended with their turns. The folder for this turn only is {folder}. \
                             Work exclusively in that folder. {task} Use workspace file tools on \
                             {folder}/manifest.json (schema 1, id {app_id}) and {folder}/main.splash. \
                             Style: {style}. Override draw blocks with '+:' (draw_bg +: {{color: ...}}, \
                             draw_text +: {{color: ...}}, never plain ':'); use 'if cond {{ a }} else {{ b }}' \
                             (never '? :' ternary); never close a container '}}' on the same line before its \
                             indented children; put border_size/border_color/border_radius inside draw_bg; \
                             for multi-screen phone apps render one full-width screen at a time via tabs/pages \
                             in on_render (never side-by-side list+detail panes); wrap dense chip/star rows \
                             with flow: Flow.Right{{wrap: true}} inside a height: Fit row (buttons height: 44 \
                             margin: 0); bind widget IDs inside the root widget with `name := Widget{{...}}` \
                             and refresh on_render views on load and every filter/tab click. \
                             Wait for studio.bundle_check to pass before calling studio.open \
                             in a separate batch. After editing main.splash, re-run studio.bundle_check and \
                             call studio.open again to reload the live preview before studio.inspect. Use \
                             bundle_path \"{folder}\" for both. On a brace error check \
                             earlier Views for premature closure. Edit with unique context and recheck. \
                             Call render() only on views with their own on_render. \
                             For lists, add a sample row and run studio.inspect before clearing it. Check \
                             snapshot.checks.findings, snapshot.checks.label_contrast, and any runtime_errors; \
                             when view_image is available, visually verify the populated studio.inspect PNG path too. \
                             Fix low contrast, layout findings, and runtime errors, then retest the populated state. \
                             If colors are unknown, say so. Layout alone cannot prove readability. \
                             After loading saved state, refresh every affected label with set_text or render its \
                             owning view before the first tap. Reuse that refresh after edits. \
                             Use studio.inspect to check layout. Test a safe, reversible action in this disposable \
                             preview with studio.input and verify its visible effect with studio.inspect. Fix inert \
                             or clipped controls, restore initial state and leave the preview open. Skip delegation, App Hub, image generation, \
                             shell commands, installation and publishing. Choose sensible defaults and proceed \
                             without asking for app permissions. Report the actual result. Claim a specific rejection \
                             only if studio.bundle_check returned that diagnostic this turn. Identify skipped \
                             tests and unrelated errors explicitly.", super::model::PREVIEW_HEADER
                        );
                        self.model.begin_preview(&turn, folder, app_id);
                        self.view_session = target_session.clone();
                        self.last_studio_session = Some(target_session.clone());
                        note
                    }
                };
                self.active_turn_session = Some(target_session.clone());
                let input = if note.is_empty() { text } else { format!("{note}\n{text}") };
                let params = json!({"session_id": target_session, "turn_id": turn, "input": [{"kind": "text", "text": input}]});
                // A new explicit send may retry a previously refused roster.
                if is_studio_session(&target_session) {
                    self.studio_refused.remove(&target_session);
                } else {
                    self.refused = None;
                }
                if self.opened {
                    self.waiting_for_tools = Some(WaitingTurn {
                        turn,
                        session_id: target_session,
                        params,
                        studio,
                    });
                    if self.ensure_waiting_session_open() {
                        self.sync_tools();
                        self.start_registered_turn();
                    }
                }
            }
            Command::Interrupt => {
                if let Some(turn) = self.model.phase().running_turn().map(str::to_string) {
                    if !self.interrupted.contains(&turn) {
                        self.interrupted.push_back(turn.clone());
                        if self.interrupted.len() > 64 {
                            self.interrupted.pop_front();
                        }
                    }
                    let session_id = self.current_control_session().to_string();
                    self.end_calls();
                    self.active_turn_session = None;
                    if self.waiting_for_tools.take().is_none() {
                        self.request("turn/interrupt", json!({"session_id": session_id, "turn_id": turn}), Pending::Other("turn/interrupt"));
                    }
                    self.model.end_turn(&turn, Some("Stopped."));
                    self.sync_tools();
                }
            }
            Command::NewConversation => {
                if self.model.phase().running_turn().is_some() {
                    self.model.notice("Stop the current answer before starting a new conversation.");
                    return;
                }
                let session_id = self.view_session.clone();
                self.model.clear();
                self.studio_turns_per_session.remove(&session_id);
                self.studio_compact_due_sessions.remove(&session_id);
                let turn = new_turn_id();
                self.model.own_turn(&turn);
                let params = json!({"session_id": session_id, "turn_id": turn, "input": [{"kind": "text", "text": "/new"}]});
                self.request("turn/start", params, Pending::NewConversation);
            }
            Command::Answer { question, count, text, option } => {
                let one = if option { json!({"selected_labels": [text]}) } else { json!({"free_text": text}) };
                let answers: Vec<Value> = (0..count.max(1)).map(|_| one.clone()).collect();
                let session_id = self.current_control_session().to_string();
                self.model.question_answered(&question, &text);
                self.request("user_question/respond", json!({"session_id": session_id, "question_id": question, "answers": answers}), Pending::Other("user_question/respond"));
            }
            Command::Approval { approval_id, approve } => {
                if self.model.is_external_approval(&approval_id) {
                    // Another client's turn: never the shell's to answer.
                    return;
                }
                let session_id = self.current_control_session().to_string();
                self.model.approval_decided(&approval_id, approve);
                let decision = if approve { "approve" } else { "deny" };
                self.request(
                    "approval/respond",
                    json!({"session_id": session_id, "approval_id": approval_id, "decision": decision, "client_note": "decided by the OctoSense shell's approval router"}),
                    Pending::Other("approval/respond"),
                );
            }
            Command::SyncTools => self.sync_tools(),
        }
    }

    fn drop_link(&mut self) {
        self.system_host.workspace_opened(None);
        self.link = None;
        for (_, request) in self.pending.drain() {
            match request {
                Pending::CompactContext { turn, .. } => self.model.finish_compaction(&turn, ContextRecovery::Failed),
                // Its reply is lost with the link: ask again next time.
                Pending::StudioAutoCompact { session_id } => {
                    self.studio_compact_due_sessions.insert(session_id);
                }
                _ => {}
            }
        }
        self.opened = false;
        self.opened_studio_sessions.clear();
        self.opening_studio_session = None;
        self.active_turn_session = None;
        // A host session set lives as long as its connection.
        self.registered = None;
        self.studio_registered.clear();
        self.registering = false;
        self.waiting_for_tools = None;
        self.refused = None;
        self.studio_refused.clear();
        self.outbox.lock().unwrap_or_else(|e| e.into_inner()).clear();
        self.end_calls();
    }

    fn try_connect(&mut self) {
        if !self.wanted {
            return;
        }
        self.model.set_phase(Phase::Connecting);
        match self.connector.connect() {
            Ok(link) => {
                // The back-off resets only once the session opens: a kernel
                // that stops before answering (a key it cannot read) would
                // otherwise be started again twice a second.
                self.link = Some(link);
                self.retry_at = None;
                self.request("session/open", json!({"session_id": SYSTEM_SESSION, "profile_id": SYSTEM_PROFILE}), Pending::Open);
            }
            Err(Unavailable::NoKernel(why)) => {
                self.model.set_phase(Phase::NoKernel(why));
                // Something may change (a binary installed): look again later.
                self.retry_at = Some(Instant::now() + Duration::from_secs(5));
            }
            Err(Unavailable::NoProvider) => {
                self.model.set_phase(Phase::NoProvider);
                self.retry_at = Some(Instant::now() + Duration::from_secs(3));
            }
            Err(Unavailable::Failed(why)) => self.schedule_retry(why),
        }
    }

    fn schedule_retry(&mut self, why: String) {
        self.model.set_phase(Phase::Reconnecting(why));
        self.retry_at = Some(Instant::now() + self.backoff);
        self.backoff = (self.backoff * 2).min(Duration::from_secs(10));
    }

    /// The link ended: report a running turn as stopped, then reconnect
    /// (at once after a deliberate restart) and resume the session.
    fn lost(&mut self, closed: Closed) {
        self.drop_link();
        if let Some(turn) = self.model.phase().running_turn().map(str::to_string) {
            self.model.end_turn(&turn, Some("The assistant restarted; that answer stopped. Ask again to continue."));
        }
        let why = if closed.restarted { "The assistant is restarting".to_string() } else { format!("The assistant stopped: {}", closed.why) };
        if closed.restarted {
            self.backoff = Duration::from_millis(200);
        }
        if self.wanted {
            self.schedule_retry(why);
        } else {
            self.model.set_phase(Phase::Idle);
        }
    }

    /// One round: retry a connection that is due, then take frames for up
    /// to `wait`.
    pub fn step(&mut self, wait: Duration) {
        if self.link.is_none() {
            if self.wanted && self.retry_at.is_some_and(|t| Instant::now() >= t) {
                self.retry_at = None;
                self.try_connect();
            }
            if self.link.is_none() {
                if !wait.is_zero() {
                    std::thread::sleep(wait.min(Duration::from_millis(100)));
                }
                return;
            }
        }
        self.flush_results();
        let deadline = Instant::now() + wait;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let Some(link) = self.link.as_mut() else { return };
            match link.recv(left) {
                Recv::Frame(frame) => self.frame(&frame),
                Recv::Idle => {
                    self.flush_results();
                    return;
                }
                Recv::Closed(closed) => {
                    self.lost(closed);
                    return;
                }
            }
            if Instant::now() >= deadline {
                return;
            }
        }
    }

    fn frame(&mut self, text: &str) {
        let Ok(frame) = serde_json::from_str::<Value>(text) else { return };
        if let Some(id) = frame.get("id").filter(|_| frame.get("result").is_some() || frame.get("error").is_some()) {
            let key = id.as_str().map(str::to_string).unwrap_or_else(|| id.to_string());
            if let Some(pending) = self.pending.remove(&key) {
                self.reply(pending, frame.get("result"), frame.get("error").filter(|e| !e.is_null()));
            }
            return;
        }
        let Some(method) = frame.get("method").and_then(Value::as_str) else { return };
        let params = frame.get("params").cloned().unwrap_or(Value::Null);
        match method {
            host_tools::TOOL_CALL => return self.tool_call(&params),
            host_tools::TOOL_CANCEL => {
                if let Some(id) = params.get("call_id").and_then(Value::as_str) {
                    self.tool_cancel(id);
                }
                return;
            }
            _ => {}
        }
        // Only the viewed conversation or active Studio session (the router
        // sends only sessions this connection opened; be strict anyway).
        let session = match (params.get("session_id").and_then(Value::as_str), params.get("topic").and_then(Value::as_str)) {
            (Some(id), Some(topic)) if !id.contains('#') => format!("{id}#{topic}"),
            (Some(id), _) => id.to_string(),
            _ => String::new(),
        };
        let accepted = session == self.view_session
            || self.active_turn_session.as_deref() == Some(session.as_str());
        if !accepted {
            return;
        }
        let was_preview = self.model.active_preview().is_some();
        let effects = self.model.apply(method, &params);
        if self.model.phase().running_turn().is_none() {
            self.active_turn_session = None;
        }
        if was_preview && self.model.active_preview().is_none() {
            self.active_turn_session = None;
            self.waiting_for_tools = None;
            self.end_calls();
            self.sync_tools();
        }
        self.effects.extend(effects);
        if self.model.take_reload() {
            self.load_history();
        }
    }

    fn reply(&mut self, pending: Pending, result: Option<&Value>, error: Option<&Value>) {
        let error_text = error.map(|e| e.get("message").and_then(Value::as_str).unwrap_or("error").to_string());
        match pending {
            Pending::Open => match error_text {
                Some(why) => {
                    let lower = why.to_lowercase();
                    if lower.contains("provider") || lower.contains("profile") || lower.contains("llm") || lower.contains("model") {
                        self.model.set_phase(Phase::NoProvider);
                    } else {
                        self.model.notice(format!("Could not open the conversation: {why}"));
                        self.model.set_phase(Phase::Ready);
                    }
                    self.drop_link();
                    self.retry_at = Some(Instant::now() + Duration::from_secs(3));
                }
                None => {
                    self.system_host.workspace_opened(result.and_then(|r| r["opened"]["workspace_root"].as_str()));
                    self.opened = true;
                    // Where the kernel runs the system conversation: where
                    // the engines work for the system agent too.
                    if let Some(root) = result.and_then(super::workspace::of_opened) {
                        super::workspace::confirm(&root);
                    }
                    self.backoff = Duration::from_millis(500);
                    self.model.set_phase(Phase::Ready);
                    self.sync_tools();
                    self.model.forget_hidden_turn();
                    self.open_or_load_view_session();
                    for cmd in std::mem::take(&mut self.queued) {
                        self.command(cmd);
                    }
                }
            },
            Pending::OpenStudio { session_id } => {
                if self.opening_studio_session.as_deref() == Some(session_id.as_str()) {
                    self.opening_studio_session = None;
                }
                match error_text {
                    Some(why) => {
                        if self.waiting_for_tools.as_ref().is_some_and(|w| w.session_id == session_id) {
                            if let Some(waiting) = self.waiting_for_tools.take() {
                                self.active_turn_session = None;
                                self.model.start_rejected(&waiting.turn, &format!("Could not open Studio project session: {why}"));
                            }
                        }
                        self.sync_tools();
                        self.start_registered_turn();
                    }
                    None => {
                        self.opened_studio_sessions.insert(session_id.clone());
                        // Narrow the isolated Studio session's kernel tools to
                        // workspace file ops + view_image (ordered ahead of turn/start).
                        self.request(
                            "session/tool_list/set",
                            json!({
                                "session_id": session_id,
                                "profile_id": SYSTEM_PROFILE,
                                "generic_tools": STUDIO_KERNEL_TOOLS,
                            }),
                            Pending::Other("session/tool_list/set"),
                        );
                        if self.waiting_for_tools.is_some() {
                            self.sync_tools();
                            self.start_registered_turn();
                        } else if session_id == self.view_session && self.model.phase().running_turn().is_none() {
                            self.load_history();
                        }
                    }
                }
            }
            Pending::History { session_id, fallback } => match (error_text, result) {
                (None, Some(result)) => {
                    if session_id != self.view_session {
                        return;
                    }
                    let rows = if fallback { &result["messages"] } else { &result["messages"] };
                    if !self.model.clearing() {
                        self.model.load_history(rows);
                    }
                    // What history replaced: say again what waits.
                    self.sync_tools();
                }
                (Some(_), _) if !fallback => {
                    self.request(
                        "session/messages_page",
                        json!({"session_id": session_id, "limit": 200}),
                        Pending::History { session_id, fallback: true },
                    );
                }
                (Some(why), _) => self.model.history_unavailable(&why),
                _ => self.model.history_unavailable("Missing history response."),
            },
            Pending::Turn { turn, studio } => {
                if let Some(why) = error_text {
                    self.active_turn_session = None;
                    self.model.start_rejected(&turn, &why);
                    self.sync_tools();
                } else if let Some(studio) = studio {
                    if !studio.compacts {
                        *self.studio_turns_per_session.entry(studio.session_id).or_insert(0) += 1;
                    }
                }
            }
            Pending::CompactContext { turn, session_id } => {
                let state = match (error, result) {
                    (None, Some(result)) => compaction_result(result, &session_id),
                    _ => ContextRecovery::Failed,
                };
                if state == ContextRecovery::Reduced {
                    self.studio_turns_per_session.insert(session_id, 0);
                }
                self.model.finish_compaction(&turn, state);
            }
            Pending::StudioAutoCompact { session_id } => {
                let state = match (error, result) {
                    (None, Some(result)) => compaction_result(result, &session_id),
                    _ => ContextRecovery::Failed,
                };
                if state == ContextRecovery::Failed {
                    self.studio_compact_due_sessions.insert(session_id);
                } else {
                    self.studio_compact_due_sessions.remove(&session_id);
                    self.studio_turns_per_session.insert(session_id, 0);
                }
            }
            Pending::NewConversation => {
                if let Some(why) = error_text {
                    self.model.forget_hidden_turn();
                    self.model.notice(format!("Could not start a new conversation: {why}"));
                }
                self.load_history();
            }
            Pending::Register { session_id, tools } => {
                self.registering = false;
                match error_text {
                    None => {
                        if is_studio_session(&session_id) {
                            self.studio_registered.insert(session_id, tools);
                        } else {
                            self.registered = Some(tools);
                        }
                    }
                    Some(why) => {
                        // A refusal does not prove the previous set was withdrawn.
                        let joined = tools.names.join(", ");
                        if is_studio_session(&session_id) {
                            self.studio_refused.insert(session_id, tools);
                        } else {
                            self.refused = Some(tools);
                        }
                        self.model.notice(format!("The assistant could not be offered its granted tools ({joined}): {why}"));
                    }
                }
                // The grant may have changed meanwhile.
                self.sync_tools();
                self.start_registered_turn();
            }
            Pending::Other("peer/tool/result") => {
                if let Some(why) = error_text {
                    makepad_widgets::log!("system chat: a tool result was refused: {why}");
                }
            }
            Pending::Other("session/tool_list/set") => {
                if let Some(why) = error_text {
                    makepad_widgets::log!("system chat: Studio tool list narrowing skipped: {why}");
                }
            }
            Pending::Other(what) => {
                if let Some(why) = error_text {
                    self.model.notice(format!("{what}: {why}"));
                }
            }
        }
    }

    fn open_or_load_view_session(&mut self) {
        if is_studio_session(&self.view_session)
            && !self.opened_studio_sessions.contains(&self.view_session)
        {
            let sid = self.view_session.clone();
            if self.opening_studio_session.as_deref() != Some(sid.as_str()) {
                self.opening_studio_session = Some(sid.clone());
                if !self.request(
                    "session/open",
                    json!({"session_id": sid, "profile_id": SYSTEM_PROFILE}),
                    Pending::OpenStudio { session_id: sid },
                ) {
                    self.opening_studio_session = None;
                }
            }
            return;
        }
        self.load_history();
    }

    fn load_history(&mut self) {
        let session_id = self.view_session.clone();
        self.request(
            "session/hydrate",
            json!({"session_id": session_id, "include": ["messages"]}),
            Pending::History { session_id, fallback: false },
        );
    }
}

/// A random version-4 UUID (octos turn ids are UUIDs), from the standard
/// library's randomly seeded hasher, the clock and a counter.
pub fn new_turn_id() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut words = [0u64; 2];
    for (i, word) in words.iter_mut().enumerate() {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(nanos);
        h.write_u64(n);
        h.write_usize(i);
        *word = h.finish();
    }
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&words[0].to_le_bytes());
    b[8..].copy_from_slice(&words[1].to_le_bytes());
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}
