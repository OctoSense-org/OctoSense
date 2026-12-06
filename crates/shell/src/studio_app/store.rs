//! Persistent project workspace, version snapshots, deterministic pre-flight
//! checks, Creator Sandbox local installation, and App Hub submission staging
//! for OctoSense Studio (ADR 0016).

use super::templates::{
    find_style_variant, find_template, generate_listing, generate_manifest,
    generate_splash_source_localized, localized_template_title, pick_variant_for_preset,
    slugify_app_id, IconKind, StylePreset, TEMPLATES,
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

    pub fn is_chinese(&self) -> bool {
        matches!(self.locale.as_str(), "zh" | "bilingual")
    }

    pub fn is_bilingual(&self) -> bool {
        self.locale == "bilingual"
    }

    pub fn locale_badge(&self) -> &'static str {
        match self.locale.as_str() {
            "bilingual" => "\u{4e2d}/EN",
            "zh" => "\u{4e2d}\u{6587}",
            _ => "EN",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RefinementOutcome {
    pub instant_changes: Vec<String>,
    pub ai_dispatched: bool,
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightCheck {
    pub label: String,
    pub passed: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightReport {
    pub checks: Vec<PreflightCheck>,
    pub all_passed: bool,
    pub bundle_hash: String,
    pub permissions_summary: String,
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
    pub ux_score: u8,
    pub installed: bool,
    pub published_to_hub: bool,
    pub updated_at: u64,
    pub last_status: String,
    #[serde(default)]
    pub share_path: Option<String>,
    #[serde(default)]
    pub submission_path: Option<String>,
    #[serde(default)]
    pub locale: String,
    #[serde(default)]
    pub recent_changes: Vec<String>,
}

/// Shell-side actions requested by the Studio UI (drained on the UI thread in `lib.rs`).
#[derive(Clone, Debug)]
pub enum ShellAction {
    LaunchApp(String),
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

pub fn load_all_projects_at(root: &Path) -> Vec<StudioProject> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(root) {
        for entry in entries.flatten() {
            let meta = entry.path().join("project.json");
            if let Ok(bytes) = std::fs::read(&meta) {
                if let Ok(project) = serde_json::from_slice::<StudioProject>(&bytes) {
                    out.push(project);
                }
            }
        }
    }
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
                ux_score: 96,
                installed: true,
                published_to_hub: false,
                updated_at: now_secs(),
                last_status: "Installed on Home".to_string(),
                share_path: None,
                submission_path: None,
                locale: infer_locale_from_text(&bundle.name).unwrap_or("en").to_string(),
                recent_changes: Vec::new(),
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
    std::fs::write(dir.join("project.json"), body).map_err(|e| e.to_string())
}

pub fn save_snapshot_at(root: &Path, project: &StudioProject) -> Result<(), String> {
    let src = project_src_dir(root, &project.id);
    let snap = project_dir(root, &project.id)
        .join("snapshots")
        .join(format!("v{}", project.version));
    std::fs::create_dir_all(&snap).map_err(|e| e.to_string())?;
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
    project.version = prev;
    project.updated_at = now_secs();
    project.last_status = format!("Restored snapshot v{prev}");
    save_project_at(root, project)?;
    Ok(project.last_status.clone())
}

pub fn build_from_template(template_id: &str) -> StudioProject {
    build_from_template_custom(template_id, None, None)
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
    let suffix = (ts % 100_000).wrapping_add(nonce);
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

    let inferred_locale = trimmed_prompt
        .and_then(infer_locale_from_text)
        .unwrap_or("en");
    let mut initial_changes = Vec::new();
    let final_title = if inferred_locale != "en" && title == tpl.name {
        localized_template_title(Some(tpl.id), &title, inferred_locale)
    } else {
        title
    };
    if inferred_locale == "bilingual" {
        initial_changes.push("Chinese + English (中/EN) UI enabled".to_string());
    } else if inferred_locale == "zh" {
        initial_changes.push("Chinese (中文) UI enabled".to_string());
    }

    StudioProject {
        id,
        app_id,
        title: final_title,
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
        ux_score: chosen_variant.map(|v| v.judge_score).unwrap_or(96),
        installed: false,
        published_to_hub: false,
        updated_at: ts,
        last_status,
        share_path: None,
        submission_path: None,
        locale: inferred_locale.to_string(),
        recent_changes: initial_changes,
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
    let trimmed = idea.trim();
    let ts = now_secs();
    let nonce = next_project_nonce();
    let suffix = (ts % 100_000).wrapping_add(nonce);
    let title = if trimmed.is_empty() {
        "New App".to_string()
    } else {
        extract_title_from_template_prompt(trimmed, &infer_title_from_idea(trimmed))
    };
    let base_slug = slugify_app_id(&title);
    let app_id = format!("{base_slug}-{suffix}");
    let id = format!("idea-{}-{suffix}", base_slug.trim_start_matches("dev.studio."));
    let icon = infer_icon_from_idea(trimmed);
    let category = infer_category_from_idea(trimmed);
    let default_archetype = match style {
        StylePreset::TactileDark => "pocket_ledger",
        StylePreset::MinimalInk => "pulsewire",
        StylePreset::SunsetTide => "parislumiere",
        StylePreset::LiquidOrb => "auraflow",
    };
    let template_id = infer_template_from_idea(trimmed).unwrap_or(default_archetype);
    let style_variant = pick_variant_for_preset(template_id, style, None).map(|v| v.id.to_string());
    let locale = infer_locale_from_text(trimmed).unwrap_or("en").to_string();
    let subtitle = format!("{} \u{00b7} Built in Studio", style.title());
    StudioProject {
        id,
        app_id,
        title,
        subtitle,
        idea: trimmed.to_string(),
        category: category.to_string(),
        template_id: Some(template_id.to_string()),
        style_variant,
        style,
        icon,
        stage: ProjectStage::Idea,
        version: 1,
        semver: "1.0.0".to_string(),
        ux_score: 96,
        installed: false,
        published_to_hub: false,
        updated_at: ts,
        last_status: "Ready to build".to_string(),
        share_path: None,
        submission_path: None,
        locale,
        recent_changes: Vec::new(),
    }
}

/// Update an existing project's identity cleanly when building from a fresh typed/spoken idea.
pub fn recompute_project_from_idea(project: &mut StudioProject, idea: &str, style: StylePreset) {
    let trimmed = idea.trim();
    project.style = style;
    project.updated_at = now_secs();
    if !trimmed.is_empty() {
        project.idea = trimmed.to_string();
        let new_title = extract_title_from_template_prompt(trimmed, &infer_title_from_idea(trimmed));
        project.title = new_title;
        project.icon = infer_icon_from_idea(trimmed);
        project.category = infer_category_from_idea(trimmed).to_string();
        let tid = infer_template_from_idea(trimmed).unwrap_or(match style {
            StylePreset::TactileDark => "pocket_ledger",
            StylePreset::MinimalInk => "pulsewire",
            StylePreset::SunsetTide => "parislumiere",
            StylePreset::LiquidOrb => "auraflow",
        });
        project.template_id = Some(tid.to_string());
        if let Some(v) = pick_variant_for_preset(tid, style, None) {
            project.style_variant = Some(v.id.to_string());
            project.ux_score = v.judge_score;
        }
        if let Some(loc) = infer_locale_from_text(trimmed) {
            project.locale = loc.to_string();
        }
        let suffix = (project.updated_at % 100_000).wrapping_add(next_project_nonce());
        let base_slug = slugify_app_id(&project.title);
        project.app_id = format!("{base_slug}-{suffix}");
        project.subtitle = format!("{} \u{00b7} Built in Studio", style.title());
    }
}

/// Rename a project cleanly, updating its manifest and generated app source asynchronously.
pub fn rename_project(project: &mut StudioProject, new_title: &str) -> bool {
    let clean: String = new_title.trim().chars().take(28).collect();
    let clean = clean.trim();
    if clean.is_empty() || clean == project.title {
        return false;
    }
    project.title = clean.to_string();
    project.updated_at = now_secs();
    project.last_status = format!("Renamed to \"{}\"", project.title);
    project
        .recent_changes
        .insert(0, format!("Renamed app to \"{}\"", project.title));
    project.recent_changes.truncate(5);
    write_project_files_async(project.clone());
    true
}

fn infer_template_from_idea(idea: &str) -> Option<&'static str> {
    let lower = idea.to_lowercase();
    if lower.contains("paris") || idea.contains("巴黎") {
        Some("parislumiere")
    } else if lower.contains("travel") || lower.contains("trip") || lower.contains("itinerary") || idea.contains("旅行") || idea.contains("攻略") {
        Some("wanderatlas")
    } else if lower.contains("weather") || lower.contains("forecast") || idea.contains("天气") {
        Some("skypulse")
    } else if lower.contains("news") || lower.contains("tech") || idea.contains("新闻") || idea.contains("科技") {
        Some("pulsewire")
    } else if lower.contains("budget") || lower.contains("ledger") || lower.contains("expense") || lower.contains("spend") || idea.contains("记账") || idea.contains("账本") {
        Some("pocket_ledger")
    } else if lower.contains("habit") || lower.contains("streak") || idea.contains("习惯") || idea.contains("打卡") {
        Some("habit_grid")
    } else if lower.contains("focus") || lower.contains("timer") || lower.contains("pomodoro") || idea.contains("专注") || idea.contains("番茄") {
        Some("focus_timer")
    } else if lower.contains("water") || lower.contains("wellness") || lower.contains("breath") || idea.contains("健康") || idea.contains("喝水") {
        Some("auraflow")
    } else {
        None
    }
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
    let dir = project_dir(root, &project.id);
    let src = project_src_dir(root, &project.id);
    std::fs::create_dir_all(&src).map_err(|e| e.to_string())?;
    let manifest = generate_manifest(&project.app_id, &project.title, &project.semver);
    std::fs::write(
        src.join("manifest.json"),
        serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let splash = generate_splash_source_localized(
        &project.title,
        project.template_id.as_deref(),
        project.style,
        project.style_variant.as_deref(),
        if project.locale.is_empty() { "en" } else { &project.locale },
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
    let path = project_src_dir(&projects_root(), &project.id).join("main.splash");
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

/// Deterministic App Hub pre-flight gate run locally on the project bundle.
pub fn run_preflight(project: &StudioProject) -> PreflightReport {
    flush_pending_writes();
    run_preflight_at(&projects_root(), project)
}

pub fn run_preflight_at(root: &Path, project: &StudioProject) -> PreflightReport {
    let src = project_src_dir(root, &project.id);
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
    if bundle_valid && offline_safe {
        if let Err(err) = crate::host_tools::studio_bundles::check_creator_dir(&src) {
            bundle_valid = false;
            bundle_detail = err;
        }
    }

    let ux_ok = project.ux_score >= 95;
    checks.push(PreflightCheck {
        label: "Bundle Valid".to_string(),
        passed: bundle_valid,
        detail: bundle_detail,
    });
    checks.push(PreflightCheck {
        label: format!("UX Score {}/100", project.ux_score),
        passed: ux_ok,
        detail: if ux_ok {
            "Meets >= 95/100 visual & layout gate".to_string()
        } else {
            "Polish in Build step until UX >= 95/100".to_string()
        },
    });
    checks.push(PreflightCheck {
        label: "100% Offline Safe".to_string(),
        passed: offline_safe,
        detail: if offline_safe {
            "Zero external URLs or unpermitted assets".to_string()
        } else {
            "Remove network URLs or reduce main.splash <= 64 KiB".to_string()
        },
    });
    checks.push(PreflightCheck {
        label: format!("Permissions: {permissions_summary}"),
        passed: true,
        detail: "Derived deterministically from manifest.json".to_string(),
    });

    let mut hasher = Sha256::new();
    hasher.update(manifest_raw.as_bytes());
    hasher.update(b"\0");
    hasher.update(splash_raw.as_bytes());
    let bundle_hash = format!("{:x}", hasher.finalize());

    let all_passed = checks.iter().all(|c| c.passed);
    PreflightReport {
        checks,
        all_passed,
        bundle_hash,
        permissions_summary,
    }
}

/// Install a Studio project persistently onto Home via Creator Sandbox (ADR 0016 §2).
pub fn install_to_home(project: &mut StudioProject) -> Result<String, String> {
    flush_pending_writes();
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    {
        let src = project_src_dir(&projects_root(), &project.id);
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
    if !report.all_passed {
        return Err("Fix pre-flight checks before exporting a share pack.".to_string());
    }
    let src = project_src_dir(root, &project.id);
    let export_dir = project_dir(root, &project.id).join("export");
    std::fs::create_dir_all(&export_dir).map_err(|e| e.to_string())?;
    let slug = project.app_id.trim_start_matches("dev.studio.");
    let out_path = export_dir.join(format!("{slug}-v{}.octoapp.json", project.semver));
    let pack = json!({
        "format": "octosense-creator-pack/v1",
        "kind": "creator_preview",
        "app_id": project.app_id,
        "title": project.title,
        "version": project.semver,
        "ux_score": project.ux_score,
        "sha256": report.bundle_hash,
        "permissions": report.permissions_summary,
        "manifest": std::fs::read_to_string(src.join("manifest.json")).unwrap_or_default(),
        "listing": std::fs::read_to_string(src.join("listing.json")).unwrap_or_default(),
        "main_splash": std::fs::read_to_string(src.join("main.splash")).unwrap_or_default(),
    });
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
    let src = project_src_dir(root, &project.id);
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
        src.join("listing.json"),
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
        "ux_score": project.ux_score,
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

/// Detect explicit language/locale intent from English or Chinese requests.
pub fn infer_locale_from_text(text: &str) -> Option<&'static str> {
    let lower = text.to_lowercase();
    if lower.contains("english only")
        || lower.contains("switch to english")
        || text.contains("改成英文")
        || text.contains("纯英文")
    {
        return Some("en");
    }
    if lower.contains("bilingual")
        || lower.contains("add chinese")
        || lower.contains("with chinese")
        || lower.contains("support chinese")
        || text.contains("双语")
        || text.contains("中英")
        || text.contains("加中文")
        || text.contains("加上中文")
        || text.contains("添加中文")
        || text.contains("支持中文")
    {
        return Some("bilingual");
    }
    if lower.contains("chinese")
        || lower.contains("mandarin")
        || text.contains("中文")
        || text.contains("汉语")
        || text.contains("简体")
        || text.contains("繁体")
    {
        return Some("zh");
    }
    // If the user spoke a CJK prompt (like "东京美食攻略" / "记账本"), default to Chinese UI.
    if text.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c)) {
        return Some("zh");
    }
    None
}

fn is_default_template_title(project: &StudioProject) -> bool {
    let Some(tid) = project.template_id.as_deref() else {
        return false;
    };
    let en = find_template(tid).map(|t| t.name).unwrap_or("");
    let zh = localized_template_title(Some(tid), en, "zh");
    let bi = localized_template_title(Some(tid), en, "bilingual");
    project.title == en || project.title == zh || project.title == bi
}

/// Apply deterministic, immediate visual/locale/style updates right inside Studio so
/// requests like `"add Chinese"`, `"中文 / EN"`, `"Dark mode"`, or `"More colorful"`
/// visibly update BOTH the live Studio preview and `src/main.splash` immediately.
pub fn apply_instant_refinement(project: &mut StudioProject, instruction: &str) -> Vec<String> {
    let trimmed = instruction.trim();
    let lower = trimmed.to_lowercase();
    let mut changes = Vec::new();

    // Explicit 1-tap toggle chip ("中文 / EN") cycles EN -> Bilingual -> Chinese -> EN.
    if trimmed == "中文 / EN" || lower == "toggle_locale" {
        let next = match project.locale.as_str() {
            "bilingual" => "zh",
            "zh" => "en",
            _ => "bilingual",
        };
        project.locale = next.to_string();
        if is_default_template_title(project) {
            project.title = localized_template_title(
                project.template_id.as_deref(),
                &project.title,
                next,
            );
        }
        let msg = match next {
            "bilingual" => "Added Chinese + English (中/EN) labels".to_string(),
            "zh" => "Switched app to Chinese (中文)".to_string(),
            _ => "Switched app to English (EN)".to_string(),
        };
        changes.push(msg);
    } else if let Some(loc) = infer_locale_from_text(trimmed) {
        if project.locale != loc {
            project.locale = loc.to_string();
            if is_default_template_title(project) {
                project.title = localized_template_title(
                    project.template_id.as_deref(),
                    &project.title,
                    loc,
                );
            }
            let msg = match loc {
                "bilingual" => "Added Chinese + English (中/EN) labels".to_string(),
                "zh" => "Switched app to Chinese (中文)".to_string(),
                _ => "Switched app to English (EN)".to_string(),
            };
            changes.push(msg);
        }
    }

    let archetype = match project.template_id.as_deref() {
        Some(tid) => tid.to_string(),
        None => {
            let inferred = match project.style {
                StylePreset::TactileDark => "pocket_ledger",
                StylePreset::MinimalInk => "pulsewire",
                StylePreset::SunsetTide => "parislumiere",
                StylePreset::LiquidOrb => "auraflow",
            };
            // Pin archetype explicitly so toggling Dark/Colorful/Wave never morphs the app domain!
            project.template_id = Some(inferred.to_string());
            inferred.to_string()
        }
    };

    if lower.contains("dark mode") || lower.contains("dark theme") || trimmed.contains("深色") || trimmed.contains("暗黑") {
        project.style = StylePreset::TactileDark;
        if let Some(v) = pick_variant_for_preset(&archetype, StylePreset::TactileDark, project.style_variant.as_deref()) {
            project.style_variant = Some(v.id.to_string());
            project.ux_score = v.judge_score;
            changes.push(format!("Applied Dark Mode ({})", v.short_label));
        } else {
            changes.push("Applied Dark Mode palette".to_string());
        }
    } else if lower.contains("more colorful") || lower.contains("colorful") || lower.contains("vivid") || trimmed.contains("彩色") {
        project.style = StylePreset::SunsetTide;
        if let Some(v) = pick_variant_for_preset(&archetype, StylePreset::SunsetTide, project.style_variant.as_deref()) {
            project.style_variant = Some(v.id.to_string());
            project.ux_score = v.judge_score;
            changes.push(format!("Applied Colorful Style ({})", v.short_label));
        } else {
            changes.push("Applied Colorful palette".to_string());
        }
    } else if lower.contains("wave motion") || lower.contains("liquid") || trimmed.contains("波浪") {
        project.style = StylePreset::LiquidOrb;
        if let Some(v) = pick_variant_for_preset(&archetype, StylePreset::LiquidOrb, project.style_variant.as_deref()) {
            project.style_variant = Some(v.id.to_string());
            project.ux_score = v.judge_score;
            changes.push(format!("Applied Fluid Style ({})", v.short_label));
        } else {
            changes.push("Enabled Liquid Glass motion".to_string());
        }
    }

    for ch in changes.iter().rev() {
        project.recent_changes.insert(0, ch.clone());
    }
    project.recent_changes.truncate(5);
    changes
}

/// Relative folder inside the System Agent's conversation workspace where Studio stages
/// this project's live `manifest.json` + `main.splash` so `studio.bundle_check` / `studio.install` work.
pub fn agent_bundle_rel_path(project: &StudioProject) -> String {
    format!("studio_projects/{}", project.id)
}

/// Copy `manifest.json`, `main.splash`, and `listing.json` into the System Agent's workspace
/// so the agent can edit the real files and pass `bundle_path` to `studio.bundle_check` / `studio.install`.
pub fn stage_project_for_agent(project: &StudioProject) -> Option<String> {
    let ws = crate::system_chat::workspace::current()?;
    let rel = agent_bundle_rel_path(project);
    let dst = ws.join(&rel);
    let src = project_src_dir(&projects_root(), &project.id);
    if std::fs::create_dir_all(&dst).is_err() {
        return None;
    }
    for name in ["manifest.json", "main.splash", "listing.json"] {
        let from = src.join(name);
        if from.is_file() {
            let _ = std::fs::copy(&from, dst.join(name));
        }
    }
    Some(rel)
}

/// Pull any updated `main.splash` produced by the System Agent (either installed via `studio.install`
/// or edited in `<workspace>/studio_projects/<id>/main.splash`) back into the Studio project.
pub fn sync_project_from_agent(project: &mut StudioProject) -> Option<String> {
    let root = projects_root();
    let src_dir = project_src_dir(&root, &project.id);
    let current_src = std::fs::read_to_string(src_dir.join("main.splash")).unwrap_or_default();

    // 1. Prefer an installed developer bundle matching this project's `app_id`.
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    {
        if let Some(bundle) = crate::host_tools::studio_bundles::installed_apps()
            .into_iter()
            .find(|b| b.id == project.app_id)
        {
            if !bundle.source.trim().is_empty() && bundle.source != current_src {
                let _ = std::fs::create_dir_all(&src_dir);
                if std::fs::write(src_dir.join("main.splash"), &bundle.source).is_ok() {
                    project.installed = true;
                    project.version = project.version.saturating_add(1);
                    project.updated_at = now_secs();
                    project.last_status = "AI installed updated app \u{2713}".to_string();
                    project
                        .recent_changes
                        .insert(0, "Synced AI-built bundle from installed app".to_string());
                    project.recent_changes.truncate(5);
                    let _ = save_project_at(&root, project);
                    return Some(project.last_status.clone());
                }
            }
        }
    }

    // 2. Fallback: check the staged folder inside the System Agent's workspace.
    if let Some(ws) = crate::system_chat::workspace::current() {
        let agent_splash = ws.join(agent_bundle_rel_path(project)).join("main.splash");
        if let Ok(updated) = std::fs::read_to_string(&agent_splash) {
            if !updated.trim().is_empty() && updated != current_src {
                let _ = std::fs::create_dir_all(&src_dir);
                if std::fs::write(src_dir.join("main.splash"), &updated).is_ok() {
                    project.version = project.version.saturating_add(1);
                    project.updated_at = now_secs();
                    project.last_status = "AI updated your app \u{2713}".to_string();
                    project
                        .recent_changes
                        .insert(0, "Synced AI updates to your app".to_string());
                    project.recent_changes.truncate(5);
                    let _ = save_project_at(&root, project);
                    return Some(project.last_status.clone());
                }
            }
        }
    }
    None
}

fn can_dispatch_to_system_agent() -> Result<(), String> {
    let snap = crate::system_chat::snapshot();
    match snap.phase() {
        crate::system_chat::model::Phase::NoProvider => {
            return Err("Set up an AI provider to unlock full AI building.".to_string());
        }
        crate::system_chat::model::Phase::NoKernel(why) => {
            return Err(format!("AI builder unavailable ({why})."));
        }
        _ => {}
    }
    #[cfg(kernel)]
    if !crate::system_chat::provider_configured(crate::ai_host::kernel::profile().as_deref()) {
        return Err("Set up an AI provider to unlock full AI building.".to_string());
    }
    if crate::system_chat::is_turn_active() {
        return Err("AI is already building — tap AI Log to check progress.".to_string());
    }
    Ok(())
}

/// Apply instant Studio updates (such as Chinese/Bilingual UI & Splash regeneration),
/// stage the real template bundle in the System Agent's workspace, and dispatch a full
/// AI build/refinement turn when an AI provider is configured.
pub fn dispatch_ai_refinement(
    project: &mut StudioProject,
    instruction: &str,
) -> Result<RefinementOutcome, String> {
    flush_pending_writes();
    let trimmed = instruction.trim();
    if trimmed.is_empty() {
        return Err("Speak or type a refinement instruction first.".to_string());
    }

    let root = projects_root();
    let _ = save_snapshot_at(&root, project);

    // 1. Apply any deterministic instant refinements right away (e.g. Chinese/Bilingual, Dark mode).
    let instant_changes = apply_instant_refinement(project, trimmed);
    let instant_only_toggle = matches!(
        trimmed,
        "中文 / EN"
            | "More colorful"
            | "Dark mode"
            | "Wave motion"
            | "Refine Hero: make it More colorful"
            | "Refine Hero: make it Dark mode"
            | "Refine Hero: make it Wave motion"
            | "Refine Quick Actions: make it More colorful"
            | "Refine Quick Actions: make it Dark mode"
            | "Refine Quick Actions: make it Wave motion"
    );

    if !instant_changes.is_empty() {
        project.version = project.version.saturating_add(1);
        project.stage = ProjectStage::Develop;
        project.updated_at = now_secs();
        // Rewrite `main.splash`, `manifest.json`, and `project.json` immediately on disk.
        let _ = write_project_files_at(&root, project);
    }

    // 2. Stage the project bundle inside the System Agent's workspace so `studio.bundle_check` /
    //    `studio.install` can read and modify the exact template files.
    let staged_rel = stage_project_for_agent(project);

    // 3. Dispatch to the System Agent for deeper customization unless this was a pure local toggle.
    let mut ai_dispatched = false;
    let mut ai_skip_reason: Option<String> = None;
    if !instant_only_toggle {
        match can_dispatch_to_system_agent() {
            Ok(()) => {
                if instant_changes.is_empty() {
                    project.version = project.version.saturating_add(1);
                    project.stage = ProjectStage::Develop;
                    project.updated_at = now_secs();
                }
                let bundle_hint = match &staged_rel {
                    Some(rel) => format!(
                        "The starter bundle is ALREADY staged in your workspace at `{rel}` \
                         (containing `manifest.json` and `main.splash`). Read `{rel}/main.splash` first, \
                         edit `{rel}/main.splash` and `{rel}/manifest.json` (keep id `{}`), \
                         validate with `studio.bundle_check` (bundle_path: \"{rel}\"), \
                         install with `studio.install` (bundle_path: \"{rel}\"), and inspect via `studio.open` + `studio.inspect`.",
                        project.app_id
                    ),
                    None => format!(
                        "Create folder `studio_projects/{}` with `manifest.json` (id `{}`) and `main.splash`, \
                         validate with `studio.bundle_check`, install with `studio.install`, and verify via `studio.open` + `studio.inspect`.",
                        project.id, project.app_id
                    ),
                };
                let locale_hint = if project.is_bilingual() {
                    "Language: Bilingual Chinese + English (中文/EN) with an in-app toggle."
                } else if project.is_chinese() {
                    "Language: Simplified Chinese (简体中文) for all visible labels, tabs, and sample data."
                } else {
                    "Language: English."
                };
                let note = format!(
                    "[OctoSense Studio build request for \"{}\" ({})] \
                     Template: {:?}, Style: {} ({}). {} {} \
                     Keep valid Splash syntax (read app-studio SKILL.md + reference.md if unsure) and verify >= 95/100 UX.",
                    project.title,
                    project.app_id,
                    project.template_id.as_deref().unwrap_or("custom"),
                    project.style.title(),
                    project.style.prompt_hint(),
                    locale_hint,
                    bundle_hint,
                );
                crate::system_chat::send_with_note(trimmed, &note);
                ai_dispatched = true;
            }
            Err(reason) => {
                ai_skip_reason = Some(reason);
            }
        }
    }

    let summary = if !instant_changes.is_empty() && ai_dispatched {
        format!("{} · AI also refining in background", instant_changes[0])
    } else if !instant_changes.is_empty() {
        instant_changes[0].clone()
    } else if ai_dispatched {
        format!("AI building v{}: {}", project.version, trimmed)
    } else {
        // Nothing changed locally AND AI couldn't start — tell the user clearly!
        let err = ai_skip_reason.unwrap_or_else(|| "Could not start AI build.".to_string());
        project.last_status = err.clone();
        let _ = save_project_at(&root, project);
        return Err(err);
    };

    project.last_status = summary.clone();
    let _ = save_project_at(&root, project);
    Ok(RefinementOutcome {
        instant_changes,
        ai_dispatched,
        summary,
    })
}

fn infer_title_from_idea(idea: &str) -> String {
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
                proj.ux_score = v.judge_score;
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

    #[test]
    fn pocket_ledger_add_chinese_updates_locale_and_passes_splash_lint() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-zh-ledger-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let mut proj = create_from_template_at(&tmp, "pocket_ledger").unwrap();
        assert!(!proj.is_chinese());
        let changes = apply_instant_refinement(&mut proj, "please add chinese to pocket ledger");
        assert!(!changes.is_empty(), "expected instant Chinese refinement");
        assert!(proj.is_chinese());
        assert!(proj.is_bilingual());
        assert!(proj.title.contains("口袋账本"));

        write_project_files_at(&tmp, &proj).unwrap();
        let src = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();
        assert!(src.contains("中 / EN"), "generated Pocket Ledger splash must include live 中/EN toggle");
        assert!(src.contains("本月累计支出"), "generated Pocket Ledger splash must include Chinese UI");

        let report = run_preflight_at(&tmp, &proj);
        assert!(
            report.all_passed,
            "Chinese Pocket Ledger failed preflight/Splash lint: {:?}",
            report.checks
        );

        // Verify every builtin template also passes offline preflight & Splash lint in Chinese mode
        for tpl in TEMPLATES {
            let mut p = create_from_template_at(&tmp, tpl.id).unwrap();
            let _ = apply_instant_refinement(&mut p, "add chinese");
            write_project_files_at(&tmp, &p).unwrap();
            let rep = run_preflight_at(&tmp, &p);
            assert!(
                rep.all_passed,
                "localized template {} failed preflight: {:?}",
                tpl.id, rep.checks
            );
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
