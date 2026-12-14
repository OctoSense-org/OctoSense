//! Persistent project workspace, version snapshots, deterministic pre-flight
//! checks, Creator Sandbox local installation, and App Hub submission staging
//! for OctoSense Studio (ADR 0016).

use super::templates::{
    escape_splash_str, find_style_variant, find_template, generate_listing, generate_manifest,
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
    /// True when the app has genuinely been installed to Home or packaged for App Hub.
    pub fn is_published(&self) -> bool {
        self.published_to_hub || self.installed
    }

    /// Canonical user-facing status label for My Work filter badges.
    pub fn status_label(&self) -> &'static str {
        if self.published_to_hub {
            "Hub Ready"
        } else if self.installed {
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

static PROJECT_SYNC_GEN: AtomicU64 = AtomicU64::new(0);

/// Monotonic counter bumped whenever a background or external path (AI workspace sync,
/// fullscreen voice refine, delete) updates project metadata on disk so `StudioAppView`
/// refreshes its in-memory list instead of overwriting disk changes with stale state.
pub fn project_sync_generation() -> u64 {
    PROJECT_SYNC_GEN.load(Ordering::Acquire)
}

fn bump_project_sync_generation() {
    PROJECT_SYNC_GEN.fetch_add(1, Ordering::AcqRel);
    makepad_widgets::makepad_platform::SignalToUI::set_ui_signal();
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
    flush_pending_writes();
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
    let meta = serde_json::to_string_pretty(project).map_err(|e| e.to_string())?;
    std::fs::write(snap.join("project.json"), meta).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn rollback_snapshot(project: &mut StudioProject) -> Result<String, String> {
    flush_pending_writes();
    let msg = rollback_snapshot_at(&projects_root(), project)?;
    let _ = stage_project_for_agent(project);
    if project.installed {
        let _ = install_to_home(project);
    }
    bump_project_sync_generation();
    Ok(msg)
}

pub fn rollback_snapshot_at(root: &Path, project: &mut StudioProject) -> Result<String, String> {
    if project.version <= 1 {
        return Err("Already at the earliest version (v1).".to_string());
    }
    let snapshots_dir = project_dir(root, &project.id).join("snapshots");
    let mut target_ver = None;
    for candidate in (1..project.version).rev() {
        if snapshots_dir
            .join(format!("v{candidate}"))
            .join("main.splash")
            .is_file()
        {
            target_ver = Some(candidate);
            break;
        }
    }
    let Some(prev) = target_ver else {
        return Err(format!("No earlier snapshot found before v{}.", project.version));
    };
    let snap = snapshots_dir.join(format!("v{prev}"));
    let src = project_src_dir(root, &project.id);
    std::fs::create_dir_all(&src).map_err(|e| e.to_string())?;
    for name in ["manifest.json", "main.splash", "listing.json"] {
        let from = snap.join(name);
        if from.is_file() {
            std::fs::copy(&from, src.join(name)).map_err(|e| e.to_string())?;
        }
    }
    if let Ok(bytes) = std::fs::read(snap.join("project.json")) {
        if let Ok(prev_meta) = serde_json::from_slice::<StudioProject>(&bytes) {
            project.title = prev_meta.title;
            project.subtitle = prev_meta.subtitle;
            project.idea = prev_meta.idea;
            project.category = prev_meta.category;
            project.template_id = prev_meta.template_id;
            project.style_variant = prev_meta.style_variant;
            project.style = prev_meta.style;
            project.icon = prev_meta.icon;
            project.ux_score = prev_meta.ux_score;
            project.locale = prev_meta.locale;
        }
    }
    project.version = prev;
    project.updated_at = now_secs();
    project.last_status = format!("Restored snapshot v{prev}");
    project
        .recent_changes
        .insert(0, format!("Rolled back to v{prev}"));
    project.recent_changes.truncate(5);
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

    let derived_style = match chosen_variant {
        Some(v) if v.is_dark => StylePreset::TactileDark,
        Some(_) if tpl.default_style == StylePreset::TactileDark => StylePreset::LiquidOrb,
        _ => tpl.default_style,
    };

    StudioProject {
        id,
        app_id,
        title: final_title,
        subtitle,
        idea,
        category: tpl.store_category.to_string(),
        template_id: Some(tpl.id.to_string()),
        style_variant: chosen_variant.map(|v| v.id.to_string()),
        style: derived_style,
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

/// Update an existing project's idea & style cleanly.
/// For brand-new blank drafts (`!installed && !published_to_hub && version == 1 && template_id.is_none()`),
/// derives a fresh title, template, and `app_id`. For already-built or installed apps, preserves
/// `app_id`, custom title, and installed Home link so editing Step 1 never orphans an installed app.
pub fn recompute_project_from_idea(project: &mut StudioProject, idea: &str, style: StylePreset) {
    let trimmed = idea.trim();
    let is_fresh_blank = !project.installed
        && !project.published_to_hub
        && project.version <= 1
        && (project.title == "New App" || project.idea.trim().is_empty());
    project.style = style;
    project.updated_at = now_secs();
    if !trimmed.is_empty() {
        project.idea = trimmed.to_string();
        if let Some(loc) = infer_locale_from_text(trimmed) {
            project.locale = loc.to_string();
        }
        if is_fresh_blank {
            let new_title =
                extract_title_from_template_prompt(trimmed, &infer_title_from_idea(trimmed));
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
            let suffix = (project.updated_at % 100_000).wrapping_add(next_project_nonce());
            let base_slug = slugify_app_id(&project.title);
            project.app_id = format!("{base_slug}-{suffix}");
            project.subtitle = format!("{} \u{00b7} Built in Studio", style.title());
        } else {
            // Preserve existing `app_id`, template archetype, and custom title!
            if let Some(explicit_rename) = extract_rename_target(trimmed, &project.title) {
                project.title = explicit_rename;
            }
            let tid = project.template_id.clone().unwrap_or_else(|| {
                infer_template_from_idea(trimmed)
                    .unwrap_or(match style {
                        StylePreset::TactileDark => "pocket_ledger",
                        StylePreset::MinimalInk => "pulsewire",
                        StylePreset::SunsetTide => "parislumiere",
                        StylePreset::LiquidOrb => "auraflow",
                    })
                    .to_string()
            });
            project.template_id = Some(tid.clone());
            if let Some(v) = pick_variant_for_preset(&tid, style, project.style_variant.as_deref()) {
                project.style_variant = Some(v.id.to_string());
                project.ux_score = v.judge_score;
            }
            project.subtitle = format!("{} \u{00b7} Built in Studio", style.title());
        }
    }
}

/// Replace an existing project's title in-place inside `src/manifest.json`, `src/listing.json`,
/// and `src/main.splash` (preserving any prior AI customizations in `main.splash`), falling back
/// to full template generation when no `main.splash` exists yet.
fn write_title_rename_at(root: &Path, project: &StudioProject, old_title: &str) -> Result<(), String> {
    let src = project_src_dir(root, &project.id);
    let splash_path = src.join("main.splash");
    if let Ok(existing) = std::fs::read_to_string(&splash_path) {
        if !existing.trim().is_empty() {
            let safe_new = escape_splash_str(&project.title);
            let has_app_title_const = existing
                .lines()
                .any(|l| l.trim_start().starts_with("let app_title = "));
            let updated = if has_app_title_const {
                let mut out = String::with_capacity(existing.len() + 32);
                let mut replaced = false;
                for (idx, line) in existing.lines().enumerate() {
                    if idx == 0 && line.starts_with("// ") {
                        if let Some(dash) = line.find(" — ") {
                            out.push_str(&format!("// {safe_new}{}\n", &line[dash..]));
                            continue;
                        }
                    }
                    if !replaced && line.trim_start().starts_with("let app_title = ") {
                        out.push_str(&format!("let app_title = \"{safe_new}\"\n"));
                        replaced = true;
                    } else {
                        out.push_str(line);
                        out.push('\n');
                    }
                }
                out
            } else {
                let mut u = existing.clone();
                if !old_title.trim().is_empty() {
                    let safe_old = escape_splash_str(old_title.trim());
                    u = u.replace(&safe_old, &safe_new);
                }
                if let Some(tid) = project.template_id.as_deref() {
                    if let Some(tpl) = find_template(tid) {
                        u = u.replace(tpl.name, &safe_new);
                        let zh_def = localized_template_title(Some(tid), tpl.name, "zh");
                        if !zh_def.is_empty() && zh_def != safe_new {
                            u = u.replace(&zh_def, &safe_new);
                        }
                    }
                }
                u
            };
            std::fs::create_dir_all(&src).map_err(|e| e.to_string())?;
            let manifest = generate_manifest(&project.app_id, &project.title, &project.semver);
            std::fs::write(
                src.join("manifest.json"),
                serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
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
            std::fs::write(&splash_path, updated).map_err(|e| e.to_string())?;
            save_project_at(root, project)?;
            save_snapshot_at(root, project)?;
            return Ok(());
        }
    }
    write_project_files_at(root, project)
}

/// Rename a project cleanly, updating its manifest, listing, Splash title, snapshot, and installed Home bundle.
pub fn rename_project(project: &mut StudioProject, new_title: &str) -> bool {
    let clean: String = new_title
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .chars()
        .take(28)
        .collect();
    let clean = clean.trim();
    if clean.is_empty() || clean == project.title {
        return false;
    }
    flush_pending_writes();
    let root = projects_root();
    let _ = save_snapshot_at(&root, project);
    let old_title = project.title.clone();
    project.title = clean.to_string();
    project.version = project.version.saturating_add(1);
    project.updated_at = now_secs();
    project.last_status = format!("Renamed to \"{}\"", project.title);
    project
        .recent_changes
        .insert(0, format!("Renamed app to \"{}\"", project.title));
    project.recent_changes.truncate(5);
    let _ = write_title_rename_at(&root, project, &old_title);
    let _ = stage_project_for_agent(project);
    if project.installed {
        let _ = install_to_home(project);
    }
    bump_project_sync_generation();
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
    let root = projects_root();
    let dir = project_dir(&root, project_id);
    // Uninstall Creator Sandbox bundle BEFORE removing the project directory so
    // `load_all_projects_at` never resurrects the deleted app as `installed-<slug>`.
    let app_id = std::fs::read(dir.join("project.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<StudioProject>(&bytes).ok())
        .map(|p| p.app_id)
        .or_else(|| {
            project_id
                .strip_prefix("installed-")
                .map(|slug| format!("dev.studio.{slug}"))
        });
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    if let Some(id) = app_id.as_deref() {
        let _ = crate::host_tools::studio_bundles::uninstall_creator_app(id);
    }
    if let Some(ws) = crate::system_chat::workspace::current() {
        let staged = ws.join("studio_projects").join(project_id);
        if staged.exists() {
            let _ = std::fs::remove_dir_all(&staged);
        }
    }
    let res = delete_project_at(&root, project_id);
    bump_project_sync_generation();
    res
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

    let mut permissions_ok = true;
    let mut permissions_detail = "Derived deterministically from manifest.json".to_string();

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
            if caps.iter().any(|c| c != "storage") {
                permissions_ok = false;
                permissions_detail = "Offline Studio apps only allow storage capability".to_string();
            }
            if !val["id"]
                .as_str()
                .map(|s| s.starts_with("dev.studio."))
                .unwrap_or(false)
            {
                bundle_valid = false;
                bundle_detail = "App id must start with dev.studio.".to_string();
            }
        }
        Err(e) => {
            bundle_valid = false;
            bundle_detail = format!("Invalid manifest.json: {e}");
            permissions_ok = false;
            permissions_detail = "Cannot verify permissions without valid manifest.json".to_string();
        }
    }

    let offline_safe = !splash_raw.is_empty()
        && splash_raw.len() <= 64 * 1024
        && !splash_raw.contains("://")
        && !splash_raw.contains("http_resource(")
        && !splash_raw.contains("{{assets}}");

    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    if bundle_valid {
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
        passed: permissions_ok,
        detail: permissions_detail,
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

fn is_non_name_descriptor(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return true;
    }
    let lower = trimmed.to_lowercase();
    const EXACT_NON_NAMES: &[&str] = &[
        "中文", "英文", "英语", "汉语", "双语", "简体", "繁体", "简体中文", "繁体中文",
        "中文版", "英文版", "双语版", "日文", "日语", "法语", "韩语", "深色", "浅色",
        "暗黑", "亮色", "夜间", "护眼", "彩色", "极简", "复古", "现代", "圆角", "直角",
        "红色", "蓝色", "绿色", "黄色", "紫色", "橙色", "黑色", "白色", "粉色", "灰色",
        "浅蓝", "浅绿", "深蓝", "深绿", "大号", "小号", "列表", "网格", "卡片",
        "chinese", "english", "bilingual", "dark", "light", "dark mode", "light mode",
        "colorful", "minimal", "modern", "retro", "red", "blue", "green", "yellow",
        "purple", "orange", "black", "white", "pink", "gray", "grey", "grid", "list",
        "bold", "bigger", "smaller", "larger",
    ];
    if EXACT_NON_NAMES.contains(&lower.as_str()) {
        return true;
    }
    const NON_NAME_FRAGMENTS: &[&str] = &[
        "模式", "主题", "风格", "样式", "配色", "语言", "字体", "字号", "布局", "排版",
        "颜色", "背景", "中文版", "英文版", "双语版", "dark mode", "light mode", "theme",
        "color", "font", "layout", "language", "palette", "chinese", "english", "bilingual",
    ];
    if NON_NAME_FRAGMENTS.iter().any(|f| lower.contains(f)) {
        return true;
    }
    if trimmed.starts_with('更') || trimmed.starts_with("一点") {
        return true;
    }
    false
}

fn clean_rename_candidate(raw: &str, current_title: &str) -> Option<String> {
    let mut s = raw.trim();
    // Cut trailing chained clauses like "极客世界并改成中文版" or "GeekWorld and make it dark".
    for sep in [
        "并且", "而且", "然后", "顺便", "同时", "并把", "并将", "并改", "并换", "并加",
        " and ", " with ", " plus ",
    ] {
        if let Some(idx) = s.to_lowercase().find(sep) {
            s = s[..idx].trim();
        }
    }
    let s = s.trim_matches(|c| {
        matches!(
            c,
            '"' | '\'' | '“' | '”' | '‘' | '’' | '《' | '》' | '「' | '」' | '`' | '（' | '）'
                | '(' | ')' | ' ' | '\t' | '。' | '.' | '!' | '！' | '?' | '？' | ',' | '，'
                | ':' | '：'
        )
    });
    let mut cand = s.to_string();
    for suf in ["吧", "呀", "哦", "啊", "呢", "好了", "一下", "谢谢", " please", " plz"] {
        if cand.len() > suf.len() + 1 && cand.ends_with(suf) {
            cand.truncate(cand.len() - suf.len());
            cand = cand.trim().to_string();
        }
    }
    let cand = cand.trim();
    if cand.is_empty()
        || cand.chars().count() > 32
        || cand.eq_ignore_ascii_case(current_title.trim())
        || is_non_name_descriptor(cand)
    {
        return None;
    }
    Some(cand.to_string())
}

/// Extract an explicit app rename target from natural-language Chinese or English voice/text
/// commands (e.g. `"把极客脉搏改成极客世界"`, `"改成极客世界，改成中文版。"`, `"rename PulseWire to GeekWorld"`),
/// while ignoring style/locale/color changes like `"改成中文版"` or `"把颜色改成蓝色"`.
pub fn extract_rename_target(instruction: &str, current_title: &str) -> Option<String> {
    const STYLE_NOUNS: &[&str] = &[
        "颜色", "背景", "字体", "字号", "主题", "风格", "样式", "按钮", "图标", "布局",
        "排版", "语言", "界面", "卡片", "边框", "阴影", "间距", "圆角", "配色", "文字",
        "内容", "大小", "color", "theme", "font", "style", "background", "layout", "language",
    ];
    const EXPLICIT_ZH_MARKERS: &[&str] = &[
        "重命名为", "改名为", "改名叫", "改名成", "改名字为", "改名字叫", "改名",
        "应用名称改成", "应用名称改为", "应用名改成", "应用名改为",
        "名字改成", "名字改为", "名称改成", "名称改为",
        "标题改成", "标题改为", "叫做", "叫作",
    ];

    for raw_clause in instruction.split(|c| matches!(c, '，' | ',' | '。' | '！' | '!' | '；' | ';' | '\n' | '、')) {
        let clause = raw_clause.trim();
        if clause.is_empty() {
            continue;
        }
        // 1. Explicit Chinese rename markers (highest confidence).
        for marker in EXPLICIT_ZH_MARKERS {
            if let Some(pos) = clause.find(marker) {
                let after = &clause[pos + marker.len()..];
                if let Some(name) = clean_rename_candidate(after, current_title) {
                    return Some(name);
                }
            }
        }
        // 2. Chinese "把<X>改成<Y>" / "将<X>改为<Y>" — reject when <X> is a UI style noun.
        for lead in ["把", "将"] {
            if let Some(lpos) = clause.find(lead) {
                let rest = &clause[lpos + lead.len()..];
                for verb in ["改成", "改为", "换成"] {
                    if let Some(vpos) = rest.find(verb) {
                        let target_obj = rest[..vpos].trim();
                        let obj_lower = target_obj.to_lowercase();
                        if STYLE_NOUNS.iter().any(|n| obj_lower.contains(n)) {
                            continue;
                        }
                        let after = &rest[vpos + verb.len()..];
                        if let Some(name) = clean_rename_candidate(after, current_title) {
                            return Some(name);
                        }
                    }
                }
            }
        }
        // 3. Bare Chinese "改成<Y>" / "改为<Y>" / "换成<Y>" (non-name filter blocks "改成中文版" etc.).
        for verb in ["改成", "改为", "换成"] {
            if let Some(vpos) = clause.find(verb) {
                let before = clause[..vpos].trim();
                let before_lower = before.to_lowercase();
                if STYLE_NOUNS.iter().any(|n| before_lower.contains(n)) {
                    continue;
                }
                let after = &clause[vpos + verb.len()..];
                if let Some(name) = clean_rename_candidate(after, current_title) {
                    return Some(name);
                }
            }
        }
        // 4. English rename phrasings.
        let lower = clause.to_lowercase();
        for prefix in [
            "rename to ",
            "rename it to ",
            "rename app to ",
            "rename the app to ",
            "change name to ",
            "change the name to ",
            "change app name to ",
            "change title to ",
            "change the title to ",
            "call it ",
            "name it ",
        ] {
            if let Some(pos) = lower.find(prefix) {
                let after = &clause[pos + prefix.len()..];
                if let Some(name) = clean_rename_candidate(after, current_title) {
                    return Some(name);
                }
            }
        }
        if let Some(rpos) = lower.find("rename ") {
            let tail_lower = &lower[rpos + "rename ".len()..];
            if let Some(tpos) = tail_lower.find(" to ") {
                let after = &clause[rpos + "rename ".len() + tpos + " to ".len()..];
                if let Some(name) = clean_rename_candidate(after, current_title) {
                    return Some(name);
                }
            }
        }
        if !current_title.trim().is_empty() {
            let pat = format!("change {} to ", current_title.trim().to_lowercase());
            if let Some(pos) = lower.find(&pat) {
                let after = &clause[pos + pat.len()..];
                if let Some(name) = clean_rename_candidate(after, current_title) {
                    return Some(name);
                }
            }
        }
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

/// Apply deterministic, immediate visual/locale/style/rename updates right inside Studio so
/// requests like `"把极客脉搏改成极客世界"`, `"add Chinese"`, `"中文 / EN"`, `"Dark mode"`,
/// or `"More colorful"` visibly update BOTH the live Studio preview and `src/main.splash` immediately.
pub fn apply_instant_refinement(project: &mut StudioProject, instruction: &str) -> Vec<String> {
    let trimmed = instruction.trim();
    let lower = trimmed.to_lowercase();
    let mut changes = Vec::new();
    let mut renamed_explicitly = false;

    // 0. Explicit app rename (runs BEFORE default-title localization so custom titles are never clobbered).
    if let Some(new_title) = extract_rename_target(trimmed, &project.title) {
        project.title = new_title.clone();
        renamed_explicitly = true;
        changes.push(format!("Renamed app to \"{}\"", new_title));
    }

    // Explicit 1-tap toggle chip ("中文 / EN") cycles EN -> Bilingual -> Chinese -> EN.
    if trimmed == "中文 / EN" || lower == "toggle_locale" {
        let next = match project.locale.as_str() {
            "bilingual" => "zh",
            "zh" => "en",
            _ => "bilingual",
        };
        project.locale = next.to_string();
        if !renamed_explicitly && is_default_template_title(project) {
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
            if !renamed_explicitly && is_default_template_title(project) {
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

/// Sync updated `manifest.json` (`"name"`) and `main.splash` from a staged workspace directory
/// into `root/<project.id>/src`, validating the bundle atomically before committing.
pub fn sync_project_from_workspace_dir_at(
    root: &Path,
    agent_dir: &Path,
    project: &mut StudioProject,
) -> Option<String> {
    if !agent_dir.is_dir() {
        return None;
    }
    let src_dir = project_src_dir(root, &project.id);
    let current_src = std::fs::read_to_string(src_dir.join("main.splash")).unwrap_or_default();
    let agent_splash = std::fs::read_to_string(agent_dir.join("main.splash")).ok();
    let agent_manifest_raw = std::fs::read_to_string(agent_dir.join("manifest.json")).ok();
    let agent_manifest_json = agent_manifest_raw
        .as_deref()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
    let agent_name = agent_manifest_json
        .as_ref()
        .and_then(|v| v["name"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() <= 64)
        .map(str::to_string);

    let splash_changed = agent_splash
        .as_deref()
        .is_some_and(|s| !s.trim().is_empty() && s != current_src);
    let title_changed = agent_name.as_deref().is_some_and(|n| n != project.title);
    if !splash_changed && !title_changed {
        return None;
    }

    let next_title = agent_name.unwrap_or_else(|| project.title.clone());
    let next_splash = if splash_changed {
        agent_splash.unwrap_or(current_src)
    } else {
        current_src
    };
    if next_splash.trim().is_empty() {
        return None;
    }

    let mut manifest = agent_manifest_json
        .filter(|v| v.is_object())
        .unwrap_or_else(|| generate_manifest(&project.app_id, &next_title, &project.semver));
    manifest["id"] = json!(project.app_id);
    manifest["name"] = json!(next_title);
    if let Some(obj) = manifest.as_object_mut() {
        obj.remove("integrity");
    }
    let manifest_text = serde_json::to_string_pretty(&manifest).ok()?;

    // Atomically validate the edited bundle before touching `src_dir`.
    let check_dir = project_dir(root, &project.id).join(".sync_check");
    let _ = std::fs::remove_dir_all(&check_dir);
    if std::fs::create_dir_all(&check_dir).is_err() {
        return None;
    }
    let staged_ok = std::fs::write(check_dir.join("manifest.json"), &manifest_text).is_ok()
        && std::fs::write(check_dir.join("main.splash"), &next_splash).is_ok();
    let valid = if !staged_ok {
        false
    } else {
        #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
        {
            crate::host_tools::studio_bundles::check_creator_dir(&check_dir).is_ok()
        }
        #[cfg(not(all(unix, any(feature = "app-hub", native_mobile))))]
        {
            true
        }
    };
    let _ = std::fs::remove_dir_all(&check_dir);
    if !valid {
        return None;
    }

    // Ensure current pre-sync version is safely snapshotted before overwriting `src_dir`.
    let _ = save_snapshot_at(root, project);

    let _ = std::fs::create_dir_all(&src_dir);
    if std::fs::write(src_dir.join("manifest.json"), &manifest_text).is_err()
        || std::fs::write(src_dir.join("main.splash"), &next_splash).is_err()
    {
        return None;
    }

    if title_changed {
        project.title = next_title.clone();
        let listing = generate_listing(
            &project.title,
            &project.subtitle,
            &project.idea,
            &project.category,
            &project.semver,
        );
        let _ = std::fs::write(
            src_dir.join("listing.json"),
            serde_json::to_string_pretty(&listing).unwrap_or_default(),
        );
    }
    if project.locale == "en"
        && next_splash
            .chars()
            .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
    {
        project.locale = "zh".to_string();
    }
    project.version = project.version.saturating_add(1);
    project.updated_at = now_secs();
    project.last_status = format!("AI updated {} \u{2713}", project.title);
    let change_note = if title_changed {
        format!("AI updated app & renamed to \"{}\"", project.title)
    } else {
        "Synced AI updates to your app".to_string()
    };
    project.recent_changes.insert(0, change_note);
    project.recent_changes.truncate(5);
    let _ = save_project_at(root, project);
    let _ = save_snapshot_at(root, project);
    Some(project.last_status.clone())
}

/// Pull any updated `manifest.json` + `main.splash` produced by the System Agent (either edited in
/// `<workspace>/studio_projects/<id>/` or installed via `studio.install`) back into the Studio
/// project, and automatically reinstall the Creator Sandbox bundle so Home & open apps refresh.
pub fn sync_project_from_agent(project: &mut StudioProject) -> Option<String> {
    let root = projects_root();
    let src_dir = project_src_dir(&root, &project.id);

    // 1. Check the staged folder inside the System Agent's workspace first — this works
    //    even when Developer Mode (`studio.*` tools) is OFF on device!
    if let Some(ws) = crate::system_chat::workspace::current() {
        let agent_dir = ws.join(agent_bundle_rel_path(project));
        if let Some(msg) = sync_project_from_workspace_dir_at(&root, &agent_dir, project) {
            if project.installed {
                let _ = install_to_home(project);
            }
            bump_project_sync_generation();
            return Some(msg);
        }
    }

    // 2. Fallback: check an installed developer bundle matching this project's `app_id`
    //    (e.g. if Developer Mode is ON and the agent called `studio.install` from another path).
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    {
        let current_src = std::fs::read_to_string(src_dir.join("main.splash")).unwrap_or_default();
        if let Some(bundle) = crate::host_tools::studio_bundles::installed_apps()
            .into_iter()
            .find(|b| b.id == project.app_id)
        {
            let splash_changed = !bundle.source.trim().is_empty() && bundle.source != current_src;
            let title_changed = !bundle.name.trim().is_empty() && bundle.name.trim() != project.title;
            if splash_changed || title_changed {
                let _ = save_snapshot_at(&root, project);
                let _ = std::fs::create_dir_all(&src_dir);
                if title_changed {
                    project.title = bundle.name.trim().to_string();
                }
                let manifest = generate_manifest(&project.app_id, &project.title, &project.semver);
                let _ = std::fs::write(
                    src_dir.join("manifest.json"),
                    serde_json::to_string_pretty(&manifest).unwrap_or_default(),
                );
                let listing = generate_listing(
                    &project.title,
                    &project.subtitle,
                    &project.idea,
                    &project.category,
                    &project.semver,
                );
                let _ = std::fs::write(
                    src_dir.join("listing.json"),
                    serde_json::to_string_pretty(&listing).unwrap_or_default(),
                );
                if !splash_changed || std::fs::write(src_dir.join("main.splash"), &bundle.source).is_ok() {
                    project.installed = true;
                    project.version = project.version.saturating_add(1);
                    project.updated_at = now_secs();
                    project.last_status = format!("AI installed {} \u{2713}", project.title);
                    project
                        .recent_changes
                        .insert(0, "Synced AI-built bundle from installed app".to_string());
                    project.recent_changes.truncate(5);
                    let _ = save_project_at(&root, project);
                    let _ = save_snapshot_at(&root, project);
                    bump_project_sync_generation();
                    return Some(project.last_status.clone());
                }
            }
        }
    }

    None
}

/// Scan all Studio projects after a System Agent turn completes, syncing any workspace edits
/// (`manifest.json` + `main.splash`) and reinstalling updated bundles so open Splash apps hot-reload.
pub fn sync_all_projects_from_agent() -> Vec<(String, String)> {
    flush_pending_writes();
    let mut synced = Vec::new();
    for mut project in load_all_projects() {
        if sync_project_from_agent(&mut project).is_some() {
            synced.push((project.app_id.clone(), project.title.clone()));
        }
    }
    synced
}

pub struct VoiceRefineOutcome {
    pub title: String,
    pub instant_summary: Option<String>,
    pub staged_rel: Option<String>,
}

/// Immediately apply any deterministic refinement (rename, Chinese/English, Dark/Colorful/Wave)
/// when the user speaks via the floating voice bar inside an open `dev.studio.*` Splash app,
/// reinstall the updated Creator Sandbox bundle so the live screen hot-reloads right away,
/// and stage the project folder so the System Agent edits the exact files.
pub fn refine_open_app_by_voice(
    app_id: &str,
    current_title: &str,
    instruction: &str,
) -> VoiceRefineOutcome {
    flush_pending_writes();
    let root = projects_root();
    let mut projects = load_all_projects_at(&root);
    let Some(project) = projects.iter_mut().find(|p| p.app_id == app_id) else {
        return VoiceRefineOutcome {
            title: current_title.to_string(),
            instant_summary: None,
            staged_rel: None,
        };
    };

    let _ = save_snapshot_at(&root, project);
    let old_title = project.title.clone();
    let old_locale = project.locale.clone();
    let old_style = project.style;
    let old_variant = project.style_variant.clone();

    let instant_changes = apply_instant_refinement(project, instruction);
    let instant_summary = if !instant_changes.is_empty() {
        project.version = project.version.saturating_add(1);
        project.stage = ProjectStage::Develop;
        project.updated_at = now_secs();
        let rename_only = project.title != old_title
            && project.locale == old_locale
            && project.style == old_style
            && project.style_variant == old_variant;
        if rename_only {
            let _ = write_title_rename_at(&root, project, &old_title);
        } else {
            let _ = write_project_files_at(&root, project);
        }
        let _ = install_to_home(project);
        bump_project_sync_generation();
        Some(instant_changes.join(" · "))
    } else {
        None
    };

    let staged_rel = stage_project_for_agent(project);
    VoiceRefineOutcome {
        title: project.title.clone(),
        instant_summary,
        staged_rel,
    }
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

/// Apply instant Studio updates (such as renaming, Chinese/Bilingual UI & Splash regeneration),
/// stage the real template bundle in the System Agent's workspace, and dispatch a full
/// AI build/refinement turn when an AI provider is configured.
pub fn dispatch_ai_refinement(
    project: &mut StudioProject,
    instruction: &str,
) -> Result<RefinementOutcome, String> {
    dispatch_ai_refinement_ex(project, instruction, instruction, false)
}

/// Dispatch an AI build/refinement turn with separate `instant_input` (raw user text for
/// deterministic extraction) and `agent_prompt` (full prompt for the System Agent),
/// optionally locking the user's selected `style_variant` before writing & staging files.
pub fn dispatch_ai_refinement_ex(
    project: &mut StudioProject,
    instant_input: &str,
    agent_prompt: &str,
    lock_style_variant: bool,
) -> Result<RefinementOutcome, String> {
    flush_pending_writes();
    let trimmed = agent_prompt.trim();
    let instant_trimmed = instant_input.trim();
    if trimmed.is_empty() {
        return Err("Speak or type a refinement instruction first.".to_string());
    }

    let root = projects_root();
    let _ = save_snapshot_at(&root, project);
    let old_title = project.title.clone();
    let old_locale = project.locale.clone();
    let old_style = project.style;
    let old_variant = project.style_variant.clone();
    let old_score = project.ux_score;

    // 1. Apply any deterministic instant refinements right away (e.g. rename, Chinese/Bilingual, Dark mode).
    let mut instant_changes = apply_instant_refinement(project, instant_trimmed);
    if lock_style_variant && project.style_variant != old_variant {
        project.style_variant = old_variant.clone();
        project.style = old_style;
        project.ux_score = old_score;
        instant_changes.retain(|c| !c.starts_with("Applied "));
    }
    let instant_only_toggle = matches!(
        instant_trimmed,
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
        let rename_only = project.title != old_title
            && project.locale == old_locale
            && project.style == old_style
            && project.style_variant == old_variant;
        // Rewrite `main.splash`, `manifest.json`, and `project.json` immediately on disk.
        if rename_only {
            let _ = write_title_rename_at(&root, project, &old_title);
        } else {
            let _ = write_project_files_at(&root, project);
        }
        if project.installed {
            let _ = install_to_home(project);
        }
    }

    // 2. Stage the project bundle inside the System Agent's workspace so the agent can edit it directly.
    let staged_rel = stage_project_for_agent(project);

    // 3. Dispatch to the System Agent for deeper customization unless this was a pure local toggle.
    let mut ai_dispatched = false;
    let mut ai_skip_reason: Option<String> = None;
    if !instant_only_toggle {
        match can_dispatch_to_system_agent() {
            Ok(()) => {
                // Keep `project.version` until the AI turn actually commits valid edits
                // (avoiding version skips like v1 -> v2 -> v3 with no v2 snapshot).
                project.stage = ProjectStage::Develop;
                project.updated_at = now_secs();
                let bundle_hint = match &staged_rel {
                    Some(rel) => format!(
                        "The starter bundle is ALREADY staged in your workspace at `{rel}` \
                         (containing `manifest.json` and `main.splash`). Read `{rel}/main.splash` and `{rel}/manifest.json` first, \
                         apply the requested changes directly to `{rel}/main.splash` and `{rel}/manifest.json` \
                         (keep id `{}`, and update \"name\" if renamed). \
                         If `studio.bundle_check` / `studio.install` tools are available in this session, validate and install `{rel}`; \
                         otherwise simply save the updated files in `{rel}` — OctoSense Studio will automatically validate, reinstall, and hot-reload the live app as soon as your turn finishes.",
                        project.app_id
                    ),
                    None => format!(
                        "Create folder `studio_projects/{}` with `manifest.json` (id `{}`) and `main.splash`. \
                         If `studio.bundle_check` / `studio.install` are available, validate and install it; \
                         otherwise save the updated files in `studio_projects/{}` and OctoSense Studio will auto-sync and hot-reload the app.",
                        project.id, project.app_id, project.id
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
        format!("AI refining v{}: {}", project.version, trimmed)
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

    #[test]
    fn natural_language_rename_extraction_handles_zh_and_en_without_false_positives() {
        assert_eq!(
            extract_rename_target("把极客脉搏改成极客世界", "极客脉搏").as_deref(),
            Some("极客世界")
        );
        assert_eq!(
            extract_rename_target("改成极客世界，改成中文版。", "极客脉搏").as_deref(),
            Some("极客世界")
        );
        assert_eq!(
            extract_rename_target("改成中文版，把名字改成极客世界", "极客脉搏").as_deref(),
            Some("极客世界")
        );
        assert_eq!(
            extract_rename_target("把极客脉搏改成极客世界并改成中文版", "极客脉搏").as_deref(),
            Some("极客世界")
        );
        assert_eq!(
            extract_rename_target("我让他把极客脉搏改成极客世界", "极客脉搏").as_deref(),
            Some("极客世界")
        );
        assert_eq!(
            extract_rename_target("改名叫极客世界吧", "极客脉搏").as_deref(),
            Some("极客世界")
        );
        assert_eq!(
            extract_rename_target("rename PulseWire to GeekWorld", "PulseWire").as_deref(),
            Some("GeekWorld")
        );
        assert_eq!(
            extract_rename_target("change PulseWire to GeekWorld and make it dark", "PulseWire")
                .as_deref(),
            Some("GeekWorld")
        );

        // Non-rename refinements MUST return None.
        for non_rename in [
            "改成中文版",
            "改成英文",
            "改成深色模式",
            "把颜色改成蓝色",
            "把背景改成黑色",
            "把字体改大一点",
            "改成更简洁一点",
            "switch to english",
            "make it dark mode",
            "change color to blue",
        ] {
            assert_eq!(
                extract_rename_target(non_rename, "极客脉搏"),
                None,
                "false positive rename for `{non_rename}`"
            );
        }
    }

    #[test]
    fn rename_and_agent_workspace_sync_updates_title_manifest_and_splash() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-rename-sync-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let mut proj = create_from_template_at(&tmp, "pulsewire").unwrap();
        assert_eq!(proj.title, "PulseWire");

        // Combined rename + Chinese request must set custom title AND Chinese locale without clobbering.
        let changes = apply_instant_refinement(&mut proj, "改成极客世界，改成中文版。");
        assert_eq!(proj.title, "极客世界");
        assert!(proj.is_chinese());
        assert!(changes.iter().any(|c| c.contains("极客世界")));

        write_project_files_at(&tmp, &proj).unwrap();
        let src = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();
        let manifest_raw =
            std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("manifest.json")).unwrap();
        assert!(src.contains("极客世界"), "main.splash must display renamed title");
        assert!(!src.contains("PulseWire"), "all default brand occurrences must be replaced");
        assert!(manifest_raw.contains("极客世界"), "manifest.json must carry renamed title");
        assert!(
            run_preflight_at(&tmp, &proj).all_passed,
            "renamed Chinese PulseWire must pass preflight & Splash lint"
        );

        // In-place rename preserves prior AI-customized Splash content while updating title.
        let custom_src = src.replace("离线精选", "自定义AI角标");
        std::fs::write(project_src_dir(&tmp, &proj.id).join("main.splash"), &custom_src).unwrap();
        let old = proj.title.clone();
        proj.title = "星辰科技".to_string();
        write_title_rename_at(&tmp, &proj, &old).unwrap();
        let renamed_src =
            std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();
        assert!(renamed_src.contains("星辰科技"));
        assert!(
            renamed_src.contains("自定义AI角标"),
            "in-place rename must preserve prior AI edits"
        );

        // Agent workspace sync pulls BOTH manifest.json `name` and updated main.splash, and is idempotent.
        let agent_dir = tmp.join("agent_ws").join(agent_bundle_rel_path(&proj));
        std::fs::create_dir_all(&agent_dir).unwrap();
        let ai_manifest = generate_manifest(&proj.app_id, "硅谷前沿", &proj.semver);
        std::fs::write(
            agent_dir.join("manifest.json"),
            serde_json::to_string_pretty(&ai_manifest).unwrap(),
        )
        .unwrap();
        let ai_splash = renamed_src.replace("星辰科技", "硅谷前沿");
        std::fs::write(agent_dir.join("main.splash"), &ai_splash).unwrap();

        let synced = sync_project_from_workspace_dir_at(&tmp, &agent_dir, &mut proj);
        assert!(synced.is_some(), "expected workspace sync to succeed");
        assert_eq!(proj.title, "硅谷前沿");
        let synced_manifest =
            std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("manifest.json")).unwrap();
        assert!(synced_manifest.contains("硅谷前沿"));

        // Second sync with unchanged agent files must be a no-op (no endless reloads).
        assert!(
            sync_project_from_workspace_dir_at(&tmp, &agent_dir, &mut proj).is_none(),
            "repeated sync on unchanged files must be idempotent"
        );

        // Invalid Splash (e.g. external URL) must be rejected atomically without overwriting src_dir.
        std::fs::write(
            agent_dir.join("main.splash"),
            "SolidView{ Label{ text: \"https://bad.example\" } }",
        )
        .unwrap();
        assert!(
            sync_project_from_workspace_dir_at(&tmp, &agent_dir, &mut proj).is_none(),
            "invalid AI splash edit must be rejected"
        );
        assert_eq!(proj.title, "硅谷前沿");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn all_40_style_variants_meet_wcag_aa_contrast() {
        use super::super::templates::{contrast_ratio, resolve_splash_palette};
        let mut count = 0usize;
        for tpl in TEMPLATES {
            let variants = styles_for_template(tpl.id);
            assert_eq!(variants.len(), 5, "template {} must have 5 variants", tpl.id);
            for v in variants {
                let p = resolve_splash_palette(v);
                let checks: &[(&str, (u8, u8, u8), (u8, u8, u8), f64)] = &[
                    ("ink/bg_canvas", p.ink, p.bg_canvas, 7.0),
                    ("ink/surface", p.ink, p.surface, 7.0),
                    ("ink/surface_alt", p.ink, p.surface_alt, 7.0),
                    ("ink/done_bg", p.ink, p.done_bg, 7.0),
                    ("muted/bg_canvas", p.muted, p.bg_canvas, 4.5),
                    ("muted/surface", p.muted, p.surface, 4.5),
                    ("muted/surface_alt", p.muted, p.surface_alt, 4.5),
                    ("muted/done_bg", p.muted, p.done_bg, 4.5),
                    ("accent/surface", p.accent, p.surface, 4.5),
                    ("accent/surface_alt", p.accent, p.surface_alt, 4.5),
                    ("on_accent/accent", p.on_accent, p.accent, 4.5),
                    ("accent_alt/surface", p.accent_alt, p.surface, 4.5),
                    ("on_accent/accent_alt", p.on_accent, p.accent_alt, 4.5),
                    ("on_ink/ink", p.on_ink, p.ink, 7.0),
                    ("badge_fg/badge_bg", p.badge_fg, p.badge_bg, 4.5),
                ];
                for &(pair, fg, bg, min_cr) in checks {
                    let cr = contrast_ratio(fg, bg);
                    assert!(
                        cr >= min_cr,
                        "WCAG contrast fail on {}/{} ({}): fg={:?} bg={:?} cr={:.2} < {:.1}",
                        tpl.id, v.id, pair, fg, bg, cr, min_cr
                    );
                }
                count += 1;
            }
        }
        assert_eq!(count, 40, "must verify all 40 style variants");
    }

    #[test]
    fn five_flagship_apps_full_dev_refine_rollback_publish_delete_lifecycle() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-5flagship-e2e-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let cases: &[(&str, &str, &str, &str)] = &[
            ("wanderatlas", "solari", "用这个模版做一个京都深度游", "星辰旅行"),
            ("auraflow", "wabisabi", "用这个模版做一个冥想呼吸助手", "清风灵息"),
            ("skypulse", "braun", "用这个模版做一个冲浪气象站", "极光天气"),
            ("parislumiere", "art_deco", "用这个模版做一个左岸咖啡漫步", "左岸漫游"),
            ("pulsewire", "bloomberg", "用这个模版做一个AI前沿简报", "极客世界"),
        ];

        for &(tid, init_variant, prompt, renamed_zh) in cases {
            // 1. Create custom project from template + variant + Chinese voice prompt
            let mut proj = create_from_template_custom_at(&tmp, tid, Some(init_variant), Some(prompt))
                .expect("create flagship project");
            assert_eq!(proj.template_id.as_deref(), Some(tid));
            assert_eq!(proj.style_variant.as_deref(), Some(init_variant));
            let initial_title = proj.title.clone();
            let initial_locale = proj.locale.clone();
            let src0 = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();
            assert!(src0.contains("let app_title ="), "{tid} missing let app_title");
            assert!(src0.contains("bottom: 108"), "{tid} missing ScrollYView bottom clearance");
            assert!(!src0.contains(".to_lowercase("), "{tid} must not call missing .to_lowercase(");
            assert!(run_preflight_at(&tmp, &proj).all_passed, "{tid} initial preflight failed");

            // 2. Save v1 snapshot, then rename to custom Chinese title (updates manifest + listing + splash)
            save_snapshot_at(&tmp, &proj).unwrap();
            let old_title = proj.title.clone();
            proj.title = renamed_zh.to_string();
            proj.version = proj.version.saturating_add(1);
            write_title_rename_at(&tmp, &proj, &old_title).unwrap();
            save_project_at(&tmp, &proj).unwrap();

            let src_renamed = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();
            let manifest_renamed = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("manifest.json")).unwrap();
            let listing_renamed = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("listing.json")).unwrap();
            assert!(src_renamed.contains(renamed_zh), "{tid} splash missing renamed title");
            assert!(manifest_renamed.contains(renamed_zh), "{tid} manifest missing renamed title");
            assert!(listing_renamed.contains(renamed_zh), "{tid} listing missing renamed title");
            assert!(run_preflight_at(&tmp, &proj).all_passed, "{tid} renamed preflight failed");

            // 3. Switch locales (zh -> bilingual) and verify native lang + toggle injection
            proj.locale = "bilingual".to_string();
            write_project_files_at(&tmp, &proj).unwrap();
            let src_bi = std::fs::read_to_string(project_src_dir(&tmp, &proj.id).join("main.splash")).unwrap();
            assert!(src_bi.contains("let lang = \"zh\""), "{tid} bilingual must initialize lang=zh");
            assert!(src_bi.contains("let show_lang_toggle = true"), "{tid} bilingual must show toggle");
            assert!(run_preflight_at(&tmp, &proj).all_passed, "{tid} bilingual preflight failed");

            // 4. Cycle through ALL 5 curated style variants and verify every one passes preflight
            for v in styles_for_template(tid) {
                proj.style_variant = Some(v.id.to_string());
                proj.style = if v.is_dark { StylePreset::TactileDark } else { StylePreset::MinimalInk };
                write_project_files_at(&tmp, &proj).unwrap();
                let rep = run_preflight_at(&tmp, &proj);
                assert!(rep.all_passed, "{tid}/{} variant preflight failed: {:?}", v.id, rep.checks);
            }

            // 5. Rollback across a version gap (v4 -> v2 renamed snapshot, then v2 -> v1 initial snapshot)
            //    verifying BOTH source AND metadata (title, locale, variant) restore cleanly at each step!
            proj.version = proj.version.saturating_add(2); // simulate skipped version gap
            let restored_v2 = rollback_snapshot_at(&tmp, &mut proj).expect("first rollback must scan back to v2");
            assert!(restored_v2.contains("v2"), "{tid} should scan back to v2 snapshot, got: {restored_v2}");
            assert_eq!(proj.version, 2, "{tid} first rollback version must be 2");
            assert_eq!(proj.title, renamed_zh, "{tid} v2 snapshot must preserve renamed title");

            let restored_v1 = rollback_snapshot_at(&tmp, &mut proj).expect("second rollback must restore v1");
            assert!(restored_v1.contains("v1"), "{tid} should restore v1 snapshot, got: {restored_v1}");
            assert_eq!(proj.version, 1, "{tid} rollback version must be 1");
            assert_eq!(proj.title, initial_title, "{tid} rollback must restore title");
            assert_eq!(proj.locale, initial_locale, "{tid} rollback must restore locale");
            assert_eq!(proj.style_variant.as_deref(), Some(init_variant), "{tid} rollback must restore variant");
            assert!(run_preflight_at(&tmp, &proj).all_passed, "{tid} rolled-back preflight failed");

            // 6. Export share pack + prepare App Hub submission (Publish stage verification)
            let pack_path = export_share_pack_at(&tmp, &mut proj).expect("export share pack");
            assert!(pack_path.is_file(), "{tid} share pack must exist");
            let pack_json: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&pack_path).unwrap()).unwrap();
            assert_eq!(pack_json["format"], "octosense-creator-pack/v1");
            assert!(!pack_json["sha256"].as_str().unwrap_or_default().is_empty());

            let hub_path = prepare_apphub_submission_at(&tmp, &mut proj).expect("prepare apphub submission");
            assert!(hub_path.is_file(), "{tid} hub submission must exist");
            assert!(proj.published_to_hub);
            assert!(proj.is_published());
            let hub_json: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(&hub_path).unwrap()).unwrap();
            assert_eq!(hub_json["sha256"], pack_json["sha256"]);

            // 7. Delete project and verify full disk cleanup
            delete_project_at(&tmp, &proj.id).expect("delete project");
            assert!(!project_dir(&tmp, &proj.id).exists(), "{tid} dir must be removed on delete");
        }

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn preflight_validates_permissions_and_syntax_even_with_external_url() {
        let tmp = std::env::temp_dir().join(format!("octo-studio-preflight-honest-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();

        let proj = create_from_template_at(&tmp, "skypulse").unwrap();
        let src_dir = project_src_dir(&tmp, &proj.id);

        // Inject BOTH an external URL AND an invalid Splash method (.to_lowercase) + bad capability ("net")
        let mut manifest: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(src_dir.join("manifest.json")).unwrap()).unwrap();
        manifest["capabilities"] = serde_json::json!(["storage", "net"]);
        std::fs::write(src_dir.join("manifest.json"), serde_json::to_string_pretty(&manifest).unwrap()).unwrap();
        std::fs::write(
            src_dir.join("main.splash"),
            "let q = \"https://bad.example\".to_lowercase()\nView{ Label{ text: q } }",
        )
        .unwrap();

        let report = run_preflight_at(&tmp, &proj);
        assert!(!report.all_passed);
        let offline = report.checks.iter().find(|c| c.label == "100% Offline Safe").unwrap();
        let perms = report.checks.iter().find(|c| c.label.starts_with("Permissions:")).unwrap();
        let lint = report.checks.iter().find(|c| c.label == "Bundle Valid").unwrap();
        assert!(!offline.passed, "external URL must fail Offline-safe");
        assert!(!perms.passed, "network capability must fail Permissions check honestly");
        assert!(!lint.passed, "Bundle Valid check must still run and catch .to_lowercase even when Offline-safe fails");

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn editing_idea_on_existing_installed_project_preserves_app_id_and_title() {
        let mut proj = build_from_template_custom("wanderatlas", Some("solari"), Some("My Kyoto Trip"));
        proj.installed = true;
        proj.title = "星辰京都".to_string();
        let orig_app_id = proj.app_id.clone();

        recompute_project_from_idea(&mut proj, "Add more ramen cafes and subway tips", StylePreset::TactileDark);
        assert_eq!(proj.app_id, orig_app_id, "editing idea must never change app_id of an installed app");
        assert_eq!(proj.title, "星辰京都", "editing idea must preserve custom title");
        assert_eq!(proj.template_id.as_deref(), Some("wanderatlas"), "editing idea must preserve archetype");
        assert!(proj.installed, "editing idea must preserve installed flag");
    }

    #[test]
    fn secondary_dark_templates_remap_light_backgrounds_without_inverting_text() {
        let habit_dark = generate_splash_source_localized(
            "Night Habit",
            Some("habit_grid"),
            StylePreset::TactileDark,
            Some("midnight_grid"),
            "en",
        );
        assert!(!habit_dark.contains("draw_bg.color: #xf0fdf4"));
        assert!(!habit_dark.contains("draw_bg +: {color: #xffffff"));
        assert!(habit_dark.contains("draw_text.color: #xffffff"), "checkmark white ink must remain intact");

        let focus_dark = generate_splash_source_localized(
            "Night Focus",
            Some("focus_timer"),
            StylePreset::TactileDark,
            Some("carbon_chrono"),
            "en",
        );
        assert!(!focus_dark.contains("draw_bg.color: #xf4f2ee"));
        assert!(!focus_dark.contains("draw_bg +: {\n                    color: #xffffff"));
        assert!(focus_dark.contains("draw_text +: {color: #xffffff"), "primary CTA button white text must remain intact");
    }
}
