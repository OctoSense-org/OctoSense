//! Persistent project workspace, version snapshots, deterministic pre-flight
//! checks, Creator Sandbox local installation, and App Hub submission staging
//! for OctoSense Studio (ADR 0016).

mod generated;
pub use generated::{apply_generated, discard_generated, has_generated, invalidate_request,
    open_generated, pending_generated, review_contrast, review_generated, review_input_notice};
pub(crate) use generated::follow_up;
#[cfg(unix)]
pub(crate) use generated::refinement_files;
#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
pub(crate) use generated::{capture_generated, is_input_tested, main_splash_changed, record_contrast, record_input_tested};

use super::templates::{
    find_style_variant, find_template, generate_listing, generate_manifest,
    generate_splash_source_with_variant, slugify_app_id, IconKind, StylePreset, TEMPLATES,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Mutex, OnceLock,
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProjectStage {
    Idea,
    Develop,
    Publish,
    Live,
}

impl ProjectStage {
    pub fn step_index(self) -> usize {
        match self {
            ProjectStage::Idea => 0,
            ProjectStage::Develop => 1,
            ProjectStage::Publish => 2,
            ProjectStage::Live => 3,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            ProjectStage::Idea => "Idea",
            ProjectStage::Develop => "Developing",
            ProjectStage::Publish => "Ready",
            ProjectStage::Live => "Published",
        }
    }
}

impl StudioProject {
    /// An idea has a fallback source on disk, but it is not a chosen template.
    pub(super) fn is_draft(&self) -> bool {
        self.template_id.is_none() && !has_generated(self) && !self.installed && !self.published_to_hub
    }

    /// Legacy projects also assigned the template score to drafts and kept
    /// it after applying a generated revision. Neither is a rated template.
    pub(super) fn template_score(&self) -> Option<u8> {
        self.template_id.as_ref()?;
        if has_generated(self) { None } else { self.ux_score }
    }

    /// An empty refinement still has a saved app behind it.
    pub(super) fn is_blank_draft(&self) -> bool {
        self.idea.trim().is_empty() && self.is_draft()
    }

    /// True when the app is published to App Hub, installed to Home, or in Live stage.
    pub fn is_published(&self) -> bool {
        self.stage == ProjectStage::Live || self.published_to_hub || self.installed
    }

    /// Canonical user-facing status label for My Work filter badges.
    pub fn status_label(&self) -> &'static str {
        if self.published_to_hub {
            "Published"
        } else if self.installed || self.stage == ProjectStage::Live {
            "Installed"
        } else {
            self.stage.badge()
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CheckStatus {
    Passed,
    Failed,
    Unmeasured,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightCheck {
    pub label: String,
    pub status: CheckStatus,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightReport {
    pub checks: Vec<PreflightCheck>,
    pub all_passed: bool,
    pub bundle_hash: String,
    pub permissions_summary: String,
    #[serde(skip)]
    pub current_install: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StudioProject {
    pub id: String,
    pub app_id: String,
    pub title: String,
    pub subtitle: String,
    pub idea: String,
    pub category: String,
    pub template_id: Option<String>,
    #[serde(default)]
    pub style_variant: Option<String>,
    pub style: StylePreset,
    pub icon: IconKind,
    pub stage: ProjectStage,
    pub version: u32,
    pub semver: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ux_score: Option<u8>,
    pub installed: bool,
    pub published_to_hub: bool,
    pub updated_at: u64,
    pub last_status: String,
    #[serde(default)]
    pub share_path: Option<String>,
    #[serde(default)]
    pub submission_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) generated: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) request: Option<generated::Request>,
}

/// Shell-side actions requested by the Studio UI (drained on the UI thread in `lib.rs`).
#[derive(Clone, Debug)]
pub enum ShellAction {
    LaunchApp(String),
    ShowPreview(String),
    OpenAssistant,
    OpenAiProviders,
}

static SHELL_ACTIONS: OnceLock<Mutex<VecDeque<ShellAction>>> = OnceLock::new();

enum PersistJob {
    SaveMeta(StudioProject),
    WriteFiles(StudioProject),
    Delete(String),
    Flush(mpsc::SyncSender<()>),
}

static PERSIST_TX: OnceLock<mpsc::Sender<PersistJob>> = OnceLock::new();

fn persist_tx() -> &'static mpsc::Sender<PersistJob> {
    PERSIST_TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel::<PersistJob>();
        let _ = std::thread::Builder::new()
            .name("studio-persist".to_string())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    match job {
                        PersistJob::SaveMeta(proj) => {
                            let _ = save_project(&proj);
                        }
                        PersistJob::WriteFiles(proj) => {
                            let _ = write_project_files(&proj);
                        }
                        PersistJob::Delete(id) => {
                            let _ = delete_project(&id);
                        }
                        PersistJob::Flush(done) => {
                            let _ = done.send(());
                        }
                    }
                }
            });
        tx
    })
}

/// Queue metadata persistence off the UI thread so taps and stage switches never block VSync.
pub fn save_project_async(project: StudioProject) {
    let _ = persist_tx().send(PersistJob::SaveMeta(project));
}

/// Queue full project bundle writes (manifest + Splash + listing + snapshot) off the UI thread.
pub fn write_project_files_async(project: StudioProject) {
    let _ = persist_tx().send(PersistJob::WriteFiles(project));
}

/// Queue project directory deletion off the UI thread.
pub fn delete_project_async(project_id: String) {
    let _ = persist_tx().send(PersistJob::Delete(project_id));
}

/// Wait until all queued async project writes have finished on disk before a read/install/export.
pub fn flush_pending_writes() {
    if let Some(tx) = PERSIST_TX.get() {
        let (done_tx, done_rx) = mpsc::sync_channel(1);
        if tx.send(PersistJob::Flush(done_tx)).is_ok() {
            let _ = done_rx.recv();
        }
    }
}

fn action_queue() -> &'static Mutex<VecDeque<ShellAction>> {
    SHELL_ACTIONS.get_or_init(Default::default)
}

pub fn request_shell_action(action: ShellAction) {
    action_queue()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .push_back(action);
    makepad_widgets::makepad_platform::SignalToUI::set_ui_signal();
}

pub fn take_shell_actions() -> Vec<ShellAction> {
    let mut q = action_queue().lock().unwrap_or_else(|e| e.into_inner());
    q.drain(..).collect()
}

fn next_project_nonce() -> u64 {
    static NONCE: AtomicU64 = AtomicU64::new(1);
    NONCE.fetch_add(1, Ordering::Relaxed)
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn relative_time(updated_at: u64) -> String {
    let now = now_secs();
    let delta = now.saturating_sub(updated_at);
    if delta < 60 {
        "Just now".to_string()
    } else if delta < 3600 {
        format!("{}m ago", delta / 60)
    } else if delta < 86400 {
        format!("{}h ago", delta / 3600)
    } else {
        format!("{}d ago", delta / 86400)
    }
}

/// Root folder for Studio creator projects (`<makepad_home>/studio/projects`).
pub fn projects_root() -> PathBuf {
    crate::theme::makepad_home().join("studio").join("projects")
}

pub fn project_dir(root: &Path, id: &str) -> PathBuf {
    root.join(id)
}

pub fn project_src_dir(root: &Path, id: &str) -> PathBuf {
    root.join(id).join("src")
}

pub fn load_all_projects() -> Vec<StudioProject> {
    load_all_projects_at(&projects_root())
}

/// One project as it is on disk, with its build request joined to the build
/// in progress, or `None` when the folder holds no project of that id.
fn tracked_project_at(root: &Path, id: &str) -> Option<StudioProject> {
    let dir = project_dir(root, id);
    let mut project: StudioProject = serde_json::from_slice(&std::fs::read(dir.join("project.json")).ok()?).ok()?;
    if project.id != id {
        return None;
    }
    generated::restore_review(&dir, &mut project);
    Some(project)
}

/// The projects Studio keeps on disk, and nothing else: reading them writes
/// nothing.
fn tracked_projects_at(root: &Path) -> Vec<StudioProject> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| tracked_project_at(root, entry.file_name().to_str()?))
        .collect()
}

pub fn load_all_projects_at(root: &Path) -> Vec<StudioProject> {
    let mut out = tracked_projects_at(root);
    // Surface any already-installed local `dev.studio.*` apps (such as apps
    // authored through Assistant) in My Work if not already tracked as a project.
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    {
        for bundle in crate::host_tools::studio_bundles::installed_apps() {
            if out.iter().any(|p| p.app_id == bundle.id) {
                continue;
            }
            let slug = bundle.id.trim_start_matches("dev.studio.");
            let id = format!("installed-{slug}");
            let proj = StudioProject {
                id: id.clone(),
                app_id: bundle.id.clone(),
                title: bundle.name.clone(),
                subtitle: "Installed on this device".to_string(),
                idea: format!("Installed Studio app {}", bundle.name),
                category: "lifestyle".to_string(),
                template_id: None,
                style_variant: None,
                style: StylePreset::LiquidOrb,
                icon: IconKind::WaterOrb,
                stage: ProjectStage::Live,
                version: 1,
                semver: bundle.version.clone(),
                ux_score: None,
                installed: true,
                published_to_hub: false,
                updated_at: now_secs(),
                last_status: "Installed on Home".to_string(),
                share_path: None,
                submission_path: None,
                generated: None,
                request: None,
            };
            // Mirror its source into a project directory so the creator can inspect/publish/refine it.
            let src = project_src_dir(root, &id);
            if !src.join("main.splash").is_file() {
                let _ = std::fs::create_dir_all(&src);
                let _ = std::fs::write(src.join("main.splash"), &bundle.source);
                let manifest = generate_manifest(&bundle.id, &bundle.name, &bundle.version);
                let _ = std::fs::write(
                    src.join("manifest.json"),
                    serde_json::to_string_pretty(&manifest).unwrap_or_default(),
                );
                let listing = generate_listing(
                    &bundle.name,
                    "Built with OctoSense Studio",
                    &proj.idea,
                    "lifestyle",
                    &bundle.version,
                );
                let _ = std::fs::write(
                    src.join("listing.json"),
                    serde_json::to_string_pretty(&listing).unwrap_or_default(),
                );
                let _ = save_project_at(root, &proj);
            }
            out.push(proj);
        }
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    out
}

pub fn save_project(project: &StudioProject) -> Result<(), String> {
    save_project_at(&projects_root(), project)
}

pub fn save_project_at(root: &Path, project: &StudioProject) -> Result<(), String> {
    let dir = project_dir(root, &project.id);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let body = serde_json::to_string_pretty(project).map_err(|e| e.to_string())?;
    generated::atomic_write(&dir.join("project.json"), body.as_bytes())
}

pub fn save_snapshot_at(root: &Path, project: &StudioProject) -> Result<(), String> {
    let src = project_src_dir(root, &project.id);
    let snap = project_dir(root, &project.id)
        .join("snapshots")
        .join(format!("v{}", project.version));
    std::fs::create_dir_all(&snap).map_err(|e| e.to_string())?;
    let mut saved = project.clone();
    invalidate_request(&mut saved);
    generated::atomic_write(&snap.join("project.json"), &serde_json::to_vec(&saved).map_err(|e| e.to_string())?)?;
    if has_generated(&saved) {
        return Ok(());
    }
    for name in ["manifest.json", "main.splash", "listing.json"] {
        let from = src.join(name);
        if from.is_file() {
            std::fs::copy(&from, snap.join(name)).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn rollback_snapshot(project: &mut StudioProject) -> Result<String, String> {
    flush_pending_writes();
    rollback_snapshot_at(&projects_root(), project)
}

pub fn rollback_snapshot_at(root: &Path, project: &mut StudioProject) -> Result<String, String> {
    if project.version <= 1 {
        return Err("Already at the earliest version (v1).".to_string());
    }
    let prev = project.version - 1;
    let snap = project_dir(root, &project.id)
        .join("snapshots")
        .join(format!("v{prev}"));
    // Old snapshots contain only the template files.
    let mut saved = if snap.join("project.json").is_file() {
        let bytes = std::fs::read(snap.join("project.json")).map_err(|e| e.to_string())?;
        let saved: StudioProject = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
        if saved.id != project.id || saved.app_id != project.app_id || saved.version != prev {
            return Err("Snapshot does not match this project.".into());
        }
        saved
    } else {
        let mut legacy = project.clone();
        legacy.generated = None;
        legacy.version = prev;
        legacy
    };
    invalidate_request(&mut saved);
    if has_generated(&saved) {
        generated::checked_source(root, &saved)?;
    } else {
        if !snap.join("main.splash").is_file() {
            return Err(format!("Snapshot v{prev} not found."));
        }
        let src = project_src_dir(root, &project.id);
        std::fs::create_dir_all(&src).map_err(|e| e.to_string())?;
        for name in ["manifest.json", "main.splash", "listing.json"] {
            let from = snap.join(name);
            if from.is_file() {
                std::fs::copy(&from, src.join(name)).map_err(|e| e.to_string())?;
            }
        }
    }
    // Undo restores source, never the separate install or publication.
    saved.installed = false;
    saved.published_to_hub = false;
    saved.stage = ProjectStage::Develop;
    saved.updated_at = now_secs();
    saved.last_status = format!("Restored snapshot v{prev}");
    save_project_at(root, &saved)?;
    *project = saved;
    Ok(project.last_status.clone())
}

pub fn build_from_template(template_id: &str) -> StudioProject {
    build_from_template_custom(template_id, None, None)
}

/// Extract an explicit app name from prompts like
/// `"Build an offline Reading Log app called PageMark with 3 preloaded books"`
/// or `"Make an app named \"Habit Pulse\" for workouts"`.
fn extract_explicit_app_name(prompt: &str) -> Option<String> {
    let trimmed = prompt.trim();
    if trimmed.is_empty() {
        return None;
    }

    // Check ASCII English markers ("called", "named", "titled") at word boundaries.
    let lower = trimmed.to_ascii_lowercase();
    let bytes = lower.as_bytes();
    let is_word = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut after: Option<&str> = None;
    for marker in ["called", "named", "titled"] {
        let mut search = 0;
        while let Some(rel) = lower[search..].find(marker) {
            let start = search + rel;
            let end = start + marker.len();
            let before_ok = start == 0 || !is_word(bytes[start - 1]);
            let after_ok = end < bytes.len() && bytes[end].is_ascii_whitespace();
            if before_ok && after_ok {
                after = Some(trimmed[end..].trim_start());
                break;
            }
            search = start + 1;
        }
        if after.is_some() {
            break;
        }
    }

    // Check common Chinese explicit naming markers.
    if after.is_none() {
        for marker in ["叫做", "名为", "叫"] {
            if let Some(pos) = trimmed.find(marker) {
                let rest = trimmed[pos + marker.len()..].trim_start();
                if !rest.is_empty() {
                    after = Some(rest);
                    break;
                }
            }
        }
    }

    let rest = after?;
    if rest.is_empty() {
        return None;
    }

    // If explicitly quoted, read up to the matching closing quote.
    let mut chars = rest.chars();
    let first = chars.next()?;
    let closing = match first {
        '"' => Some('"'),
        '\'' => Some('\''),
        '“' => Some('”'),
        '‘' => Some('’'),
        '《' => Some('》'),
        '「' => Some('」'),
        _ => None,
    };
    let candidate = if let Some(close) = closing {
        let inner = chars.as_str();
        let end = inner.find(close)?;
        inner[..end].trim().to_string()
    } else {
        // Stop at clause punctuation or CJK particle `的`, then take up to 3 words
        // stopping before English connector/clause words.
        let clause_end = rest
            .find(|c: char| {
                matches!(
                    c,
                    ',' | '.' | ';' | ':' | '!' | '?' | '(' | ')' | '—' | '–'
                        | '，' | '。' | '、' | '；' | '：' | '！' | '？' | '的'
                )
            })
            .unwrap_or(rest.len());
        let clause = rest[..clause_end].trim();
        let stop_words = [
            "with", "that", "which", "for", "where", "to", "using", "featuring",
            "showing", "having", "and", "in", "on", "by", "from", "as", "whose",
            "after", "app", "application",
        ];
        let mut words = Vec::new();
        for raw_word in clause.split_whitespace() {
            let clean = raw_word.trim_matches(|c: char| {
                matches!(c, '"' | '\'' | '“' | '”' | '‘' | '’' | ',' | '.' | ':' | ';')
            });
            if clean.is_empty() {
                continue;
            }
            if stop_words.contains(&clean.to_ascii_lowercase().as_str()) {
                break;
            }
            words.push(clean);
            if words.len() >= 3 {
                break;
            }
        }
        words.join(" ")
    };

    let candidate = candidate.trim();
    if candidate.is_empty() {
        return None;
    }
    let short: String = candidate.chars().take(24).collect();
    let short = short.trim();
    (!short.is_empty()).then(|| short.to_string())
}

/// Extract a crisp app title from a natural-language Chinese or English voice/text
/// prompt spoken on top of a template (e.g., `"用这个模版做一个东京美食攻略 app"` -> `"东京美食攻略"`,
/// `"Make a Tokyo Ramen Guide app with this template"` -> `"Tokyo Ramen Guide"`).
pub fn extract_title_from_template_prompt(prompt: &str, fallback: &str) -> String {
    let mut s = prompt.trim().trim_matches(|c| {
        matches!(
            c,
            '"' | '\'' | '“' | '”' | '‘' | '’' | '。' | '!' | '！' | '?' | '？' | '.' | ',' | '，'
        )
    });
    if s.is_empty() {
        return fallback.to_string();
    }
    if let Some(explicit) = extract_explicit_app_name(s) {
        return explicit;
    }

    // Strip common Chinese lead-in phrases (longest first).
    let zh_prefixes = [
        "请帮我用这个模版做一个",
        "请帮我用这个模板做一个",
        "帮我用这个模版做一个",
        "帮我用这个模板做一个",
        "帮我用这个模版做个",
        "帮我用这个模板做个",
        "用这个模版帮我做一个",
        "用这个模板帮我做一个",
        "用这个模版做一个",
        "用这个模板做一个",
        "用这个模版做个",
        "用这个模板做个",
        "用这个模版制作一个",
        "用这个模板制作一个",
        "用这个模版制作",
        "用这个模板制作",
        "用这个模版做",
        "用这个模板做",
        "基于这个模版做一个",
        "基于这个模板做一个",
        "基于这个模版做",
        "基于这个模板做",
        "用此模版做一个",
        "用此模板做一个",
        "帮我做一个",
        "帮我做个",
        "我想做一个",
        "我想做个",
        "新建一个",
        "做一个",
        "做个",
    ];
    for pref in zh_prefixes {
        if let Some(rest) = s.strip_prefix(pref) {
            s = rest.trim();
            break;
        }
    }

    // Strip common English lead-in phrases (case-insensitive).
    let lower = s.to_lowercase();
    let en_prefixes = [
        "use this template to make an ",
        "use this template to make a ",
        "use this template to build an ",
        "use this template to build a ",
        "use this template to create an ",
        "use this template to create a ",
        "use this template for an ",
        "use this template for a ",
        "use this template for ",
        "make an app with this template for ",
        "make a app with this template for ",
        "make an ",
        "make a ",
        "build an ",
        "build a ",
        "create an ",
        "create a ",
        "please make an ",
        "please make a ",
    ];
    for pref in en_prefixes {
        if lower.starts_with(pref) {
            s = s[pref.len()..].trim();
            break;
        }
    }

    // Strip trailing boilerplate in English or Chinese.
    let mut cleaned = s.to_string();
    for suf in [
        " with this template",
        " using this template",
        " from this template",
        " app",
        " App",
        " APP",
        "应用",
        "小程序",
        "软件",
    ] {
        if cleaned.len() > suf.len() + 1 && cleaned.ends_with(suf) {
            cleaned.truncate(cleaned.len() - suf.len());
            cleaned = cleaned.trim().to_string();
        }
    }

    // Trim trailing punctuation again and limit length cleanly by Unicode scalar values.
    let cleaned = cleaned.trim_matches(|c| {
        matches!(
            c,
            '"' | '\'' | '“' | '”' | '。' | '!' | '！' | '?' | '？' | '.' | ',' | '，' | ' '
        )
    });
    if cleaned.is_empty() {
        return fallback.to_string();
    }

    // Title-case pure ASCII Latin prompts nicely; keep CJK/mixed prompts crisp as spoken.
    let is_ascii_latin = cleaned.chars().all(|c| c.is_ascii());
    let formatted = if is_ascii_latin {
        cleaned
            .split_whitespace()
            .take(4)
            .map(|w| {
                let mut chars = w.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        cleaned.to_string()
    };

    let short: String = formatted.chars().take(24).collect();
    if short.trim().is_empty() {
        fallback.to_string()
    } else {
        short.trim().to_string()
    }
}

pub fn build_from_template_custom(
    template_id: &str,
    style_variant: Option<&str>,
    custom_prompt: Option<&str>,
) -> StudioProject {
    let tpl = find_template(template_id).unwrap_or(&TEMPLATES[0]);
    let ts = now_secs();
    let nonce = next_project_nonce();
    let suffix = format!("{ts}-{nonce}");
    let id = format!("{}-{suffix}", tpl.id);
    let chosen_variant = find_style_variant(tpl.id, style_variant);
    let trimmed_prompt = custom_prompt.map(str::trim).filter(|s| !s.is_empty());

    let title = match trimmed_prompt {
        Some(p) => extract_title_from_template_prompt(p, tpl.name),
        None => tpl.name.to_string(),
    };

    // Ensure every created project gets a valid, collision-free ASCII `dev.studio.*` id,
    // even when named in Chinese or when creating multiple apps from the same template.
    let base_slug = slugify_app_id(&title);
    let app_id = if base_slug == "dev.studio.my-app" {
        format!("dev.studio.{}-{suffix}", tpl.id.replace('_', "-"))
    } else {
        format!("{base_slug}-{suffix}")
    };

    let subtitle = match (trimmed_prompt, chosen_variant) {
        (Some(_), Some(v)) => format!("From {} \u{00b7} {}", tpl.name, v.short_label),
        (Some(_), None) => format!("From {} template", tpl.name),
        (None, Some(v)) => format!("{} \u{00b7} {}", tpl.subtitle, v.short_label),
        (None, None) => tpl.subtitle.to_string(),
    };
    let idea = trimmed_prompt
        .map(|s| s.to_string())
        .unwrap_or_else(|| tpl.starter_idea.to_string());
    let last_status = match trimmed_prompt {
        Some(p) => format!("Created from {}: {}", tpl.name, p),
        None => format!("Created from {} template", tpl.name),
    };

    StudioProject {
        id,
        app_id,
        title,
        subtitle,
        idea,
        category: tpl.store_category.to_string(),
        template_id: Some(tpl.id.to_string()),
        style_variant: chosen_variant.map(|v| v.id.to_string()),
        style: tpl.default_style,
        icon: tpl.icon,
        stage: ProjectStage::Develop,
        version: 1,
        semver: "1.0.0".to_string(),
        ux_score: Some(chosen_variant.map(|v| v.judge_score).unwrap_or(96)),
        installed: false,
        published_to_hub: false,
        updated_at: ts,
        last_status,
        share_path: None,
        submission_path: None,
        generated: None,
        request: None,
    }
}

/// Zero-blocking template creation for UI taps: builds in memory and persists asynchronously.
pub fn create_from_template_fast(template_id: &str) -> StudioProject {
    create_from_template_custom_fast(template_id, None, None)
}

/// Zero-blocking customized template creation (preserves selected artistic UX variant and
/// optional voice/text customization prompt) and persists asynchronously to My Work.
pub fn create_from_template_custom_fast(
    template_id: &str,
    style_variant: Option<&str>,
    custom_prompt: Option<&str>,
) -> StudioProject {
    let project = build_from_template_custom(template_id, style_variant, custom_prompt);
    write_project_files_async(project.clone());
    project
}

pub fn create_from_template_custom_at(
    root: &Path,
    template_id: &str,
    style_variant: Option<&str>,
    custom_prompt: Option<&str>,
) -> Result<StudioProject, String> {
    let project = build_from_template_custom(template_id, style_variant, custom_prompt);
    write_project_files_at(root, &project)?;
    Ok(project)
}

pub fn create_from_template(template_id: &str) -> Result<StudioProject, String> {
    create_from_template_at(&projects_root(), template_id)
}

pub fn create_from_template_at(root: &Path, template_id: &str) -> Result<StudioProject, String> {
    let project = build_from_template(template_id);
    write_project_files_at(root, &project)?;
    Ok(project)
}

pub fn build_from_idea(idea: &str, style: StylePreset) -> StudioProject {
    let idea_text = idea.trim().to_string();
    let title = infer_title_from_idea(&idea_text);
    let ts = now_secs();
    let app_id = format!("{}-{}", slugify_app_id(&title), &uuid::Uuid::new_v4().simple().to_string()[..12]);
    let id = format!("idea-{}", app_id.trim_start_matches("dev.studio."));
    let icon = infer_icon_from_idea(&idea_text);
    let category = infer_category_from_idea(&idea_text);
    let subtitle = format!("{} · Built in Studio", style.title());
    StudioProject {
        id,
        app_id,
        title,
        subtitle,
        idea: idea_text,
        category: category.to_string(),
        template_id: None,
        style_variant: None,
        style,
        icon,
        stage: ProjectStage::Idea,
        version: 1,
        semver: "1.0.0".to_string(),
        ux_score: None,
        installed: false,
        published_to_hub: false,
        updated_at: ts,
        last_status: "Ready to build".to_string(),
        share_path: None,
        submission_path: None,
        generated: None,
        request: None,
    }
}

/// Keep the draft's identity stable when the user replaces the initial idea.
pub fn finish_idea(project: &mut StudioProject) {
    project.idea = project.idea.trim().to_string();
    if project.template_id.is_none() && project.version == 1 && !project.installed {
        // The fallback Splash embeds this title in both a line comment and a
        // quoted label. Keep line breaks and escapes in the prompt only.
        let title_input = project.idea.replace(|c: char| c.is_control() || c == '\\', " ");
        project.title = extract_title_from_template_prompt(&title_input, "My Studio App");
        project.icon = infer_icon_from_idea(&project.idea);
        project.category = infer_category_from_idea(&project.idea).to_string();
    }
    project.updated_at = now_secs();
}

/// Zero-blocking idea creation for UI taps: builds in memory and persists asynchronously.
pub fn create_from_idea_fast(idea: &str, style: StylePreset) -> StudioProject {
    let project = build_from_idea(idea, style);
    write_project_files_async(project.clone());
    project
}

pub fn create_from_idea(idea: &str, style: StylePreset) -> Result<StudioProject, String> {
    create_from_idea_at(&projects_root(), idea, style)
}

pub fn create_from_idea_at(
    root: &Path,
    idea: &str,
    style: StylePreset,
) -> Result<StudioProject, String> {
    let project = build_from_idea(idea, style);
    write_project_files_at(root, &project)?;
    Ok(project)
}

pub fn write_project_files(project: &StudioProject) -> Result<(), String> {
    write_project_files_at(&projects_root(), project)
}

pub fn write_project_files_at(root: &Path, project: &StudioProject) -> Result<(), String> {
    // Editing the next prompt must never regenerate the saved app or the
    // template beneath it.
    if has_generated(project) {
        return save_project_at(root, project);
    }
    let dir = project_dir(root, &project.id);
    let src = project_src_dir(root, &project.id);
    std::fs::create_dir_all(&src).map_err(|e| e.to_string())?;
    let manifest = generate_manifest(&project.app_id, &project.title, &project.semver);
    std::fs::write(
        src.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let splash = generate_splash_source_with_variant(
        &project.title,
        project.template_id.as_deref(),
        project.style,
        project.style_variant.as_deref(),
    );
    std::fs::write(src.join("main.splash"), splash).map_err(|e| e.to_string())?;
    let listing = generate_listing(
        &project.title,
        &project.subtitle,
        &project.idea,
        &project.category,
        &project.semver,
    );
    std::fs::write(
        src.join("listing.json"),
        serde_json::to_string_pretty(&listing).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let variant_title = project
        .template_id
        .as_deref()
        .and_then(|tid| find_style_variant(tid, project.style_variant.as_deref()))
        .map(|v| v.title)
        .unwrap_or_else(|| project.style.title());
    let brief = json!({
        "title": project.title,
        "idea": project.idea,
        "style": project.style.id(),
        "style_variant": project.style_variant,
        "style_movement": variant_title,
        "style_hint": project.style.prompt_hint(),
        "capabilities": ["storage"],
    });
    std::fs::write(
        dir.join("brief.json"),
        serde_json::to_string_pretty(&brief).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    save_project_at(root, project)?;
    save_snapshot_at(root, project)?;
    Ok(())
}

pub fn read_project_source(project: &StudioProject) -> String {
    flush_pending_writes();
    let path = generated::source_dir(&projects_root(), project).join("main.splash");
    std::fs::read_to_string(path).unwrap_or_else(|_| "// No source yet".to_string())
}

pub fn delete_project(project_id: &str) -> Result<(), String> {
    delete_project_at(&projects_root(), project_id)
}

pub fn delete_project_at(root: &Path, project_id: &str) -> Result<(), String> {
    let dir = project_dir(root, project_id);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub(super) fn matches_home_source(project: &StudioProject, source: &str, installed: Option<&str>) -> bool {
    project.installed && !source.is_empty() && installed == Some(source)
}

pub(super) fn home_generation() -> u64 {
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    return crate::host_tools::studio_bundles::generation();
    #[cfg(not(all(unix, any(feature = "app-hub", native_mobile))))]
    return 0;
}

/// Deterministic App Hub pre-flight gate run locally on the project bundle.
pub fn run_preflight(project: &StudioProject) -> PreflightReport {
    flush_pending_writes();
    run_preflight_at(&projects_root(), project)
}

pub fn run_preflight_at(root: &Path, project: &StudioProject) -> PreflightReport {
    let src = generated::source_dir(root, project);
    let mut checks = Vec::new();
    let mut bundle_valid = true;
    let mut bundle_detail = "manifest.json + main.splash valid".to_string();
    let mut permissions_summary = "Storage only".to_string();

    let manifest_raw = std::fs::read_to_string(src.join("manifest.json")).unwrap_or_default();
    let splash_raw = std::fs::read_to_string(src.join("main.splash")).unwrap_or_default();

    match serde_json::from_str::<Value>(&manifest_raw) {
        Ok(val) => {
            let caps: Vec<String> = val["capabilities"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default();
            if caps.is_empty() {
                permissions_summary = "None (Fully Offline)".to_string();
            } else {
                permissions_summary = caps.join(", ");
            }
            if val["id"].as_str().map(|s| s.starts_with("dev.studio.")).unwrap_or(false) == false {
                bundle_valid = false;
                bundle_detail = "App id must start with dev.studio.".to_string();
            }
        }
        Err(e) => {
            bundle_valid = false;
            bundle_detail = format!("Invalid manifest.json: {e}");
        }
    }

    let offline_safe = !splash_raw.is_empty()
        && splash_raw.len() <= 64 * 1024
        && !splash_raw.contains("://")
        && !splash_raw.contains("http_resource(")
        && !splash_raw.contains("{{assets}}");

    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    if bundle_valid && offline_safe && !has_generated(project) {
        if let Err(err) = crate::host_tools::studio_bundles::check_creator_dir(&src) {
            bundle_valid = false;
            bundle_detail = err;
        }
    }

    if let Err(err) = generated::checked_source(root, project) {
        bundle_valid = false;
        bundle_detail = err;
    }
    checks.push(PreflightCheck {
        label: "Bundle Valid".to_string(),
        status: if bundle_valid { CheckStatus::Passed } else { CheckStatus::Failed },
        detail: bundle_detail,
    });
    checks.push(match project.template_score() {
        Some(score) => PreflightCheck {
            label: format!("Template UX {score}/100"),
            status: if score >= 95 { CheckStatus::Passed } else { CheckStatus::Failed },
            detail: "App Hub requires at least 95/100.".into(),
        },
        None => PreflightCheck {
            label: "UX not measured".into(),
            status: CheckStatus::Unmeasured,
            detail: "No UX review is available for this revision.".into(),
        },
    });
    checks.push(PreflightCheck {
        label: "100% Offline Safe".to_string(),
        status: if offline_safe { CheckStatus::Passed } else { CheckStatus::Failed },
        detail: if offline_safe {
            "Zero external URLs or unpermitted assets".to_string()
        } else {
            "Remove network URLs or reduce main.splash <= 64 KiB".to_string()
        },
    });
    checks.push(PreflightCheck {
        label: format!("Permissions: {permissions_summary}"),
        status: CheckStatus::Passed,
        detail: "Derived deterministically from manifest.json".to_string(),
    });

    // A local edit can leave the old receipt in place. Only offer Open for
    // the current Creator installation. Generated manifests also pin assets.
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    let current_install = project.installed
        && crate::host_tools::studio_bundles::installed(&project.app_id, None).is_ok_and(|b| {
            b.dev_tag.profile_id == crate::host_tools::studio_bundles::CREATOR_TAG_PROFILE
                && matches_home_source(project, &splash_raw, Some(&b.source))
                && (project.generated.is_none()
                    || std::fs::read_to_string(b.root.join("manifest.json"))
                        .is_ok_and(|installed| installed == manifest_raw))
        });
    #[cfg(not(all(unix, any(feature = "app-hub", native_mobile))))]
    let current_install = false;

    let mut hasher = Sha256::new();
    hasher.update(manifest_raw.as_bytes());
    hasher.update(b"\0");
    hasher.update(splash_raw.as_bytes());
    let bundle_hash = format!("{:x}", hasher.finalize());

    let all_passed = checks.iter().all(|c| c.status == CheckStatus::Passed);
    PreflightReport {
        checks,
        all_passed,
        bundle_hash,
        permissions_summary,
        current_install,
    }
}

/// Install a Studio project persistently onto Home via Creator Sandbox (ADR 0016 §2).
pub fn install_to_home(project: &mut StudioProject) -> Result<String, String> {
    flush_pending_writes();
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    {
        let src = generated::checked_source(&projects_root(), project)?;
        if crate::studio::apps::app_is_open(&project.app_id) {
            return Err("Close the installed app on Home before replacing it.".into());
        }
        let result = crate::host_tools::studio_bundles::install_creator_dir(&src)?;
        let app_id = result["id"]
            .as_str()
            .unwrap_or(&project.app_id)
            .to_string();
        project.app_id = app_id.clone();
        project.installed = true;
        project.updated_at = now_secs();
        project.last_status = format!("Installed {} to Home", project.title);
        let _ = save_project(project);
        Ok(app_id)
    }
    #[cfg(not(all(unix, any(feature = "app-hub", native_mobile))))]
    {
        let _ = project;
        Err("Local Studio install is not supported on this build target.".to_string())
    }
}

/// Export a hash-verified shareable `.octoapp.json` creator preview pack.
pub fn export_share_pack(project: &mut StudioProject) -> Result<PathBuf, String> {
    flush_pending_writes();
    export_share_pack_at(&projects_root(), project)
}

pub fn export_share_pack_at(root: &Path, project: &mut StudioProject) -> Result<PathBuf, String> {
    let report = run_preflight_at(root, project);
    // A local preview pack may be unrated. Pending, invalid and unsafe
    // bundles still fail, as do templates below the existing score threshold.
    if report.checks.iter().any(|c| c.status == CheckStatus::Failed) {
        return Err("Fix pre-flight checks before exporting a share pack.".to_string());
    }
    let src = generated::source_dir(root, project);
    let export_dir = project_dir(root, &project.id).join("export");
    std::fs::create_dir_all(&export_dir).map_err(|e| e.to_string())?;
    let slug = project.app_id.trim_start_matches("dev.studio.");
    let file = if let Some(key) = &project.generated {
        format!("{slug}-r{}-{key}.octoapp.json", project.version)
    } else {
        format!("{slug}-v{}.octoapp.json", project.semver)
    };
    let out_path = export_dir.join(file);
    let listing = match std::fs::read_to_string(src.join("listing.json")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.to_string()),
    };
    let mut pack = json!({
        "format": "octosense-creator-pack/v1",
        "kind": "creator_preview",
        "app_id": project.app_id,
        "title": project.title,
        "version": project.semver,
        "ux_score": project.template_score(),
        "sha256": report.bundle_hash,
        "permissions": report.permissions_summary,
        "manifest": std::fs::read_to_string(src.join("manifest.json")).map_err(|e| e.to_string())?,
        "listing": listing,
        "main_splash": std::fs::read_to_string(src.join("main.splash")).map_err(|e| e.to_string())?,
    });
    if has_generated(project) {
        generated::include_files(&src, &mut pack)?;
    }
    std::fs::write(
        &out_path,
        serde_json::to_string_pretty(&pack).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    project.share_path = Some(out_path.to_string_lossy().into_owned());
    project.updated_at = now_secs();
    project.last_status = format!("Share pack ready ({})", &report.bundle_hash[..8]);
    save_project_at(root, project)?;
    Ok(out_path)
}

/// Prepare an App Hub submission bundle (index entry + listing + digest) and
/// transition the project into Stage 4 (Live).
pub fn prepare_apphub_submission(project: &mut StudioProject) -> Result<PathBuf, String> {
    flush_pending_writes();
    prepare_apphub_submission_at(&projects_root(), project)
}

pub fn prepare_apphub_submission_at(
    root: &Path,
    project: &mut StudioProject,
) -> Result<PathBuf, String> {
    let report = run_preflight_at(root, project);
    if !report.all_passed {
        return Err("Complete all pre-flight checks (>= 95/100 UX & valid bundle) before publishing.".to_string());
    }
    let pub_dir = project_dir(root, &project.id).join("publish");
    std::fs::create_dir_all(&pub_dir).map_err(|e| e.to_string())?;
    let listing = generate_listing(
        &project.title,
        &project.subtitle,
        &project.idea,
        &project.category,
        &project.semver,
    );
    std::fs::write(
        pub_dir.join("listing.json"),
        serde_json::to_string_pretty(&listing).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    let submission_path = pub_dir.join("apphub-submission.json");
    let submission = json!({
        "schema": 1,
        "target": "OctoSense-org/OctoSense-App-Hub",
        "app_id": project.app_id,
        "version": project.semver,
        "sha256": report.bundle_hash,
        "ux_score": project.template_score(),
        "permissions": report.permissions_summary,
        "status": "precheck_passed_ready_for_hub",
        "listing": listing,
    });
    std::fs::write(
        &submission_path,
        serde_json::to_string_pretty(&submission).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;

    project.published_to_hub = true;
    project.stage = ProjectStage::Live;
    project.submission_path = Some(submission_path.to_string_lossy().into_owned());
    project.updated_at = now_secs();
    project.last_status = "Submitted · Pre-check passed".to_string();
    save_project_at(root, project)?;
    Ok(submission_path)
}

/// Check the same tools and primary model as the system session. A text
/// build can use a model that does not provide speech transcription.
pub(super) fn check_ai_build() -> Result<(), String> {
    use crate::{host_tools, system_chat};
    #[cfg(kernel)]
    let provider = || system_chat::provider_configured(crate::ai_host::kernel::profile().as_deref());
    #[cfg(not(kernel))]
    let provider = || false;
    check_requirements(
        cfg!(kernel) && host_tools::studio::skill::OFFERED,
        provider,
        system_chat::is_turn_active(),
        system_chat::snapshot().open_question().is_some(),
    )
}

fn check_requirements(
    tools: bool, provider: impl FnOnce() -> bool, busy: bool, question: bool,
) -> Result<(), String> {
    if !tools {
        Err("This build lacks Studio AI tools.".into())
    } else if question {
        Err("Answer the open question in Assistant first.".into())
    } else if busy {
        Err("Assistant is busy. Try again when it finishes.".into())
    } else if !provider() {
        Err("Set a primary model in AI Providers.".into())
    } else {
        Ok(())
    }
}

/// Return the Assistant turn ID. The caller can follow this request even
/// when another conversation starts or the project list changes.
pub fn dispatch_ai_refinement(project: &mut StudioProject, instruction: &str) -> Result<String, String> {
    let trimmed = instruction.trim();
    if trimmed.is_empty() {
        return Err("Speak or type a refinement instruction first.".to_string());
    }
    check_ai_build()?;
    flush_pending_writes();
    let route = generated::begin(&projects_root(), project)
        .map_err(|_| "Could not save this project. Check storage.")?;
    let style = format!("{} ({})", project.style.title(), project.style.prompt_hint());
    Ok(generated::dispatch(route, trimmed, style))
}

/// The project a refinement spoken over an open app belongs to: one Studio
/// keeps on disk whose source Studio generated, so the build starts from the
/// app on screen. A template project or an installed app Studio only mirrors
/// has no such source, and a build for it would start from an empty folder.
fn refinable_project_at(root: &Path, app_id: &str) -> Option<StudioProject> {
    tracked_projects_at(root)
        .into_iter()
        .filter(|p| p.app_id == app_id && generated::has_generated(p))
        .max_by_key(|p| p.updated_at)
}

/// Route a refinement spoken over an open app through the tracked Studio
/// preview pipeline when the app is a project Studio generated. Returns
/// `Ok(None)` for every other app: the caller asks the assistant directly.
pub fn dispatch_ai_refinement_by_app_id(
    app_id: &str,
    instruction: &str,
) -> Result<Option<String>, String> {
    // Saves the Studio view has queued land first, so the request is saved
    // over the project's newest state.
    flush_pending_writes();
    let Some(mut project) = refinable_project_at(&projects_root(), app_id) else {
        return Ok(None);
    };
    let turn = dispatch_ai_refinement(&mut project, instruction)?;
    note_outside_build(&project.id, &turn);
    Ok(Some(turn))
}

/// Builds started outside the Studio view, newest last: `(sequence, project,
/// turn)`. The view holds its own copy of every project; one it does not
/// bring up to date knows nothing of the build and would save over its
/// request.
static OUTSIDE_BUILDS: Mutex<(u64, VecDeque<(u64, String, String)>)> = Mutex::new((0, VecDeque::new()));

fn note_outside_build(project_id: &str, turn: &str) {
    let mut builds = OUTSIDE_BUILDS.lock().unwrap_or_else(|e| e.into_inner());
    builds.0 += 1;
    let sequence = builds.0;
    // One entry for each project: only its latest build matters.
    builds.1.retain(|(_, id, _)| id != project_id);
    builds.1.push_back((sequence, project_id.to_owned(), turn.to_owned()));
    while builds.1.len() > 16 {
        builds.1.pop_front();
    }
}

/// The builds started outside the Studio view after `seen`, as `(project,
/// turn)`, and the sequence to pass next time.
pub fn outside_builds_after(seen: u64) -> (u64, Vec<(String, String)>) {
    let builds = OUTSIDE_BUILDS.lock().unwrap_or_else(|e| e.into_inner());
    let new = builds
        .1
        .iter()
        .filter(|(sequence, _, _)| *sequence > seen)
        .map(|(_, id, turn)| (id.clone(), turn.clone()))
        .collect();
    (builds.0, new)
}

/// A project as it is on disk now, joined to its build in progress.
pub fn reload_project(id: &str) -> Option<StudioProject> {
    tracked_project_at(&projects_root(), id)
}

fn infer_title_from_idea(idea: &str) -> String {
    if let Some(explicit) = extract_explicit_app_name(idea) {
        return explicit;
    }
    let lower = idea.to_lowercase();
    if lower.contains("paris") || lower.contains("seine") || lower.contains("eiffel") || idea.contains("巴黎") {
        return "Paris Lumière".to_string();
    }
    if lower.contains("travel") || lower.contains("trip") || lower.contains("itinerary") || lower.contains("pack") || idea.contains("旅行") || idea.contains("行程") {
        return "WanderAtlas".to_string();
    }
    if lower.contains("weather") || lower.contains("forecast") || lower.contains("rain") || lower.contains("climate") || idea.contains("天气") {
        return "SkyPulse".to_string();
    }
    if lower.contains("news") || lower.contains("tech") || lower.contains("hacker") || lower.contains("wire") || idea.contains("新闻") || idea.contains("科技") {
        return "PulseWire".to_string();
    }
    if lower.contains("water") || lower.contains("hydrat") || lower.contains("wellness") || lower.contains("breath") || lower.contains("meditat") || idea.contains("喝水") || idea.contains("呼吸") || idea.contains("健康") {
        return "AuraFlow".to_string();
    }
    if lower.contains("habit") || lower.contains("streak") || idea.contains("习惯") || idea.contains("打卡") {
        return "Habit Grid".to_string();
    }
    if lower.contains("budget") || lower.contains("expense") || lower.contains("money") || lower.contains("ledger") || idea.contains("记账") {
        return "Pocket Ledger".to_string();
    }
    if lower.contains("focus") || lower.contains("pomodoro") || lower.contains("timer") || lower.contains("chrono") || idea.contains("专注") || idea.contains("番茄") {
        return "Focus Studio".to_string();
    }
    let words: Vec<&str> = idea
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_alphanumeric()))
        .take(3)
        .collect();
    if !words.is_empty() {
        let joined = words.join(" ");
        let short: String = joined.chars().take(24).collect();
        if !short.is_empty() {
            return short;
        }
    }
    "My Studio App".to_string()
}

fn infer_icon_from_idea(idea: &str) -> IconKind {
    let lower = idea.to_lowercase();
    if lower.contains("paris") || lower.contains("eiffel") || idea.contains("巴黎") {
        IconKind::SparkNotes
    } else if lower.contains("travel") || lower.contains("trip") || lower.contains("itinerary") || idea.contains("旅行") {
        IconKind::FocusRing
    } else if lower.contains("weather") || lower.contains("forecast") || idea.contains("天气") {
        IconKind::ZenRings
    } else if lower.contains("news") || lower.contains("tech") || idea.contains("新闻") || idea.contains("科技") {
        IconKind::LedgerBars
    } else if lower.contains("water") || lower.contains("hydrat") || lower.contains("wellness") || lower.contains("breath") || idea.contains("水") || idea.contains("呼吸") {
        IconKind::WaterOrb
    } else if lower.contains("habit") || lower.contains("grid") || idea.contains("习惯") {
        IconKind::HabitDots
    } else {
        IconKind::SparkNotes
    }
}

fn infer_category_from_idea(idea: &str) -> &'static str {
    let lower = idea.to_lowercase();
    if lower.contains("travel") || lower.contains("trip") || lower.contains("paris") || idea.contains("旅行") || idea.contains("巴黎") {
        "travel"
    } else if lower.contains("weather") || lower.contains("forecast") || idea.contains("天气") {
        "weather"
    } else if lower.contains("news") || lower.contains("tech") || idea.contains("新闻") || idea.contains("科技") {
        "news"
    } else if lower.contains("water") || lower.contains("breath") || lower.contains("wellness") || idea.contains("水") || idea.contains("呼吸") {
        "health"
    } else {
        "productivity"
    }
}

#[cfg(test)]
mod tests {
    use super::super::templates::styles_for_template;
    use super::*;

    #[test]
    fn blank_ideas_stay_empty_and_distinct_from_templates() {
        let first = build_from_idea("", StylePreset::LiquidOrb);
        let second = build_from_idea("  \n", StylePreset::LiquidOrb);
        assert_eq!(first.idea, "");
        assert!(json!(first)["ux_score"].is_null());
        assert_eq!(second.idea, "");
        assert_ne!(first.id, second.id);
        assert_ne!(first.app_id, second.app_id);
        assert_eq!(build_from_template("wanderatlas").idea, find_template("wanderatlas").unwrap().starter_idea);
    }

    #[test]
    fn blank_ideas_keep_their_random_workspace_after_editing() {
        let mut project = build_from_idea("", StylePreset::LiquidOrb);
        let (id, app_id) = (project.id.clone(), project.app_id.clone());
        let suffix = app_id.rsplit_once('-').unwrap().1;
        assert_eq!(suffix.len(), 12);
        assert!(suffix.bytes().all(|b| b.is_ascii_hexdigit()));

        project.idea = "Make a counter".into();
        finish_idea(&mut project);
        assert_eq!(project.id, id);
        assert_eq!(project.app_id, app_id);
        assert_eq!(project.title, "Counter");
    }

    #[test]
    fn multiline_idea_stays_intact_with_a_single_line_splash_title() {
        let mut project = build_from_idea("", StylePreset::LiquidOrb);
        let prompt = "喝水\n每天提醒\\";
        project.idea = prompt.into();
        finish_idea(&mut project);
        assert_eq!(project.idea, prompt);
        assert_eq!(project.title, "喝水 每天提醒");
    }

    #[test]
    fn build_requires_tools_and_model_and_never_answers_another_question() {
        let skip = || panic!("blocked builds must not read the provider profile");
        assert!(check_requirements(false, skip, false, false).unwrap_err().contains("tools"));
        assert!(check_requirements(true, skip, true, false).unwrap_err().contains("busy"));
        assert!(check_requirements(true, skip, true, true).unwrap_err().contains("question"));
        assert!(check_requirements(true, || false, false, false).unwrap_err().contains("Providers"));
        assert!(check_requirements(true, || true, false, false).is_ok());
    }

    #[test]
    fn all_builtin_templates_pass_offline_preflight_and_lint() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-tpl-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        for tpl in TEMPLATES {
            let proj = create_from_template_at(&tmp, tpl.id).unwrap();
            let report = run_preflight_at(&tmp, &proj);
            assert!(
                report.all_passed,
                "template {} failed preflight: {:?}",
                tpl.id, report.checks
            );
            assert_eq!(report.bundle_hash.len(), 64);
        }
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn snapshot_and_rollback_restore_previous_splash_source() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-snap-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut proj = create_from_idea_at(&tmp, "Daily water tracker", StylePreset::LiquidOrb).unwrap();
        let v1_src = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();

        proj.version = 2;
        std::fs::write(project_src_dir(&tmp, &proj.id).join("main.splash"), "// v2 changed\n").unwrap();
        save_project_at(&tmp, &proj).unwrap();

        let msg = rollback_snapshot_at(&tmp, &mut proj).unwrap();
        assert!(msg.contains("v1"));
        assert_eq!(proj.version, 1);
        let restored = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();
        assert_eq!(restored, v1_src);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn export_and_apphub_submission_generate_verified_artifacts() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-pub-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let mut proj = create_from_template_at(&tmp, "hydrate_orb").unwrap();

        let pack = export_share_pack_at(&tmp, &mut proj).unwrap();
        assert!(pack.is_file());
        let json: Value = serde_json::from_slice(&std::fs::read(&pack).unwrap()).unwrap();
        assert_eq!(json["ux_score"], json!(proj.ux_score));
        assert!(json["ux_score"].is_number());
        let sub = prepare_apphub_submission_at(&tmp, &mut proj).unwrap();
        assert!(sub.is_file());
        assert_eq!(proj.stage, ProjectStage::Live);
        assert!(proj.published_to_hub);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn all_25_artistic_ux_variants_pass_offline_preflight_and_lint() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-25ux-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let categories = ["wanderatlas", "auraflow", "skypulse", "parislumiere", "pulsewire"];
        let mut total_variants = 0usize;
        for tid in categories {
            let variants = styles_for_template(tid);
            assert_eq!(variants.len(), 5, "category {tid} must expose 5 distinct UX styles");
            for v in variants {
                assert!(v.judge_score >= 95, "variant {} score < 95", v.id);
                let mut proj = create_from_template_at(&tmp, tid).unwrap();
                proj.id = format!("{}-{}", tid, v.id);
                proj.style_variant = Some(v.id.to_string());
                proj.ux_score = Some(v.judge_score);
                write_project_files_at(&tmp, &proj).unwrap();
                let report = run_preflight_at(&tmp, &proj);
                assert!(
                    report.all_passed,
                    "variant {tid}/{} failed preflight: {:?}",
                    v.id, report.checks
                );
                total_variants += 1;
            }
        }
        assert_eq!(total_variants, 25);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn voice_template_prompt_extraction_and_custom_project_lifecycle() {
        assert_eq!(
            extract_title_from_template_prompt("用这个模版做一个东京美食攻略 app", "WanderAtlas"),
            "东京美食攻略"
        );
        assert_eq!(
            extract_title_from_template_prompt("帮我用这个模板做个京都咖啡打卡应用", "WanderAtlas"),
            "京都咖啡打卡"
        );
        assert_eq!(
            extract_title_from_template_prompt("Make a Tokyo Ramen Guide app with this template", "WanderAtlas"),
            "Tokyo Ramen Guide"
        );
        assert_eq!(
            extract_title_from_template_prompt("Use this template to build a surf weather tracker", "SkyPulse"),
            "Surf Weather Tracker"
        );
        assert_eq!(
            extract_title_from_template_prompt(
                "Build an offline Reading Log app called PageMark with 3 preloaded books",
                "My Studio App"
            ),
            "PageMark"
        );
        assert_eq!(
            extract_title_from_template_prompt(
                "Build a simple offline counter app called QuickCount with a big count number",
                "My Studio App"
            ),
            "QuickCount"
        );
        assert_eq!(
            extract_title_from_template_prompt(
                "Make an app named \"Habit Pulse\" for daily workouts",
                "My Studio App"
            ),
            "Habit Pulse"
        );
        assert_eq!(
            extract_title_from_template_prompt("帮我做一个叫书签日记的阅读应用", "My Studio App"),
            "书签日记"
        );
        assert_eq!(
            build_from_idea("Build a habit tracker called StreakBox with streaks", StylePreset::SunsetTide).title,
            "StreakBox"
        );

        let tmp = std::env::temp_dir().join(format!("octo-studio-voice-tpl-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let proj_zh = create_from_template_custom_at(
            &tmp,
            "wanderatlas",
            Some("solari"),
            Some("用这个模版做一个东京美食攻略 app"),
        )
        .unwrap();
        assert_eq!(proj_zh.title, "东京美食攻略");
        assert_eq!(proj_zh.style_variant.as_deref(), Some("solari"));
        assert!(proj_zh.app_id.starts_with("dev.studio.wanderatlas-"));
        assert!(proj_zh.app_id.is_ascii());
        let report_zh = run_preflight_at(&tmp, &proj_zh);
        assert!(report_zh.all_passed, "Chinese voice template project failed preflight: {:?}", report_zh.checks);

        let proj_en = create_from_template_custom_at(
            &tmp,
            "wanderatlas",
            Some("risograph"),
            Some("Make a Kyoto Coffee Guide app with this template"),
        )
        .unwrap();
        assert_eq!(proj_en.title, "Kyoto Coffee Guide");
        assert_ne!(proj_zh.id, proj_en.id);
        assert_ne!(proj_zh.app_id, proj_en.app_id);
        let report_en = run_preflight_at(&tmp, &proj_en);
        assert!(report_en.all_passed, "English voice template project failed preflight: {:?}", report_en.checks);

        // Verify delete removes old project cleanly from disk
        assert!(project_dir(&tmp, &proj_zh.id).is_dir());
        delete_project_at(&tmp, &proj_zh.id).unwrap();
        assert!(!project_dir(&tmp, &proj_zh.id).exists());
        assert!(project_dir(&tmp, &proj_en.id).is_dir());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
