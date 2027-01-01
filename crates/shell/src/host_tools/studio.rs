//! Developer-only L0 glance rendering. The relay authorizes and audits the
//! call; this executor opens files relative to a trusted workspace descriptor.
//! No source/output path can select a different app, account or context.
use super::relay::{app_of_peer, SYSTEM};
use crate::ai_host::app_peers::host_tools::{
    CallerKind, HostToolCall, ToolExecutor, ToolOutcome, ToolReply,
};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const RENDER: &str = "studio.render";
/// Only for the host-created Studio turn, never persistent installs or images.
pub(crate) const PREVIEW_TOOLS: &[&str] = &[
    "studio.bundle_check", "studio.open", "studio.input", "studio.inspect", "studio.close",
];
pub const APP_TOOLS: &[&str] = &[
    "studio.bundle_check",
    "studio.open",
    "studio.input",
    "studio.inspect",
    "studio.close",
    "studio.install",
    "studio.uninstall",
    "studio.image",
];
/// A development build only (`cfg(dev_mode)`: a debug build, or the
/// `dev-mode` feature): a release build has no studio, whatever it is
/// launched with.
pub fn is_tool(name: &str) -> bool {
    cfg!(dev_mode)
        && (name == RENDER
            || cfg!(all(unix, any(feature = "app-hub", native_mobile))) && APP_TOOLS.contains(&name))
}
pub fn declarations(app: &str) -> Vec<Value> {
    if !cfg!(dev_mode) {
        return Vec::new();
    }
    let mut out = vec![declaration(app)];
    if cfg!(all(unix, any(feature = "app-hub", native_mobile))) {
        out.extend(
            APP_TOOLS
                .iter()
                .filter(|name| app == SYSTEM || !SYSTEM_ONLY.contains(*name))
                .map(|name| tool_declaration(app, name)),
        );
    }
    out
}
/// The tools of [`APP_TOOLS`] the system agent alone gets: `studio.image`
/// spends the person's image budget, so an app's agent is not offered it
/// in this slice (ADR 0006).
const SYSTEM_ONLY: &[&str] = &["studio.image"];
/// Whether `tool` is a studio tool that `app`'s agent may be granted at
/// all: every one for the system agent, all but [`SYSTEM_ONLY`] for an
/// app's own agent. The relay's grant and the executor both ask.
pub fn granted_to(app: &str, tool: &str) -> bool {
    is_tool(tool) && (app == SYSTEM || !SYSTEM_ONLY.contains(&tool))
}
/// The declaration of one of [`APP_TOOLS`].
fn tool_declaration(app: &str, name: &str) -> Value {
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    if name == super::studio_image::TOOL {
        return super::studio_image::declaration(app);
    }
    app_declaration(app, name)
}
fn app_declaration(app: &str, name: &str) -> Value {
    let (description,properties,required)=match name {
        "studio.bundle_check" => ("Stage and validate an offline main.splash developer bundle from your conversation workspace. bundle_path is a folder in that workspace holding manifest.json and main.splash (not the file itself). Computes and stamps the digest only on a private copy; never modifies source, signs a publisher release, or installs.",json!({"bundle_path":{"type":"string","minLength":1,"maxLength":1024,"description":"A folder in your workspace holding manifest.json and main.splash."}}),vec!["bundle_path"]),
        "studio.install" => ("Install an offline main.splash bundle locally as a developer app. Requires dev.studio.* id. It appears in Home while its developer grant remains valid; its own state persists across close/reopen. No catalog or publisher signature is created.",json!({"bundle_path":{"type":"string","minLength":1,"maxLength":1024}}),vec!["bundle_path"]),
        "studio.open" => ("Open a visible contained app. Supply exactly one of bundle_path (disposable preview state) or app_id (previous developer install, persistent app state). Returns an instance id after layout; inspect it before targeting input.",json!({"bundle_path":{"type":"string","minLength":1,"maxLength":1024},"app_id":{"type":"string","minLength":1,"maxLength":100}}),vec![]),
        "studio.input" => ("Tap, scroll or enter text using a visible, enabled selector from inspect in your Studio app instance. The text action replaces the contents of an editable TextInput without opening the keyboard (pass \"\" to clear). Never targets another app or host UI.",json!({"instance_id":{"type":"string","minLength":1,"maxLength":100},"widget_id":{"type":"string","minLength":1,"maxLength":512},"action":{"type":"string","enum":["tap","text","scroll"]},"text":{"type":"string","maxLength":2048},"delta_y":{"type":"number","minimum":-2000,"maximum":2000}}),vec!["instance_id","widget_id","action"]),
        "studio.inspect" => ("Inspect your Studio app. Pass exact visible selectors to studio.input. Follow next_offset with offset for more. Check snapshot.checks.findings and snapshot.checks.label_contrast after adding rows. A layout pass cannot prove readability. Use path for the PNG and snapshot_path for full diagnostic JSON.",json!({"instance_id":{"type":"string","minLength":1,"maxLength":100},"offset":{"type":"integer","minimum":0}}),vec!["instance_id"]),
        "studio.uninstall" => ("Remove one of your own local developer installs: its receipt, snapshot, app data and owner record. Close its open instance first. Catalog apps are never touched.",json!({"app_id":{"type":"string","minLength":1,"maxLength":100}}),vec!["app_id"]),
        _ => ("Close your Studio app instance. Preview state is discarded; an installed app's state persists.",json!({"instance_id":{"type":"string","minLength":1,"maxLength":100}}),vec!["instance_id"]),
    };
    // The system agent has the app-studio skill (`skill`); the first live run
    // showed it needs telling before it writes a bundle.
    let description = if name == "studio.bundle_check" && app == SYSTEM && skill::OFFERED {
        let topics = skill::topics().collect::<Vec<_>>().join(", ");
        format!("{description} Read the app-studio skill first (SKILL.md, then only the topic file you need: {topics}): main.splash is Splash, not Swift or JavaScript.")
    } else {
        description.to_owned()
    };
    json!({"name":name,"app":app,"description":description,
        "input_schema":{"type":"object","properties":properties,"required":required,"additionalProperties":false},
        "output_schema":{"type":"object"},"risk":if name=="studio.install" || name=="studio.uninstall" || name=="studio.input" || name=="studio.open" {"act"} else {"read"},"background":false,"shareable":false})
}
/// Whether the system agent may use the `model` service as itself: only
/// while developer mode covers it, for the studio's image tool
/// (`apps.rs` consults this when it registers the model service).
pub fn system_caller_admitted(app: &str) -> bool {
    system_caller_admitted_given(app, crate::dev_mode::grants_all(SYSTEM))
}
/// [`system_caller_admitted`] with the live grant answered by the caller.
pub fn system_caller_admitted_given(app: &str, system_granted_all: bool) -> bool {
    SUPPORTED && app == SYSTEM && system_granted_all
}
/// Whether this build has the studio at all: a development build on a unix
/// target. Release builds answer no tool, module, launcher row or fixture.
pub const SUPPORTED: bool = cfg!(all(unix, dev_mode));
/// The system agent's skill for the studio, installed like the engines'
/// (ADR 0013, `system_chat::skills`): `SKILL.md` says what a bundle is,
/// the loop and the tools; `reference.md` is the Splash a studio app may
/// use, which the model must read rather than guess (it wrote SwiftUI on
/// the first live run); `template/` is a working notes app to start from.
/// `SKILL.md` stays under 4 KiB because the kernel's context manager shows
/// the model the first 4 KiB of any tool reply, `read_file` included.
pub mod skill {
    pub const NAME: &str = "app-studio";
    pub const FILES: &[(&str, &str)] = &[
        ("SKILL.md", include_str!("studio_skill/SKILL.md")),
        ("reference.md", include_str!("studio_skill/reference.md")),
        ("syntax.md", include_str!("studio_skill/syntax.md")),
        ("widgets.md", include_str!("studio_skill/widgets.md")),
        ("storage.md", include_str!("studio_skill/storage.md")),
        ("recipes.md", include_str!("studio_skill/recipes.md")),
        ("debugging.md", include_str!("studio_skill/debugging.md")),
        ("template/main.splash", include_str!("studio_skill/template/main.splash")),
        ("template/manifest.json", include_str!("studio_skill/template/manifest.json")),
    ];
    /// The topic files `SKILL.md` and `reference.md` point to, in the order
    /// the agent is told of them.
    pub fn topics() -> impl Iterator<Item = &'static str> {
        FILES
            .iter()
            .map(|(path, _)| *path)
            .filter(|path| path.ends_with(".md") && !matches!(*path, "SKILL.md" | "reference.md"))
    }
    /// Whether this build offers the skill: the studio with its bundle
    /// tools (the same condition as [`super::declarations`]'s second half).
    pub const OFFERED: bool = super::SUPPORTED && cfg!(any(feature = "app-hub", native_mobile));
}
pub const SOURCE_MAX: usize = 16 * 1024;
pub const DATA_MAX: usize = 32 * 1024;
const MAX_WAIT: Duration = Duration::from_secs(25);
const MAX_IN_FLIGHT: usize = 2;
static IN_FLIGHT: AtomicUsize = AtomicUsize::new(0);
static SYSTEM_WORKSPACE: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Called only with the kernel's session/open response by the system driver.
pub fn system_workspace_opened(path: Option<&str>) {
    *SYSTEM_WORKSPACE.lock().unwrap_or_else(|e| e.into_inner()) = path
        .filter(|p| Path::new(p).is_absolute())
        .and_then(|p| std::fs::canonicalize(p).ok());
}

/// Prepare only a pending project, using the kernel-confirmed workspace and
/// the host's own folder assignment. No Developer Mode grant is created.
#[cfg(unix)]
pub(crate) fn prepare_system_preview(folder: &str) -> Result<crate::system_chat::session::PreviewSource, String> {
    use crate::system_chat::session::PreviewSource;
    if !skill::OFFERED {
        return Err("This build lacks Studio AI tools.".into());
    }
    let root = SYSTEM_WORKSPACE.lock().unwrap_or_else(|e| e.into_inner()).clone()
        .ok_or("Studio needs a confirmed Assistant workspace.")?;
    let scope = scoped::Workspace::open(&root, None)
        .map_err(|_| "Studio could not open the Assistant workspace.")?;
    let seed = crate::studio_app::store::refinement_files(folder)?;
    let source = if seed.is_empty() { PreviewSource::New } else { PreviewSource::Saved };
    scope.prepare_folder(folder).and_then(|_| {
        for (name, bytes) in seed {
            scope.seed_file(&format!("{folder}/{name}"), &bytes)?;
        }
        scope.verify(&root, None)
    })
        .map_err(|_| "Studio could not prepare the project folder. Check storage and try again.")?;
    Ok(source)
}

pub fn declaration(app: &str) -> Value {
    json!({
        "name": RENDER, "app": app,
        "description": "Developer mode only. Render an L0 glance card at this device's actual glance width while Home is foreground. Read source_path and optional data_path from your own conversation workspace. Returns a PNG path for view_image; no bundle install or app execution. Rendering may take up to 20 seconds; the host call has its normal 30-second deadline.",
        "input_schema": {"type":"object", "properties": {
            "source_path":{"type":"string", "minLength":1,"maxLength":1024},
            "data_path":{"type":"string", "minLength":1,"maxLength":1024},
            "dark":{"type":"boolean"}
        }, "required":["source_path"],"additionalProperties":false},
        "output_schema": {"type":"object", "properties": {
            "path":{"type":"string"}, "width":{"type":"integer","minimum":1},
            "height":{"type":"integer","minimum":1}, "settled":{"type":"boolean"}
        }, "required":["path","width","height","settled"],"additionalProperties":false},
        "risk":"read", "background":false,"shareable":false
    })
}

fn workspace(call: &HostToolCall) -> Result<PathBuf, String> {
    if call.caller_kind == CallerKind::System {
        let valid_session = call.session_id == crate::system_chat::session::SYSTEM_SESSION
            || crate::system_chat::session::is_studio_session(&call.session_id);
        if call.calling_app != SYSTEM
            || call.peer.is_some()
            || call.context_id.is_some()
            || !valid_session
        {
            return Err("not the shell's system conversation".into());
        }
        return SYSTEM_WORKSPACE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
            .ok_or_else(|| "the kernel has not confirmed the system workspace".into());
    }
    app_available(call)?;
    // A resumed peer can retain a kernel-owned cwd rather than the account
    // directory offered for new peers. Use only the broker's confirmed cwd;
    // agent_workspace() is a proposal for new peers, not their actual cwd.
    call.peer_workspace
        .clone()
        .filter(|p| p.is_absolute())
        .ok_or_else(|| "the broker has not confirmed this peer workspace".into())
}

pub(super) fn app_available(call: &HostToolCall) -> Result<(), String> {
    let account = call
        .account
        .as_deref()
        .ok_or("the calling app has no account")?;
    if super::suspended(&call.calling_app, Some(account)) {
        return Err("the calling app account is suspended".into());
    }
    if let Some(why) = crate::app_storage::host()
        .and_then(|storage| super::workspace_refused_in(storage, &call.calling_app, account))
    {
        return Err(why);
    }
    Ok(())
}

pub(super) fn authorized(app: &str, tag: &crate::dev_mode::DevTag) -> bool {
    crate::dev_mode::tag_valid(tag) && crate::dev_mode::grants_all(app)
}

/// Keep the current assignment visible even when earlier builds of this app
/// are in the conversation. The host independently enforces the folder.
pub(crate) fn preview_declarations(folder: &str) -> Vec<Value> {
    PREVIEW_TOOLS.iter().map(|&name| {
        let mut tool = app_declaration(SYSTEM, name);
        if matches!(name, "studio.bundle_check" | "studio.open") {
            let task = if name == "studio.open" {
                "Open this disposable preview after its bundle check passes. Inspect the returned instance before input."
            } else {
                tool["description"].as_str().unwrap()
            };
            tool["description"] = json!(format!(
                "{task} Work on {folder}/manifest.json and {folder}/main.splash. Ignore paths and diagnostics from prior builds."
            ));
            tool["input_schema"]["properties"] = json!({
                "bundle_path": {"type":"string", "enum":[folder]}
            });
            tool["input_schema"]["required"] = json!(["bundle_path"]);
        }
        // Octos schedules reads before writes in a mixed batch. Stage the
        // preview in the same serial phase as write_file and edit_file so
        // validation sees preceding changes, including a repair and recheck.
        if name == "studio.bundle_check" {
            tool["risk"] = json!("act");
        }
        tool
    }).collect()
}

#[derive(Default)]
pub struct StudioExecutor {
    running: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}
impl ToolExecutor for StudioExecutor {
    fn execute(&self, call: HostToolCall, reply: ToolReply) {
        let root = match workspace(&call) {
            Ok(root) => root,
            Err(why) => {
                reply.finish(ToolOutcome::error("no_workspace", why));
                return;
            }
        };
        self.execute_scoped(call, reply, root);
    }
    fn cancel(&self, id: &str) {
        if let Some(flag) = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(id)
        {
            flag.store(true, Ordering::SeqCst);
        }
        crate::studio::cancel(id);
        #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
        crate::studio::apps::cancel(id);
    }
}
impl StudioExecutor {
    fn execute_scoped(&self, call: HostToolCall, reply: ToolReply, root: PathBuf) {
        let app = app_of_peer(&call.calling_app).to_string();
        let tag = crate::dev_mode::tag().filter(|t| authorized(&app, t));
        #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
        let tag = if skill::OFFERED && crate::system_chat::preview_target(&call).is_some() {
            Some(super::studio_bundles::creator_tag())
        } else {
            tag
        };
        let Some(tag) = tag else {
            reply.finish(ToolOutcome::error(
                "not_granted",
                "This Studio tool requires a live project preview or a developer grant",
            ));
            return;
        };
        if call.app != app || !is_tool(&call.name) {
            reply.finish(ToolOutcome::error(
                "not_granted",
                "studio.render belongs to the calling agent",
            ));
            return;
        }
        if app != SYSTEM && SYSTEM_ONLY.contains(&call.name.as_str()) {
            reply.finish(ToolOutcome::error(
                "not_granted",
                "studio.image is the system agent's tool",
            ));
            return;
        }
        let decl = if call.name == RENDER {
            declaration(&app)
        } else {
            tool_declaration(&app, &call.name)
        };
        if let Err(why) = super::schema::check(&decl["input_schema"], &call.args) {
            reply.finish(ToolOutcome::error("invalid_args", why));
            return;
        }
        crate::dev_mode::audit_tool_call(
            &app,
            &call.name,
            &call.args.to_string(),
            &call.calling_app,
        );
        if IN_FLIGHT.fetch_add(1, Ordering::SeqCst) >= MAX_IN_FLIGHT {
            IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
            reply.finish(ToolOutcome::error(
                "busy",
                "two studio requests are already in flight",
            ));
            return;
        }
        let flag = Arc::new(AtomicBool::new(false));
        {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            if running.contains_key(&call.call_id) {
                IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
                reply.finish(ToolOutcome::error(
                    "busy",
                    "this studio call is already running",
                ));
                return;
            }
            running.insert(call.call_id.clone(), flag.clone());
        }
        let running = self.running.clone();
        std::thread::spawn(move || {
            #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
            let outcome = if call.name == super::studio_image::TOOL {
                super::studio_image::execute(&call, &root, &app, &tag, &flag, &reply)
            } else if call.name != RENDER {
                super::studio_bundles::execute(&call, &root, &tag, &flag, &reply)
            } else {
                render_call(&call, &root, &app, &tag, &flag, &reply)
            };
            #[cfg(not(all(unix, any(feature = "app-hub", native_mobile))))]
            let outcome = render_call(&call, &root, &app, &tag, &flag, &reply);
            reply.finish(outcome);
            running
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&call.call_id);
            IN_FLIGHT.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

fn render_call(
    call: &HostToolCall,
    root: &Path,
    app: &str,
    tag: &crate::dev_mode::DevTag,
    cancel: &AtomicBool,
    reply: &ToolReply,
) -> ToolOutcome {
    #[cfg(not(unix))]
    {
        let _ = (call, root, app, tag, cancel, reply);
        ToolOutcome::error("unsupported", "studio rendering requires a Unix workspace")
    }
    #[cfg(unix)]
    {
        let run = || -> Result<Value, String> {
            let scope = scoped::Workspace::open(root, call.context_id.as_deref())?;
            let source = scope.read(call.args["source_path"].as_str().unwrap_or(""), SOURCE_MAX)?;
            let data = match call.args["data_path"].as_str() {
                Some(path) => serde_json::from_str(&scope.read(path, DATA_MAX)?)
                    .map_err(|e| format!("invalid data JSON: {e}"))?,
                None => json!({}),
            };
            let output = scope.output()?;
            if !authorized(app, tag) || cancel.load(Ordering::SeqCst) || !reply.is_open() {
                return Err("cancelled or developer mode revoked".into());
            }
            let (tx, rx) = std::sync::mpsc::channel();
            crate::studio::submit(crate::studio::RenderJob {
                id: call.call_id.clone(),
                app: app.to_string(),
                source,
                data,
                dark: call.args["dark"].as_bool().unwrap_or(false),
                width: None,
                output: output.file.try_clone().map_err(|e| e.to_string())?,
                reply: tx,
                dev_tag: tag.clone(),
            })?;
            if call.call_id.starts_with("studio-test-") {
                makepad_widgets::log!("studio-test-started: {}", call.call_id);
            }
            let timeout =
                Duration::from_millis(call.timeout_ms.saturating_sub(500).max(1)).min(MAX_WAIT);
            let deadline = Instant::now() + timeout;
            let result = loop {
                if cancel.load(Ordering::SeqCst) || !reply.is_open() || !authorized(app, tag) {
                    crate::studio::cancel(&call.call_id);
                    break Err("cancelled or developer mode revoked".to_string());
                }
                if Instant::now() >= deadline {
                    crate::studio::cancel(&call.call_id);
                    break Err("studio render timed out".to_string());
                }
                match rx.recv_timeout(Duration::from_millis(25)) {
                    Ok(value) => break value,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => break Err("studio renderer stopped".into()),
                }
            }?;
            if !authorized(app, tag) || cancel.load(Ordering::SeqCst) || !reply.is_open() {
                return Err("cancelled or developer mode revoked".into());
            }
            if call.caller_kind == CallerKind::AppPeer {
                app_available(call)?;
            }
            scope.verify(root, call.context_id.as_deref())?;
            // Pinned octos resolves a peer-context session to binding.cwd,
            // <peer cwd>/contexts/<id> (app_binding::resolve_session_app_binding).
            // Its view_image is rooted there, not at the parent peer workspace.
            let path = output.keep();
            Ok(
                json!({"path":path,"width":result.width,"height":result.height,"settled":result.settled}),
            )
        };
        match run() {
            Ok(data) => ToolOutcome::Ok(data),
            Err(why) => ToolOutcome::error("studio_render_failed", why),
        }
    }
}

/// Explicit developer test action only. Its workspace comes from a local
/// launch fixture, never from model tool arguments. No provider is required.
pub fn test_action(spec_path: &str) -> Result<(), String> {
    let home = crate::octosense::paths::home();
    makepad_widgets::log!(
        "studio-test-profile: home={} canonical={} build={:?}",
        home.display(),
        std::fs::canonicalize(&home)
            .unwrap_or(home.clone())
            .display(),
        crate::dev_mode::BuildKind::current()
    );
    if !crate::dev_mode::grants_all(SYSTEM) {
        return Err("studio test action requires developer mode for system".into());
    }
    confine_to_fixtures(Path::new(spec_path))?;
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(spec_path)
        .map_err(|e| e.to_string())?
        .take(8193)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() > 8192 {
        return Err("studio test fixture is too large".into());
    }
    let mut args: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let root = PathBuf::from(
        args["workspace"]
            .as_str()
            .ok_or("fixture needs workspace")?,
    );
    if !root.is_absolute() {
        return Err("fixture workspace must be absolute".into());
    }
    confine_to_fixtures(&root)?;
    args.as_object_mut()
        .ok_or("fixture must be an object")?
        .remove("workspace");
    let id = format!("studio-test-{}", uuid::Uuid::new_v4());
    let mut call = HostToolCall::parse(&json!({"call_id":id,"name":RENDER,"app":SYSTEM,"session_id":crate::system_chat::session::SYSTEM_SESSION,
        "caller":{"kind":"system"},"args":args,"timeout_ms":30_000,"risk":"read"})).map_err(|e| e.to_string())?;
    call.calling_app = SYSTEM.into();
    #[cfg(unix)]
    let result_file = scoped::Workspace::open(&root, None)?.result_file()?;
    let reply = ToolReply::new(id, move |fields| {
        #[cfg(unix)]
        {
            use std::io::Write;
            let data = fields.to_string();
            if data.len() <= 8192 {
                let mut file = &result_file;
                if let Err(error) = file
                    .write_all(data.as_bytes())
                    .and_then(|_| file.sync_all())
                {
                    makepad_widgets::log!("studio-test-result-file-error: {}", error);
                }
            }
        }
        makepad_widgets::log!("studio-test-result: {}", fields)
    });
    StudioExecutor::default().execute_scoped(call, reply, root);
    Ok(())
}

/// Explicit launch-only instrument transport for an already authored project.
/// It shares the system owner and executor with real agent tools. The private
/// spool never enables developer mode and is not exposed as an agent tool.
#[cfg(unix)]
pub fn test_flow(spec_path: &str) -> Result<(), String> {
    use std::io::{Read, Write};
    let Some(tag) = crate::dev_mode::tag().filter(|t| authorized(SYSTEM, t)) else {
        return Err("studio flow requires developer mode for system".into());
    };
    confine_to_fixtures(Path::new(spec_path))?;
    let mut text = String::new();
    std::fs::File::open(spec_path)
        .map_err(|e| e.to_string())?
        .take(8193)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() > 8192 {
        return Err("studio flow config exceeds limit".into());
    }
    let config: Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let root = PathBuf::from(config["workspace"].as_str().ok_or("flow needs workspace")?);
    if !root.is_absolute() {
        return Err("flow workspace must be absolute".into());
    }
    confine_to_fixtures(&root)?;
    for name in ["requests", "responses"] {
        let dir = root.join(name);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        if std::fs::symlink_metadata(&dir)
            .map_err(|e| e.to_string())?
            .file_type()
            .is_symlink()
        {
            return Err("flow directory must not be a symlink".into());
        }
    }
    let scope = scoped::Workspace::open(&root, None)?;
    std::thread::spawn(move || {
        let executor = StudioExecutor::default();
        let mut seen = std::collections::HashSet::new();
        while authorized(SYSTEM, &tag) && seen.len() < 1024 {
            let Ok(entries) = std::fs::read_dir(root.join("requests")) else {
                break;
            };
            for entry in entries.flatten() {
                if seen.len() >= 1024 {
                    break;
                }
                let name = entry.file_name().to_string_lossy().into_owned();
                let Some(id) = name.strip_suffix(".json") else {
                    continue;
                };
                if uuid::Uuid::parse_str(id).is_err() || seen.contains(&name) {
                    continue;
                }
                // A durable response (including an interrupted empty claim)
                // means this UUID was consumed. Never replay input/install
                // when the test process restarts to check persistent state.
                if scope
                    .read(&format!("responses/{name}"), 1024 * 1024)
                    .is_ok()
                {
                    continue;
                }
                let Ok(text) = scope.read(&format!("requests/{name}"), 16 * 1024) else {
                    continue;
                };
                let Ok(request) = serde_json::from_str::<Value>(&text) else {
                    continue;
                };
                seen.insert(name.clone());
                let tool = request["name"].as_str().unwrap_or("");
                // A fixture drives the free tools only: `studio.image`
                // spends the person's image budget.
                if !is_tool(tool) || SYSTEM_ONLY.contains(&tool) {
                    continue;
                }
                let mut call = match HostToolCall::parse(
                    &json!({"call_id":id,"name":tool,"app":SYSTEM,"session_id":crate::system_chat::session::SYSTEM_SESSION,"caller":{"kind":"system"},"args":request["args"],"timeout_ms":30_000,"risk":"read"}),
                ) {
                    Ok(call) => call,
                    Err(_) => continue,
                };
                call.calling_app = SYSTEM.into();
                let output = match scope.create_file(&format!("responses/{name}")) {
                    Ok(file) => file,
                    Err(_) => continue,
                };
                let reply = ToolReply::new(id.to_string(), move |fields| {
                    let data = fields.to_string();
                    if data.len() <= 1024 * 1024 {
                        let mut out = &output;
                        let _ = out.write_all(data.as_bytes()).and_then(|_| out.sync_all());
                    }
                });
                executor.execute_scoped(call, reply, root.clone());
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        makepad_widgets::log!(
            "studio flow: stopped after {} request(s); developer mode {}",
            seen.len(),
            if authorized(SYSTEM, &tag) { "still on" } else { "ended" }
        );
    });
    Ok(())
}

/// Launch fixtures live in one host-owned folder, `studio-fixture`: beside
/// the OctoSense home on Android and OpenHarmony (in the package's private
/// `files/`), inside the home elsewhere. The intent extra that names a fixture
/// is readable by any app that can start Home, so a spec or workspace anywhere
/// else, an app's own storage say, is refused before anything is created.
fn fixtures_root() -> Result<PathBuf, String> {
    let home = crate::octosense::paths::home();
    let parent = if cfg!(any(target_os = "android", target_env = "ohos")) {
        home.parent().map(Path::to_path_buf).unwrap_or_else(|| home.clone())
    } else {
        home
    };
    let root = parent.join("studio-fixture");
    std::fs::create_dir_all(&root).map_err(|e| format!("fixtures: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("fixtures: {e}"))?;
    }
    std::fs::canonicalize(&root).map_err(|e| format!("fixtures: {e}"))
}
/// Refuses `path` unless it is inside the fixtures folder. A path that does
/// not exist yet is judged by its nearest existing ancestor, before it is
/// created.
fn confine_to_fixtures(path: &Path) -> Result<(), String> {
    let root = fixtures_root()?;
    if !path.is_absolute()
        || path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return Err("fixture paths must be absolute, without ..".into());
    }
    let mut probe = path.to_path_buf();
    while !probe.exists() {
        let Some(parent) = probe.parent() else { break };
        probe = parent.to_path_buf();
    }
    let real = std::fs::canonicalize(&probe).map_err(|e| format!("fixture path: {e}"))?;
    if !real.starts_with(&root) {
        return Err("fixture paths must be inside OctoSense's studio-fixture folder".into());
    }
    Ok(())
}

#[cfg(unix)]
pub(super) mod scoped {
    use super::*;
    use std::ffi::{CString, OsStr};
    use std::fs::File;
    use std::io::Read;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    use std::path::Component;

    pub struct Workspace {
        dir: Arc<OwnedFd>,
        identity: (u64, u64),
    }
    fn cstr(s: &OsStr) -> Result<CString, String> {
        CString::new(s.as_bytes()).map_err(|_| "NUL in path".into())
    }
    fn openat(dir: i32, name: &OsStr, flags: i32) -> Result<OwnedFd, String> {
        let c = cstr(name)?;
        let fd = unsafe {
            libc::openat(
                dir,
                c.as_ptr(),
                flags | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
                0o600,
            )
        };
        if fd < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        Ok(unsafe { OwnedFd::from_raw_fd(fd) })
    }
    fn parts(path: &str) -> Result<Vec<&OsStr>, String> {
        let parts: Result<Vec<_>, _> = Path::new(path)
            .components()
            .map(|p| match p {
                Component::Normal(n) => Ok(n),
                _ => Err("path must stay relative to your own workspace".to_string()),
            })
            .collect();
        let parts = parts?;
        if parts.is_empty() {
            return Err("empty path".into());
        }
        if parts[0].to_string_lossy().eq_ignore_ascii_case("contexts") {
            return Err("other conversation folders are not inputs".into());
        }
        Ok(parts)
    }
    impl Workspace {
        pub fn prepare_folder(&self, path: &str) -> Result<(), String> {
            let names = parts(path)?;
            if names.len() != 1 || names[0] != OsStr::new(path) {
                return Err("expected one Studio folder name".into());
            }
            let name = cstr(names[0])?;
            let dir = self.dir.as_raw_fd();
            // SAFETY: the descriptor and NUL-terminated name outlive mkdirat.
            if unsafe { libc::mkdirat(dir, name.as_ptr(), 0o700) } != 0 {
                let err = std::io::Error::last_os_error();
                if err.kind() != std::io::ErrorKind::AlreadyExists {
                    return Err(err.to_string());
                }
            }
            // Also verify an existing draft is a directory, without following a link.
            openat(dir, names[0], libc::O_RDONLY | libc::O_DIRECTORY)?;
            Ok(())
        }

        pub fn seed_file(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            use std::io::Write;
            self.create_file_at(path, true)?.write_all(bytes).map_err(|e| e.to_string())
        }

        pub fn create_file(&self, path: &str) -> Result<File, String> {
            self.create_file_at(path, false)
        }

        fn create_file_at(&self, path: &str, parents: bool) -> Result<File, String> {
            let names = parts(path)?;
            let mut dir = self.dir.clone();
            for name in &names[..names.len() - 1] {
                if parents {
                    let part = cstr(name)?;
                    // SAFETY: parent descriptor and component stay valid throughout mkdirat.
                    if unsafe { libc::mkdirat(dir.as_raw_fd(), part.as_ptr(), 0o700) } != 0 {
                        let e = std::io::Error::last_os_error();
                        if e.kind() != std::io::ErrorKind::AlreadyExists {
                            return Err(e.to_string());
                        }
                    }
                }
                dir = Arc::new(openat(
                    dir.as_raw_fd(),
                    name,
                    libc::O_RDONLY | libc::O_DIRECTORY,
                )?);
            }
            openat(
                dir.as_raw_fd(),
                names[names.len() - 1],
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            )
            .map(File::from)
        }
        /// Copy only bounded regular files through directory descriptors.
        /// Neither a symlink swap nor an authored relative path can redirect
        /// this snapshot outside the calling conversation's workspace.
        pub fn copy_bundle(
            &self,
            path: &str,
            target: &Path,
            files: usize,
            bytes: usize,
            per_file: usize,
        ) -> Result<(), String> {
            let mut dir = self.dir.clone();
            for name in parts(path)? {
                dir = Arc::new(openat(
                    dir.as_raw_fd(),
                    name,
                    libc::O_RDONLY | libc::O_DIRECTORY,
                )?);
            }
            let mut budget = (files, bytes);
            copy_directory(dir.as_raw_fd(), target, 0, &mut budget, per_file)
        }
        pub fn open(root: &Path, context: Option<&str>) -> Result<Self, String> {
            let mut fd = openat(
                libc::AT_FDCWD,
                root.as_os_str(),
                libc::O_RDONLY | libc::O_DIRECTORY,
            )?;
            if let Some(context) = context {
                let component = parts(context)?;
                if component.len() != 1 {
                    return Err("invalid trusted context id".into());
                }
                fd = openat(
                    fd.as_raw_fd(),
                    OsStr::new("contexts"),
                    libc::O_RDONLY | libc::O_DIRECTORY,
                )?;
                fd = openat(
                    fd.as_raw_fd(),
                    component[0],
                    libc::O_RDONLY | libc::O_DIRECTORY,
                )?;
            }
            let file = File::from(fd);
            let m = file.metadata().map_err(|e| e.to_string())?;
            Ok(Self {
                identity: (m.dev(), m.ino()),
                dir: Arc::new(file.into()),
            })
        }
        pub fn verify(&self, root: &Path, context: Option<&str>) -> Result<(), String> {
            if Self::open(root, context)?.identity != self.identity {
                return Err("workspace changed during render".into());
            }
            Ok(())
        }
        pub fn read(&self, path: &str, cap: usize) -> Result<String, String> {
            let names = parts(path)?;
            let mut dir = self.dir.clone();
            for name in &names[..names.len() - 1] {
                dir = Arc::new(openat(
                    dir.as_raw_fd(),
                    name,
                    libc::O_RDONLY | libc::O_DIRECTORY,
                )?);
            }
            let mut file = File::from(openat(
                dir.as_raw_fd(),
                names[names.len() - 1],
                libc::O_RDONLY,
            )?);
            let meta = file.metadata().map_err(|e| e.to_string())?;
            if !meta.is_file() || meta.len() > cap as u64 {
                return Err("input must be a bounded regular file".into());
            }
            let mut out = String::new();
            (&mut file)
                .take(cap as u64 + 1)
                .read_to_string(&mut out)
                .map_err(|e| e.to_string())?;
            if out.len() > cap {
                return Err("input exceeds render limit".into());
            }
            Ok(out)
        }
        pub fn result_file(&self) -> Result<File, String> {
            openat(
                self.dir.as_raw_fd(),
                OsStr::new("studio-result.json"),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            )
            .map(File::from)
        }
        pub fn output(&self) -> Result<Output, String> {
            self.output_extension("png")
        }
        pub fn output_json(&self) -> Result<Output, String> {
            self.output_extension("json")
        }
        /// An image file, in the formats the `model` service returns.
        pub fn output_image(&self, format: &str) -> Result<Output, String> {
            if !matches!(format, "png" | "jpg") {
                return Err(format!("unexpected image format {format}"));
            }
            self.output_extension(format)
        }
        fn output_extension(&self, extension: &str) -> Result<Output, String> {
            let name = format!(".studio-{}.{}", uuid::Uuid::new_v4(), extension);
            let fd = openat(
                self.dir.as_raw_fd(),
                OsStr::new(&name),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            )?;
            Ok(Output {
                file: File::from(fd),
                dir: self.dir.clone(),
                name,
                keep: false,
            })
        }
    }
    fn copy_directory(
        fd: i32,
        target: &Path,
        depth: usize,
        budget: &mut (usize, usize),
        per_file: usize,
    ) -> Result<(), String> {
        use std::os::unix::ffi::OsStringExt;
        if depth > 8 {
            return Err("bundle directory depth exceeds 8".into());
        }
        let duplicate = unsafe { libc::dup(fd) };
        if duplicate < 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        let stream = unsafe { libc::fdopendir(duplicate) };
        if stream.is_null() {
            unsafe {
                libc::close(duplicate);
            }
            return Err(std::io::Error::last_os_error().to_string());
        }
        struct Dir(*mut libc::DIR);
        impl Drop for Dir {
            fn drop(&mut self) {
                unsafe {
                    libc::closedir(self.0);
                }
            }
        }
        let stream = Dir(stream);
        loop {
            let entry = unsafe { libc::readdir(stream.0) };
            if entry.is_null() {
                break;
            }
            let name = unsafe { std::ffi::CStr::from_ptr((*entry).d_name.as_ptr()) }.to_bytes();
            if name == b"." || name == b".." {
                continue;
            }
            if budget.0 == 0 {
                return Err("bundle exceeds file/directory count limit".into());
            }
            budget.0 -= 1;
            let name = std::ffi::OsString::from_vec(name.to_vec());
            if name.to_string_lossy().to_ascii_lowercase().ends_with(".wasm") {
                return Err("this Studio release accepts no WebAssembly files".into());
            }
            let input = File::from(openat(fd, &name, libc::O_RDONLY)?);
            let meta = input.metadata().map_err(|e| e.to_string())?;
            let output = target.join(&name);
            if meta.is_dir() {
                std::fs::create_dir(&output).map_err(|e| e.to_string())?;
                copy_directory(input.as_raw_fd(), &output, depth + 1, budget, per_file)?;
            } else if meta.is_file() {
                let cap = per_file.min(budget.1);
                if meta.len() > cap as u64 {
                    return Err("bundle exceeds byte limit".into());
                }
                let mut bytes = Vec::new();
                input
                    .take(cap as u64 + 1)
                    .read_to_end(&mut bytes)
                    .map_err(|e| e.to_string())?;
                if bytes.len() > cap {
                    return Err("bundle exceeds byte limit".into());
                }
                budget.1 -= bytes.len();
                std::fs::write(&output, bytes).map_err(|e| e.to_string())?;
            } else {
                return Err("bundle accepts only regular files and directories".into());
            }
        }
        Ok(())
    }
    pub struct Output {
        pub file: File,
        dir: Arc<OwnedFd>,
        name: String,
        keep: bool,
    }
    impl Output {
        pub fn path(&self) -> &str {
            &self.name
        }
        pub fn keep(mut self) -> String {
            self.keep = true;
            self.name.clone()
        }
    }
    impl Drop for Output {
        fn drop(&mut self) {
            if !self.keep {
                if let Ok(name) = CString::new(self.name.clone()) {
                    unsafe {
                        libc::unlinkat(self.dir.as_raw_fd(), name.as_ptr(), 0);
                    }
                }
            }
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    #[test]
    fn context_inputs_and_outputs_stay_with_the_caller() {
        let temp = crate::app_storage::tests::Scratch::new("studio");
        let root = temp.0.as_path();
        std::fs::create_dir_all(root.join("contexts/a")).unwrap();
        std::fs::create_dir_all(root.join("contexts/b")).unwrap();
        std::fs::write(root.join("contexts/a/card.l0"), "own").unwrap();
        std::fs::write(root.join("contexts/b/card.l0"), "other").unwrap();
        let scope = scoped::Workspace::open(root, Some("a")).unwrap();
        assert_eq!(scope.read("card.l0", SOURCE_MAX).unwrap(), "own");
        for path in ["../b/card.l0", "/etc/passwd", "../../card.l0"] {
            assert!(scope.read(path, SOURCE_MAX).is_err(), "{path}");
        }
        assert!(scoped::Workspace::open(root, Some("../b")).is_err());
        let output = scope.output().unwrap();
        let name = output.keep();
        assert!(root.join("contexts/a").join(&name).is_file());
        assert!(!root.join(&name).exists());
        assert!(!root.join("contexts/b").join(&name).exists());
        let peer = scoped::Workspace::open(root, None).unwrap();
        assert!(peer.read("contexts/b/card.l0", SOURCE_MAX).is_err());
        assert!(peer.read("Contexts/b/card.l0", SOURCE_MAX).is_err());
    }

    #[test]
    fn inputs_reject_links_devices_and_oversized_data() {
        let temp = crate::app_storage::tests::Scratch::new("studio");
        let outside = crate::app_storage::tests::Scratch::new("studio");
        std::fs::write(outside.0.as_path().join("private"), "private").unwrap();
        symlink(outside.0.as_path(), temp.0.as_path().join("jump")).unwrap();
        symlink(
            outside.0.as_path().join("private"),
            temp.0.as_path().join("file-link"),
        )
        .unwrap();
        symlink("/dev/zero", temp.0.as_path().join("device")).unwrap();
        std::fs::write(temp.0.as_path().join("large"), vec![b'x'; DATA_MAX + 1]).unwrap();
        let scope = scoped::Workspace::open(temp.0.as_path(), None).unwrap();
        for path in ["jump/private", "file-link", "device", "large"] {
            assert!(scope.read(path, DATA_MAX).is_err(), "{path}");
        }
        std::fs::create_dir_all(temp.0.as_path().join("contexts")).unwrap();
        symlink(outside.0.as_path(), temp.0.as_path().join("contexts/other")).unwrap();
        assert!(scoped::Workspace::open(temp.0.as_path(), Some("other")).is_err());
    }

    #[test]
    fn failed_outputs_are_unlinked_and_workspace_replacement_is_detected() {
        let temp = crate::app_storage::tests::Scratch::new("studio");
        let root = temp.0.as_path().join("workspace");
        std::fs::create_dir(&root).unwrap();
        let scope = scoped::Workspace::open(&root, None).unwrap();
        {
            let _output = scope.output().unwrap();
            let artifact = scope.output_json().unwrap();
            assert!(artifact.path().ends_with(".json"));
        }
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        std::fs::rename(&root, temp.0.as_path().join("old")).unwrap();
        std::fs::create_dir(&root).unwrap();
        assert!(scope.verify(&root, None).is_err());
    }

    #[test]
    fn studio_preview_prepares_only_its_project_folder_and_preserves_edits() {
        let temp = crate::app_storage::tests::Scratch::new("studio");
        let root = temp.0.as_path();
        let scope = scoped::Workspace::open(root, None).unwrap();
        let name = "studio-1234567890abcdef";
        scope.prepare_folder(name).unwrap();
        let source = root.join(name).join("main.splash");
        std::fs::write(&source, "saved").unwrap();
        scope.prepare_folder(name).unwrap();
        assert_eq!(std::fs::read_to_string(source).unwrap(), "saved");
        symlink(root.join(name), root.join("studio-link")).unwrap();
        scope.seed_file(&format!("{name}/art/icon.png"), &[1, 2, 3]).unwrap();
        assert_eq!(std::fs::read(root.join(name).join("art/icon.png")).unwrap(), [1, 2, 3]);
        assert!(scope.seed_file(&format!("{name}/main.splash"), b"replace").is_err());
        assert!(scope.seed_file("studio-link/art/other", b"escape").is_err());
        assert!(scope.seed_file("../outside", b"escape").is_err());
        std::fs::write(root.join("studio-file"), "unrelated").unwrap();
        for path in ["../outside", "/absolute", "other/child", "contexts", "studio-link", "studio-file"] {
            assert!(scope.prepare_folder(path).is_err(), "{path}");
        }
    }

    #[test]
    fn schema_does_not_accept_workspace_output_or_bundle_paths() {
        let schema = declaration("system")["input_schema"].clone();
        assert!(super::super::schema::check(
            &schema,
            &json!({"source_path":"main.card","dark":true})
        )
        .is_ok());
        for extra in [
            "workspace",
            "app",
            "context_id",
            "output",
            "bundle",
            "width",
        ] {
            let mut args = json!({"source_path":"main.card"});
            args[extra] = json!("untrusted");
            assert!(
                super::super::schema::check(&schema, &args).is_err(),
                "{extra}"
            );
        }
    }

    #[test]
    fn flow_response_claim_survives_restart_without_replaying_a_request() {
        let temp = crate::app_storage::tests::Scratch::new("studio-flow-claim");
        std::fs::create_dir(temp.0.join("responses")).unwrap();
        let path = "responses/11111111-1111-4111-8111-111111111111.json";
        {
            let first = scoped::Workspace::open(&temp.0, None).unwrap();
            let _claim = first.create_file(path).unwrap();
            assert!(first.create_file(path).is_err());
        }
        let restarted = scoped::Workspace::open(&temp.0, None).unwrap();
        // Even a crash before writing the response consumes the UUID. The
        // polling loop sees this before adding it to its per-process limit.
        assert_eq!(restarted.read(path, 1024 * 1024).unwrap(), "");
        assert!(restarted.create_file(path).is_err());
    }

    #[test]
    fn cancellation_marks_the_running_call() {
        let executor = StudioExecutor::default();
        let flag = Arc::new(AtomicBool::new(false));
        let id = format!("cancel-test-{}", uuid::Uuid::new_v4());
        executor
            .running
            .lock()
            .unwrap()
            .insert(id.clone(), flag.clone());
        executor.cancel(&id);
        assert!(flag.load(Ordering::SeqCst));
    }
}
