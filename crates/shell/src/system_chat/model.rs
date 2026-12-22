//! The system chat's model: the conversation as the pane draws it, built
//! only from the kernel's UI Protocol frames (OUP `octos-ui/v1alpha1`) and
//! the person's own actions. No drawing and no I/O here, so it is tested
//! frame by frame.
//!
//! - **Streamed text**: `message/delta` (and a v2 `projection/envelope`'s
//!   `assistant_delta` / `assistant_persisted`) grow the turn's assistant
//!   message.
//! - **Tool calls** with their status: `tool/started` → running,
//!   `tool/progress` → its message, `tool/completed` → the reported outcome.
//! - **Questions**: `user_question/requested` (the system agent's
//!   `ask_user_question`), answered from the pane.
//! - **Approvals** are NOT answered here: `approval/requested` becomes an
//!   [`Effect::Approval`] for the shell's approval router (ADR 0004 §8); the
//!   pane only notes that the sheet is waiting and what was decided. Only a
//!   turn this chat started ([`ChatModel::start_turn`]) is the system
//!   agent's on the person's behalf; an approval of any other turn on the
//!   session (an external client's, e.g. Talk to Octos) is marked
//!   [`ApprovalAsk::external`] and shown read-only: that client answers it.
//! - **History**: `session/hydrate`'s rows replace the transcript; its tool
//!   rows keep the names the transcript showed ([`ToolNames`]).

use std::collections::HashMap;
use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

use serde_json::Value;

mod checks;

pub(super) const PREVIEW_HEADER: &str = "[OctoSense Studio preview] Build this offline Splash preview yourself now.";

/// The same per-turn folder identifies a build when its note is reloaded.
pub(crate) fn preview_folder(turn: &str) -> String {
    use sha2::{Digest, Sha256};
    let hash = format!("{:x}", Sha256::digest(turn.as_bytes()));
    format!("studio-{}", &hash[..16])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolStatus {
    Running,
    Done,
    Failed,
    Cancelled,
    Unknown,
}

impl ToolStatus {
    fn from_history(row: &Value, name: &str, content: &str, prior: Self) -> Self {
        // Octos records the retained completion as is_error. A missing
        // outcome can also mean the call id was ambiguous.
        if let Some(failed) = row["is_error"].as_bool() {
            return if failed { Self::Failed } else { Self::Done };
        }
        // execution::cancelled_result pairs an unstarted sibling with a
        // synthetic result. No tool/completed was emitted for that call.
        let cancelled = content.strip_prefix("Tool '").and_then(|s| s.strip_suffix(
            "' cancelled due to earlier sibling error in the same batch. Re-issue this call on the next turn if still needed."
        ));
        if cancelled.is_some_and(|tool| {
            !tool.is_empty() && tool.bytes().all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                && tool_name(row).is_none_or(|reported| reported == tool)
        }) {
            return Self::Cancelled;
        }
        if matches!(name, "studio_bundle_check" | "studio.bundle_check" | "tool")
            && content.starts_with("studio.bundle_check failed (host:")
        {
            return Self::Failed;
        }
        prior
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ApprovalState {
    /// On the shell's sheet, waiting for the person.
    Waiting,
    Approved,
    Denied,
    /// The kernel withdrew it (the turn ended).
    Cancelled,
    /// Another client's turn asked it: shown read-only, that client
    /// answers it.
    External,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Message {
        role: Role,
        text: String,
        turn: Option<String>,
        /// A v2 envelope's `assistant_segment_id`: one message per segment.
        segment: Option<String>,
        /// The ledger position (`cursor.seq`) of the envelope that made it:
        /// envelopes may arrive out of order, items stay in ledger order.
        seq: Option<u64>,
        /// Who spoke, when the surface names speakers (an app's
        /// conversation: "You", "System agent", "News's agent"); `None`:
        /// the role's own label.
        speaker: Option<String>,
    },
    Tool {
        call_id: String,
        name: String,
        status: ToolStatus,
        detail: String,
        turn: Option<String>,
        /// As for a message: the ledger position of a v2 `tool_start`/`tool_end`.
        seq: Option<u64>,
    },
    Question {
        id: String,
        turn: String,
        title: String,
        body: String,
        /// The first question's options (labels).
        options: Vec<String>,
        /// How many questions the kernel asked (each is answered).
        count: usize,
        answered: Option<String>,
    },
    /// A tool approval the shell's router holds; the sheet shows the call.
    Approval {
        id: String,
        tool: String,
        title: String,
        state: ApprovalState,
    },
    /// Something the person should know (an error, a restart).
    Notice(String),
}

/// One user-requested reduction of the latest failed Studio turn's context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ContextRecovery {
    Available,
    Pending,
    Reduced,
    Unchanged,
    Failed,
}

fn context_limit(error: &Value) -> bool {
    const CODE: &str = "context_length_exceeded";
    if error["code"] == CODE || error["error"]["code"] == CODE { return true; }
    let Some(message) = error["message"].as_str() else { return false };
    let Some((_, body)) = message.split_once("HTTP 400 - ") else { return false };
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        return json["error"]["code"] == CODE;
    }
    // Octos truncates the HTTP body at 200 characters and may append lane
    // diagnostics. Accept a complete first error.code field even if later
    // fields were cut off. Never match prose or fragments of the code.
    let mut rest = body;
    for token in ["{", r#""error""#, ":", "{", r#""code""#, ":", r#""context_length_exceeded""#] {
        let Some(tail) = rest.trim_start().strip_prefix(token) else { return false };
        rest = tail;
    }
    rest.trim_start().starts_with([',', '}'])
}

/// Where the conversation stands.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub enum Phase {
    /// Not connected (the pane is closed, or has not connected yet).
    #[default]
    Idle,
    Connecting,
    /// No kernel on this shell (no binary, iOS, a build without one).
    NoKernel(String),
    /// No model provider is configured: nothing to talk to.
    NoProvider,
    /// Open and waiting for the person.
    Ready,
    /// A turn is running (the pane's own, or another client's on the same
    /// system conversation).
    Running { turn: String },
    /// The kernel went away; the chat reconnects and resumes the session.
    Reconnecting(String),
}

impl Phase {
    pub fn running_turn(&self) -> Option<&str> {
        match self {
            Phase::Running { turn } => Some(turn),
            _ => None,
        }
    }
}

/// An approval the chat hands to the approval router.
#[derive(Clone, Debug, PartialEq)]
pub struct ApprovalAsk {
    pub approval_id: String,
    pub turn: String,
    pub tool: String,
    pub title: String,
    pub body: String,
    /// The exact arguments as the kernel gave them (typed details when
    /// present, else the title and body).
    pub args: Value,
    /// The person's words that started the turn: the batch's plan.
    pub plan: String,
    /// A host-routed tool's approval (`approval_kind: "host_tool"`,
    /// UPCR-2026-035): the app that owns the tool. `tool` and `args` are
    /// then the declared name and the exact arguments.
    pub app: Option<String>,
    /// The same call ran before and its outcome is unknown.
    pub outcome_unknown: bool,
    /// The turn is not one this chat started (an external client's turn on
    /// the same session): never the shell's to answer.
    pub external: bool,
}

/// What the driver must do after a frame.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Approval(ApprovalAsk),
    /// The approval's outcome is known; the router's pending request, if
    /// any, is moot.
    ApprovalGone(String),
    /// A `peer/tool/call` of the system agent's (a host tool registered on
    /// this session, UPCR-2026-035): for the shell's relay, answered once
    /// through `reply` on this link.
    ToolCall { call: crate::ai_host::app_peers::host_tools::HostToolCall, reply: crate::ai_host::app_peers::host_tools::ToolReply },
    /// The kernel cancelled a call, or the link that carried it ended.
    ToolCancel(String),
}

/// Shell-owned context, never inferred from chat content or tool transcripts.
#[derive(Clone, Debug)]
struct StudioPreview {
    folder: String,
    app_id: String,
    instance: Option<String>,
    checks: checks::BundleChecks,
    // Keep the instance for the progress card after automation ends.
    // A later turn/started frame cannot renew a completed local build.
    live: Arc<AtomicBool>,
}

#[derive(Clone, Debug, Default)]
pub struct ChatModel {
    pub items: Vec<Item>,
    pub phase: Phase,
    /// Bumped on every visible change.
    pub generation: u64,
    /// The prompt of each turn this model saw start (for approval batches).
    prompts: Vec<(String, String)>,
    /// History omits terminal errors. Keep only redacted messages for this
    /// conversation's own prompts, in memory, keyed by turn rather than text.
    turn_errors: HashMap<String, String>,
    /// Applies only to the most recent prompt. Never inferred from history.
    recovery: Option<ContextRecovery>,
    /// Like prompts, retained across history refreshes until a new conversation.
    previews: HashMap<String, StudioPreview>,
    /// Display only. A history header is neither evidence nor a tool grant.
    historical_previews: std::collections::HashSet<String>,
    /// A rejected `turn/start` may leave no history row at all. Keep that
    /// prompt visible until the next send or a new conversation.
    rejected_start: Option<String>,
    /// Every turn id this chat started itself (its own `turn/start`), kept
    /// across a new conversation: only these turns' approvals are routed.
    own_turns: std::collections::HashSet<String>,
    /// v2 envelope segments whose saved text arrived.
    persisted: Vec<String>,
    /// v2 segments whose position comes from a delta (the first one): a
    /// segment's saved text may be recorded at a ledger position before the
    /// tool calls its deltas followed.
    streamed: Vec<String>,
    /// The turn `/new` runs ([`ChatModel::own_turn`]): the kernel's own
    /// housekeeping. None of it reaches the transcript, and until it ends
    /// what the kernel reads back is still the old conversation.
    hidden_turn: Option<String>,
    /// That turn ended: the driver reads the conversation again.
    reload_wanted: bool,
}

impl ChatModel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn phase(&self) -> &Phase {
        &self.phase
    }

    pub fn set_phase(&mut self, phase: Phase) {
        if self.phase != phase {
            self.phase = phase;
            self.changed();
        }
    }

    fn changed(&mut self) {
        self.generation += 1;
    }

    /// Something to tell the person. Kernel and provider errors land here:
    /// key-like fragments are redacted first ([`redact_secrets`]).
    pub fn notice(&mut self, text: impl Into<String>) {
        self.items.push(Item::Notice(redact_secrets(&text.into())));
        self.changed();
    }

    /// The person sent `text` as turn `turn`.
    pub fn start_turn(&mut self, turn: &str, text: &str) {
        self.recovery = None;
        self.rejected_start = None;
        self.items.push(Item::Message { role: Role::User, text: text.to_string(), turn: Some(turn.to_string()), segment: None, seq: None, speaker: None });
        self.prompts.push((turn.to_string(), text.to_string()));
        self.own_turns.insert(turn.to_string());
        self.phase = Phase::Running { turn: turn.to_string() };
        self.changed();
    }

    pub(super) fn begin_preview(&mut self, turn: &str, folder: String, app_id: String) {
        self.previews.insert(turn.to_string(), StudioPreview {
            folder, app_id, instance: None, checks: Default::default(), live: Arc::new(AtomicBool::new(true)),
        });
    }

    pub(super) fn active_preview(&self) -> Option<&str> {
        let turn = self.phase.running_turn()?;
        (self.is_own_turn(turn) && self.previews.get(turn)?.live.load(Ordering::Acquire)).then_some(turn)
    }

    pub(super) fn active_preview_folder(&self) -> Option<&str> {
        Some(&self.previews.get(self.active_preview()?)?.folder)
    }

    pub(super) fn preview_lifetime(&self, turn: &str) -> Option<Arc<AtomicBool>> {
        (self.active_preview()? == turn).then(|| self.previews[turn].live.clone())
    }

    pub(super) fn preview_target(&self, turn: &str, name: &str, args: &Value) -> Option<&str> {
        if self.active_preview()? != turn || self.preview_refusal(turn, name, args).is_some() {
            return None;
        }
        Some(&self.previews.get(turn)?.app_id)
    }

    pub(super) fn preview_instance(&self, turn: &str) -> Option<&str> {
        self.previews.get(turn)?.instance.as_deref()
    }

    /// Restrict only shell tools on locally submitted Studio turns. Ordinary
    /// chat and kernel workspace tools still use their existing permissions.
    pub(super) fn preview_refusal(&self, turn: &str, name: &str, args: &Value) -> Option<String> {
        let preview = self.previews.get(turn)?;
        if self.active_preview() != Some(turn) {
            return Some("This Studio preview request has ended.".into());
        }
        let allowed = match name {
            "studio.bundle_check" | "studio.open" => {
                args.get("app_id").is_none()
                    && args["bundle_path"].as_str().is_some_and(|p| {
                        std::path::Path::new(p) == std::path::Path::new(&preview.folder)
                    })
            }
            "studio.inspect" | "studio.input" | "studio.close" => {
                preview.instance.as_deref().is_some_and(|id| args["instance_id"] == id)
            }
            _ => false,
        };
        if !allowed && matches!(name, "studio.bundle_check" | "studio.open") {
            let folder = &preview.folder;
            return Some(format!(
                "This call did not run. Ignore folders and diagnostics from prior builds. Read {folder}/manifest.json and \
                 {folder}/main.splash. If you edited elsewhere, reapply the requested change here. \
                 Use bundle_path \"{folder}\" for studio.bundle_check and wait for it to pass before studio.open."
            ));
        }
        (!allowed).then(|| format!(
            "Build directly with app-studio. Write manifest.json and main.splash in {}, then use studio.bundle_check and studio.open with bundle_path {}. Only this preview's Studio tools are available. Skip delegation and installation.",
            preview.folder, preview.folder,
        ))
    }

    pub(super) fn preview_result(&mut self, turn: &str, fields: &Value) {
        if self.active_preview() != Some(turn) { return; }
        let Some(preview) = self.previews.get_mut(turn) else { return };
        let data = &fields["data"];
        if fields["ok"] == true && data["ready"] == true && data["bundle"]["app_id"] == preview.app_id {
            if let Some(id) = data["instance_id"].as_str().filter(|id| !id.is_empty()) {
                preview.instance = Some(id.to_string());
                self.changed();
            }
        }
    }

    /// A turn this chat started without a visible prompt (`/new`).
    pub fn own_turn(&mut self, turn: &str) {
        self.own_turns.insert(turn.to_string());
        self.hidden_turn = Some(turn.to_string());
    }

    /// The kernel is still clearing the conversation: a reload now would
    /// bring the old one back.
    pub fn clearing(&self) -> bool {
        self.hidden_turn.is_some()
    }

    /// That turn will not be heard of again (it failed to start, or the
    /// link that carried it is gone).
    pub fn forget_hidden_turn(&mut self) {
        self.hidden_turn = None;
    }

    /// Whether the hidden turn just ended, once.
    pub fn take_reload(&mut self) -> bool {
        std::mem::take(&mut self.reload_wanted)
    }

    /// Whether this chat started `turn` itself.
    pub fn is_own_turn(&self, turn: &str) -> bool {
        self.own_turns.contains(turn)
    }

    /// Whether this conversation saw its own turn fail or stop.
    pub(crate) fn turn_failed(&self, turn: &str) -> bool {
        self.turn_errors.contains_key(turn)
    }

    pub(super) fn last_prompt_turn(&self) -> Option<&str> {
        self.prompts.last().map(|(turn, _)| turn.as_str())
    }

    pub(crate) fn context_recovery(&self, turn: &str) -> Option<ContextRecovery> {
        let state = self.recovery?;
        if state == ContextRecovery::Available && self.phase != Phase::Ready { return None; }
        (self.last_prompt_turn() == Some(turn)).then_some(state)
    }

    pub(super) fn begin_compaction(&mut self, turn: &str) -> bool {
        if self.context_recovery(turn) != Some(ContextRecovery::Available) { return false; }
        self.recovery = Some(ContextRecovery::Pending);
        self.changed();
        true
    }

    pub(super) fn finish_compaction(&mut self, turn: &str, state: ContextRecovery) {
        if self.context_recovery(turn) == Some(ContextRecovery::Pending) {
            self.recovery = Some(state);
            self.changed();
        }
    }

    fn turn_error(&mut self, turn: &str, error: &Value, message: &str) {
        if self.active_preview() == Some(turn) && self.last_prompt_turn() == Some(turn) && context_limit(error) {
            self.recovery = Some(ContextRecovery::Available);
            self.end_turn(turn, Some("The Studio build stopped because the model's context limit was reached."));
        } else {
            self.end_turn(turn, Some(message));
        }
    }

    /// The prompt that started `turn`, if this model saw it.
    pub fn prompt_of(&self, turn: &str) -> Option<&str> {
        self.prompts.iter().rev().find(|(t, _)| t == turn).map(|(_, p)| p.as_str())
    }

    pub(super) fn start_rejected(&mut self, turn: &str, why: &str) {
        if self.phase.running_turn() == Some(turn) {
            self.rejected_start = Some(turn.to_string());
        }
        self.end_turn(turn, Some(&format!("The assistant could not start: {why}")));
    }

    /// The turn ended (completed, failed, interrupted or lost): back to
    /// ready, and any tool still running is marked failed.
    pub fn end_turn(&mut self, turn: &str, error: Option<&str>) {
        if let Some(preview) = self.previews.get_mut(turn) {
            preview.live.store(false, Ordering::Release);
        }
        // A local stop may get a second terminal frame. A late failure from
        // before /new still has an owned id, but its prompt has been cleared.
        let own = self.is_own_turn(turn);
        if self.turn_failed(turn) || (own && self.prompt_of(turn).is_none()) {
            return;
        }
        for item in &mut self.items {
            if let Item::Tool { status, turn: Some(t), .. } = item {
                if t == turn && *status == ToolStatus::Running {
                    *status = ToolStatus::Failed;
                }
            }
            if let Item::Approval { state, .. } = item {
                if matches!(*state, ApprovalState::Waiting | ApprovalState::External) {
                    *state = ApprovalState::Cancelled;
                }
            }
        }
        if let Some(error) = error {
            let message = redact_secrets(error);
            if own {
                self.turn_errors.insert(turn.to_string(), message.clone());
            }
            self.items.push(Item::Notice(message));
        }
        if self.phase.running_turn() == Some(turn) {
            self.phase = Phase::Ready;
        }
        self.changed();
    }

    /// The assistant's text for `turn` grows by `delta`.
    fn append_assistant(&mut self, turn: &str, delta: &str) {
        if let Some(Item::Message { role: Role::Assistant, text, turn: Some(t), segment: None, .. }) = self.items.last_mut() {
            if t == turn {
                text.push_str(delta);
                self.changed();
                return;
            }
        }
        self.items.push(Item::Message { role: Role::Assistant, text: delta.to_string(), turn: Some(turn.to_string()), segment: None, seq: None, speaker: None });
        self.changed();
    }

    fn tool_mut(&mut self, turn: &str, call_id: &str) -> Option<&mut Item> {
        self.items.iter_mut().rev().find(|i| matches!(i,
            Item::Tool { turn: Some(t), call_id: c, .. } if t == turn && c == call_id))
    }

    /// One notification for the system session. Returns what the driver
    /// must do next.
    pub fn apply(&mut self, method: &str, params: &Value) -> Vec<Effect> {
        let s = |k: &str| params.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        let turn = s("turn_id");
        let mut effects = Vec::new();
        if self.hidden_turn.as_deref() == Some(turn.as_str()) {
            let ended = matches!(method, "turn/completed" | "turn/error")
                || (method == "projection/envelope" && params["payload"]["type"].as_str() == Some("turn_terminal"));
            if ended {
                self.hidden_turn = None;
                self.reload_wanted = true;
            }
            return effects;
        }
        match method {
            "turn/started" => {
                // Another client's turn on the same conversation (Talk to
                // Octos), or the kernel confirming ours.
                if self.previews.get(&turn).is_some_and(|p| !p.live.load(Ordering::Acquire)) {
                    return effects;
                }
                if let Some(previous) = self.active_preview().filter(|t| *t != turn).map(str::to_owned) {
                    self.end_turn(&previous, Some("Another conversation interrupted the Studio build."));
                }
                self.recovery = None;
                self.phase = Phase::Running { turn };
                self.changed();
            }
            "message/delta" => self.append_assistant(&turn, &s("text")),
            "tool/started" => {
                let detail = params.get("arguments").map(brief_args).unwrap_or_default();
                self.items.push(Item::Tool { call_id: s("tool_call_id"), name: s("tool_name"), status: ToolStatus::Running, detail, turn: Some(turn), seq: None });
                self.changed();
            }
            "tool/progress" => {
                let message = s("message");
                if let Some(Item::Tool { detail, .. }) = self.tool_mut(&turn, &s("tool_call_id")) {
                    if !message.is_empty() {
                        *detail = message;
                    }
                }
                self.changed();
            }
            "tool/completed" => {
                let outcome = match params["success"].as_bool() {
                    Some(true) => ToolStatus::Done,
                    Some(false) => ToolStatus::Failed,
                    None => ToolStatus::Unknown,
                };
                let preview = s("output_preview");
                let call_id = s("tool_call_id");
                let name = s("tool_name");
                match self.tool_mut(&turn, &call_id) {
                    Some(Item::Tool { status, detail, .. }) => {
                        *status = outcome;
                        if *status == ToolStatus::Failed && !preview.is_empty() {
                            *detail = preview;
                        }
                    }
                    _ => self.items.push(Item::Tool {
                        call_id,
                        name,
                        status: outcome,
                        detail: String::new(),
                        turn: Some(turn),
                        seq: None,
                    }),
                }
                self.changed();
            }
            "user_question/requested" => {
                let questions = params.get("questions").and_then(Value::as_array).cloned().unwrap_or_default();
                let first = questions.first();
                let options = first
                    .and_then(|q| q.get("options"))
                    .and_then(Value::as_array)
                    .map(|o| o.iter().filter_map(|o| o.get("label").and_then(Value::as_str)).map(str::to_string).collect())
                    .unwrap_or_default();
                let body = first.and_then(|q| q.get("question")).and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| s("body"));
                self.items.push(Item::Question { id: s("question_id"), turn, title: s("title"), body, options, count: questions.len().max(1), answered: None });
                self.changed();
            }
            "approval/requested" => {
                let id = s("approval_id");
                let mut tool = s("tool_name");
                let title = s("title");
                let body = s("body");
                let mut args = match params.get("typed_details") {
                    Some(details) if !details.is_null() => details.clone(),
                    _ => serde_json::json!({ "title": title, "body": body }),
                };
                // A host-routed tool's approval names its owning app, the
                // declared tool and the exact arguments.
                let mut app = None;
                let mut outcome_unknown = false;
                if s("approval_kind") == "host_tool" {
                    let host = &params["typed_details"]["host_tool"];
                    if let (Some(owner), Some(name)) = (host["app"].as_str(), host["tool"].as_str()) {
                        app = Some(owner.to_string());
                        tool = name.to_string();
                        args = host["args"].clone();
                        outcome_unknown = host["outcome_unknown_before"] == true;
                    }
                }
                let external = !self.is_own_turn(&turn);
                let plan = match self.prompt_of(&turn) {
                    Some(p) if !external => p.to_string(),
                    _ if external => "An outside client's request".to_string(),
                    _ => "The system agent's request".to_string(),
                };
                let state = if external { ApprovalState::External } else { ApprovalState::Waiting };
                self.items.push(Item::Approval { id: id.clone(), tool: tool.clone(), title: title.clone(), state });
                self.changed();
                effects.push(Effect::Approval(ApprovalAsk { approval_id: id, turn, tool, title, body, args, plan, app, outcome_unknown, external }));
            }
            "approval/decided" => {
                let approved = params.get("decision").and_then(Value::as_str) == Some("approve");
                let id = s("approval_id");
                self.set_approval(&id, if approved { ApprovalState::Approved } else { ApprovalState::Denied });
                effects.push(Effect::ApprovalGone(id));
            }
            "approval/cancelled" => {
                let id = s("approval_id");
                self.set_approval(&id, ApprovalState::Cancelled);
                effects.push(Effect::ApprovalGone(id));
            }
            "turn/completed" => self.end_turn(&turn, None),
            "turn/error" => {
                let message = params.get("message").and_then(Value::as_str).filter(|m| !m.is_empty()).map(str::to_string).unwrap_or_else(|| s("code"));
                let message = if message.is_empty() { "The assistant's turn failed.".to_string() } else { message };
                self.turn_error(&turn, params, &message);
            }
            "projection/envelope" => {
                let seq = params["cursor"]["seq"].as_u64().or_else(|| params["seq"].as_u64());
                self.envelope(&turn, seq, &params["payload"]);
            }
            _ => {}
        }
        effects
    }

    /// A v2 projection envelope (the kernel sends these on the shell's
    /// link). They can arrive out of ledger order, even after the turn's
    /// `turn_terminal`, and a segment's saved text can arrive before its
    /// last deltas: each segment is ONE message found by its id (never "the
    /// last one"), placed by its ledger position, the saved text wins and
    /// later deltas of a saved segment are dropped; a segment with no text
    /// (an iteration that only called tools) shows nothing.
    fn envelope(&mut self, turn: &str, seq: Option<u64>, payload: &Value) {
        let data = &payload["data"];
        match payload["type"].as_str().unwrap_or("") {
            kind @ ("assistant_delta" | "assistant_persisted") => {
                let segment = data["assistant_segment_id"].as_str().unwrap_or("").to_string();
                let persisted = kind == "assistant_persisted";
                let text = data["text"].as_str().unwrap_or("");
                if persisted {
                    self.persisted.push(segment.clone());
                }
                // A saved segment's late delta only tells where it belongs.
                let first_delta = !persisted && !self.streamed.contains(&segment);
                let placed_by_delta = |model: &mut Self| {
                    if first_delta {
                        model.streamed.push(segment.clone());
                    }
                };
                match self.segment_index(turn, &segment) {
                    Some(i) => {
                        let saved = self.persisted.contains(&segment);
                        let mut move_to = None;
                        if let Item::Message { text: shown, seq: at, .. } = &mut self.items[i] {
                            if persisted {
                                *shown = text.to_string();
                            } else if !saved {
                                shown.push_str(text);
                            }
                            // Placed by its saved text so far: its first
                            // delta's position is where it streamed.
                            if first_delta && seq.is_some() && *at != seq {
                                *at = seq;
                                move_to = seq;
                            }
                        }
                        placed_by_delta(self);
                        if move_to.is_some() {
                            let item = self.items.remove(i);
                            self.insert_ordered(item, move_to);
                        }
                        if persisted && text.trim().is_empty() {
                            if let Some(i) = self.segment_index(turn, &segment) {
                                self.items.remove(i);
                            }
                        }
                    }
                    None if text.trim().is_empty() => return,
                    None => {
                        placed_by_delta(self);
                        let item = Item::Message { role: Role::Assistant, text: text.to_string(), turn: Some(turn.to_string()), segment: Some(segment), seq, speaker: None };
                        self.insert_ordered(item, seq);
                    }
                }
                self.changed();
            }
            "tool_start" => {
                let call_id = data["tool_call_id"].as_str().unwrap_or("").to_string();
                if self.tool_mut(turn, &call_id).is_none() {
                    let name = data["name"].as_str().or_else(|| data["tool_name"].as_str()).unwrap_or("tool").to_string();
                    let item = Item::Tool { call_id, name, status: ToolStatus::Running, detail: String::new(), turn: Some(turn.to_string()), seq };
                    self.insert_ordered(item, seq);
                    self.changed();
                }
            }
            "tool_end" => {
                let call_id = data["tool_call_id"].as_str().unwrap_or("").to_string();
                let outcome = match data["status"].as_str() {
                    Some("complete" | "completed" | "success" | "ok") => ToolStatus::Done,
                    Some("skipped" | "aborted") => ToolStatus::Cancelled,
                    Some("error" | "failed") => ToolStatus::Failed,
                    _ => ToolStatus::Unknown,
                };
                let preview = data["output_preview"].as_str().unwrap_or("").to_string();
                match self.tool_mut(turn, &call_id) {
                    Some(Item::Tool { status, detail, .. }) => {
                        *status = outcome;
                        if *status == ToolStatus::Failed && !preview.is_empty() {
                            *detail = preview;
                        }
                    }
                    _ => {
                        let name = data["name"].as_str().or_else(|| data["tool_name"].as_str()).unwrap_or("tool").to_string();
                        let detail = if outcome == ToolStatus::Failed { preview } else { String::new() };
                        let item = Item::Tool { call_id, name, status: outcome, detail, turn: Some(turn.to_string()), seq };
                        self.insert_ordered(item, seq);
                    }
                }
                self.changed();
            }
            "turn_terminal" => {
                if data["outcome"] == "completed" {
                    self.end_turn(turn, None);
                } else {
                    let message = data["error"]["message"].as_str().unwrap_or("The assistant's turn did not complete.");
                    self.turn_error(turn, &data["error"], message);
                }
            }
            _ => {}
        }
    }

    /// The message of `segment` in `turn`, if one is shown.
    fn segment_index(&self, turn: &str, segment: &str) -> Option<usize> {
        self.items.iter().position(|i| matches!(i, Item::Message { segment: Some(s), turn: Some(t), .. } if s == segment && t == turn))
    }

    /// Add an item made from the envelope at ledger position `seq`: before
    /// the trailing items that came from later envelopes, never before
    /// anything the shell added itself (the person's prompt, a notice).
    pub fn insert_ordered(&mut self, item: Item, seq: Option<u64>) {
        let mut at = self.items.len();
        if let Some(seq) = seq {
            while at > 0 {
                let later = match &self.items[at - 1] {
                    Item::Message { seq: Some(s), .. } | Item::Tool { seq: Some(s), .. } => *s > seq,
                    _ => false,
                };
                if !later {
                    break;
                }
                at -= 1;
            }
        }
        self.items.insert(at, item);
    }

    fn set_approval(&mut self, id: &str, to: ApprovalState) {
        for item in &mut self.items {
            if let Item::Approval { id: i, state, .. } = item {
                if i == id && matches!(*state, ApprovalState::Waiting | ApprovalState::External) {
                    *state = to.clone();
                }
            }
        }
        self.changed();
    }

    /// An approval of another client's turn (shown read-only).
    pub fn is_external_approval(&self, id: &str) -> bool {
        self.items.iter().any(|i| matches!(i, Item::Approval { id: i, state: ApprovalState::External, .. } if i == id))
    }

    /// The router decided (the person, a rule or developer mode).
    pub fn approval_decided(&mut self, id: &str, approved: bool) {
        self.set_approval(id, if approved { ApprovalState::Approved } else { ApprovalState::Denied });
    }

    /// The person answered a question from the pane.
    pub fn question_answered(&mut self, id: &str, answer: &str) {
        for item in &mut self.items {
            if let Item::Question { id: i, answered, .. } = item {
                if i == id {
                    *answered = Some(answer.to_string());
                }
            }
        }
        self.changed();
    }

    /// The question waiting for the person, if any.
    pub fn open_question(&self) -> Option<(&str, usize)> {
        self.items.iter().rev().find_map(|i| match i {
            Item::Question { id, answered: None, count, .. } => Some((id.as_str(), *count)),
            _ => None,
        })
    }

    /// A failed refresh cannot confirm the session still ends at this build.
    pub(super) fn history_unavailable(&mut self, why: &str) {
        self.recovery = None;
        self.notice(format!("Could not load the conversation: {why}"));
    }

    /// The transcript from `session/hydrate` (`result.messages`), replacing
    /// what the pane showed. Rows are `{role, content, thread_id?,
    /// turn_id?}` ([`history_turn`]); a tool row is named by [`ToolNames`].
    pub fn load_history(&mut self, messages: &Value) {
        let rows = messages.as_array().map(Vec::as_slice).unwrap_or(&[]);
        // A different client can advance the session while this pane is
        // closed. History can invalidate a local recovery, never create one.
        if self.recovery.is_some() {
            let latest = rows.iter().rev().find(|row| row["role"] == "user").and_then(history_turn);
            if latest.as_deref() != self.last_prompt_turn() {
                self.recovery = None;
            }
        }
        let mut tools = ToolNames::new(&self.items, rows);
        self.historical_previews.clear();
        let mut items = Vec::new();
        // The turn of a `/new` the rows just passed.
        let mut after_new: Option<Option<String>> = None;
        for row in rows {
            // The shell's note to the system agent is not the person's words.
            let content = row.get("content").and_then(Value::as_str).unwrap_or("");
            let text = crate::agents::strip_note(content).to_string();
            let turn = history_turn(row);
            let role = row.get("role").and_then(Value::as_str).unwrap_or("");
            if role == "user" && content.starts_with(PREVIEW_HEADER) {
                if let Some(id) = turn.as_ref().filter(|id| !self.is_own_turn(id)) {
                    let marker = format!("The folder for this turn only is {}.", preview_folder(id));
                    if content.split_once('\n').is_some_and(|(note, _)| note.contains(&marker)) {
                        self.historical_previews.insert(id.clone());
                    }
                }
            }
            // The kernel keeps its own `/new` and "Session cleared.": neither
            // is the conversation.
            if role == "user" && text.trim() == "/new" {
                after_new = Some(turn);
                continue;
            }
            if let Some(new_turn) = after_new.take() {
                if role == "assistant" && ((new_turn.is_some() && new_turn == turn) || text.trim_start().starts_with("Session cleared")) {
                    continue;
                }
            }
            match role {
                "user" => items.push(Item::Message { role: Role::User, text, turn, segment: None, seq: None, speaker: None }),
                "assistant" if !text.trim().is_empty() => items.push(Item::Message { role: Role::Assistant, text, turn, segment: None, seq: None, speaker: None }),
                "tool" => {
                    let (name, prior) = tools.resolve(row, turn.as_deref());
                    items.push(Item::Tool {
                        call_id: row.get("tool_call_id").and_then(Value::as_str).unwrap_or("").to_string(),
                        status: ToolStatus::from_history(row, &name, content, prior),
                        name,
                        detail: String::new(),
                        turn,
                        seq: None,
                    });
                }
                _ => {}
            }
        }
        // Keep a question or approval still open, a rejected prompt and live
        // items of an in-flight turn whose pre-turn hydrate arrived late.
        let running_turn = self.phase.running_turn().map(str::to_string);
        for item in std::mem::take(&mut self.items) {
            let item_turn = match &item {
                Item::Message { turn, .. } | Item::Tool { turn, .. } => turn.as_deref(),
                _ => None,
            };
            let local_row = item_turn.is_some()
                && (item_turn == running_turn.as_deref() || item_turn == self.rejected_start.as_deref())
                && !items.iter().any(|existing| match (existing, &item) {
                    (Item::Message { role: r1, turn: t1, .. }, Item::Message { role: r2, turn: t2, .. }) => r1 == r2 && t1 == t2,
                    (Item::Tool { call_id: c1, .. }, Item::Tool { call_id: c2, .. }) => !c1.is_empty() && c1 == c2,
                    _ => false,
                });
            let keep = local_row
                || match &item {
                    Item::Question { answered: None, .. } => true,
                    Item::Approval { state: ApprovalState::Waiting | ApprovalState::External, .. } => true,
                    _ => false,
                };
            if keep {
                items.push(item);
            }
        }
        // Walk backwards so each error follows its turn's final visible row,
        // even if some answer text or tools were saved before the failure.
        if !self.turn_errors.is_empty() {
            let mut errors: HashMap<_, _> = self.turn_errors.iter().collect();
            let mut restored = Vec::with_capacity(items.len() + errors.len());
            for item in items.into_iter().rev() {
                if let Item::Message { turn: Some(t), .. } | Item::Tool { turn: Some(t), .. } = &item {
                    if let Some(message) = errors.remove(t) {
                        restored.push(Item::Notice(message.clone()));
                    }
                }
                restored.push(item);
            }
            restored.reverse();
            items = restored;
        }
        self.items = items;
        self.changed();
    }

    /// New conversation: the transcript is cleared at once.
    pub fn clear(&mut self) {
        self.items.clear();
        self.prompts.clear();
        self.turn_errors.clear();
        self.recovery = None;
        self.previews.clear();
        self.historical_previews.clear();
        self.rejected_start = None;
        self.changed();
    }
}

/// A history row's turn: its `turn_id`, else its `thread_id`. octos's
/// `session/hydrate` rows have no `turn_id` (its `HydratedMessage` leaves it
/// unset), but every row a turn persists carries `thread_id` = that turn's
/// id (`pre_stamp_turn_thread_id`); the broker's rows for a turn the kernel
/// never recorded carry `turn_id`.
pub fn history_turn(row: &Value) -> Option<String> {
    row.get("turn_id").and_then(Value::as_str).or_else(|| row.get("thread_id").and_then(Value::as_str)).map(str::to_string)
}

fn tool_name(row: &Value) -> Option<&str> {
    row["name"].as_str().or_else(|| row["tool_name"].as_str()).filter(|n| !n.is_empty())
}

struct ShownTool<'a> {
    name: &'a str,
    call_id: &'a str,
    status: &'a ToolStatus,
}

/// Prefer a history row's own name. The pinned kernel sends `tool_name`
/// when the matching call is still available. For older rows, keep the
/// names already shown in this turn, in order, only if their count matches.
/// Otherwise use "tool" to avoid borrowing a name from another call.
pub struct ToolNames<'a> {
    /// The calls the replaced transcript showed, per turn, in order.
    shown: HashMap<&'a str, Vec<ShownTool<'a>>>,
    /// How many tool rows the history has per turn.
    rows: HashMap<String, usize>,
    /// How many of a turn's rows were named so far.
    named: HashMap<String, usize>,
}

impl<'a> ToolNames<'a> {
    /// For `rows` (the history) replacing `items` (the transcript).
    pub fn new(items: &'a [Item], rows: &[Value]) -> Self {
        let mut shown: HashMap<&str, Vec<ShownTool>> = HashMap::new();
        for item in items {
            if let Item::Tool { name, call_id, status, turn: Some(turn), .. } = item {
                shown.entry(turn).or_default().push(ShownTool { name, call_id, status });
            }
        }
        let mut per_turn: HashMap<String, usize> = HashMap::new();
        for row in rows.iter().filter(|r| r.get("role").and_then(Value::as_str) == Some("tool")) {
            if let Some(turn) = history_turn(row) {
                *per_turn.entry(turn).or_default() += 1;
            }
        }
        ToolNames { shown, rows: per_turn, named: HashMap::new() }
    }

    /// The name of `row`, the next tool row of `turn`.
    pub fn name(&mut self, row: &Value, turn: Option<&str>) -> String {
        self.resolve(row, turn).0
    }

    fn resolve(&mut self, row: &Value, turn: Option<&str>) -> (String, ToolStatus) {
        let own = tool_name(row);
        let fallback = || (own.unwrap_or("tool").to_string(), ToolStatus::Unknown);
        let Some(turn) = turn.filter(|t| !t.is_empty()) else { return fallback() };
        let Some(calls) = self.shown.get(turn) else { return fallback() };
        let next = self.named.entry(turn.to_string()).or_default();
        let at = *next;
        *next += 1;

        // IDs may repeat across turns. An explicit id must match a single
        // call in this turn, even when history arrives in a different order.
        let id = row["tool_call_id"].as_str().filter(|s| !s.is_empty());
        let call = if let Some(id) = id {
            let mut matching = calls.iter().filter(|c| c.call_id == id);
            let first = matching.next();
            first.filter(|_| matching.next().is_none())
        } else if self.rows.get(turn) == Some(&calls.len()) {
            calls.get(at)
        } else {
            None
        };
        let Some(call) = call.filter(|c| own.is_none_or(|name| name == c.name)) else { return fallback() };
        // Older history lacks ids. A repeated tool with mixed outcomes is
        // ambiguous even when the whole turn is present.
        let ambiguous = id.is_none() && calls.iter().any(|c| c.name == call.name && c.status != call.status);
        let status = if ambiguous || *call.status == ToolStatus::Running {
            ToolStatus::Unknown
        } else {
            call.status.clone()
        };
        (call.name.to_string(), status)
    }
}

/// A provider's error as the person may see it: every word that carries a
/// key, or a visible piece of one, becomes `[key]`. Providers quote a masked
/// key back ("Your api key: ****fcb0 is invalid", "sk-proj-****abcd"), and
/// the kernel passes their error bodies on verbatim.
///
/// Redacted: a word with a run of two or more `*` (a masked key); a word
/// that starts like a key (`sk-`, `sk_`, `pk-`, `rk-`, `gsk_`, `xai-`,
/// `AIza`, `ghp_`, `github_pat_`); the word after `Bearer`; and a long
/// opaque token (24+ letters and digits, both present, no other shape it
/// could be: a UUID stays, request ids are useful).
pub fn redact_secrets(text: &str) -> String {
    const PREFIXES: &[&str] = &["sk-", "sk_", "pk-", "rk-", "gsk_", "xai-", "AIza", "ghp_", "github_pat_"];
    fn token_char(c: char) -> bool {
        c.is_ascii_alphanumeric() || matches!(c, '*' | '-' | '_' | '.' | '+' | '/' | '=')
    }
    fn uuid(t: &str) -> bool {
        let parts: Vec<&str> = t.split('-').collect();
        parts.iter().map(|p| p.len()).eq([8usize, 4, 4, 4, 12]) && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_hexdigit()))
    }
    fn keyish(t: &str) -> bool {
        let t = t.trim_matches(|c| c == '.' || c == '-' || c == '_' || c == '/' || c == '=');
        if t.is_empty() || uuid(t) {
            return false;
        }
        if t.contains("**") || PREFIXES.iter().any(|p| t.starts_with(p) && t.len() > p.len() + 3) {
            return true;
        }
        let alnum = t.chars().filter(|c| c.is_ascii_alphanumeric()).count();
        alnum >= 24 && t.chars().any(|c| c.is_ascii_digit()) && t.chars().any(|c| c.is_ascii_alphabetic()) && !t.contains('.') && !t.contains('/')
    }
    let mut out = String::with_capacity(text.len());
    let mut after_bearer = false;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if token_char(c) {
            let end = rest.find(|c: char| !token_char(c)).unwrap_or(rest.len());
            let token = &rest[..end];
            if after_bearer || keyish(token) {
                out.push_str("[key]");
            } else {
                out.push_str(token);
            }
            after_bearer = token.eq_ignore_ascii_case("bearer");
            rest = &rest[end..];
        } else {
            out.push(c);
            // `Bearer <token>`: only a space in between.
            if c != ' ' {
                after_bearer = false;
            }
            rest = &rest[c.len_utf8()..];
        }
    }
    out
}

/// One short line for a tool call's arguments ("path: notes.md").
pub fn brief_args(args: &Value) -> String {
    match args {
        Value::Object(map) => map
            .iter()
            .take(3)
            .map(|(k, v)| {
                let v = match v {
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                };
                let v: String = v.chars().take(60).collect();
                format!("{k}: {v}")
            })
            .collect::<Vec<_>>()
            .join(" \u{00b7} "),
        Value::Null => String::new(),
        other => other.to_string().chars().take(80).collect(),
    }
}
