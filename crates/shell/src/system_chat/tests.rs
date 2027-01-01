//! The system chat against a scripted kernel connection: streaming
//! assembly, tool-call status, questions, interrupt, history, new
//! conversation, reconnect-and-resume after a kernel restart, approvals
//! through the router, and the command-execution switch.

use super::grants::{self, CommandGesture, GrantStore};
use super::model::{ApprovalState, ChatModel, ContextRecovery, Effect, Item, Phase, Role, ToolStatus};
use super::session::{Closed, Command, Connector, Driver, Link, Recv, SystemHost, Unavailable, SYSTEM_SESSION};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What the fake kernel saw and will say.
#[derive(Default)]
struct Script {
    /// Every request the driver sent (method, params).
    sent: Vec<(String, Value)>,
    /// Frames waiting for the driver.
    inbox: VecDeque<String>,
    /// History `session/hydrate` answers with.
    history: Value,
    history_unavailable: bool,
    /// Close the link at the next receive (a kernel restart).
    close: Option<Closed>,
    connects: usize,
    /// `connect` answers this instead of a link.
    unavailable: Option<Unavailable>,
    /// `session/open` fails with this message.
    open_error: Option<String>,
    /// Reject the next `peer/tools/register`.
    register_error: Option<String>,
    /// Reject the next `turn/start` before a prompt reaches history.
    start_error: Option<String>,
    compact_reply: Value,
    /// Never answer `session/compact`: a kernel that hangs in it.
    compact_unanswered: bool,
    opened_workspace: Option<String>,
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Script>>);

impl Fake {
    fn s(&self) -> std::sync::MutexGuard<'_, Script> {
        self.0.lock().unwrap()
    }
    fn notify(&self, method: &str, params: Value) {
        self.notify_session(SYSTEM_SESSION, method, params);
    }
    fn notify_session(&self, session_id: &str, method: &str, mut params: Value) {
        params["session_id"] = json!(session_id);
        self.s().inbox.push_back(json!({"jsonrpc": "2.0", "method": method, "params": params}).to_string());
    }
    fn sent(&self, method: &str) -> Vec<Value> {
        self.s().sent.iter().filter(|(m, _)| m == method).map(|(_, p)| p.clone()).collect()
    }
}

struct FakeLink(Fake);

impl Link for FakeLink {
    fn send(&mut self, frame: String) -> Result<(), Closed> {
        let v: Value = serde_json::from_str(&frame).unwrap();
        let method = v["method"].as_str().unwrap().to_string();
        let mut s = self.0.s();
        s.sent.push((method.clone(), v["params"].clone()));
        let id = v["id"].clone();
        let reply = match method.as_str() {
            "session/open" => match &s.open_error {
                Some(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": e}}),
                None => {
                    let opened_sid = v["params"]["session_id"].as_str().unwrap_or(SYSTEM_SESSION);
                    json!({"jsonrpc": "2.0", "id": id, "result": {"opened": {"session_id": opened_sid, "workspace_root": s.opened_workspace}}})
                }
            },
            "peer/tools/register" if s.register_error.is_some() =>
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": s.register_error.take()}}),
            "session/hydrate" | "session/messages_page" if s.history_unavailable =>
                json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": "history unavailable"}}),
            "session/hydrate" => json!({"jsonrpc": "2.0", "id": id, "result": {"messages": s.history.clone()}}),
            "session/compact" if s.compact_unanswered => return Ok(()),
            "session/compact" => {
                let mut reply = s.compact_reply.clone();
                reply["id"] = id;
                reply
            }
            "turn/start" if s.start_error.is_some() => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32000, "message": s.start_error.take()}}),
            _ => json!({"jsonrpc": "2.0", "id": id, "result": {}}),
        };
        s.inbox.push_back(reply.to_string());
        Ok(())
    }
    fn recv(&mut self, _wait: Duration) -> Recv {
        let mut s = self.0.s();
        if let Some(closed) = s.close.take() {
            return Recv::Closed(closed);
        }
        match s.inbox.pop_front() {
            Some(f) => Recv::Frame(f),
            None => Recv::Idle,
        }
    }
}

struct FakeConnector(Fake);

impl Connector for FakeConnector {
    fn connect(&mut self) -> Result<Box<dyn Link>, Unavailable> {
        let mut s = self.0.s();
        s.connects += 1;
        if let Some(u) = s.unavailable.clone() {
            return Err(u);
        }
        Ok(Box::new(FakeLink(self.0.clone())))
    }
}

/// The system session's grants as a test sets them (and a token it never sends).
#[derive(Clone, Default)]
struct Grants(Arc<Mutex<(Vec<Value>, Option<String>)>>);

impl SystemHost for Grants {
    fn prepare_preview(&self, folder: &str) -> Result<super::session::PreviewSource, String> {
        use super::session::PreviewSource;
        match folder {
            "studio-test" => Ok(PreviewSource::New),
            "studio-revision" | "studio-next" => Ok(PreviewSource::Saved),
            _ => panic!("unexpected test folder {folder}"),
        }
    }
    fn declarations(&self) -> Vec<Value> {
        self.0.lock().unwrap().0.clone()
    }
}

fn driver() -> (Driver, Fake) {
    let (d, fake, _) = driver_with(Grants::default());
    (d, fake)
}

fn driver_with(grants: Grants) -> (Driver, Fake, Grants) {
    let fake = Fake::default();
    (Driver::with_system_host(Box::new(FakeConnector(fake.clone())), Box::new(grants.clone())), fake, grants)
}

/// Step until nothing is left to read.
fn settle(d: &mut Driver) {
    for _ in 0..20 {
        d.step(Duration::ZERO);
    }
}

fn opened() -> (Driver, Fake) {
    let (mut d, fake) = driver();
    d.command(Command::Open);
    settle(&mut d);
    assert_eq!(d.model.phase(), &Phase::Ready);
    (d, fake)
}

fn text_of(model: &ChatModel, role: Role) -> Vec<String> {
    model.items.iter().filter_map(|i| match i {
        Item::Message { role: r, text, .. } if *r == role => Some(text.clone()),
        _ => None,
    }).collect()
}

// ---------------------------------------------------------------- the model

#[test]
fn deltas_assemble_the_answer_of_their_turn() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "What's on today?");
    for piece in ["You have ", "two ", "meetings."] {
        m.apply("message/delta", &json!({"turn_id": "t1", "text": piece}));
    }
    assert_eq!(text_of(&m, Role::Assistant), ["You have two meetings."]);
    assert_eq!(m.phase().running_turn(), Some("t1"));
    m.apply("turn/completed", &json!({"turn_id": "t1"}));
    assert_eq!(m.phase(), &Phase::Ready);
    // The next turn's text starts a new message.
    m.start_turn("t2", "And tomorrow?");
    m.apply("message/delta", &json!({"turn_id": "t2", "text": "Nothing."}));
    assert_eq!(text_of(&m, Role::Assistant), ["You have two meetings.", "Nothing."]);
}

#[test]
fn v2_envelopes_stream_and_the_saved_text_wins() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "hi");
    let env = |kind: &str, text: &str| json!({"turn_id": "t1", "payload": {"type": kind, "data": {"assistant_segment_id": "s1", "text": text}}});
    m.apply("projection/envelope", &env("assistant_delta", "Hel"));
    m.apply("projection/envelope", &env("assistant_delta", "lo"));
    m.apply("projection/envelope", &env("assistant_persisted", "Hello!"));
    m.apply("projection/envelope", &env("assistant_delta", "late"));
    assert_eq!(text_of(&m, Role::Assistant), ["Hello!"]);
    m.apply("projection/envelope", &json!({"turn_id": "t1", "payload": {"type": "turn_terminal", "data": {"outcome": "completed"}}}));
    assert_eq!(m.phase(), &Phase::Ready);
}

/// The frames a real kernel (octos e045c727, stdio) sent for one turn that
/// streamed, called `peer_list`, then answered, in the order it sent them:
/// `turn_terminal` first, a segment's saved text before its last deltas,
/// the second segment saved before the tool ran. The live run showed the
/// same text twice, a partial row ("There's no peer available for") left
/// behind, and an empty "Assistant" row between them.
#[test]
fn out_of_order_envelopes_make_one_message_per_segment_in_ledger_order() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "list peers");
    let a = "t1:iteration:1";
    let b = "t1:iteration:2";
    let env = |cursor: u64, kind: &str, data: Value| json!({"turn_id": "t1", "cursor": {"seq": cursor}, "payload": {"type": kind, "data": data}});
    let text = |segment: &str, text: &str| json!({"assistant_segment_id": segment, "text": text});
    let frames = [
        env(30, "turn_terminal", json!({"outcome": "completed"})),
        env(7, "user_message", json!({"text": "list peers"})),
        env(8, "assistant_delta", text(a, "There's no peer ")),
        env(9, "assistant_persisted", text(a, "There's no peer available for that yet. Let me check.")),
        env(10, "assistant_delta", text(a, "available for ")),
        env(11, "assistant_delta", text(a, "that yet. Let me check.")),
        env(12, "assistant_persisted", text(b, "Here are both results: done.")),
        env(16, "tool_start", json!({"tool_call_id": "call_1", "name": "peer_list"})),
        env(18, "tool_end", json!({"tool_call_id": "call_1", "status": "complete", "output_preview": "(no peers staged)"})),
        env(24, "assistant_delta", text(b, "Here are ")),
        env(25, "assistant_delta", text(b, "both results: ")),
        env(26, "assistant_delta", text(b, "done.")),
    ];
    for frame in &frames {
        m.apply("projection/envelope", frame);
    }
    assert_eq!(text_of(&m, Role::Assistant), ["There's no peer available for that yet. Let me check.", "Here are both results: done."]);
    assert_eq!(m.phase(), &Phase::Ready);
    // You, the first answer, the tool, the second answer: nothing else.
    let shape: Vec<String> = m.items.iter().map(|i| match i {
        Item::Message { role: Role::User, .. } => "you".to_string(),
        Item::Message { text, .. } => format!("assistant:{}", &text[..9]),
        Item::Tool { name, status, .. } => format!("tool:{name}:{status:?}"),
        other => format!("{other:?}"),
    }).collect();
    assert_eq!(shape, ["you", "assistant:There's n", "tool:peer_list:Done", "assistant:Here are "]);
}

/// An iteration that only called tools saves an empty segment: no empty
/// "Assistant" row; and text that only streamed is shown until it is saved.
#[test]
fn an_empty_segment_shows_nothing_and_streamed_text_shows_before_it_is_saved() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "hi");
    let env = |cursor: u64, kind: &str, segment: &str, text: &str| json!({"turn_id": "t1", "cursor": {"seq": cursor}, "payload": {"type": kind, "data": {"assistant_segment_id": segment, "text": text}}});
    m.apply("projection/envelope", &env(3, "assistant_persisted", "s1", ""));
    assert!(text_of(&m, Role::Assistant).is_empty());
    m.apply("projection/envelope", &env(5, "assistant_delta", "s2", "Work"));
    m.apply("projection/envelope", &env(6, "assistant_delta", "s2", "ing"));
    assert_eq!(text_of(&m, Role::Assistant), ["Working"]);
    // Saved empty after all (the text was withdrawn): the row goes.
    m.apply("projection/envelope", &env(7, "assistant_persisted", "s2", " "));
    assert!(text_of(&m, Role::Assistant).is_empty());
}

/// A provider's 401 as the kernel passes it on (the live run's, with its
/// masked key tail): the person never sees a piece of the key.
#[test]
fn provider_errors_are_shown_without_key_fragments() {
    use super::model::redact_secrets;
    let raw = r#"Authentication failed for deepseek@api/deepseek-v4-flash - check your API key (HTTP 401 - {"error":{"message":"Authentication Fails, Your api key: ****fcb0 is invalid (request_id: 0a94e4b1-824d-456b-942a-d4a7f2f84553)","type":"authentication_error"}})"#;
    let shown = redact_secrets(raw);
    assert!(!shown.contains("fcb0"), "{shown}");
    assert!(shown.contains("Your api key: [key] is invalid"), "{shown}");
    assert!(shown.contains("deepseek@api/deepseek-v4-flash") && shown.contains("0a94e4b1-824d-456b-942a-d4a7f2f84553"), "the rest stays: {shown}");
    for (input, gone) in [
        ("Incorrect API key provided: sk-proj-****abcd.", "abcd"),
        ("Authorization: Bearer abcDEF123ghiJKL456", "abcDEF"),
        ("key sk-ant-api03-Zx9Qw8Er7Ty6 rejected", "Zx9Qw8"),
        ("token 9f8e7d6c5b4a39281706f5e4d3c2b1a0ffeeddcc", "9f8e7d6c5b4a"),
    ] {
        let shown = redact_secrets(input);
        assert!(!shown.contains(gone) && shown.contains("[key]"), "{input} -> {shown}");
    }
    assert_eq!(redact_secrets("The model gpt-4o-mini timed out after 30 s."), "The model gpt-4o-mini timed out after 30 s.");
    // The model's own notices go through it.
    let mut m = ChatModel::new();
    m.start_turn("t1", "hi");
    m.apply("turn/error", &json!({"turn_id": "t1", "message": raw}));
    assert!(m.items.iter().any(|i| matches!(i, Item::Notice(n) if n.contains("[key]") && !n.contains("fcb0"))));
}

#[test]
fn tool_calls_carry_their_status() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "read my notes");
    m.apply("tool/started", &json!({"turn_id": "t1", "tool_call_id": "c1", "tool_name": "read_file", "arguments": {"path": "notes.md"}}));
    m.apply("tool/started", &json!({"turn_id": "t1", "tool_call_id": "c2", "tool_name": "web_fetch", "arguments": {"url": "https://example.org"}}));
    let status = |m: &ChatModel, id: &str| m.items.iter().find_map(|i| match i {
        Item::Tool { call_id, status, detail, .. } if call_id == id => Some((status.clone(), detail.clone())),
        _ => None,
    }).unwrap();
    assert_eq!(status(&m, "c1"), (ToolStatus::Running, "path: notes.md".into()));
    m.apply("tool/progress", &json!({"turn_id": "t1", "tool_call_id": "c2", "message": "fetching"}));
    assert_eq!(status(&m, "c2").1, "fetching");
    m.apply("tool/completed", &json!({"turn_id": "t1", "tool_call_id": "c1", "tool_name": "read_file", "success": true}));
    m.apply("tool/completed", &json!({"turn_id": "t1", "tool_call_id": "c2", "tool_name": "web_fetch", "success": false, "output_preview": "404"}));
    assert_eq!(status(&m, "c1").0, ToolStatus::Done);
    assert_eq!(status(&m, "c2"), (ToolStatus::Failed, "404".into()));
    // A tool still running when its turn ends did not finish.
    m.apply("tool/started", &json!({"turn_id": "t1", "tool_call_id": "c3", "tool_name": "grep"}));
    m.apply("turn/error", &json!({"turn_id": "t1", "code": "x", "message": "The provider refused."}));
    assert_eq!(status(&m, "c3").0, ToolStatus::Failed);
    assert!(matches!(m.items.last(), Some(Item::Notice(n)) if n == "The provider refused."));
}

#[test]
fn history_replaces_the_transcript_and_keeps_what_is_still_open() {
    let mut m = ChatModel::new();
    m.notice("old");
    m.apply("user_question/requested", &json!({"turn_id": "t9", "question_id": "q1", "title": "Which?", "body": "b",
        "questions": [{"header": "h", "question": "Which Edward?", "options": [{"label": "Edward A", "description": ""}, {"label": "Edward B", "description": ""}]}]}));
    m.load_history(&json!([
        {"seq": 1, "role": "user", "content": "hello"},
        {"seq": 2, "role": "assistant", "content": "Hi there."},
        {"seq": 3, "role": "tool", "content": "{}", "name": "read_file", "is_error": false},
        {"seq": 4, "role": "system", "content": "ignored"},
    ]));
    assert_eq!(text_of(&m, Role::User), ["hello"]);
    assert_eq!(text_of(&m, Role::Assistant), ["Hi there."]);
    assert!(m.items.iter().any(|i| matches!(i, Item::Tool { name, status: ToolStatus::Done, .. } if name == "read_file")));
    assert!(!m.items.iter().any(|i| matches!(i, Item::Notice(_))), "notices are not history");
    assert_eq!(m.open_question(), Some(("q1", 1)), "an open question survives a reload");
}

fn studio_session() -> String {
    super::session::studio_session_id("dev.studio.test")
}

fn studio_call_in(fake: &Fake, session_id: &str, turn: &str, id: &str, name: &str, args: Value) {
    fake.notify_session(session_id, "peer/tool/call", json!({
        "turn_id":turn, "call_id":id, "tool_call_id":format!("tc-{id}"), "args_digest":"d",
        "name":name, "app":name.split('.').next().unwrap(),
        "caller":{"kind":"system", "session_id":session_id, "turn_id":turn},
        "args":args, "risk":"destructive", "confirm_required":false, "timeout_ms":30000, "tools_version":1,
    }));
}

fn studio_call(fake: &Fake, turn: &str, id: &str, name: &str, args: Value) {
    studio_call_in(fake, &studio_session(), turn, id, name, args);
}

fn start_preview(d: &mut Driver) {
    d.command(Command::SendNoted {
        text: "Build a counter".into(), turn: "build".into(),
        note: super::session::TurnNote::StudioPreview {
            folder: "studio-test".into(), app_id: "dev.studio.test".into(), style: "Simple".into(),
        },
    });
    settle(d);
}

// Octos truncates the provider body at 200 characters, then appends lane details.
const STUDIO_CONTEXT_ERROR: &str = r#"HTTP 400 - {
  "error": {
    "code": "context_length_exceeded",
    "message": "Your input exceeds the context window of this model. Please adjust your input and try again.",
    "param": "input",
    "type": " [lanes: API error (test): context window exceeded]"#;

fn context_failure() -> (Driver, Fake) {
    let (mut d, fake) = opened();
    start_preview(&mut d);
    fake.notify_session(&studio_session(), "turn/error", json!({"turn_id":"build", "message":STUDIO_CONTEXT_ERROR}));
    settle(&mut d);
    (d, fake)
}

#[test]
fn studio_context_failure_hides_provider_details_and_never_retries() {
    let (d, fake) = context_failure();
    assert_eq!(d.model.context_recovery("build"), Some(ContextRecovery::Available));
    assert_eq!(super::progress_for(&d.model, "build", false), super::TurnProgress::Context {
        turn: "build".into(), state: ContextRecovery::Available,
    });
    assert!(d.model.turn_failed("build"));
    assert!(matches!(d.model.items.last(), Some(Item::Notice(text))
        if text.contains("context") && !text.contains("HTTP") && !text.contains("lanes")));
    assert_eq!(fake.sent("turn/start").len(), 1);
    assert!(fake.sent("session/compact").is_empty());
}

fn compact() -> Command {
    Command::CompactContext { turn: "build".into() }
}

fn installed() -> Value {
    installed_for(&studio_session())
}

fn installed_for(session_id: &str) -> Value {
    json!({"result": {
        "session_id": session_id, "status": "installed", "compacted": true,
        "token_estimate_before": 4000, "token_estimate_after": 1500,
    }})
}

#[test]
fn studio_context_reduction_is_explicit_single_use_and_keeps_the_transcript() {
    let (mut d, fake) = context_failure();
    let before = d.model.items.clone();
    fake.s().compact_reply = installed();
    d.command(Command::CompactContext { turn: "other".into() });
    assert!(fake.sent("session/compact").is_empty());
    d.command(compact());
    d.command(compact());
    assert_eq!(d.model.context_recovery("build"), Some(ContextRecovery::Pending));
    settle(&mut d);
    assert_eq!(d.model.context_recovery("build"), Some(ContextRecovery::Reduced));
    fake.notify_session(&studio_session(), "turn/error", json!({"turn_id":"build", "message":STUDIO_CONTEXT_ERROR}));
    settle(&mut d);
    d.command(compact());
    assert_eq!(fake.sent("session/compact"), vec![json!({
        "session_id":studio_session(), "profile_id":super::session::SYSTEM_PROFILE
    })]);
    assert_eq!(fake.sent("turn/start").len(), 1);
    assert_eq!(d.model.items, before);
    assert!(d.model.turn_failed("build"));
}

#[test]
fn studio_context_requires_the_latest_owned_preview_and_exact_provider_code() {
    for message in [
        "context_length_exceeded",
        r#"HTTP 400 - {"error":{"code":"context_length_exceeded_other"}}"#,
        r#"HTTP 400 - {"error":{"message":"context_length_exceeded","code":"max_tokens"}}"#,
    ] {
        let (mut d, fake) = opened();
        start_preview(&mut d);
        fake.notify_session(&studio_session(), "turn/error", json!({"turn_id":"build","message":message}));
        settle(&mut d);
        d.command(compact());
        assert_eq!(d.model.context_recovery("build"), None);
        assert!(fake.sent("session/compact").is_empty());
    }
    let mut m = ChatModel::new();
    m.start_turn("chat", "hello");
    m.apply("turn/error", &json!({"turn_id":"chat", "code":"context_length_exceeded"}));
    assert_eq!(m.context_recovery("chat"), None);
    m.start_turn("preview", "build");
    m.begin_preview("preview", "studio-test".into(), "dev.studio.test".into());
    m.apply("projection/envelope", &json!({"turn_id":"preview", "payload":{
        "type":"turn_terminal","data":{"outcome":"errored","error":{"code":"context_length_exceeded"}}
    }}));
    assert_eq!(m.context_recovery("preview"), Some(ContextRecovery::Available));
    m.apply("turn/started", &json!({"turn_id":"external"}));
    m.apply("turn/error", &json!({"turn_id":"external", "message":STUDIO_CONTEXT_ERROR}));
    assert_eq!(m.context_recovery("external"), None);
    assert_eq!(m.context_recovery("preview"), None);
}

#[test]
fn studio_context_checks_rpc_success_and_reduction_before_reporting_it() {
    use ContextRecovery::{Failed, Unchanged};
    for (reply, expected) in [
        (json!({"error":{"message":"private RPC details"}}), Failed),
        (json!({"result":{"session_id":studio_session(), "compacted":false, "status":"failed",
            "reason":"no_safe_semantic_boundary"}}), Unchanged),
        ({ let mut r = installed(); r["result"]["token_estimate_after"] = json!(4000); r }, Unchanged),
        ({ let mut r = installed(); r["result"]["token_estimate_after"] = Value::Null; r }, Failed),
        ({ let mut r = installed(); r["result"]["session_id"] = json!("other"); r }, Failed),
        ({ let mut r = installed(); r["result"]["status"] = json!("failed"); r }, Failed),
    ] {
        let (mut d, fake) = context_failure();
        let before = d.model.items.clone();
        fake.s().compact_reply = reply;
        d.command(compact());
        settle(&mut d);
        assert_eq!(d.model.context_recovery("build"), Some(expected));
        assert_eq!(d.model.items, before);
        assert_eq!(fake.sent("turn/start").len(), 1);
    }
}

#[test]
fn studio_context_never_queues_across_disconnects_or_reuses_a_stale_reply() {
    let (mut d, fake) = context_failure();
    d.command(Command::Close);
    d.command(compact());
    assert_eq!(fake.s().connects, 1);
    d.command(Command::Open);
    settle(&mut d);
    assert!(fake.sent("session/compact").is_empty());

    let (mut d, fake) = context_failure();
    fake.s().compact_reply = installed();
    d.command(compact());
    fake.s().close = Some(Closed { restarted:true, why:"restart".into() });
    d.step(Duration::ZERO);
    assert_eq!(d.model.context_recovery("build"), Some(ContextRecovery::Failed));

    let (mut d, fake) = context_failure();
    fake.s().compact_reply = installed();
    d.command(compact());
    d.command(Command::NewConversation);
    settle(&mut d);
    assert_eq!(d.model.context_recovery("build"), None);
    d.command(compact());
    assert_eq!(fake.sent("session/compact").len(), 1);
}

#[test]
fn studio_context_rechecks_the_latest_turn_across_a_history_refresh() {
    let (mut d, fake) = context_failure();
    fake.s().history = json!([{"role":"user","thread_id":"build","content":"Build a counter"}]);
    d.command(Command::OpenStudio);
    settle(&mut d);
    assert_eq!(d.model.context_recovery("build"), Some(ContextRecovery::Available));

    // Another client used the same Studio session while the pane was disconnected.
    d.command(Command::Close);
    fake.s().history = json!([{"role":"user","thread_id":"newer","content":"A different turn"}]);
    d.command(Command::OpenStudio);
    d.step(Duration::ZERO); // open acknowledged, Studio session open / history still in flight
    d.command(compact());
    settle(&mut d);
    d.command(compact());
    assert!(fake.sent("session/compact").is_empty());
    assert_eq!(d.model.context_recovery("build"), None);

    let (mut d, fake) = context_failure();
    d.command(Command::Close);
    fake.s().history_unavailable = true;
    d.command(Command::OpenStudio);
    settle(&mut d);
    d.command(compact());
    assert!(fake.sent("session/compact").is_empty());
    assert_eq!(d.model.context_recovery("build"), None);
}

#[test]
fn studio_preview_does_not_send_the_idea_when_workspace_setup_fails() {
    struct NoWorkspace;
    impl SystemHost for NoWorkspace {
        fn declarations(&self) -> Vec<Value> { Vec::new() }
    }
    let fake = Fake::default();
    let mut d = Driver::with_system_host(Box::new(FakeConnector(fake.clone())), Box::new(NoWorkspace));
    d.command(Command::Open);
    settle(&mut d);
    start_preview(&mut d);
    assert!(fake.sent("turn/start").is_empty());
    assert!(d.model.turn_failed("build"));
}

#[test]
#[cfg(all(unix, dev_mode, any(feature = "app-hub", native_mobile)))]
fn studio_preview_uses_a_temporary_tool_set_on_a_cold_connection() {
    let grants = Grants::default();
    grants.0.lock().unwrap().0 = vec![json!({"name":"agents.list"})];
    let (mut d, fake, _) = driver_with(grants);
    start_preview(&mut d);
    let sid = studio_session();
    let previews = ["studio.bundle_check", "studio.open", "studio.input", "studio.inspect", "studio.close"];
    assert_eq!(d.registered_tools().unwrap(), previews);
    {
        let sent = &fake.s().sent;
        let start = sent.iter().position(|(m, _)| m == "turn/start").unwrap();
        assert!(sent[..start].iter().any(|(m, p)| m == "session/open" && p["session_id"] == sid));
        assert!(sent[..start].iter().any(|(m, p)| {
            m == "session/tool_list/set"
                && p["session_id"] == sid
                && p["generic_tools"] == json!(["read_file", "write_file", "edit_file", "diff_edit", "apply_patch", "list_dir", "glob", "grep", "view_image"])
        }));
        assert!(sent[..start].iter().any(|(m, p)| {
            m == "peer/tools/register" && p["session_id"] == sid && p["tools"][0]["name"] == previews[0]
        }));
        assert_eq!(sent[start].1["session_id"], sid);
    }
    fake.notify_session(&sid, "turn/completed", json!({"turn_id":"build"}));
    settle(&mut d);
    assert_eq!(d.registered_tools().unwrap(), ["agents.list"]);
}

#[test]
#[cfg(all(unix, dev_mode, any(feature = "app-hub", native_mobile)))]
fn studio_preview_registers_validation_in_the_same_serial_phase_as_file_writes() {
    let (mut d, fake, _) = driver_with(Grants::default());
    start_preview(&mut d);
    let registrations = fake.sent("peer/tools/register");
    let tools = registrations.iter().find_map(|params| {
        params["tools"].as_array().filter(|tools| tools.iter().any(|t| t["name"] == "studio.bundle_check"))
    }).expect("preview registration");
    let check = tools.iter().find(|t| t["name"] == "studio.bundle_check").unwrap();
    // The kernel runs reads first, even if both writes precede the check.
    assert_eq!(check["risk"], "act");
    assert_eq!(check["background"], false);
    assert_eq!(check["shareable"], false);
    assert!(tools.iter().any(|t| t["name"] == "studio.inspect" && t["risk"] == "read"));
    let ordinary = crate::host_tools::studio::declarations("system");
    assert!(ordinary.iter().any(|t| t["name"] == "studio.bundle_check" && t["risk"] == "read"));
}

#[test]
#[cfg(all(unix, dev_mode, any(feature = "app-hub", native_mobile)))]
fn studio_preview_never_sends_the_idea_if_registration_fails() {
    let (mut d, fake) = opened();
    fake.s().register_error = Some("denied".into());
    d.command(Command::SendNoted {
        text: "Only for a preview".into(), turn: "build".into(),
        note: super::session::TurnNote::StudioPreview {
            folder: "studio-test".into(), app_id: "dev.studio.test".into(), style: "Simple".into(),
        },
    });
    assert!(fake.sent("turn/start").is_empty());
    settle(&mut d);
    assert!(fake.sent("turn/start").is_empty());
    assert!(d.model.turn_failed("build"));
    d.command(Command::SendNoted {
        text: "Retry".into(), turn: "retry".into(),
        note: super::session::TurnNote::StudioPreview {
            folder: "studio-test".into(), app_id: "dev.studio.test".into(), style: "Simple".into(),
        },
    });
    settle(&mut d);
    assert_eq!(fake.sent("turn/start").len(), 1);
    assert_eq!(fake.sent("turn/start")[0]["turn_id"], "retry");
    assert_eq!(fake.sent("turn/start")[0]["session_id"], studio_session());
}

#[test]
fn studio_preview_interrupted_while_registering_restores_chat_before_sending() {
    let (mut d, fake) = opened();
    d.command(Command::SendNoted {
        text: "Create counter".into(), turn: "build".into(),
        note: super::session::TurnNote::StudioPreview {
            folder: "studio-test".into(), app_id: "dev.studio.test".into(), style: "Simple".into(),
        },
    });
    d.command(Command::Interrupt);
    d.command(Command::Send("Hello".into()));
    settle(&mut d);
    assert!(d.registered_tools().unwrap_or(&[]).is_empty());
    assert_eq!(fake.sent("turn/start").len(), 1);
    assert_eq!(fake.sent("turn/start")[0]["session_id"], SYSTEM_SESSION);
    assert_eq!(fake.sent("turn/start")[0]["input"][0]["text"], "Hello");
}

#[test]
fn studio_preview_stops_on_interruption_or_a_superseding_client() {
    let sid = studio_session();
    for interrupt in [true, false] {
        let (mut d, fake) = opened();
        d.command(Command::SendNoted {
            text: "Create counter".into(), turn: "build".into(),
            note: super::session::TurnNote::StudioPreview {
                folder: "studio-test".into(), app_id: "dev.studio.test".into(), style: "Simple".into(),
            },
        });
        if interrupt {
            d.command(Command::Interrupt);
        } else {
            let mut s = fake.s();
            s.inbox.push_front(json!({"method":"turn/started","params":{
                "session_id":sid,"turn_id":"other"
            }}).to_string());
        }
        settle(&mut d);
        assert!(fake.sent("turn/start").is_empty());
        assert!(d.model.turn_failed("build"));
        if !interrupt { assert_eq!(d.model.phase().running_turn(), Some("other")); }
        fake.notify_session(&sid, "turn/started", json!({"turn_id":"build"}));
        settle(&mut d);
        assert_eq!(d.model.active_preview(), None);
        assert_ne!(d.model.phase().running_turn(), Some("build"));
    }
}

#[test]
fn studio_preview_is_limited_to_its_folder_and_ready_instance() {
    let mut model = ChatModel::new();
    let open = json!({"bundle_path":"studio-test"});
    let id = "dev.studio.test";
    model.start_turn("build", "Studio preview");
    assert_eq!(model.preview_target("build", "studio.open", &open), None);
    model.begin_preview("build", "studio-test".into(), id.into());
    assert_eq!(model.preview_target("build", "studio.open", &open), Some(id));
    assert_eq!(model.preview_target("other", "studio.open", &open), None);
    assert_eq!(model.preview_target("build", "studio.install", &open), None);
    assert_eq!(model.preview_target("build", "studio.open", &json!({"app_id":id})), None);
    let input = json!({"instance_id":"i"});
    for (app, expected) in [("different", None), (id, Some(id))] {
        model.preview_result("build", &json!({"ok":true,"data":{"ready":true,"instance_id":"i","bundle":{"app_id":app}}}));
        assert_eq!(model.preview_target("build", "studio.input", &input), expected);
    }
    let pending = model.clone();
    let live = pending.preview_lifetime("build").unwrap();
    model.end_turn("build", None);
    assert!(!live.load(std::sync::atomic::Ordering::Acquire));
    assert_eq!(pending.preview_target("build", "studio.input", &input), None);
    assert_eq!(model.preview_target("build", "studio.input", &input), None);
    assert_eq!(model.preview_instance("build"), Some("i"));
    model.start_turn("chat", "Studio preview");
    assert_eq!(model.preview_target("chat", "studio.open", &open), None);
}

#[test]
fn studio_preview_cannot_be_revived_by_replaying_a_turn_id() {
    let (mut d, fake) = opened();
    let sid = studio_session();
    start_preview(&mut d);
    let args = json!({"bundle_path":"studio-test"});
    assert!(d.model.preview_refusal("build", "studio.open", &args).is_none());
    fake.notify_session(&sid, "turn/completed", json!({"turn_id":"build"}));
    settle(&mut d);
    assert_eq!(d.model.phase(), &Phase::Ready);
    fake.notify_session(&sid, "turn/started", json!({"turn_id":"build"}));
    settle(&mut d);
    assert!(d.model.preview_refusal("build", "studio.open", &args).is_some());
}

#[test]
fn studio_preview_never_sends_a_delegation_or_install_to_the_shell() {
    let (mut d, fake) = opened();
    start_preview(&mut d);
    for (i, name) in ["agents.list", "agents.ask", "studio.install", "studio.image", "terminal.run", "studio.open", "studio.input"].iter().enumerate() {
        studio_call(&fake, "build", &format!("denied-{i}"), name, json!({"bundle_path":"unrelated","instance_id":"other"}));
        settle(&mut d);
        assert!(d.effects.is_empty(), "{name} must not prompt or run");
        let results = fake.sent("peer/tool/result");
        assert_eq!(results.len(), i + 1);
        assert_eq!(results[i]["ok"], false);
    }
    // A cross-project Studio tool call is refused before touching the shell.
    let other_studio = super::session::studio_session_id("dev.studio.other");
    studio_call_in(&fake, &other_studio, "build", "wrong-session", "studio.open", json!({"bundle_path":"studio-test"}));
    settle(&mut d);
    assert!(d.effects.is_empty());
    assert_eq!(fake.sent("peer/tool/result").last().unwrap()["error"]["kind"], "not_this_hosts_session");
    // A matching line in ordinary chat cannot change its tool policy.
    d.model.end_turn("build", None);
    d.command(Command::Send("[OctoSense Studio preview] project information".into()));
    settle(&mut d);
    let chat = fake.sent("turn/start")[1]["turn_id"].as_str().unwrap().to_string();
    studio_call_in(&fake, SYSTEM_SESSION, &chat, "ordinary", "agents.list", json!({}));
    settle(&mut d);
    assert!(matches!(d.effects.as_slice(), [Effect::ToolCall { .. }]));
}

#[test]
fn studio_preview_context_stays_out_of_history_and_requests_direct_authoring() {
    let (mut d, fake) = opened();
    start_preview(&mut d);
    let request = &fake.sent("turn/start")[0];
    let input = request["input"][0]["text"].as_str().unwrap();
    assert_eq!(crate::agents::strip_note(input), "Build a counter");
    assert!(!input.contains("apps with an agent:"));
    assert!(input.contains("Wait for studio.bundle_check to pass before calling studio.open"));
    assert!(input.contains("unique context"));
    for term in ["app-studio", "studio-test", "dev.studio.test", "main.splash", "manifest.json", "studio.bundle_check", "studio.open", "bundle_path", "studio.input", "studio.inspect", "on_render", "saved state", "set_text"] {
        assert!(input.contains(term), "missing {term}");
    }
    assert_eq!(text_of(&d.model, Role::User), ["Build a counter"]);
}

#[test]
fn studio_projects_use_isolated_sessions_narrow_tools_and_per_session_compaction() {
    let (mut d, fake) = opened();
    let run_preview = |d: &mut Driver, fake: &Fake, turn: &str, folder: &str, app_id: &str| {
        let sid = super::session::studio_session_id(app_id);
        d.command(Command::SendNoted {
            text: format!("Build {app_id}"),
            turn: turn.into(),
            note: super::session::TurnNote::StudioPreview {
                folder: folder.into(),
                app_id: app_id.into(),
                style: "Simple".into(),
            },
        });
        settle(d);
        fake.notify_session(&sid, "turn/completed", json!({"turn_id": turn}));
        settle(d);
        sid
    };

    // Project Alpha gets its own isolated Studio session with narrowed kernel tools.
    let alpha_sid = run_preview(&mut d, &fake, "t1", "studio-test", "dev.studio.alpha");
    assert!(super::session::is_studio_session(&alpha_sid));
    assert!(fake.sent("session/compact").is_empty());
    let first_req = &fake.sent("turn/start")[0];
    assert_eq!(first_req["session_id"], alpha_sid);
    let first_input = first_req["input"][0]["text"].as_str().unwrap().to_string();
    assert!(first_input.contains("view_image"));
    assert_eq!(fake.sent("session/tool_list/set").len(), 1);
    assert_eq!(fake.sent("session/tool_list/set")[0]["session_id"], alpha_sid);

    // Follow-up refinement on Alpha reuses Alpha's session without reopening or compacting.
    run_preview(&mut d, &fake, "t2", "studio-revision", "dev.studio.alpha");
    assert!(fake.sent("session/compact").is_empty());
    assert_eq!(fake.sent("session/open").iter().filter(|p| p["session_id"] == alpha_sid).count(), 1);

    // Switching to project Beta opens a distinct isolated session: no compaction needed
    // and SYSTEM_SESSION never receives any Studio turns or preview tool registrations.
    let beta_sid = run_preview(&mut d, &fake, "t3", "studio-next", "dev.studio.beta");
    assert_ne!(alpha_sid, beta_sid);
    assert!(fake.sent("session/compact").is_empty());
    assert!(fake.sent("turn/start").iter().all(|r| r["session_id"] != SYSTEM_SESSION));
    assert!(fake.sent("peer/tools/register").iter().all(|r| r["session_id"] != SYSTEM_SESSION));

    // Opening Assistant from Home reloads SYSTEM_SESSION; OpenStudio reloads Beta's session.
    d.command(Command::Open);
    settle(&mut d);
    assert_eq!(fake.sent("session/hydrate").last().unwrap()["session_id"], SYSTEM_SESSION);
    d.command(Command::OpenStudio);
    settle(&mut d);
    assert_eq!(fake.sent("session/hydrate").last().unwrap()["session_id"], beta_sid);

    // /new clears the viewed Studio session and resets its auto-compaction counter.
    d.command(Command::NewConversation);
    settle(&mut d);
    let clear_turn = fake.sent("turn/start").pop().unwrap();
    assert_eq!(clear_turn["session_id"], beta_sid);
    fake.notify_session(&beta_sid, "turn/completed", json!({"turn_id": clear_turn["turn_id"]}));
    settle(&mut d);

    // Consecutive turns on the same project auto-compact on turn 7 (after 6 uncompacted).
    let gamma_sid = run_preview(&mut d, &fake, "g1", "studio-test", "dev.studio.gamma");
    for n in 2..=6 {
        run_preview(&mut d, &fake, &format!("g{n}"), "studio-revision", "dev.studio.gamma");
    }
    assert!(fake.sent("session/compact").is_empty());
    fake.s().compact_reply = installed_for(&gamma_sid);
    run_preview(&mut d, &fake, "g7", "studio-next", "dev.studio.gamma");
    assert_eq!(fake.sent("session/compact"), vec![json!({
        "session_id": gamma_sid,
        "profile_id": super::session::SYSTEM_PROFILE,
    })]);
}

fn send_preview(d: &mut Driver, turn: &str, app_id: &str) {
    d.command(Command::SendNoted {
        text: format!("Build {app_id}"),
        turn: turn.into(),
        note: super::session::TurnNote::StudioPreview {
            // One of the folders the test host prepares.
            folder: "studio-next".into(),
            app_id: app_id.into(),
            style: "Simple".into(),
        },
    });
    settle(d);
}

fn finish_project(d: &mut Driver, fake: &Fake, app_id: &str, turn: &str) {
    let sid = super::session::studio_session_id(app_id);
    fake.notify_session(&sid, "turn/completed", json!({"turn_id": turn}));
    settle(d);
}

fn started(fake: &Fake, turn: &str) -> Option<String> {
    fake.sent("turn/start")
        .into_iter()
        .find(|r| r["turn_id"] == turn)
        .map(|r| r["input"][0]["text"].as_str().unwrap().to_string())
}

#[test]
fn a_compaction_that_never_answers_holds_no_turn() {
    let (mut d, fake) = opened();
    for n in 1..=6 {
        let turn = format!("a{n}");
        send_preview(&mut d, &turn, "dev.studio.alpha");
        finish_project(&mut d, &fake, "dev.studio.alpha", &turn);
    }

    // The kernel takes the compaction and the turn in order; the shell does
    // not wait between them, so a compaction that hangs holds nothing here.
    fake.s().compact_unanswered = true;
    send_preview(&mut d, "a7", "dev.studio.alpha");
    assert_eq!(fake.sent("session/compact").len(), 1);
    let order: Vec<String> = fake.s().sent.iter().map(|(method, _)| method.clone()).collect();
    let compact = order.iter().rposition(|m| m == "session/compact").unwrap();
    let start = order.iter().rposition(|m| m == "turn/start").unwrap();
    assert!(compact < start, "the compaction goes ahead of its turn: {order:?}");
    assert!(started(&fake, "a7").is_some());

    // Stop, then an ordinary message: it goes out on SYSTEM_SESSION.
    d.command(Command::Interrupt);
    settle(&mut d);
    d.command(Command::Send("Are you there?".into()));
    settle(&mut d);
    let last = fake.sent("turn/start").pop().unwrap();
    assert_eq!(last["session_id"], SYSTEM_SESSION);
    assert_eq!(last["input"][0]["text"], "Are you there?");
}

#[test]
fn a_refused_studio_turn_does_not_advance_the_compaction_count() {
    let (mut d, fake) = opened();
    let alpha_sid = super::session::studio_session_id("dev.studio.alpha");
    fake.s().compact_reply = installed_for(&alpha_sid);
    for n in 1..=5 {
        let turn = format!("a{n}");
        send_preview(&mut d, &turn, "dev.studio.alpha");
        finish_project(&mut d, &fake, "dev.studio.alpha", &turn);
    }

    fake.s().start_error = Some("The model is unavailable".into());
    send_preview(&mut d, "a6_fail", "dev.studio.alpha");
    assert!(fake.sent("session/compact").is_empty());
    assert_eq!(d.model.phase().running_turn(), None, "the kernel refused the turn");

    // The refused turn never ran, so the 6th accepted turn still needs no compaction.
    send_preview(&mut d, "a6", "dev.studio.alpha");
    assert!(fake.sent("session/compact").is_empty());
    finish_project(&mut d, &fake, "dev.studio.alpha", "a6");

    // The 7th turn triggers auto-compaction on Alpha's session.
    send_preview(&mut d, "a7", "dev.studio.alpha");
    assert_eq!(fake.sent("session/compact").len(), 1);
    assert_eq!(fake.sent("session/compact")[0]["session_id"], alpha_sid);
}

#[test]
fn a_failed_compaction_is_asked_for_again_and_an_unneeded_one_is_not() {
    let (mut d, fake) = opened();
    let alpha_sid = super::session::studio_session_id("dev.studio.alpha");
    for n in 1..=6 {
        let turn = format!("a{n}");
        send_preview(&mut d, &turn, "dev.studio.alpha");
        finish_project(&mut d, &fake, "dev.studio.alpha", &turn);
    }

    fake.s().compact_reply = json!({"error": {"code": -32000, "message": "compaction failed"}});
    send_preview(&mut d, "a7", "dev.studio.alpha");
    finish_project(&mut d, &fake, "dev.studio.alpha", "a7");
    assert_eq!(fake.sent("session/compact").len(), 1);

    // Compaction failed: the next turn on Alpha asks again.
    fake.s().compact_reply = json!({"result": {"session_id": alpha_sid, "compacted": false, "status": "failed"}});
    send_preview(&mut d, "a8", "dev.studio.alpha");
    finish_project(&mut d, &fake, "dev.studio.alpha", "a8");
    assert_eq!(fake.sent("session/compact").len(), 2);

    // The kernel had nothing to compact: that is an answer, not a failure.
    send_preview(&mut d, "a9", "dev.studio.alpha");
    finish_project(&mut d, &fake, "dev.studio.alpha", "a9");
    assert_eq!(fake.sent("session/compact").len(), 2);

    // A compaction whose reply is lost with the link is asked for again.
    for n in 10..=14 {
        let turn = format!("a{n}");
        send_preview(&mut d, &turn, "dev.studio.alpha");
        finish_project(&mut d, &fake, "dev.studio.alpha", &turn);
    }
    fake.s().compact_unanswered = true;
    send_preview(&mut d, "a15", "dev.studio.alpha");
    assert_eq!(fake.sent("session/compact").len(), 3);
    fake.s().close = Some(Closed { why: "restart".into(), restarted: true });
    settle(&mut d);
    d.retry_now();
    settle(&mut d);
    assert_eq!(d.model.phase(), &Phase::Ready);
    fake.s().compact_unanswered = false;
    send_preview(&mut d, "a16", "dev.studio.alpha");
    assert_eq!(fake.sent("session/compact").len(), 4);
}

#[test]
fn studio_refinement_waits_for_its_own_folder_even_when_tool_names_match() {
    let (mut d, fake) = opened();
    let sid = studio_session();
    let refine = |turn: &str, folder: &str| Command::SendNoted {
        text: "Update the heading".into(), turn: turn.into(),
        note: super::session::TurnNote::StudioPreview {
            folder: folder.into(), app_id: "dev.studio.test".into(), style: "Simple".into(),
        },
    };
    // Open and register once so the isolated session exists on this link.
    d.command(refine("seed", "studio-revision"));
    settle(&mut d);
    fake.notify_session(&sid, "turn/completed", json!({"turn_id": "seed"}));
    settle(&mut d);
    let baseline_starts = fake.sent("turn/start").len();

    // Now interrupt during registration and immediately refine with a new folder.
    d.command(refine("first", "studio-next"));
    d.command(Command::Interrupt);
    fake.s().register_error = Some("denied".into());
    d.command(refine("second", "studio-revision"));
    settle(&mut d);
    let registrations = fake.sent("peer/tools/register");
    assert_eq!(registrations.len(), 3);
    for (registration, folder) in registrations.iter().zip(["studio-revision", "studio-next", "studio-revision"]) {
        assert_eq!(registration["session_id"], sid);
        assert!(registration.get("generic_tools").is_none());
        for tool in &registration["tools"].as_array().unwrap()[..2] {
            let schema = &tool["input_schema"];
            assert_eq!(schema["required"], json!(["bundle_path"]));
            assert_eq!(schema["properties"]["bundle_path"]["enum"], json!([folder]));
            assert!(schema["properties"].get("app_id").is_none());
            assert!(tool["description"].as_str().unwrap().contains(&format!("{folder}/main.splash")));
        }
    }
    // Refusal of the new registration must not start it with the old schema.
    assert_eq!(fake.sent("turn/start").len(), baseline_starts);
    assert!(d.model.turn_failed("second"));
    d.command(refine("retry", "studio-next"));
    settle(&mut d);
    assert_eq!(fake.sent("turn/start").last().unwrap()["turn_id"], "retry");
}

#[test]
fn studio_refinement_recovers_from_a_stale_path_without_reusing_old_diagnostics() {
    let (mut d, fake) = opened();
    let sid = studio_session();
    d.model.load_history(&json!([{"seq":1, "role":"user", "content":"Keep this chat"}]));
    for (turn, folder) in [("first", "studio-revision"), ("second", "studio-next")] {
        d.command(Command::SendNoted {
            text: "Update the heading".into(), turn: turn.into(),
            note: super::session::TurnNote::StudioPreview {
                folder: folder.into(), app_id: "dev.studio.test".into(), style: "Simple".into(),
            },
        });
        settle(&mut d);
        if turn == "first" {
            d.model.preview_check_result(turn, &json!({"ok":false, "error":{"kind":"studio_app_failed",
                "message":"main.splash: unexpected closing '}' on line 42"}}));
            fake.notify_session(&sid, "turn/completed", json!({"turn_id":turn}));
            settle(&mut d);
        }
    }
    studio_call(&fake, "second", "stale", "studio.bundle_check", json!({"bundle_path":"studio-revision"}));
    settle(&mut d);
    assert!(d.effects.is_empty());
    let refused = &fake.sent("peer/tool/result")[0]["error"];
    assert_eq!(refused["kind"], "studio_preview_only");
    let message = refused["message"].as_str().unwrap();
    for hint in ["studio-next/main.splash", "studio-next/manifest.json", "reapply", "did not run"] {
        assert!(message.contains(hint), "{message}");
    }
    assert!(!message.contains("studio-revision") && !message.contains("line 42"));
    studio_call(&fake, "second", "current", "studio.bundle_check", json!({"bundle_path":"studio-next"}));
    settle(&mut d);
    assert!(matches!(d.effects.as_slice(), [Effect::ToolCall { call, .. }] if call.call_id == "current"));
    assert_eq!(text_of(&d.model, Role::User), ["Keep this chat", "Update the heading", "Update the heading"]);
}

#[test]
fn studio_refinement_uses_the_saved_copy_in_its_own_turn_folder() {
    let (mut d, fake) = opened();
    start_preview(&mut d);
    d.model.end_turn("build", None);
    d.command(Command::SendNoted {
        text: "Change only the heading".into(),
        turn: "refine".into(),
        note: super::session::TurnNote::StudioPreview {
            folder: "studio-revision".into(),
            app_id: "dev.studio.test".into(),
            style: "Simple".into(),
        },
    });
    settle(&mut d);
    let sent = fake.sent("turn/start");
    let first = sent[0]["input"][0]["text"].as_str().unwrap();
    let second = sent[1]["input"][0]["text"].as_str().unwrap();
    assert!(first.contains("for this turn only"));
    assert!(!first.contains("copied the saved revision"));
    // A fresh folder has no input files. A read of either destination may
    // return File not found, even when Studio prepared the folder correctly.
    for term in ["empty folder", "write_file", "File not found", "studio-test/manifest.json", "studio-test/main.splash"] {
        assert!(first.contains(term), "new preview missing {term}");
    }
    assert!(!first.contains("Read both files here first"));
    assert!(!second.contains("empty folder"));
    assert!(!second.contains("File not found"));
    assert!(second.contains("Read both files here first"));
    assert!(second.contains("copied the saved revision"));
    assert!(second.contains("for this turn only"));
    assert!(second.contains("studio-revision/main.splash"));
    assert!(!second.contains("studio-test"));
    assert_eq!(crate::agents::strip_note(second), "Change only the heading");
    for (folder, refused) in [("studio-test", true), ("studio-revision", false)] {
        let args = json!({"bundle_path":folder});
        assert_eq!(d.model.preview_refusal("refine", "studio.open", &args).is_some(), refused);
    }
}

#[test]
fn studio_checks_distinguish_unrelated_errors_skipped_tests_and_repairs() {
    use crate::ai_host::app_peers::host_tools::ToolOutcome;
    let passed = || ToolOutcome::Ok(json!({"app_id":"dev.studio.test","admission":"local_developer"}));
    let rejected = |reason: &str| ToolOutcome::error("studio_app_failed", reason);
    let brace = |line| rejected(&format!("main.splash: unexpected closing '}}' on line {line}"));
    let wrap = "main.splash: Label has no direct wrap property. Use flow: Flow.Right { wrap: true }";
    for (results, expected) in [
        (vec![brace(129), brace(130), brace(131), passed()],
            vec!["closing brace on line 129", "closing brace on line 130", "closing brace on line 131", "Passed"]),
        (vec![rejected("main.splash: unexpected closing '}' on line 228\nCheck for a View that may close before its indented children (line 193). sensitive details")],
            vec!["Unexpected closing brace on line 228."]),
        (vec![passed()], vec!["Passed", "No rejection was recorded"]),
        (vec![rejected(wrap), passed()], vec!["Rejected", "Label has no direct wrap property", "Passed"]),
        (vec![], vec!["No bundle check result was recorded"]),
        (vec![ToolOutcome::error("unavailable", "sensitive details")], vec!["No validator result"]),
        (vec![rejected("sensitive details")], vec!["Check failed for another reason"]),
        (vec![rejected("main.splash:191: View has flow: but closes '}' on the same line before its indented child on line 192. sensitive details"), passed()],
            vec!["Container closed before indented children on line 191.", "Passed"]),
        (vec![rejected("main.splash: pixel: fn(...) takes no parameters in Splash; sensitive details")],
            vec!["Invalid GPU pixel shader syntax."]),
        (vec![rejected("main.splash: ui.box.render() would stop the handler because box has no on_render. sensitive details")],
            vec!["render() targeted a view without on_render."]),
        (vec![rejected("main.splash: load() restores n after count was created. Refresh the label at the end of load(). sensitive details")],
            vec!["Deferred saved-state load did not refresh its label."]),
        (vec![rejected("main.splash: 'ok' is a reserved Splash keyword and cannot be used. sensitive details")],
            vec!["Used a reserved Splash keyword as a name."]),
        (vec![rejected("main.splash: 'ListView' is not a supported Splash widget. sensitive details")],
            vec!["Used an unsupported widget name."]),
        (vec![rejected("main.splash: ui.missing references an undeclared widget ID. sensitive details")],
            vec!["Handler referenced an undeclared ui.<id> widget."]),
        (vec![rejected("main.splash VM check failed: main.splash:14:2: variable foo not found. sensitive details")],
            vec!["Splash VM validation failed on line 14."]),
        (vec![rejected("main.splash VM check failed: script has no root widget. sensitive details")],
            vec!["Splash VM validation failed."]),
        (vec![ToolOutcome::Ok(json!({"app_id":"unrelated","admission":"local_developer"}))], vec!["No validator result"]),
    ] {
        let (mut d, fake) = opened();
        start_preview(&mut d);
        studio_call(&fake, "build", "wrong", "studio.bundle_check", json!({"bundle_path":"unrelated"}));
        settle(&mut d);
        assert!(d.effects.is_empty());
        let count = results.len();
        for (i, result) in results.into_iter().enumerate() {
            studio_call(&fake, "build", &format!("check-{i}"), "studio.bundle_check", json!({"bundle_path":"studio-test"}));
            settle(&mut d);
            let effects = std::mem::take(&mut d.effects);
            let [Effect::ToolCall { reply, .. }] = effects.as_slice() else { panic!("check should run") };
            assert!(reply.acknowledge());
            assert!(reply.finish(result));
            settle(&mut d);
        }
        let claim = "I verified the direct wrap rejection.";
        d.model.apply("message/delta", &json!({"turn_id":"build","text":claim}));
        assert!(d.model.clone().present_studio_checks(None).is_empty());
        d.model.end_turn("build", None);
        let mut visible = d.model.clone();
        let notes = visible.present_studio_checks(None);
        let replies = text_of(&visible, Role::Assistant);
        assert_eq!(replies.len(), 1);
        let summary = &replies[0];
        assert_eq!(summary.matches(" — ").count(), count);
        let mut remaining = summary.as_str();
        for phrase in expected {
            remaining = remaining.split_once(phrase).unwrap_or_else(|| panic!("missing {phrase} in {summary}")).1;
        }
        assert!(!summary.contains(claim) && !summary.contains("sensitive details"));
        assert_eq!(notes.get(&(visible.items.len()-1)).map(String::as_str), Some("build"));
        let mut expanded = d.model.clone();
        expanded.present_studio_checks(Some("build"));
        assert_eq!(text_of(&expanded, Role::Assistant), [claim, summary.as_str()]);
        assert_eq!(text_of(&d.model, Role::Assistant), [claim]);
    }
}

#[test]
fn studio_checks_stay_with_their_turn_during_refresh_and_after_clear() {
    let (mut d, fake) = opened();
    start_preview(&mut d);
    let request = &fake.sent("turn/start")[0]["input"][0]["text"];
    let input = request.as_str().unwrap().replace("studio-test", "studio-44575cf5b28512d7");
    let failure = json!({"ok":false, "error":{"kind":"studio_app_failed",
        "message":"main.splash: unexpected closing '}' on line 42"}});
    d.model.preview_check_result("build", &failure);
    d.model.end_turn("build", None);
    d.model.preview_check_result("build", &failure); // late result
    d.model.start_turn("chat", "Hello");
    d.model.end_turn("chat", None);
    let history = json!([
        {"role":"user", "thread_id":"build", "content":input},
        {"role":"assistant", "thread_id":"build", "content":"Checking now."},
        {"role":"tool", "thread_id":"build", "content":"studio.bundle_check failed (host:studio_app_failed): unrelated"},
        {"role":"assistant", "thread_id":"build", "content":"Invented wrap rejection."},
        {"role":"user", "thread_id":"chat", "content":input},
        {"role":"assistant", "thread_id":"chat", "content":"Ordinary reply."}
    ]);
    d.model.load_history(&history);
    let mut visible = d.model.clone();
    assert_eq!(visible.present_studio_checks(None).len(), 1);
    assert_eq!(text_of(&visible, Role::Assistant), ["Check 1 — Rejected. Unexpected closing brace on line 42.", "Ordinary reply."]);
    assert!(visible.items.iter().any(|item| matches!(item, Item::Tool {status: ToolStatus::Failed, ..})));
    let mut restored = ChatModel::new();
    restored.load_history(&history);
    assert!(restored.preview_lifetime("build").is_none());
    restored.present_studio_checks(None);
    assert_eq!(text_of(&restored, Role::Assistant), ["Check results are unavailable for this earlier build.", "Ordinary reply."]);
    d.model.clear();
    assert!(d.model.present_studio_checks(None).is_empty());
    assert!(d.model.items.is_empty());
}

#[test]
fn studio_checks_keep_rejections_when_a_repair_takes_many_attempts() {
    let (mut d, _) = opened();
    start_preview(&mut d);
    d.model.preview_check_result("build", &json!({"ok":false, "error":{"kind":"studio_app_failed",
        "message":"main.splash: Label has no direct wrap property."}}));
    for _ in 0..6 {
        d.model.preview_check_result("build", &json!({"ok":true, "data":{"app_id":"dev.studio.test","admission":"local_developer"}}));
    }
    d.model.end_turn("build", None);
    d.model.present_studio_checks(None);
    let replies = text_of(&d.model, Role::Assistant);
    assert!(replies[0].contains("Label wrapping rejected × 1"), "{}", replies[0]);
    assert!(replies[0].contains("Check 7 — Passed."));
    assert!(!replies[0].contains("No rejection"));
}

#[test]
fn studio_checks_leave_an_interrupted_turn_and_its_error_visible() {
    let (mut d, _) = opened();
    start_preview(&mut d);
    d.model.apply("message/delta", &json!({"turn_id":"build","text":"Checking"}));
    d.model.end_turn("build", Some("Stopped"));
    let original = d.model.items.clone();
    assert!(d.model.present_studio_checks(None).is_empty());
    assert_eq!(d.model.items, original);
    assert!(d.model.turn_failed("build"));
}

#[test]
fn studio_preview_requires_a_successful_ready_result_for_this_build() {
    use super::{progress_for, TurnProgress::*};
    use crate::ai_host::app_peers::host_tools::ToolOutcome;
    for (outcome, expected) in [
        (ToolOutcome::error("invalid", "bundle rejected"), Ended),
        (ToolOutcome::Ok(json!({"instance_id":"counter","ready":false})), Ended),
        (ToolOutcome::Ok(json!({"instance_id":"counter","ready":true,"bundle":{"app_id":"unrelated"}})), Ended),
        (ToolOutcome::Ok(json!({"instance_id":"counter","ready":true,"bundle":{"app_id":"dev.studio.test"}})), PreviewOpened("counter".into())),
    ] {
        let (mut d, fake) = opened();
        start_preview(&mut d);
        studio_call(&fake, "build", "open", "studio.open", json!({"bundle_path":"studio-test"}));
        settle(&mut d);
        let [Effect::ToolCall { reply, .. }] = d.effects.as_slice() else { panic!("preview should run") };
        assert!(reply.finish(outcome));
        settle(&mut d);
        assert!(matches!(progress_for(&d.model, "build", false), Active(_)));
        d.model.end_turn("build", None);
        assert_eq!(progress_for(&d.model, "build", false), expected);
        d.model.load_history(&json!([{"role":"user","turn_id":"build","text":"Build a counter"}]));
        assert_eq!(progress_for(&d.model, "build", false), expected);
        d.model.start_turn("other", "Build a counter");
        d.model.end_turn("other", None);
        assert_eq!(progress_for(&d.model, "other", false), Ended);
        d.model.clear();
        assert_eq!(progress_for(&d.model, "build", false), Unavailable);
    }
}

#[test]
fn studio_tracks_only_its_request_across_tools_questions_and_errors() {
    use super::{progress_for, TurnProgress::*};
    let (mut d, fake) = opened();
    let id = "project-request";
    assert_eq!(progress_for(&d.model, id, true), Queued);
    d.command(Command::SendNoted { text: "Build a counter".into(), note: super::session::TurnNote::Chat("project info".into()), turn: id.into() });
    settle(&mut d);
    assert_eq!(fake.sent("turn/start")[0]["turn_id"], id);
    fake.notify("tool/started", json!({"turn_id":id, "tool_call_id":"c1", "tool_name":"studio.inspect"}));
    settle(&mut d);
    assert_eq!(progress_for(&d.model, id, false), Active("Inspecting app…".into()));
    assert_eq!(progress_for(&d.model, "other", false), Unavailable);
    fake.notify("user_question/requested", json!({"turn_id":id, "question_id":"q1","title":"Which?"}));
    settle(&mut d);
    assert_eq!(progress_for(&d.model, id, false), NeedsInput);
    d.model.question_answered("q1", "first");
    fake.notify("turn/error", json!({"turn_id":id,"message":"Failed"}));
    settle(&mut d);
    assert_eq!(progress_for(&d.model, id, false), Failed);
    d.model.start_turn("next", "Build a counter");
    assert_eq!(progress_for(&d.model, id, false), Failed);
    d.model.end_turn("next", None);
    assert_eq!(progress_for(&d.model, "next", false), Ended);
    d.model.clear();
    assert_eq!(progress_for(&d.model, id, false), Unavailable);
}

#[test]
fn history_keeps_redacted_failures_with_their_own_turns() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "Build a counter");
    m.apply("turn/error", &json!({"turn_id": "t1", "message": "Invalid key ****abcd"}));
    m.start_turn("t2", "Build a counter");
    m.apply("projection/envelope", &json!({
        "turn_id": "t2", "payload": {"type": "turn_terminal", "data": {"outcome": "failed", "error": {"message": "Timed out"}}}
    }));
    m.start_turn("t3", "Build a counter");
    m.end_turn("t3", Some("Stopped."));
    m.apply("turn/error", &json!({"turn_id": "t3", "message": "Interrupted"}));
    assert_eq!(m.items.iter().filter(|i| matches!(i, Item::Notice(_))).count(), 3, "only one notice per failure");
    m.notice("Transient connection notice");
    let history = json!([
        {"role": "user", "content": "Build a counter", "thread_id": "t1"},
        {"role": "user", "content": "Build a counter", "turn_id": "t2"},
        {"role": "assistant", "content": "Starting", "thread_id": "t2"},
        {"role": "tool", "content": "{}", "thread_id": "t2"},
        {"role": "user", "content": "Build a counter", "thread_id": "t3"},
        {"role": "user", "content": "Build a counter", "thread_id": "t4"},
        {"role": "assistant", "content": "Done", "thread_id": "t4"}
    ]);
    for _ in 0..2 {
        m.load_history(&history);
        assert!(m.turn_failed("t1") && m.turn_failed("t2") && m.turn_failed("t3"));
        assert!(!m.turn_failed("t4"));
        let rows: Vec<&str> = m.items.iter().map(|item| match item {
            Item::Message { turn: Some(t), .. } | Item::Tool { turn: Some(t), .. } => t.as_str(),
            Item::Notice(message) => message.as_str(),
            other => panic!("{other:?}"),
        }).collect();
        assert_eq!(rows, ["t1", "Invalid key [key]", "t2", "t2", "t2", "Timed out", "t3", "Stopped.", "t4", "t4"]);
    }
    m.clear();
    assert!(!m.turn_failed("t1"));
    m.apply("turn/error", &json!({"turn_id": "t1", "message": "Late error from the previous conversation"}));
    assert!(m.items.is_empty(), "an old failure must not surface in a new conversation");
    m.load_history(&history);
    assert!(!m.items.iter().any(|i| matches!(i, Item::Notice(_))), "new conversations forget old failures");
}

#[test]
fn studio_tool_outcomes_need_completion_evidence() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "Build a tracker");
    m.apply("tool/completed", &json!({"turn_id":"t1", "tool_call_id":"missing", "tool_name":"studio_open"}));
    for (id, status) in [("skip","skipped"), ("stop","aborted"), ("unknown",""), ("done","complete")] {
        m.apply("projection/envelope", &json!({"turn_id":"t1", "payload":{"type":"tool_end",
            "data":{"tool_call_id":id, "status":status}}}));
    }
    m.apply("turn/completed", &json!({"turn_id":"t1"}));
    let rows: Vec<_> = m.items.iter().filter_map(|row| match row {
        Item::Tool { status, .. } => Some(status.clone()),
        _ => None,
    }).collect();
    use ToolStatus::*;
    assert_eq!(rows, [Unknown, Cancelled, Cancelled, Unknown, Done]);
}

#[test]
fn studio_tool_outcomes_survive_reopening_assistant() {
    let (mut d, fake) = opened();
    let sid = studio_session();
    start_preview(&mut d);
    fake.notify_session(&sid, "tool/started", json!({"turn_id":"build", "tool_call_id":"check", "tool_name":"studio_bundle_check"}));
    fake.notify_session(&sid, "tool/completed", json!({"turn_id":"build", "tool_call_id":"check", "success":false}));
    // The serial dispatcher never started the sibling. Only the hydrated
    // transcript has its synthetic result, without an is_error flag.
    fake.notify_session(&sid, "turn/completed", json!({"turn_id":"build"}));
    settle(&mut d);
    let cancelled = "Tool 'studio_open' cancelled due to earlier sibling error in the same batch. Re-issue this call on the next turn if still needed.";
    fake.s().history = json!([
        {"role":"tool", "thread_id":"build", "tool_call_id":"check", "tool_name":"studio_bundle_check", "is_error":true, "content":"rejected"},
        {"role":"tool", "thread_id":"build", "tool_call_id":"open", "tool_name":"studio_open", "content":cancelled},
        {"role":"tool", "thread_id":"build", "tool_call_id":"edit", "tool_name":"edit_file", "is_error":true, "content":"Found 2 occurrences"},
        {"role":"tool", "thread_id":"build", "tool_call_id":"read", "tool_name":"read_file", "is_error":false, "content":cancelled},
        {"role":"tool", "thread_id":"build", "tool_call_id":"other", "tool_name":"read_file", "content":cancelled},
    ]);
    d.command(Command::OpenStudio);
    settle(&mut d);
    let rows: Vec<_> = d.model.items.iter().filter_map(|row| match row {
        Item::Tool { name, status, .. } => Some((name.as_str(), status.clone())),
        _ => None,
    }).collect();
    use ToolStatus::*;
    assert_eq!(rows, [
        ("studio_bundle_check", Failed), ("studio_open", Cancelled), ("edit_file", Failed),
        ("read_file", Done), ("read_file", Unknown),
    ]);
    assert!(d.model.preview_instance("build").is_none());
}

#[test]
fn legacy_tool_history_preserves_completed_studio_calls_in_the_same_turn() {
    let (mut d, fake) = opened();
    let sid = studio_session();
    start_preview(&mut d);
    for (id, name, success) in [
        ("a", "read_file", true), ("b", "edit_file", false),
        ("c", "studio_bundle_check", true), ("d", "studio_open", true),
    ] {
        fake.notify_session(&sid, "tool/started", json!({"turn_id":"build", "tool_call_id":id, "tool_name":name}));
        fake.notify_session(&sid, "tool/completed", json!({"turn_id":"build", "tool_call_id":id, "success":success}));
    }
    fake.notify_session(&sid, "turn/completed", json!({"turn_id":"build"}));
    settle(&mut d);
    fake.s().history = json!([
        {"role":"tool", "thread_id":"build", "content":"Expense tracker"},
        {"role":"tool", "thread_id":"build", "content":"Found 2 occurrences"},
        {"role":"tool", "thread_id":"build", "content":"checked"},
        {"role":"tool", "thread_id":"build", "content":"opened"},
        {"role":"tool", "thread_id":"other", "content":"opened", "tool_name":"studio_open", "tool_call_id":"d"},
    ]);
    for _ in 0..2 {
        d.command(Command::OpenStudio);
        settle(&mut d);
        let rows: Vec<_> = d.model.items.iter().filter_map(|item| match item {
            Item::Tool {name, status, ..} => Some((name.as_str(), status.clone())),
            _ => None,
        }).collect();
        use ToolStatus::*;
        assert_eq!(rows, [
            ("read_file", Done), ("edit_file", Failed), ("studio_bundle_check", Done),
            ("studio_open", Done), ("studio_open", Unknown),
        ]);
    }
}

#[test]
fn legacy_tool_history_matches_call_ids_within_their_turn_only() {
    let mut m = ChatModel::new();
    for (turn, id, ok) in [("a","x",false), ("a","y",true), ("b","x",true)] {
        m.apply("tool/completed", &json!({"turn_id":turn, "tool_name":"edit_file", "tool_call_id":id, "success":ok}));
    }
    m.load_history(&json!([
        {"role":"tool", "thread_id":"a", "tool_call_id":"y", "tool_name":"edit_file"},
        {"role":"tool", "thread_id":"a", "tool_call_id":"x", "tool_name":"edit_file"},
        {"role":"tool", "thread_id":"b", "tool_call_id":"x", "tool_name":"edit_file"},
    ]));
    let rows: Vec<_> = m.items.iter().filter_map(|item| match item {
        Item::Tool {status, ..} => Some(status.clone()),
        _ => None,
    }).collect();
    use ToolStatus::*;
    assert_eq!(rows, [Done, Failed, Done]);
}

#[test]
fn legacy_tool_history_never_promotes_unmatched_or_cancelled_rows() {
    let mut m = ChatModel::new();
    let cancelled = "Tool 'studio_open' cancelled due to earlier sibling error in the same batch. Re-issue this call on the next turn if still needed.";
    for turn in ["one", "two", "three", "four", "five"] {
        m.apply("tool/completed", &json!({"turn_id":turn, "tool_name":"studio_open", "tool_call_id":turn, "success":true}));
    }
    for (id, ok) in [("a", false), ("b", true)] {
        m.apply("tool/completed", &json!({"turn_id":"mixed", "tool_name":"edit_file", "tool_call_id":id, "success":ok}));
    }
    m.apply("tool/started", &json!({"turn_id":"active", "tool_name":"read_file", "tool_call_id":"running"}));
    m.load_history(&json!([
        {"role":"tool", "thread_id":"one", "content":cancelled},
        {"role":"tool", "thread_id":"two", "content":"partial"},
        {"role":"tool", "thread_id":"two", "content":cancelled},
        {"role":"tool", "thread_id":"three", "tool_name":"edit_file", "content":"other tool"},
        {"role":"tool", "thread_id":"four", "tool_call_id":"one", "content":"other call"},
        {"role":"tool", "thread_id":"five", "is_error":true, "content":"rejected"},
        {"role":"tool", "content":"no turn"},
        {"role":"tool", "thread_id":"mixed", "tool_name":"edit_file", "content":"first"},
        {"role":"tool", "thread_id":"mixed", "tool_name":"edit_file", "content":"second"},
        {"role":"tool", "thread_id":"active", "tool_call_id":"running", "content":"waiting"},
    ]));
    let rows: Vec<_> = m.items.iter().filter_map(|item| match item {
        Item::Tool {status, ..} => Some(status.clone()),
        _ => None,
    }).collect();
    use ToolStatus::*;
    assert_eq!(rows, [Cancelled, Unknown, Cancelled, Unknown, Unknown, Failed, Unknown, Unknown, Unknown, Unknown]);
}

/// Older `session/hydrate` rows carried no tool name, so a reloaded tool row read
/// "⚙ tool · done" where the live one had said "peer_send_input". It keeps
/// the name the chat showed for the same turn's call (octos stamps each row
/// a turn persists with `thread_id` = the turn id), across reloads; a turn
/// the chat never saw in full stays "tool", never another call's name.
#[test]
fn a_reload_keeps_the_tool_names_the_chat_showed() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "MAIL_NOTIFY");
    m.apply("tool/started", &json!({"turn_id": "t1", "tool_call_id": "c1", "tool_name": "peer_send_input", "arguments": {"slug": "os-mail-1"}}));
    m.apply("tool/completed", &json!({"turn_id": "t1", "tool_call_id": "c1", "tool_name": "peer_send_input", "success": true}));
    m.apply("message/delta", &json!({"turn_id": "t1", "text": "DELEGATED"}));
    m.apply("turn/completed", &json!({"turn_id": "t1"}));
    // A turn the chat followed only in part: one of its two calls.
    m.apply("tool/started", &json!({"turn_id": "t2", "tool_call_id": "c3", "tool_name": "web_fetch"}));
    m.apply("tool/completed", &json!({"turn_id": "t2", "tool_call_id": "c3", "tool_name": "web_fetch", "success": true}));
    // Older session/hydrate rows sent neither a name nor a call id.
    let row = |seq: u64, role: &str, content: &str, thread: &str| json!({"seq": seq, "role": role, "content": content, "thread_id": thread, "persisted_at": "2026-10-02T05:56:00Z"});
    let history = json!([
        row(0, "user", "an earlier run's request", "t0"),
        row(1, "assistant", "", "t0"),
        row(2, "tool", "[]", "t0"),
        row(3, "user", "MAIL_NOTIFY", "t1"),
        row(4, "assistant", "", "t1"),
        row(5, "tool", "message sent to peer os-mail-1", "t1"),
        row(6, "assistant", "DELEGATED", "t1"),
        row(7, "user", "read two pages", "t2"),
        row(8, "tool", "page one", "t2"),
        row(9, "tool", "page two", "t2"),
    ]);
    let tools = |m: &ChatModel| -> Vec<(String, Option<String>)> {
        m.items.iter().filter_map(|i| match i {
            Item::Tool { name, turn, .. } => Some((name.clone(), turn.clone())),
            _ => None,
        }).collect()
    };
    let expected = vec![
        ("tool".to_string(), Some("t0".to_string())),
        ("peer_send_input".to_string(), Some("t1".to_string())),
        ("tool".to_string(), Some("t2".to_string())),
        ("tool".to_string(), Some("t2".to_string())),
    ];
    m.load_history(&history);
    assert_eq!(tools(&m), expected);
    m.load_history(&history);
    assert_eq!(tools(&m), expected, "a second reload keeps it");
    assert_eq!(text_of(&m, Role::Assistant), ["DELEGATED"], "an empty tool-call row shows nothing");
}

#[test]
fn an_approval_is_handed_on_never_answered_by_the_model() {
    let mut m = ChatModel::new();
    m.start_turn("t1", "Email Ana the notes");
    let effects = m.apply("approval/requested", &json!({"turn_id": "t1", "approval_id": "a1", "tool_name": "write_file",
        "title": "Write notes.md", "body": "outside the workspace"}));
    let Some(Effect::Approval(ask)) = effects.first() else { panic!("{effects:?}") };
    assert_eq!(ask.plan, "Email Ana the notes", "the turn's prompt is the batch's plan");
    assert_eq!(ask.args, json!({"title": "Write notes.md", "body": "outside the workspace"}));
    assert!(matches!(&m.items.last(), Some(Item::Approval { state: ApprovalState::Waiting, .. })));
    m.apply("approval/decided", &json!({"turn_id": "t1", "approval_id": "a1", "decision": "deny"}));
    assert!(matches!(&m.items.last(), Some(Item::Approval { state: ApprovalState::Denied, .. })));
}

// ---------------------------------------------------------------- the driver

#[test]
fn opening_resumes_the_system_session_and_loads_its_history() {
    let (mut d, fake) = driver();
    fake.s().history = json!([{"seq": 1, "role": "user", "content": "earlier"}, {"seq": 2, "role": "assistant", "content": "Earlier answer."}]);
    d.command(Command::Open);
    settle(&mut d);
    let open = fake.sent("session/open");
    assert_eq!(open, [json!({"session_id": SYSTEM_SESSION, "profile_id": "_main"})], "the one system conversation, no cwd, no token");
    assert_eq!(fake.sent("session/hydrate")[0]["include"], json!(["messages"]));
    assert_eq!(text_of(&d.model, Role::Assistant), ["Earlier answer."]);
    assert_eq!(d.model.phase(), &Phase::Ready);
}

#[test]
fn a_turn_streams_and_interrupt_stops_it() {
    let (mut d, fake) = opened();
    d.command(Command::Send("  Plan my Tuesday  ".into()));
    let start = fake.sent("turn/start");
    assert_eq!(start[0]["input"], json!([{"kind": "text", "text": "Plan my Tuesday"}]));
    let turn = start[0]["turn_id"].as_str().unwrap().to_string();
    assert_eq!(turn.len(), 36, "a UUID turn id");
    fake.notify("message/delta", json!({"turn_id": turn, "text": "Looking"}));
    fake.notify("tool/started", json!({"turn_id": turn, "tool_call_id": "c1", "tool_name": "peer_list"}));
    settle(&mut d);
    assert_eq!(text_of(&d.model, Role::Assistant), ["Looking"]);
    assert_eq!(d.model.phase().running_turn(), Some(turn.as_str()));
    // A second prompt waits for the first.
    d.command(Command::Send("again".into()));
    assert_eq!(fake.sent("turn/start").len(), 1);
    d.command(Command::Interrupt);
    assert_eq!(fake.sent("turn/interrupt"), [json!({"session_id": SYSTEM_SESSION, "turn_id": turn})]);
    assert_eq!(d.model.phase(), &Phase::Ready);
    assert!(d.model.items.iter().any(|i| matches!(i, Item::Tool { status: ToolStatus::Failed, .. })), "the running tool is marked stopped");
}

#[test]
fn a_question_is_answered_from_the_pane() {
    let (mut d, fake) = opened();
    d.command(Command::Send("invite Edward".into()));
    let turn = fake.sent("turn/start")[0]["turn_id"].clone();
    fake.notify("user_question/requested", json!({"turn_id": turn, "question_id": "q1", "title": "Which Edward?", "body": "b",
        "questions": [{"header": "h", "question": "Which one?", "options": [{"label": "Edward A", "description": ""}]}]}));
    settle(&mut d);
    let (q, n) = d.model.open_question().map(|(q, n)| (q.to_string(), n)).unwrap();
    d.command(Command::Answer { question: q, count: n, text: "Edward A".into(), option: true });
    let respond = fake.sent("user_question/respond");
    assert_eq!(respond[0]["answers"], json!([{"selected_labels": ["Edward A"]}]));
    assert_eq!(d.model.open_question(), None);
}

#[test]
fn approvals_are_answered_only_with_the_routers_decision() {
    let (mut d, fake) = opened();
    d.command(Command::Send("tidy my notes".into()));
    let turn = fake.sent("turn/start")[0]["turn_id"].clone();
    fake.notify("approval/requested", json!({"turn_id": turn, "approval_id": "a1", "tool_name": "write_file", "title": "t", "body": "b"}));
    settle(&mut d);
    assert!(matches!(d.effects.as_slice(), [Effect::Approval(a)] if a.approval_id == "a1"));
    assert!(fake.sent("approval/respond").is_empty(), "the chat never answers on its own");
    d.command(Command::Approval { approval_id: "a1".into(), approve: true });
    assert_eq!(fake.sent("approval/respond")[0]["decision"], "approve");
}

#[test]
fn new_conversation_clears_and_reloads() {
    let (mut d, fake) = opened();
    d.model.notice("something");
    d.command(Command::NewConversation);
    assert!(d.model.items.is_empty());
    assert_eq!(fake.sent("turn/start")[0]["input"][0]["text"], "/new", "the kernel's own new-conversation command, no model call");
    settle(&mut d);
    assert_eq!(fake.sent("session/hydrate").len(), 2, "history reloaded after");
}

/// The kernel answers `/new`'s `turn/start` before it has cleared anything
/// and says "Session cleared." in that turn: the old conversation must not
/// come back meanwhile, and the kernel's words are not the conversation.
#[test]
fn a_new_conversation_stays_empty_while_the_kernel_clears() {
    let (mut d, fake) = opened();
    fake.s().history = json!([{"role": "user", "content": "old words"}]);
    d.command(Command::NewConversation);
    settle(&mut d);
    assert!(d.model.items.is_empty(), "{:?}", d.model.items);
    let turn = fake.sent("turn/start")[0]["turn_id"].clone();
    fake.s().history = json!([
        {"role": "user", "content": "/new", "turn_id": turn},
        {"role": "assistant", "content": "Session cleared.", "turn_id": turn},
    ]);
    fake.notify("turn/started", json!({"turn_id": turn}));
    fake.notify("message/delta", json!({"turn_id": turn, "text": "Session cleared."}));
    fake.notify("turn/completed", json!({"turn_id": turn}));
    settle(&mut d);
    assert_eq!(fake.sent("session/hydrate").len(), 3, "read again when the kernel has cleared");
    assert!(d.model.items.is_empty(), "{:?}", d.model.items);
    assert_eq!(d.model.phase(), &Phase::Ready);
}

#[test]
fn a_reload_leaves_out_the_kernels_new_command() {
    let mut m = ChatModel::new();
    m.load_history(&json!([
        {"seq": 1, "role": "user", "content": "before"},
        {"seq": 2, "role": "user", "content": "/new", "thread_id": "t0"},
        {"seq": 3, "role": "assistant", "content": "Session cleared.", "thread_id": "t0"},
        {"seq": 4, "role": "user", "content": "hi", "thread_id": "t1"},
        {"seq": 5, "role": "assistant", "content": "Hello.", "thread_id": "t1"},
    ]));
    assert_eq!(text_of(&m, Role::User), ["before", "hi"]);
    assert_eq!(text_of(&m, Role::Assistant), ["Hello."]);
}

#[test]
fn a_kernel_restart_resumes_the_same_session() {
    let (mut d, fake) = opened();
    d.command(Command::Send("long job".into()));
    fake.s().close = Some(Closed { restarted: true, why: "restarted".into() });
    settle(&mut d);
    assert!(matches!(d.model.phase(), Phase::Reconnecting(_)), "{:?}", d.model.phase());
    assert!(d.model.items.iter().any(|i| matches!(i, Item::Notice(n) if n.contains("restarted"))));
    std::thread::sleep(Duration::from_millis(250));
    settle(&mut d);
    assert_eq!(fake.s().connects, 2, "reconnected");
    assert_eq!(fake.sent("session/open").len(), 2, "reopened the same session");
    assert!(fake.sent("session/open").iter().all(|p| p["session_id"] == SYSTEM_SESSION));
    assert_eq!(d.model.phase(), &Phase::Ready);
}

/// A kernel that stops before the session opens (on HarmonyOS, a provider
/// key the embedded core could not read) is started again with a growing
/// back-off, not twice a second; a session that opens resets it.
#[test]
fn a_kernel_that_stops_before_the_session_opens_backs_off() {
    let (mut d, fake) = driver();
    let stop = || Some(Closed { restarted: false, why: "the kernel closed its output".into() });
    let mut delays = Vec::new();
    d.command(Command::Open);
    for _ in 0..4 {
        fake.s().inbox.clear();
        fake.s().close = stop();
        settle(&mut d);
        assert!(matches!(d.model.phase(), Phase::Reconnecting(_)), "{:?}", d.model.phase());
        delays.push(d.retry_in().expect("a retry is scheduled"));
        d.retry_now();
    }
    let ms: Vec<u128> = delays.iter().map(|d| d.as_millis()).collect();
    for (got, want) in ms.iter().zip([500, 1000, 2000, 4000]) {
        assert!(*got > want - 100 && *got <= want, "back-off {ms:?}");
    }
    assert_eq!(fake.s().connects, 4);
    // The fifth start works: the session opens, and the next stop waits the
    // shortest delay again.
    fake.s().inbox.clear();
    settle(&mut d);
    assert_eq!(d.model.phase(), &Phase::Ready);
    fake.s().close = stop();
    settle(&mut d);
    let again = d.retry_in().expect("a retry is scheduled").as_millis();
    assert!(again > 400 && again <= 500, "reset to {again} ms");
}

#[test]
fn no_provider_and_no_kernel_are_said_plainly() {
    let (mut d, fake) = driver();
    fake.s().unavailable = Some(Unavailable::NoProvider);
    d.command(Command::Open);
    assert_eq!(d.model.phase(), &Phase::NoProvider);
    // Sending waits for a provider rather than failing.
    d.command(Command::Send("hello".into()));
    assert!(fake.sent("turn/start").is_empty());
    let (mut d, fake) = driver();
    fake.s().unavailable = Some(Unavailable::NoKernel("no kernel binary".into()));
    d.command(Command::Open);
    assert_eq!(d.model.phase(), &Phase::NoKernel("no kernel binary".into()));
    assert_eq!(super::view::phase_text(d.model.phase()), "The assistant isn't available on this device: no kernel binary.");
}

#[test]
fn closing_the_pane_lets_the_kernel_go_unless_a_turn_runs() {
    let (mut d, _fake) = opened();
    d.command(Command::Close);
    assert!(!d.is_connected(), "idle: the kernel may stop");
    let (mut d, _fake) = opened();
    d.command(Command::Send("keep going".into()));
    d.command(Command::Close);
    assert!(d.is_connected(), "a running turn keeps its connection");
}

/// Closing and reopening the pane shows the conversation again: after an
/// idle close the reconnect loads the history, and a reopen on a
/// connection a running turn kept loads it again once nothing runs (the
/// pane once came back empty until Home restarted).
#[test]
fn reopening_the_pane_loads_the_history_again() {
    let (mut d, fake) = opened();
    fake.s().history = json!([{"seq": 1, "role": "user", "content": "earlier"}, {"seq": 2, "role": "assistant", "content": "Earlier answer."}]);
    d.command(Command::Close);
    d.model.load_history(&json!([]));
    d.command(Command::Open);
    settle(&mut d);
    assert_eq!(text_of(&d.model, Role::Assistant), ["Earlier answer."], "an idle close: reconnect and history");

    // A turn keeps the connection through a close; the reopen after it
    // ended loads the history again on the same connection.
    d.command(Command::Send("go on".into()));
    let turn = fake.sent("turn/start").last().unwrap()["turn_id"].as_str().unwrap().to_string();
    d.command(Command::Close);
    assert!(d.is_connected());
    fake.notify("turn/completed", json!({"turn_id": turn}));
    settle(&mut d);
    let hydrates = fake.sent("session/hydrate").len();
    fake.s().history = json!([{"seq": 1, "role": "user", "content": "go on"}, {"seq": 2, "role": "assistant", "content": "Went on."}]);
    d.command(Command::Open);
    settle(&mut d);
    assert_eq!(fake.sent("session/hydrate").len(), hydrates + 1);
    assert_eq!(text_of(&d.model, Role::Assistant), ["Went on."]);
    // While a turn runs, a reopen keeps the live rows instead.
    d.command(Command::Send("more".into()));
    d.command(Command::Close);
    d.command(Command::Open);
    settle(&mut d);
    assert_eq!(fake.sent("session/hydrate").len(), hydrates + 1);
    assert!(text_of(&d.model, Role::User).contains(&"more".to_string()));
}

#[test]
fn reopening_after_a_rejected_start_shows_the_unsaved_request_without_resending() {
    let (mut d, fake) = opened();
    fake.s().start_error = Some("Invalid token sk-test-123456".into());
    d.command(Command::Send("Build a counter".into()));
    d.command(Command::Close);
    settle(&mut d);
    for _ in 0..2 {
        d.command(Command::Open);
        settle(&mut d);
        assert_eq!(text_of(&d.model, Role::User), ["Build a counter"]);
        assert!(matches!(d.model.items.as_slice(), [Item::Message { .. }, Item::Notice(n)] if n == "The assistant could not start: Invalid token [key]"));
    }
    assert_eq!(fake.sent("turn/start").len(), 1);
    d.command(Command::NewConversation);
    settle(&mut d);
    assert!(d.model.items.is_empty());
}

// ---------------------------------------------------------------- approvals

#[test]
fn the_chats_approvals_reach_the_router_batched_per_request() {
    use crate::approvals::{sheet::Place, Approvals, Route};
    let mut a = Approvals::memory();
    let ask = |id: &str| super::model::ApprovalAsk {
        approval_id: id.into(), turn: "t1".into(), tool: "write_file".into(), title: "t".into(), body: "b".into(),
        args: json!({"path": id}), plan: "Tidy my notes".into(), app: None, outcome_unknown: false, external: false,
    };
    // What `route_approval` sends, on a router of our own.
    for id in ["a1", "a2"] {
        let ask = ask(id);
        let context = crate::approvals::RequestContext {
            call_id: format!("{}{}", super::HELD_PREFIX, ask.approval_id),
            trigger: crate::approvals::Trigger::Person,
            batch: Some(crate::approvals::Batch { id: format!("{}{}", super::HELD_PREFIX, ask.turn), plan: ask.plan.clone() }),
            ..Default::default()
        };
        let route = a.router.request(crate::approvals::router::make_request(super::APP, crate::approvals::ToolSpec::host(&ask.tool), ask.args.clone(), crate::approvals::Caller::SystemAgent, context, 1, 0), 1);
        assert!(matches!(route, Route::Sheet(_)), "{route:?}");
    }
    assert_eq!(a.router.sheets().len(), 1, "one sheet for the request");
    let sheet = &a.router.sheets()[0];
    assert!(matches!(&sheet.place, Place::SystemChat { plan, .. } if plan == "Tidy my notes"));
    assert_eq!(sheet.lines.len(), 2);
}

// ---------------------------------------------------------------- command execution

#[test]
fn command_execution_needs_the_persons_gesture_and_changes_the_tool_set() {
    let mut store = GrantStore::memory();
    assert!(!store.grants().command_execution, "off by default");
    assert!(store.tools().host_tools().is_empty());
    // No gesture, no grant.
    assert!(store.set_command_execution(true, None).is_err());
    assert!(!store.grants().command_execution);
    assert!(CommandGesture::settings_phrase("run commands").is_none());
    assert!(CommandGesture::settings_phrase("yes").is_none());
    let gesture = CommandGesture::settings_phrase("  Let the Assistant  run commands ").expect("the typed phrase");
    store.set_command_execution(true, Some(gesture)).unwrap();
    assert!(store.tools().command_execution());
    assert!(store.tools().host_tools().contains(grants::COMMAND_TOOL), "terminal.run joins the system agent's set");
    #[cfg(kernel)]
    assert!(!store.tools().names().contains("shell"), "never octos's shell");
    // Off needs nothing.
    store.set_command_execution(false, None).unwrap();
    assert!(store.tools().host_tools().is_empty());
}

#[test]
fn the_switch_is_persisted_owner_only() {
    let home = std::env::temp_dir().join(format!("syschat-grants-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    let mut store = GrantStore::in_home(&home);
    store.set_command_execution(true, CommandGesture::settings_phrase(grants::CONFIRM_PHRASE)).unwrap();
    assert!(GrantStore::in_home(&home).grants().command_execution);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(home.join(grants::GRANTS_FILE)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    let _ = std::fs::remove_dir_all(home);
}

#[test]
fn each_command_is_a_live_approval_with_the_exact_command() {
    use crate::approvals::dev_hooks::FixedDevMode;
    use crate::approvals::router::{make_request, AutoBy, Route};
    use crate::approvals::rules::{ApprovalGesture, RuleDraft};
    use crate::approvals::{Approvals, Caller, RequestContext, ToolSpec};
    // Not granted: refused before any sheet.
    assert!(matches!(grants::request_command(false, "c0", "ls", None), Route::Refused(_)));
    // Granted: a command no rule answers, even "everything for 60 min".
    let mut a = Approvals::memory();
    a.router.create_rule(&ApprovalGesture::settings_tap(), RuleDraft::everything(grants::COMMAND_APP, 60), 1).unwrap();
    let req = |id: &str| make_request(grants::COMMAND_APP, ToolSpec::host(grants::COMMAND_TOOL).command(), json!({"command": "rm -rf build"}),
        Caller::SystemAgent, RequestContext { call_id: id.into(), ..Default::default() }, 1, 0);
    assert!(matches!(a.router.request(req("c1"), 1), Route::Sheet(_)));
    let line = &a.router.front_sheet().unwrap().lines[0];
    assert!(line.args.iter().any(|l| l.contains("rm -rf build")), "the sheet shows the exact command: {:?}", line.args);
    assert!(line.always.is_empty(), "no \u{201c}always\u{201d} for a command");
    // Developer mode still answers it (ADR 0004 §13).
    a.router.set_hooks(Box::new(FixedDevMode::all()));
    assert_eq!(a.router.request(req("c2"), 1), Route::Approved(AutoBy::DeveloperMode));
}

/// Only Settings makes a `CommandGesture`: no agent, app, bus call or
/// service can turn command execution on.
#[test]
fn only_the_settings_row_makes_a_command_gesture() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut makers = Vec::new();
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let rel = path.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
                if rel.starts_with("system_chat/") {
                    continue;
                }
                if text.contains("CommandGesture::") {
                    makers.push(rel);
                }
            }
        }
    }
    assert_eq!(makers, ["lib.rs"], "{makers:?}");
    let lib = std::fs::read_to_string(src.join("lib.rs")).unwrap();
    let at = lib.find("CommandGesture::").unwrap();
    let handler = lib[..at].rfind("fn ").map(|i| &lib[i..at]).unwrap();
    assert!(handler.starts_with("fn assistant_commands_activate"), "only Settings makes one: {}", &handler[..60.min(handler.len())]);
    assert!(!std::fs::read_to_string(src.join("ai_bus.rs")).unwrap().contains("set_command_execution"));
}

// ---------------------------------------------------------------- a real kernel

/// A system-agent turn from the pane's driver against a real `octos`
/// kernel and a scripted model (`crates/app-peers/tests/fixtures/mock_llm.py`,
/// no network, no keys): the answer streams in, the history reloads it, a
/// kernel restart resumes the same conversation. With command execution
/// granted and no app's agent anywhere, `terminal.run` is registered on the
/// system session with no token, and again after the restart (#146,
/// octos#2657). Runs when
/// `OCTOS_CORE_TEST_KERNEL` names an `octos` binary (see
/// crates/kernel/tests/real_kernel.rs); otherwise it says so and passes.
#[cfg(kernel)]
#[test]
fn a_system_agent_turn_from_the_pane_on_a_real_kernel() {
    use octosense_ai_host::kernel::{Core, Options};
    use std::io::BufRead;
    let Some(program) = std::env::var_os("OCTOS_CORE_TEST_KERNEL") else {
        eprintln!("OCTOS_CORE_TEST_KERNEL is not set: skipping the real-kernel chat test");
        return;
    };
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../app-peers/tests/fixtures/mock_llm.py");
    let mut model = std::process::Command::new("python3").arg(script).stdout(std::process::Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    std::io::BufReader::new(model.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let port: u16 = line.trim().parse().unwrap();
    let dir = std::env::temp_dir().join(format!("syschat-real-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("profiles")).unwrap();
    std::fs::write(dir.join("profiles/_main.json"), json!({
        "id": "_main", "name": "Main", "enabled": true,
        "created_at": "2026-09-28T00:00:00Z", "updated_at": "2026-09-28T00:00:00Z",
        "config": {"llm": {"primary": {"family_id": "local", "model_id": "mock-model",
            "route": {"base_url": format!("http://127.0.0.1:{port}/v1"), "api_type": "openai"}}}}
    }).to_string()).unwrap();
    assert!(super::provider_configured(Some(&dir.join("profiles/_main.json"))));
    let core = Core::new(Options::default().program(std::path::PathBuf::from(program)).core_dir(&dir));
    struct CoreConnector(Core);
    impl Connector for CoreConnector {
        fn connect(&mut self) -> Result<Box<dyn Link>, Unavailable> {
            self.0.connect().map(super::link::link).map_err(|e| Unavailable::Failed(e.to_string()))
        }
    }
    let grants = command_grant();
    grants.0.lock().unwrap().1 = None;
    let mut d = Driver::with_system_host(Box::new(CoreConnector(core.clone())), Box::new(grants));
    let until = |d: &mut Driver, what: &str, done: &dyn Fn(&Driver) -> bool| {
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while !done(d) {
            assert!(std::time::Instant::now() < deadline, "timed out waiting for {what}: {:?} {:?}", d.model.phase(), d.model.items);
            d.step(Duration::from_millis(100));
        }
    };
    d.command(Command::Open);
    until(&mut d, "the session", &|d| d.model.phase() == &Phase::Ready);
    until(&mut d, "terminal.run registered without a token", &|d| d.registered_tools() == Some(&["terminal.run".to_string()][..]));
    d.command(Command::Send("hello from the pane".into()));
    until(&mut d, "the answer", &|d| d.model.phase() == &Phase::Ready && text_of(&d.model, Role::Assistant).iter().any(|t| t.contains("ECHO: hello from the pane")));
    // The kernel restarts (a provider change, Settings' restart): the chat
    // reconnects and the same conversation's history comes back.
    assert!(core.restart());
    until(&mut d, "the reconnect", &|d| matches!(d.model.phase(), Phase::Reconnecting(_) | Phase::Connecting));
    until(&mut d, "the resumed session", &|d| d.model.phase() == &Phase::Ready && text_of(&d.model, Role::User).iter().any(|t| t == "hello from the pane")
        && text_of(&d.model, Role::Assistant).iter().any(|t| t.contains("ECHO: hello from the pane")));
    until(&mut d, "terminal.run registered again", &|d| d.registered_tools() == Some(&["terminal.run".to_string()][..]));
    d.command(Command::Send("second".into()));
    until(&mut d, "the second answer", &|d| d.model.phase() == &Phase::Ready && text_of(&d.model, Role::Assistant).iter().any(|t| t.contains("ECHO: second")));
    drop(d);
    core.shutdown_within(Duration::from_secs(10));
    let _ = model.kill();
    let _ = model.wait();
    let _ = std::fs::remove_dir_all(dir);
}


// ---------------------------------------------------------------- host tools (UPCR-2026-035)

fn command_grant() -> Grants {
    let g = Grants::default();
    *g.0.lock().unwrap() = (vec![crate::host_tools::relay::terminal_run_declaration()], Some("peer-host-token".into()));
    g
}

#[test]
fn the_granted_command_tool_is_registered_on_the_system_session_and_withdrawn_when_the_switch_goes_off() {
    let (mut d, fake, grants) = driver_with(command_grant());
    d.command(Command::Open);
    settle(&mut d);
    let register = fake.sent("peer/tools/register");
    assert_eq!(register.len(), 1, "registered once the session is open");
    assert!(register[0].get("peer").is_none(), "the host session itself: no peer");
    assert_eq!(register[0]["session_id"], SYSTEM_SESSION);
    assert!(register[0].get("host_token").is_none(), "the host's own connection needs no app peer's token (octos#2657)");
    assert!(register[0].get("generic_tools").is_none(), "the system agent keeps its kernel tools");
    assert_eq!(register[0]["tools"][0]["name"], "terminal.run");
    assert_eq!(d.registered_tools(), Some(&["terminal.run".to_string()][..]));
    // Nothing changes, nothing is sent again.
    d.command(Command::SyncTools);
    settle(&mut d);
    assert_eq!(fake.sent("peer/tools/register").len(), 1);
    // The person turns it off: the set is withdrawn at once.
    grants.0.lock().unwrap().0.clear();
    d.command(Command::SyncTools);
    settle(&mut d);
    let register = fake.sent("peer/tools/register");
    assert_eq!(register.len(), 2);
    assert_eq!(register[1]["tools"], json!([]));
    assert_eq!(d.registered_tools(), Some(&[][..]));
}

#[test]
fn nothing_is_registered_without_a_grant_and_a_reconnect_registers_again() {
    let (mut d, fake) = opened();
    assert!(fake.sent("peer/tools/register").is_empty(), "no grant, no registration");
    let (mut d2, fake2, _) = driver_with(command_grant());
    d2.command(Command::Open);
    settle(&mut d2);
    fake2.s().close = Some(Closed { restarted: true, why: "restarted".into() });
    settle(&mut d2);
    std::thread::sleep(Duration::from_millis(250));
    settle(&mut d2);
    assert_eq!(fake2.sent("peer/tools/register").len(), 2, "the set lives with the connection: registered again");
    d.command(Command::Close);
}

/// #146: before any app's agent exists (no app peer's token anywhere) the
/// grant is registered at once, with no token and no "needs an app's
/// agent" notice (octos#2657).
#[test]
fn the_grant_is_registered_before_any_app_agent_exists() {
    let grants = command_grant();
    grants.0.lock().unwrap().1 = None;
    let (mut d, fake, _) = driver_with(grants);
    d.command(Command::Open);
    d.command(Command::Send("list my files".into()));
    settle(&mut d);
    assert!(!d.model.items.iter().any(|i| matches!(i, Item::Notice(n) if n.contains("app's agent"))));
    let s = fake.s();
    let register = s.sent.iter().position(|(m, _)| m == "peer/tools/register").expect("registered");
    assert!(s.sent[register].1.get("host_token").is_none());
    let turn = s.sent.iter().position(|(m, _)| m == "turn/start").unwrap();
    assert!(register < turn);
}

#[test]
fn the_system_agents_calls_go_to_the_relay_and_are_answered_once_on_this_link() {
    let (mut d, fake, _) = driver_with(command_grant());
    d.command(Command::Open);
    settle(&mut d);
    d.command(Command::Send("list my files".into()));
    let turn = fake.sent("turn/start")[0]["turn_id"].as_str().unwrap().to_string();
    let call = |id: &str, turn: &str| json!({"peer": null, "context_id": null, "turn_id": turn, "call_id": id, "tool_call_id": format!("tc-{id}"), "args_digest": "d",
        "name": "terminal.run", "app": "terminal", "caller": {"kind": "system", "peer": null, "session_id": SYSTEM_SESSION, "turn_id": turn},
        "args": {"command": "ls"}, "risk": "destructive", "confirm_required": false, "timeout_ms": 30000, "tools_version": 1});
    fake.notify("peer/tool/call", call("c1", &turn));
    settle(&mut d);
    let (tool_call, reply) = match d.effects.as_slice() {
        [Effect::ToolCall { call, reply }] => (call.clone(), reply.clone()),
        other => panic!("{other:?}"),
    };
    assert_eq!(tool_call.caller_kind, crate::ai_host::app_peers::host_tools::CallerKind::System);
    assert_eq!(tool_call.args["command"], "ls");
    assert!(reply.finish(crate::ai_host::app_peers::host_tools::ToolOutcome::Ok(json!({"text": "typed"}))));
    settle(&mut d);
    let results = fake.sent("peer/tool/result");
    assert_eq!(results.len(), 1);
    assert!(results[0].get("peer").is_none(), "a host session set's result names no peer");
    assert!(results[0].get("host_token").is_none(), "no token on the host's own connection");
    assert_eq!((results[0]["call_id"].as_str(), results[0]["ok"].as_bool()), (Some("c1"), Some(true)));

    // A cancel closes the call: its late answer is never sent.
    d.effects.clear();
    fake.notify("peer/tool/call", call("c2", &turn));
    settle(&mut d);
    let Some(Effect::ToolCall { reply, .. }) = d.effects.first().cloned() else { panic!() };
    fake.s().inbox.push_back(json!({"jsonrpc": "2.0", "method": "peer/tool/cancel", "params": {"call_id": "c2", "reason": "timeout"}}).to_string());
    settle(&mut d);
    assert!(d.effects.contains(&Effect::ToolCancel("c2".into())));
    assert!(!reply.finish(crate::ai_host::app_peers::host_tools::ToolOutcome::Ok(json!({}))));
    settle(&mut d);
    assert_eq!(fake.sent("peer/tool/result").len(), 1);

    // The person stops the turn: its in-flight call ends, and a late call of
    // it is refused (octos follow-up N1).
    d.effects.clear();
    fake.notify("peer/tool/call", call("c3", &turn));
    settle(&mut d);
    d.command(Command::Interrupt);
    assert!(d.effects.contains(&Effect::ToolCancel("c3".into())));
    fake.notify("peer/tool/call", call("c4", &turn));
    settle(&mut d);
    let results = fake.sent("peer/tool/result");
    assert_eq!(results.last().unwrap()["call_id"], "c4");
    assert_eq!(results.last().unwrap()["error"]["kind"], "turn_interrupted");
    assert!(!d.effects.iter().any(|e| matches!(e, Effect::ToolCall { call, .. } if call.call_id == "c4")));
}

#[test]
fn a_host_tool_approval_names_the_owning_app_the_tool_and_the_exact_arguments() {
    let (mut d, fake) = opened();
    d.command(Command::Send("list my files".into()));
    let turn = fake.sent("turn/start")[0]["turn_id"].clone();
    fake.notify("approval/requested", json!({"turn_id": turn, "approval_id": "a9", "tool_name": "terminal_run", "title": "Run", "body": "",
        "approval_kind": "host_tool", "typed_details": {"kind": "host_tool", "host_tool": {"app": "terminal", "tool": "terminal.run", "args": {"command": "ls -la"},
        "risk": "destructive", "outward": false, "calling_kind": "system", "calling_session_id": SYSTEM_SESSION, "outcome_unknown_before": false}}}));
    settle(&mut d);
    let Some(Effect::Approval(ask)) = d.effects.first().cloned() else { panic!("{:?}", d.effects) };
    assert_eq!((ask.tool.as_str(), ask.app.as_deref()), ("terminal.run", Some("terminal")));
    assert_eq!(ask.args, json!({"command": "ls -la"}));
    // The router takes it as a command: no rule answers it, the person sees it.
    use crate::approvals::{dev_hooks::FixedDevMode, Approvals, Route};
    let mut a = Approvals::memory();
    let context = crate::approvals::RequestContext { call_id: format!("{}{}", super::HELD_PREFIX, ask.approval_id), trigger: crate::approvals::Trigger::Person, ..Default::default() };
    let spec = crate::approvals::ToolSpec::host(&ask.tool).command();
    let route = a.router.request(crate::approvals::router::make_request(super::grants::COMMAND_APP, spec.clone(), ask.args.clone(), crate::approvals::Caller::SystemAgent, context.clone(), 1, 0), 1);
    assert!(matches!(route, Route::Sheet(_)), "{route:?}");
    // Developer mode answers it (ADR 0004 §13).
    a.router.set_hooks(Box::new(FixedDevMode::all()));
    let context = crate::approvals::RequestContext { call_id: "syschat:a10".into(), ..context };
    let route = a.router.request(crate::approvals::router::make_request(super::grants::COMMAND_APP, spec, ask.args.clone(), crate::approvals::Caller::SystemAgent, context, 1, 0), 1);
    assert!(matches!(route, Route::Approved(_)), "{route:?}");
}

// ---------------------------------------------------------------- external clients (G1)

/// Another client (Talk to Octos) runs a turn on the same session, and its
/// approval reaches this connection too.
fn external_turn_approval(fake: &Fake, approval: &str) {
    fake.notify("turn/started", json!({"turn_id": "talk-to-octos-1"}));
    fake.notify("approval/requested", json!({"turn_id": "talk-to-octos-1", "approval_id": approval, "tool_name": "write_file", "title": "Write", "body": "b"}));
}

#[test]
fn only_the_chats_own_turns_are_routed_as_the_system_agents() {
    let (mut d, fake) = opened();
    d.command(Command::Send("tidy my notes".into()));
    let own = fake.sent("turn/start")[0]["turn_id"].as_str().unwrap().to_string();
    fake.notify("approval/requested", json!({"turn_id": own, "approval_id": "mine", "tool_name": "write_file", "title": "t", "body": "b"}));
    external_turn_approval(&fake, "theirs");
    settle(&mut d);
    let asks: Vec<_> = d.effects.iter().filter_map(|e| match e { Effect::Approval(a) => Some(a.clone()), _ => None }).collect();
    assert_eq!(asks.len(), 2);
    let mine = asks.iter().find(|a| a.approval_id == "mine").unwrap();
    let theirs = asks.iter().find(|a| a.approval_id == "theirs").unwrap();
    assert!(!mine.external && theirs.external, "only the chat's own turn is its own");
    assert!(matches!(d.model.items.iter().find(|i| matches!(i, Item::Approval { id, .. } if id == "theirs")), Some(Item::Approval { state: ApprovalState::External, .. })));

    // What the router gets: the chat's own turn is the system agent's; the
    // other is an external caller on an external connection.
    use crate::approvals::{Caller, Connection, Trigger};
    let (_, _, _, caller, context) = super::approval_request(mine);
    assert_eq!((caller, context.connection, context.trigger), (Caller::SystemAgent, Connection::Host, Trigger::Person));
    let (_, _, _, caller, context) = super::approval_request(theirs);
    assert_eq!(caller, Caller::External { client: None });
    assert_eq!(context.connection, Connection::External);
    assert_ne!(context.trigger, Trigger::Person, "never 'triggered by the person'");
    assert!(context.batch.is_none(), "never batched with the system agent's request");
}

#[test]
fn an_external_turns_approval_is_never_auto_approved_or_answered() {
    use crate::approvals::{dev_hooks::FixedDevMode, rules::RuleDraft, rules::ApprovalGesture, Approvals, Route};
    let (mut d, fake) = opened();
    external_turn_approval(&fake, "theirs");
    settle(&mut d);
    let Some(Effect::Approval(ask)) = d.effects.first().cloned() else { panic!("{:?}", d.effects) };
    // Developer mode on for everything, and a time-boxed "everything" rule
    // on the system agent's app that also covers incoming content.
    let mut a = Approvals::memory();
    a.router.set_hooks(Box::new(FixedDevMode::all()));
    let mut everything = RuleDraft::everything(super::APP, 30);
    everything.include_incoming = true;
    a.router.create_rule(&ApprovalGesture::settings_tap(), everything, 1).unwrap();
    let (app, tool, args, caller, context) = super::approval_request(&ask);
    let route = a.router.request(crate::approvals::router::make_request(&app, tool, args, caller, context, 1, 0), 1);
    assert!(matches!(route, Route::LeftToClient(_)), "{route:?}");
    assert_eq!(a.router.pending(), 0);
    assert!(a.router.sheets().is_empty());
    assert!(crate::approvals::take_system_chat_decisions().is_empty());
    // Even a stray decision for it is not sent to the kernel.
    d.command(Command::Approval { approval_id: "theirs".into(), approve: true });
    assert!(fake.sent("approval/respond").is_empty(), "the shell never answers another client's approval");
    // The other client answers; the pane shows the outcome.
    fake.notify("approval/decided", json!({"turn_id": "talk-to-octos-1", "approval_id": "theirs", "decision": "approve"}));
    settle(&mut d);
    assert!(matches!(d.model.items.iter().find(|i| matches!(i, Item::Approval { id, .. } if id == "theirs")), Some(Item::Approval { state: ApprovalState::Approved, .. })));
}

#[test]
fn a_new_conversation_turn_is_the_chats_own() {
    let (mut d, fake) = opened();
    d.command(Command::NewConversation);
    let turn = fake.sent("turn/start")[0]["turn_id"].as_str().unwrap().to_string();
    assert!(d.model.is_own_turn(&turn));
    assert!(!d.model.is_own_turn("talk-to-octos-1"));
}

#[test]
fn the_chats_own_turns_calls_are_the_persons_and_other_turns_calls_are_the_system_agents() {
    use crate::ai_host::app_peers::TurnTrigger;
    let (mut d, fake) = opened();
    d.command(Command::Send("list my files".into()));
    let own = fake.sent("turn/start")[0]["turn_id"].as_str().unwrap().to_string();
    let call = |id: &str, turn: &str| json!({"peer": null, "context_id": null, "turn_id": turn, "call_id": id, "tool_call_id": format!("tc-{id}"), "args_digest": "d",
        "name": "terminal.run", "app": "terminal", "caller": {"kind": "system", "peer": null, "session_id": SYSTEM_SESSION, "turn_id": turn},
        "args": {"command": "ls"}, "risk": "destructive", "confirm_required": false, "timeout_ms": 30000, "tools_version": 1});
    fake.notify("peer/tool/call", call("c1", &own));
    fake.notify("peer/tool/call", call("c2", "talk-to-octos-1"));
    settle(&mut d);
    let triggers: Vec<(String, TurnTrigger)> = d.effects.iter().filter_map(|e| match e { Effect::ToolCall { call, .. } => Some((call.call_id.clone(), call.trigger.clone())), _ => None }).collect();
    // octos routes a host-session call only for a turn this connection drove
    // (never a kernel continuation, an external client or another device):
    // a turn the chat did not record is still its connection's, so it is
    // relayed as the system agent's own work, never the person's.
    assert_eq!(triggers, vec![("c1".to_string(), TurnTrigger::Person), ("c2".to_string(), TurnTrigger::SystemAgent)]);
}

/// A call that is not for this host's session (another session, or an app
/// peer's set) is refused to the kernel at once, never relayed or left to
/// time out.
#[test]
fn a_call_for_another_session_is_refused_not_relayed() {
    let (mut d, fake) = opened();
    d.command(Command::Send("hi".into()));
    let own = fake.sent("turn/start")[0]["turn_id"].as_str().unwrap().to_string();
    let call = |id: &str, session: &str, peer: Value| json!({"peer": peer, "session_id": session, "context_id": null, "turn_id": own, "call_id": id, "tool_call_id": format!("tc-{id}"), "args_digest": "d",
        "name": "terminal.run", "app": "terminal", "caller": {"kind": "system", "peer": null, "session_id": session, "turn_id": own},
        "args": {"command": "ls"}, "risk": "destructive", "confirm_required": false, "timeout_ms": 30000, "tools_version": 1});
    // `notify` stamps the system session; this one keeps its own.
    fake.s().inbox.push_back(json!({"jsonrpc": "2.0", "method": "peer/tool/call", "params": call("x1", "api:octosense#other", Value::Null)}).to_string());
    fake.notify("peer/tool/call", call("x2", SYSTEM_SESSION, json!("os-news-1")));
    settle(&mut d);
    assert!(!d.effects.iter().any(|e| matches!(e, Effect::ToolCall { .. })), "nothing relayed");
    let refused = fake.sent("peer/tool/result");
    for id in ["x1", "x2"] {
        assert!(refused.iter().any(|r| r["call_id"] == id && r["error"]["kind"] == "not_this_hosts_session"), "{id}: {refused:?}");
    }
}

/// The open app questions routed to the system chat are bounded: past the
/// cap a new one waits, said visibly, and comes in when one settles; none
/// is dropped.
#[test]
fn open_routed_questions_are_capped_and_the_rest_wait_visibly() {
    use super::model::Item;
    let q = |n: u64, open: bool| Item::Question { id: format!("routed:{n}"), turn: "t".into(), title: "?".into(), body: String::new(), options: Vec::new(), count: 1, answered: (!open).then(|| "yes".to_string()) };
    let mut list = super::Routed::default();
    for n in 1..=20 {
        list.place(n, q(n, true));
    }
    let open = |l: &super::Routed| l.shown.iter().filter(|(_, i)| matches!(i, Item::Question { answered: None, .. })).count();
    assert_eq!(open(&list), super::ROUTED_OPEN_MAX);
    assert_eq!(list.waiting.len(), 20 - super::ROUTED_OPEN_MAX);
    let items = list.items();
    assert!(matches!(items.last(), Some(Item::Notice(t)) if t.contains("4 more")), "{:?}", items.last());
    // One is answered: the next waiting one comes in.
    list.place(1, q(1, false));
    assert_eq!(open(&list), super::ROUTED_OPEN_MAX);
    assert_eq!(list.waiting.len(), 20 - super::ROUTED_OPEN_MAX - 1);
    assert!(list.shown.iter().any(|(n, _)| *n == super::ROUTED_OPEN_MAX as u64 + 1));
    // A waiting one that expires is shown as settled, not lost.
    list.place(20, q(20, false));
    assert!(list.shown.iter().any(|(n, i)| *n == 20 && matches!(i, Item::Question { answered: Some(_), .. })));
    assert!(!list.waiting.iter().any(|(n, _)| *n == 20));
}


/// G12: `terminal.run` is registered on the system session only when the
/// person granted command execution AND the Terminal runs as a process on
/// this device; granted without one, nothing is registered.
#[test]
fn terminal_run_needs_a_process_terminal_even_when_granted() {
    use super::grants::{host_tools_given, COMMAND_TOOL};
    assert!(host_tools_given(true, true).contains(COMMAND_TOOL));
    assert!(host_tools_given(true, false).is_empty(), "granted, but the Terminal runs in-process here");
    assert!(host_tools_given(false, true).is_empty());
    assert!(host_tools_given(false, false).is_empty());
}

/// Review 2026-09-30: `terminal.run` needs the Terminal's newest launch to
/// have reported its sandbox applied, not only a process Terminal. Its
/// declared description no longer calls it unsandboxed.
#[test]
fn terminal_run_needs_a_launch_that_reported_its_sandbox() {
    use super::grants::terminal_target;
    use crate::sandbox::{note_launch, Applied};
    note_launch(crate::apps::TERMINAL, Some(&Applied::Unavailable("no sandbox here".into())));
    assert!(!terminal_target(), "an unsandboxed Terminal is no target");
    note_launch(crate::apps::TERMINAL, Some(&Applied::Sandboxed("ok".into())));
    assert_eq!(terminal_target(), crate::apps::terminal_runs_as_process(), "sandboxed: as the hosting says");
    let run = crate::native_apps::find("terminal").unwrap().tools_json;
    assert!(!run.contains("unsandboxed"), "{run}");
    assert!(run.contains("inside the Terminal's own sandbox"), "{run}");
}

/// An app agent's question routed to the system chat is never dropped while
/// it is open, however many others came after it; settled ones go first.
#[test]
fn an_open_routed_question_is_never_dropped() {
    use super::model::Item;
    let q = |n: u64, open: bool| {
        (n, Item::Question { id: format!("routed:{n}"), turn: "t".into(), title: "?".into(), body: String::new(), options: Vec::new(), count: 1, answered: (!open).then(|| "yes".to_string()) })
    };
    let mut routed: Vec<(u64, Item)> = vec![q(1, true)];
    routed.extend((2..=40).map(|n| q(n, false)));
    super::trim_routed(&mut routed, super::ROUTED_KEPT);
    assert_eq!(routed.len(), super::ROUTED_KEPT, "settled ones go first");
    assert_eq!(routed[0].0, 1, "the oldest, still open, stays");
    let mut all_open: Vec<(u64, Item)> = (1..=40).map(|n| q(n, true)).collect();
    super::trim_routed(&mut all_open, super::ROUTED_KEPT);
    assert_eq!(all_open.len(), 40, "open questions are never dropped");
}

/// The system agent gets the native apps' own read tools that their
/// manifest entries name (`agent.system_tools`), for the apps that run here
/// (linked, or started as their own process), and never the Terminal's: its
/// command stays behind Setup's switch.
#[test]
fn the_system_agent_gets_the_read_tools_of_the_native_apps_that_run_here_never_the_terminals() {
    let tools = grants::native_system_tools();
    for app in crate::native_apps::APPS {
        let here = grants::native_system_tools_given(|id| id == app.id);
        let elsewhere = grants::native_system_tools_given(|id| id != app.id);
        for tool in app.system_tools {
            assert!(here.contains(*tool) && !elsewhere.contains(*tool), "{tool}");
            if crate::apps::is_linked(app.id) {
                assert!(tools.contains(*tool), "{tool}");
            }
        }
    }
    let every = grants::native_system_tools_given(|_| true);
    assert!(!every.contains("terminal.run") && !every.contains("terminal.read_screen"));
    let calculator = crate::native_apps::find("calculator").unwrap();
    assert_eq!(calculator.system_tools, ["calculator.eval"]);
    assert_eq!(crate::native_apps::find("notes").unwrap().system_tools, ["notes.search", "notes.read"]);
    assert_eq!(crate::native_apps::find("apphub").unwrap().system_tools, ["apphub.search", "apphub.installed", "apphub.updates"]);
}

/// The kernel refuses a host-tool set over its cap whole (octos
/// `MAX_APP_TOOLS`), which would leave the system agent with no host tool
/// at all: everything it can be granted at once, with every native app
/// here and command execution on, fits.
#[test]
fn the_system_agents_whole_grant_fits_the_kernels_cap() {
    let mut most = grants::host_tools_given(true, true);
    most.extend(grants::native_system_tools_given(|_| true));
    #[cfg(any(feature = "app-hub", native_mobile))]
    most.extend(grants::CALENDAR_TOOLS.iter().map(|tool| tool.to_string()));
    #[cfg(feature = "craft-engines")]
    most.extend(grants::ENGINE_TOOLS.iter().map(|tool| tool.to_string()));
    let total = most.len() + crate::agents::declarations().len();
    assert!(total <= grants::MAX_SESSION_TOOLS, "{total} host tools pass the kernel's cap of {}", grants::MAX_SESSION_TOOLS);
}

/// Past the cap, the engines' tools give way first, whatever order the
/// grants came in, and the rest keeps its order; under it nothing goes.
#[cfg(feature = "craft-engines")]
#[test]
fn over_the_kernels_cap_the_engines_tools_give_way_first() {
    let decl = |name: &str| json!({"name": name, "description": "d", "input_schema": {"type": "object"}, "risk": "read"});
    let engines: Vec<Value> = grants::ENGINE_TOOLS.iter().map(|tool| decl(tool)).collect();
    let agents = vec![decl("agents.list"), decl("agents.ask")];
    // Room for only a few engine tools after every other grant.
    let room = 5;
    assert!(engines.len() > room);
    let n = grants::MAX_SESSION_TOOLS - agents.len() - room;
    let others: Vec<Value> = (0..n).map(|i| decl(&format!("app{i}.read"))).collect();
    let mut granted = engines.clone();
    granted.extend(others.clone());
    let set = super::session::session_set(granted, agents.clone());
    assert_eq!(set.len(), grants::MAX_SESSION_TOOLS);
    assert_eq!(&set[..n], &others[..]);
    assert_eq!(&set[n..n + 2], &agents[..]);
    assert!(set[n + 2..].iter().all(|d| grants::is_engine_tool(d["name"].as_str().unwrap())));
    let set = super::session::session_set(engines.clone(), agents.clone());
    assert_eq!(set.len(), engines.len() + agents.len(), "under the cap, nothing is dropped");
    assert_eq!(&set[..2], &agents[..]);
}

#[test]
fn kernel_confirmed_system_workspace_is_delivered_and_cleared_on_disconnect() {
    struct Workspaces(Arc<Mutex<Vec<Option<String>>>>);
    impl SystemHost for Workspaces {
        fn declarations(&self) -> Vec<Value> { vec![] }
        fn workspace_opened(&self, path: Option<&str>) { self.0.lock().unwrap().push(path.map(str::to_owned)); }
    }
    let fake = Fake::default();
    fake.s().opened_workspace = Some("/kernel/system-workspace".into());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let mut driver = Driver::with_system_host(Box::new(FakeConnector(fake.clone())), Box::new(Workspaces(seen.clone())));
    driver.command(Command::Open);
    settle(&mut driver);
    assert_eq!(seen.lock().unwrap().last().cloned(), Some(Some("/kernel/system-workspace".into())));
    driver.command(Command::Close);
    settle(&mut driver);
    assert_eq!(seen.lock().unwrap().last().cloned(), Some(None));
}
