//! A preview is a proposal. Only Apply moves the project's source pointer.
//! Keep Assistant's mutable workspace completely out of the read path.
use super::*;
use std::{fs, sync::Arc};

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(in crate::studio_app) struct Request {
    id: String,
    draft: String,
    #[serde(skip)]
    ready: Arc<Mutex<Option<Proposal>>>,
}

#[derive(Debug, Default)]
struct Proposal {
    key: String,
    instance: String,
    contrast: Contrast,
    input_tested: bool,
}

#[derive(Clone, Copy, Debug, Default)]
enum Contrast {
    #[default]
    Unchecked,
    Unknown,
    Low,
    NoWarning,
}

// There is one foreground system conversation. Only its current, locally
// submitted turn can offer files, and only for this precise project folder.
static CURRENT: Mutex<Option<Route>> = Mutex::new(None);

pub(super) struct Route {
    pub(super) turn: String,
    pub(super) folder: String,
    project: String,
    app_id: String,
    request: Request,
    #[cfg(unix)]
    saved_main_hash: Option<String>,
    can_continue: bool,
    applied: bool,
}

fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn draft(p: &StudioProject) -> String {
    hash(
        json!([
            p.id,
            p.app_id,
            p.version,
            p.idea,
            p.style,
            p.style_variant,
            p.generated
        ])
        .to_string()
        .as_bytes(),
    )
}

fn valid_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(super) fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension(format!("{}.tmp", uuid::Uuid::new_v4()));
    fs::write(&tmp, bytes)
        .and_then(|_| fs::rename(&tmp, path))
        .map_err(|e| {
            let _ = fs::remove_file(tmp);
            e.to_string()
        })
}

pub(super) fn source_dir(root: &Path, p: &StudioProject) -> PathBuf {
    match p.generated.as_deref() {
        None => project_src_dir(root, &p.id),
        Some(key) => project_dir(root, &p.id)
            .join("generated")
            .join(if valid_key(key) { key } else { "invalid" }),
    }
}

pub fn has_generated(p: &StudioProject) -> bool {
    p.generated.is_some()
}

fn marker(dir: &Path, request: &Request) -> PathBuf {
    dir.join(format!("review-{}", hash(request.id.as_bytes())))
}

pub(super) fn restore_review(dir: &Path, p: &mut StudioProject) {
    // Only the running build's request is taken out under the lock; the
    // marker below is read without it.
    let running = CURRENT.lock().unwrap().as_ref().map(|route| (route.project.clone(), route.request.clone()));
    restore_review_with(running.as_ref().map(|(project, request)| (project.as_str(), request)), dir, p)
}

/// `restore_review`, with the build in progress (its project and request)
/// given by the caller.
fn restore_review_with(current: Option<(&str, &Request)>, dir: &Path, p: &mut StudioProject) {
    let Some(req) = &p.request else { return };
    if !matches(p, req) {
        invalidate_request(p);
        return;
    }
    // Reopening Studio while the worker is running must subscribe to the
    // same completion even when the result has not reached disk yet. So must
    // a copy the view reloads because the build was started elsewhere.
    if let Some((project, request)) = current {
        if project == p.id && request.id == req.id {
            p.request = Some(request.clone());
            return;
        }
    }
    if let Ok(key) = fs::read_to_string(marker(dir, req)) {
        if valid_key(&key) {
            *req.ready.lock().unwrap() = Some(Proposal { key, ..Default::default() });
        }
    }
}

pub fn pending_generated(p: &StudioProject) -> Option<String> {
    let req = p.request.as_ref()?;
    let ready = req.ready.lock().unwrap();
    Some(format!("{}:{}", req.id, ready.as_ref()?.key))
}

pub fn review_contrast(p: &StudioProject) -> Option<&'static str> {
    let ready = p.request.as_ref()?.ready.lock().unwrap();
    match ready.as_ref()?.contrast {
        Contrast::Low => Some("Low text contrast detected"),
        Contrast::Unknown | Contrast::Unchecked => Some("Check text contrast in Review"),
        Contrast::NoWarning => None,
    }
}

pub fn review_input_notice(p: &StudioProject) -> Option<&'static str> {
    let ready = p.request.as_ref()?.ready.lock().unwrap();
    (!ready.as_ref()?.input_tested)
        .then_some("Interactions not auto-tested — tap controls in Review")
}

pub fn invalidate_request(p: &mut StudioProject) {
    p.request = None;
}

fn on_disk(dir: &Path) -> Result<StudioProject, String> {
    serde_json::from_slice(&fs::read(dir.join("project.json")).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())
}

fn matches(p: &StudioProject, req: &Request) -> bool {
    p.request.as_ref().is_some_and(|r| r.id == req.id) && draft(p) == req.draft
}

pub(super) fn begin(root: &Path, p: &mut StudioProject) -> Result<Route, String> {
    let req = Request {
        id: crate::system_chat::session::new_turn_id(),
        draft: draft(p),
        ready: Default::default(),
    };
    let mut next = p.clone();
    next.request = Some(req.clone());
    next.stage = ProjectStage::Develop;
    next.updated_at = now_secs();
    next.last_status = "See Assistant for the build result".into();
    save_project_at(root, &next)?;
    *p = next;
    Ok(Route {
        turn: req.id.clone(),
        folder: crate::system_chat::model::preview_folder(&req.id),
        project: p.id.clone(),
        app_id: p.app_id.clone(),
        request: req,
        #[cfg(unix)]
        saved_main_hash: None,
        can_continue: true,
        applied: false,
    })
}

pub(super) fn dispatch(route: Route, prompt: &str, style: String) -> String {
    let turn = route.turn.clone();
    let folder = route.folder.clone();
    let app_id = route.app_id.clone();
    *CURRENT.lock().unwrap() = Some(route);
    crate::system_chat::queue_studio_preview(prompt, folder, app_id, style, turn.clone());
    turn
}

type Files = std::collections::BTreeMap<String, Vec<u8>>;

// Use a fresh workspace folder for every explicit Build. A discarded or
// rolled-back workspace must never be the input to the next refinement.
#[cfg(unix)]
pub(crate) fn refinement_files(folder: &str) -> Result<Files, String> {
    let mut current = CURRENT.lock().unwrap();
    let route = current
        .as_mut()
        .filter(|r| r.folder == folder)
        .ok_or(STALE)?;
    route.seed(&projects_root())
}

#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
pub(crate) fn main_splash_changed(turn: &str, source: &[u8]) -> Option<bool> {
    CURRENT.lock().unwrap().as_ref()?.main_splash_changed(turn, source)
}

impl Route {
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    fn bind_instance(&self, instance: &str) {
        if let Some(proposal) = self.request.ready.lock().unwrap().as_mut() {
            proposal.instance = instance.into();
        }
    }

    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    fn record_contrast(&self, turn: &str, instance: &str, status: &str) {
        if self.applied || self.turn != turn || turn.is_empty() || instance.is_empty() {
            return;
        }
        let mut ready = self.request.ready.lock().unwrap();
        if let Some(proposal) = ready.as_mut().filter(|p| p.instance == instance) {
            // Clearing the sample row cannot erase what was seen in it.
            proposal.contrast = match (proposal.contrast, status) {
                (Contrast::Low, _) | (_, "low_contrast") => Contrast::Low,
                (Contrast::Unknown, _) => Contrast::Unknown,
                (_, "no_low_contrast_found") => Contrast::NoWarning,
                _ => Contrast::Unknown,
            };
        }
    }

    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    fn record_input_tested(&self, turn: &str, instance: &str) {
        if self.applied || self.turn != turn || turn.is_empty() || instance.is_empty() {
            return;
        }
        let mut ready = self.request.ready.lock().unwrap();
        if let Some(proposal) = ready.as_mut().filter(|p| p.instance == instance) {
            proposal.input_tested = true;
        }
    }

    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    fn input_tested(&self, turn: &str, instance: &str) -> Option<bool> {
        if self.applied || self.turn != turn || turn.is_empty() || instance.is_empty() {
            return None;
        }
        let ready = self.request.ready.lock().unwrap();
        ready
            .as_ref()
            .filter(|p| p.instance == instance)
            .map(|p| p.input_tested)
    }

    #[cfg(unix)]
    fn seed(&mut self, root: &Path) -> Result<Files, String> {
        let p = on_disk(&project_dir(root, &self.project))?;
        if !matches(&p, &self.request) {
            return Err(STALE.into());
        }
        if has_generated(&p) {
            let seed = files(&checked_source(root, &p)?)?;
            // Compare against the exact copy prepared for this request, never
            // another workspace or a later revision on disk.
            self.saved_main_hash = seed.get("main.splash").map(|bytes| hash(bytes));
            return Ok(seed);
        }
        Ok(Files::new())
    }

    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    fn main_splash_changed(&self, turn: &str, source: &[u8]) -> Option<bool> {
        if self.applied || self.turn != turn || self.request.id != turn {
            return None;
        }
        Some(self.saved_main_hash.as_ref()? != &hash(source))
    }

    fn follow_up(&mut self, previous: Option<&str>, next: &str) {
        // Allow the very next local message to refine this result. Break
        // the chain on unrelated chat, reset, or an intervening project.
        if self.can_continue && previous == Some(self.turn.as_str()) {
            self.turn = next.to_owned();
            self.can_continue = false;
            self.applied = false;
        } else {
            self.turn.clear();
        }
    }

    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    fn capture(
        &mut self,
        root: &Path,
        turn: &str,
        path: &str,
        id: &str,
        src: &Path,
        still_authorized: impl FnOnce() -> Result<(), String>,
    ) -> Result<bool, String> {
        if self.applied
            || turn.is_empty()
            || turn != self.turn
            || Path::new(path) != Path::new(&self.folder)
            || id != self.app_id
        {
            return Ok(false);
        }
        let dir = project_dir(root, &self.project);
        let Ok(p) = on_disk(&dir) else { return Ok(false) };
        if !matches(&p, &self.request) {
            return Ok(false);
        }
        let key = fingerprint(src)?;
        let generated = dir.join("generated");
        fs::create_dir_all(&generated).map_err(|e| e.to_string())?;
        let target = generated.join(&key);
        if !target.exists() {
            let tmp = generated.join(uuid::Uuid::new_v4().to_string());
            fs::create_dir(&tmp).map_err(|e| e.to_string())?;
            let result = crate::host_tools::studio_bundles::copy_creator_files(src, &tmp)
                .and_then(|_| fs::rename(&tmp, &target).map_err(|e| e.to_string()));
            if let Err(e) = result {
                let _ = fs::remove_dir_all(&tmp);
                return Err(e);
            }
        }
        verify(&target, id, &key)?;
        still_authorized()?;
        // A superseding request uses a different marker. The host never
        // writes project.json or the user's current source directory.
        atomic_write(&marker(&dir, &self.request), key.as_bytes())?;
        // Reopening the same bytes with an empty list is still the same
        // proposal. Only a new fingerprint resets the observed warnings.
        let mut ready = self.request.ready.lock().unwrap();
        if ready.as_ref().is_none_or(|proposal| proposal.key != key) {
            *ready = Some(Proposal { key, ..Default::default() });
        }
        self.can_continue = true;
        Ok(true)
    }
}

pub(crate) fn follow_up(previous: Option<&str>, turn: &str) {
    if let Some(route) = CURRENT.lock().unwrap().as_mut() {
        route.follow_up(previous, turn);
    }
}

#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
pub(crate) fn capture_generated(
    turn: &str,
    path: &str,
    id: &str,
    src: &Path,
    instance: &str,
    still_authorized: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if let Some(route) = CURRENT.lock().unwrap().as_mut() {
        if route.capture(&projects_root(), turn, path, id, src, still_authorized)? {
            route.bind_instance(instance);
            crate::studio::apps::bind_review(instance, id, &route.request.id);
        }
    }
    Ok(())
}

#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
pub(crate) fn record_contrast(turn: &str, instance: &str, status: &str) {
    if let Some(route) = CURRENT.lock().unwrap().as_ref() {
        route.record_contrast(turn, instance, status);
    }
}

#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
pub(crate) fn record_input_tested(turn: &str, instance: &str) {
    if let Some(route) = CURRENT.lock().unwrap().as_ref() {
        route.record_input_tested(turn, instance);
    }
}

#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
pub(crate) fn is_input_tested(turn: &str, instance: &str) -> Option<bool> {
    CURRENT
        .lock()
        .unwrap()
        .as_ref()?
        .input_tested(turn, instance)
}

// The admitted manifest includes the digest of the entire payload. Pin its
// exact bytes too, since the payload digest excludes manifest.json itself.
fn fingerprint(src: &Path) -> Result<String, String> {
    Ok(hash(
        &fs::read(src.join("manifest.json")).map_err(|e| e.to_string())?,
    ))
}

#[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
fn verify(src: &Path, app_id: &str, key: &str) -> Result<Value, String> {
    let summary = crate::host_tools::studio_bundles::check_creator_dir(src)?;
    let raw = fs::read(src.join("manifest.json")).map_err(|e| e.to_string())?;
    let manifest: Value = serde_json::from_slice(&raw).map_err(|e| e.to_string())?;
    if hash(&raw) != key
        || summary["app_id"] != app_id
        || summary["digest"] != manifest["integrity"]["bundle_blake3"]
    {
        return Err("Saved preview changed. Build a new preview.".into());
    }
    Ok(summary)
}

#[cfg(not(all(unix, any(feature = "app-hub", native_mobile))))]
fn verify(_: &Path, _: &str, _: &str) -> Result<Value, String> {
    Err("Generated previews are unavailable on this platform.".into())
}

pub(super) fn checked_source(root: &Path, p: &StudioProject) -> Result<PathBuf, String> {
    if pending_generated(p).is_some() {
        return Err("Apply or discard the preview in Build first.".into());
    }
    let src = source_dir(root, p);
    if let Some(key) = &p.generated {
        verify(&src, &p.app_id, key)?;
    }
    Ok(src)
}

const STALE: &str = "This preview no longer matches your project. Return to Build.";

fn candidate_dir(root: &Path, p: &StudioProject, token: &str) -> Result<PathBuf, String> {
    let req = p.request.as_ref().ok_or(STALE)?;
    let dir = project_dir(root, &p.id);
    let key = fs::read_to_string(marker(&dir, req)).map_err(|_| STALE)?;
    if !matches(p, req)
        || !matches(&on_disk(&dir)?, req)
        || !valid_key(&key)
        || token != format!("{}:{key}", req.id)
        || pending_generated(p).as_deref() != Some(token)
    {
        return Err(STALE.into());
    }
    Ok(dir.join("generated").join(key))
}

fn require_idle() -> Result<(), String> {
    if crate::system_chat::is_turn_active() {
        return Err("Wait for Assistant to finish before changing the preview.".into());
    }
    Ok(())
}

fn open(src: &Path, id: &str) -> Result<String, String> {
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    return crate::host_tools::studio_bundles::open_project_preview(src, id);
    #[cfg(not(all(unix, any(feature = "app-hub", native_mobile))))]
    {
        let _ = (src, id);
        Err("Generated previews are unavailable on this platform.".into())
    }
}

pub fn review_generated(p: &StudioProject, token: &str) -> Result<String, String> {
    require_idle()?;
    flush_pending_writes();
    let src = candidate_dir(&projects_root(), p, token)?;
    verify(&src, &p.app_id, token.split_once(':').ok_or(STALE)?.1)?;
    let instance = open(&src, &p.app_id)?;
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    if let Some(req) = &p.request {
        crate::studio::apps::bind_review(&instance, &p.app_id, &req.id);
    }
    Ok(instance)
}

pub fn open_generated(p: &StudioProject) -> Result<String, String> {
    flush_pending_writes();
    let key = p.generated.as_deref().ok_or(STALE)?;
    let src = source_dir(&projects_root(), p);
    verify(&src, &p.app_id, key)?;
    open(&src, &p.app_id)
}

fn resolve_review(p: &mut StudioProject, next: StudioProject) -> Result<String, String> {
    #[cfg(all(unix, any(feature = "app-hub", native_mobile)))]
    if let Some(req) = &p.request {
        crate::studio::apps::close_reviews(&p.app_id, &req.id);
    }
    *p = next;
    Ok(p.last_status.clone())
}

pub fn discard_generated(p: &mut StudioProject, token: &str) -> Result<String, String> {
    require_idle()?;
    flush_pending_writes();
    let root = projects_root();
    candidate_dir(&root, p, token)?;
    let mut next = p.clone();
    invalidate_request(&mut next);
    next.last_status = "Preview discarded. Saved version unchanged.".into();
    save_project_at(&root, &next)?;
    resolve_review(p, next)
}

pub fn apply_generated(p: &mut StudioProject, token: &str) -> Result<String, String> {
    require_idle()?;
    if !crate::host_tools::studio::skill::OFFERED {
        return Err("This build lacks Studio AI tools.".into());
    }
    flush_pending_writes();
    apply_at(&projects_root(), p, token)
}

fn apply_at(root: &Path, p: &mut StudioProject, token: &str) -> Result<String, String> {
    let src = candidate_dir(root, p, token)?;
    let key = token.split_once(':').ok_or(STALE)?.1;
    let summary = verify(&src, &p.app_id, key)?;
    save_snapshot_at(root, p)?;
    let mut next = p.clone();
    invalidate_request(&mut next);
    next.generated = Some(key.to_string());
    next.ux_score = None;
    next.version = p.version.checked_add(1).ok_or("Version limit reached")?;
    next.subtitle = "Offline app built in Studio".into();
    next.title = summary["name"].as_str().ok_or("Missing app name")?.into();
    next.semver = summary["version"]
        .as_str()
        .ok_or("Missing app version")?
        .into();
    next.stage = ProjectStage::Develop;
    next.share_path = None;
    next.submission_path = None;
    next.installed = false;
    next.published_to_hub = false;
    next.updated_at = now_secs();
    next.last_status = format!("Saved generated app as v{}", next.version);

    // Apply closes this turn. Only a new, adjacent user message can
    // propose a further revision in the same Assistant conversation.
    let mut current = CURRENT.lock().unwrap();
    let route = current.as_mut().filter(|r| matches(p, &r.request));
    if route.is_some() {
        next.request = Some(Request {
            id: crate::system_chat::session::new_turn_id(),
            draft: draft(&next),
            ready: Default::default(),
        });
    }
    save_project_at(root, &next)?;
    if let (Some(r), Some(request)) = (route, &next.request) {
        r.request = request.clone();
        r.applied = true;
    }
    drop(current);
    resolve_review(p, next)
}

// The v1 fields already carry the primary text files. Preserve any other
// admitted bytes (including nested artwork) without lossy UTF-8 conversion.
pub(super) fn include_files(src: &Path, pack: &mut Value) -> Result<(), String> {
    use base64::Engine;
    for (name, bytes) in files(src)? {
        if !matches!(
            name.as_str(),
            "manifest.json" | "main.splash" | "listing.json"
        ) {
            pack["files_base64"][name] =
                json!(base64::engine::general_purpose::STANDARD.encode(bytes));
        }
    }
    Ok(())
}

// Only called on a private snapshot after bounded Studio admission.
fn files(src: &Path) -> Result<Files, String> {
    let mut files = Files::new();
    let mut dirs = vec![PathBuf::new()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(src.join(&dir)).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = dir.join(entry.file_name());
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() {
                dirs.push(path);
            } else if kind.is_file() {
                let name = path.to_str().ok_or("Invalid bundle file name")?;
                files.insert(
                    name.to_owned(),
                    fs::read(entry.path()).map_err(|e| e.to_string())?,
                );
            } else {
                return Err("Unsupported bundle entry".into());
            }
        }
    }
    Ok(files)
}
