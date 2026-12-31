//! Headless App Studio authoring evaluation suite (`tools/studio-eval/`).
//!
//! Runs a bundle the way the preview does, without a GPU, a network or a
//! model: bundle admission and lints, the VM check under the bundle's own
//! limits, a headless draw with the layout checks after every step, scripted
//! taps and text entry, runtime handler errors, storage written and read back
//! by a second run, and storage that is corrupt, empty or of the wrong type.
//!
//! What it does not do is keep time. A timeout the app starts fires once
//! after the step that started it, whatever its delay; an interval fires
//! only on a `tick` step. Contrast needs a rendered frame and is checked on
//! a fixture, not on the cases.
use super::*;
use makepad_widgets::makepad_platform::makepad_script_std::handle_script_tasks;
use serde::Deserialize;
use std::path::{Component, Path, PathBuf};

const FRAME: (f64, f64) = (390., 760.);

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct EvalSpec {
    name: String,
    #[serde(default)]
    brief: String,
    /// The app's own storage file, relative to its storage folder.
    #[serde(default)]
    storage_file: Option<String>,
    #[serde(default)]
    seed_storage: Option<String>,
    #[serde(default)]
    expected_after_load: Option<ExpectedText>,
    #[serde(default)]
    steps: Vec<EvalStep>,
    /// What a second run of the app shows from what the steps left stored.
    #[serde(default)]
    expected_after_reload: Option<ExpectedText>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpectedText {
    id: String,
    #[serde(default)]
    equals: Option<String>,
    #[serde(default)]
    contains: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum EvalStep {
    Tap {
        widget: String,
    },
    Text {
        widget: String,
        text: String,
    },
    AssertText {
        widget: String,
        #[serde(default)]
        equals: Option<String>,
        #[serde(default)]
        contains: Option<String>,
    },
    /// Fire every interval the app is running, once.
    Tick,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct NegativeCase {
    name: String,
    stage: String,
    source: String,
    #[serde(default)]
    tap_widget: Option<String>,
    #[serde(default)]
    expect_error_contains: String,
}

#[derive(Debug)]
struct CaseReport {
    name: String,
    brief: String,
    passed: bool,
    bundle_id: Option<String>,
    finding_count: usize,
    error_count: usize,
    steps_run: usize,
    reload_checked: bool,
    storage_faults_checked: usize,
    runtime_errors: Vec<String>,
    failure: Option<String>,
}

impl CaseReport {
    fn new(name: &str, brief: &str) -> Self {
        Self {
            name: name.into(),
            brief: brief.into(),
            passed: false,
            bundle_id: None,
            finding_count: 0,
            error_count: 0,
            steps_run: 0,
            reload_checked: false,
            storage_faults_checked: 0,
            runtime_errors: Vec::new(),
            failure: None,
        }
    }
    fn failed(name: &str, failure: String) -> Self {
        Self {
            failure: Some(failure),
            ..Self::new(name, "")
        }
    }
}

/// A comparison that compares nothing would pass whatever the app shows.
fn expects_something(what: &str, equals: &Option<String>, contains: &Option<String>) -> Result<(), String> {
    if equals.is_none() && contains.is_none() {
        return Err(format!("{what} needs `equals` or `contains`"));
    }
    Ok(())
}

fn compare(what: &str, actual: &str, equals: &Option<String>, contains: &Option<String>) -> Result<(), String> {
    if let Some(equals) = equals {
        if actual != equals {
            return Err(format!("{what} expected {equals:?}, got {actual:?}"));
        }
    }
    if let Some(part) = contains {
        if !actual.contains(part.as_str()) {
            return Err(format!("{what} expected substring {part:?}, got {actual:?}"));
        }
    }
    Ok(())
}

impl ExpectedText {
    fn check(&self, when: &str, snapshot: &Value) -> Result<(), String> {
        let actual = widget_text(snapshot, &self.id)?;
        compare(&format!("{when} {}", self.id), &actual, &self.equals, &self.contains)
    }
}

impl EvalSpec {
    fn validate(&self) -> Result<(), String> {
        if let Some(file) = &self.storage_file {
            // The file is joined to the app's storage folder: it names a
            // place inside it and nothing else.
            let plain = !file.is_empty()
                && Path::new(file)
                    .components()
                    .all(|part| matches!(part, Component::Normal(_)));
            if !plain {
                return Err(format!("storage_file {file:?} must be a relative path inside the app's storage"));
            }
        } else if self.seed_storage.is_some() || self.expected_after_reload.is_some() {
            return Err("seed_storage and expected_after_reload need storage_file".into());
        }
        for (what, expected) in [
            ("expected_after_load", &self.expected_after_load),
            ("expected_after_reload", &self.expected_after_reload),
        ] {
            if let Some(expected) = expected {
                expects_something(what, &expected.equals, &expected.contains)?;
            }
        }
        for (index, step) in self.steps.iter().enumerate() {
            if let EvalStep::AssertText { equals, contains, .. } = step {
                expects_something(&format!("step {index}: assert_text"), equals, contains)?;
            }
        }
        // Steps that change what is stored prove nothing about storage until
        // a second run reads it back.
        if self.storage_file.is_some() && !self.steps.is_empty() && self.expected_after_reload.is_none() {
            return Err("a case with storage_file and steps needs expected_after_reload".into());
        }
        Ok(())
    }
}

/// A bundle's `eval.json`: `None` when it has none, an error when it has one
/// that cannot be used.
fn load_spec(dir: &Path) -> Result<Option<EvalSpec>, String> {
    let path = dir.join("eval.json");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("eval.json could not be read: {e}")),
    };
    let spec: EvalSpec = serde_json::from_str(&text).map_err(|e| format!("eval.json is not a valid case: {e}"))?;
    spec.validate().map_err(|e| format!("eval.json is not a valid case: {e}"))?;
    Ok(Some(spec))
}

fn eval_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tools/studio-eval")
}

/// A scratch folder removed when the evaluation is done with it, on every
/// way out.
struct Scratch(PathBuf);

impl Scratch {
    fn new(purpose: &str) -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!("octo-studio-eval-{purpose}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).map_err(|e| format!("scratch folder: {e}"))?;
        Ok(Self(dir))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The limits of a bundle that declares no storage, for sources that come
/// without a manifest.
fn limits_without_storage() -> IsolateLimits {
    IsolateLimits {
        storage_quota: 0,
        instruction_budget: 5_000_000,
        memory_bytes: 16 * 1024 * 1024,
    }
}

struct Mounted {
    cx: Cx,
    window: WindowId,
    root: WidgetRef,
}

impl Mounted {
    /// Seat `source` as the preview seats an app, under `limits`, and draw
    /// its first frame.
    fn new(source: &str, jail: &Path, limits: IsolateLimits) -> Self {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        let root = cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
            super::script_mod(vm);
            let value = script_eval!(vm, { use mod.widgets.* StudioApp{} });
            WidgetRef::script_from_value(vm, value)
        });
        let window = WindowHandle::new(&mut cx).window_id();
        cx.windows[window].is_created = true;
        cx.windows[window].window_geom.inner_size = dvec2(FRAME.0, FRAME.1);
        cx.windows[window].window_geom.dpi_factor = 1.0;

        crate::glance_card::ensure_vocabulary(&mut cx);
        let card = root.splash(&mut cx, ids!(card));
        seat_contained(&mut cx, &card, "studio/eval/main.splash", jail, limits);
        card.set_text(&mut cx, source);
        // The card keeps no errors from evaluating its body; the VM check
        // before the mount reports those. From here on every handler,
        // timer and render callback is captured.
        root.borrow::<StudioApp>()
            .expect("a StudioApp")
            .enable_runtime_error_capture(&mut cx);
        let mut mounted = Self { cx, window, root };
        mounted.draw();
        mounted
    }

    /// Draw a whole frame. The app's view is cached, and a draw that does
    /// not ask for everything hands back the first frame's geometry.
    fn draw(&mut self) {
        let cx = &mut self.cx;
        let pass = DrawPass::new(cx);
        pass.set_size(cx, dvec2(FRAME.0, FRAME.1));
        let mut list = DrawList2d::new(cx);
        let event = DrawEvent {
            redraw_all: true,
            ..DrawEvent::default()
        };
        let mut draw = CxDraw::new(cx, &event);
        let mut cx = Cx2d::new(&mut draw);
        cx.begin_pass(&pass, Some(1.));
        list.begin_always(&mut cx);
        cx.begin_root_turtle(dvec2(FRAME.0, FRAME.1), Layout::flow_overlay());
        let mark = cx.unwind_mark();
        self.root
            .draw_walk_all(&mut cx, &mut Scope::empty(), Walk::fixed(FRAME.0, FRAME.1));
        assert!(cx.unwind_mark().is_balanced_with(&mark));
        cx.end_pass_sized_turtle();
        list.end(&mut cx);
        cx.end_pass(&pass);
    }

    fn root_children(&self) -> usize {
        let mut children = 0;
        if let Some(card) = self.root.splash(&self.cx, ids!(card)).borrow() {
            card.children(&mut |_, _| children += 1);
        }
        children
    }

    /// Fire the app's timers of one kind, once each, in the order they were
    /// started. A timer an earlier callback stopped does not fire, and one a
    /// callback starts waits for the next call.
    fn fire_timers(&mut self, intervals: bool) {
        let cx = &mut self.cx;
        let started: Vec<u64> = cx
            .script_data
            .timers
            .timers
            .iter()
            .filter(|timer| timer.repeat == intervals)
            .map(|timer| timer.timer.0)
            .collect();
        let hooks = cx.script_data.timers.dispatch_hooks.clone();
        for id in started {
            let timers = &mut cx.script_data.timers.timers;
            let Some(at) = timers.iter().position(|timer| timer.timer.0 == id) else {
                continue;
            };
            let timer = if intervals { timers[at].clone() } else { timers.remove(at) };
            let _ = hooks.iter().any(|hook| hook(cx, &timer, ScriptValue::NIL));
        }
        handle_script_tasks(cx);
    }

    /// Let what the last action started finish, then draw.
    fn settle(&mut self) {
        handle_script_tasks(&mut self.cx);
        self.fire_timers(false);
        self.draw();
    }

    fn runtime_errors(&mut self) -> Vec<String> {
        self.root
            .borrow_mut::<StudioApp>()
            .expect("a StudioApp")
            .drain_runtime_errors(&mut self.cx)
    }

    fn snapshot(&mut self) -> Value {
        self.root
            .borrow::<StudioApp>()
            .expect("a StudioApp")
            .instrument(&mut self.cx)
    }

    /// The snapshot of an app that has content, raised no error and passes
    /// the layout checks.
    fn sound_snapshot(&mut self, when: &str) -> Result<Value, String> {
        if self.root_children() == 0 {
            return Err(format!("{when}: the app produced no root content"));
        }
        let errors = self.runtime_errors();
        if !errors.is_empty() {
            return Err(format!("{when}: runtime errors: {}", errors.join(" | ")));
        }
        let snapshot = self.snapshot();
        if snapshot["checks"]["pass"] != true {
            return Err(format!("{when}: layout failed: {}", snapshot["checks"]["findings"]));
        }
        Ok(snapshot)
    }

    fn tap(&mut self, widget: &str) -> Result<(), String> {
        let abs = self
            .root
            .borrow::<StudioApp>()
            .ok_or("missing StudioApp")?
            .target(&mut self.cx, widget)?;
        {
            let mut app = self.root.borrow_mut::<StudioApp>().ok_or("missing StudioApp")?;
            for (time, state) in [(0.0, TouchState::Start), (0.03, TouchState::Stop)] {
                app.dispatch(
                    &mut self.cx,
                    &Event::TouchUpdate(TouchUpdateEvent {
                        time,
                        window_id: self.window,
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
        self.settle();
        Ok(())
    }

    fn enter_text(&mut self, widget: &str, text: &str) -> Result<(), String> {
        let entered = self
            .root
            .borrow_mut::<StudioApp>()
            .ok_or("missing StudioApp")?
            .enter_text(&mut self.cx, widget, text);
        self.settle();
        entered
    }

    fn run(&mut self, index: usize, step: &EvalStep) -> Result<(), String> {
        match step {
            EvalStep::Tap { widget } => self.tap(widget),
            EvalStep::Text { widget, text } => self.enter_text(widget, text),
            EvalStep::Tick => {
                self.fire_timers(true);
                self.settle();
                Ok(())
            }
            EvalStep::AssertText { widget, equals, contains } => {
                let snapshot = self.snapshot();
                if snapshot["checks"]["pass"] != true {
                    return Err(format!("layout failed: {}", snapshot["checks"]["findings"]));
                }
                compare(widget, &widget_text(&snapshot, widget)?, equals, contains)
            }
        }
        .map_err(|e| format!("step {index}: {e}"))
    }
}

fn widget_text(snap: &Value, id: &str) -> Result<String, String> {
    snap["widgets"]
        .as_array()
        .and_then(|rows| {
            rows.iter()
                .find(|w| w["id"] == id || w["selector"] == id)
                .and_then(|w| w["text"].as_str().or_else(|| w["value"].as_str()))
                .map(str::to_string)
        })
        .ok_or_else(|| format!("widget '{id}' not found in snapshot"))
}

/// Admit and lint a copy of the bundle, so admission cannot change the
/// fixture, and return its id and the limits its preview runs under.
fn admit(dir: &Path) -> Result<(String, IsolateLimits), String> {
    let stage = Scratch::new("stage")?;
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        if entry.file_name() == "eval.json" || !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        std::fs::copy(entry.path(), stage.0.join(entry.file_name())).map_err(|e| e.to_string())?;
    }
    crate::host_tools::studio_bundles::check_authored_bundle(&stage.0)
}

fn evaluate_bundle(dir: &Path, spec: Option<&EvalSpec>) -> CaseReport {
    let name = spec.map(|s| s.name.clone()).unwrap_or_else(|| {
        dir.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("bundle")
            .to_string()
    });
    let mut report = CaseReport::new(&name, spec.map_or("", |s| s.brief.as_str()));
    match evaluate(dir, spec, &mut report) {
        Ok(()) => report.passed = true,
        Err(failure) => report.failure = Some(failure),
    }
    report
}

fn evaluate(dir: &Path, spec: Option<&EvalSpec>, report: &mut CaseReport) -> Result<(), String> {
    // 1. Admission and lints.
    let (bundle_id, limits) = admit(dir).map_err(|e| format!("bundle_check failed: {e}"))?;
    report.bundle_id = Some(bundle_id);
    let source =
        std::fs::read_to_string(dir.join("main.splash")).map_err(|e| format!("read main.splash failed: {e}"))?;

    // 2. The VM check `studio.bundle_check` runs, under the bundle's limits.
    {
        let mut cx = Cx::new(Box::new(|_, _| {}));
        cx.with_vm(|vm| makepad_widgets::script_mod(vm));
        crate::glance_card::ensure_vocabulary(&mut cx);
        validate_source(&mut cx, &source, limits).map_err(|e| format!("VM check failed: {e:?}"))?;
    }

    // 3. First run: stored state restored, then the scripted steps.
    let storage_file = spec.and_then(|s| s.storage_file.as_deref());
    let jail = Scratch::new("jail")?;
    if let (Some(file), Some(seed)) = (storage_file, spec.and_then(|s| s.seed_storage.as_deref())) {
        let path = jail.0.join(file);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("seed storage failed: {e}"))?;
        }
        std::fs::write(path, seed).map_err(|e| format!("seed storage failed: {e}"))?;
    }
    let mut app = Mounted::new(&source, &jail.0, limits);
    app.settle();
    let snapshot = app.sound_snapshot("after load")?;
    let findings = snapshot["checks"]["findings"].as_array().cloned().unwrap_or_default();
    report.finding_count = findings.len();
    report.error_count = findings.iter().filter(|f| f["severity"] == "error").count();
    if let Some(expected) = spec.and_then(|s| s.expected_after_load.as_ref()) {
        expected.check("after load", &snapshot)?;
    }
    for (index, step) in spec.map_or(&[][..], |s| &s.steps).iter().enumerate() {
        let outcome = app.run(index, step);
        report.runtime_errors.extend(app.runtime_errors());
        outcome?;
        report.steps_run += 1;
    }
    if !report.runtime_errors.is_empty() {
        return Err(format!("runtime handler errors: {}", report.runtime_errors.join(" | ")));
    }
    app.sound_snapshot("after the steps")?;
    drop(app);

    // 4. Second run on what the first left stored.
    if let Some(expected) = spec.and_then(|s| s.expected_after_reload.as_ref()) {
        let mut app = Mounted::new(&source, &jail.0, limits);
        app.settle();
        expected.check("after reload", &app.sound_snapshot("after reload")?)?;
        report.reload_checked = true;
    }

    // 5. Storage that is corrupt, empty or of the wrong type.
    if let Some(file) = storage_file {
        for (fault, payload) in [("corrupt_json", "{truncated"), ("empty_file", ""), ("wrong_type", "12345")] {
            let jail = Scratch::new("fault")?;
            let path = jail.0.join(file);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("storage fault '{fault}': {e}"))?;
            }
            std::fs::write(path, payload).map_err(|e| format!("storage fault '{fault}': {e}"))?;
            let mut app = Mounted::new(&source, &jail.0, limits);
            app.settle();
            app.sound_snapshot(&format!("storage fault '{fault}'"))?;
            report.storage_faults_checked += 1;
        }
    }
    Ok(())
}

#[test]
fn canonical_studio_eval_cases_pass_vm_layout_interaction_and_storage_faults() {
    let cases_dir = eval_root().join("cases");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(&cases_dir)
        .expect("tools/studio-eval/cases must exist")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    assert!(dirs.len() >= 5, "expected at least 5 canonical eval cases");

    let mut reports = Vec::new();
    for dir in &dirs {
        let spec = load_spec(dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .unwrap_or_else(|| panic!("{}: missing eval.json", dir.display()));
        reports.push(evaluate_bundle(dir, Some(&spec)));
    }

    if let Ok(extra) = std::env::var("STUDIO_EVAL_BUNDLE_DIR") {
        let extra_path = PathBuf::from(&extra);
        reports.push(match load_spec(&extra_path) {
            Ok(spec) => evaluate_bundle(&extra_path, spec.as_ref()),
            // A case file that cannot be used is a failed case, not a
            // bundle with no steps.
            Err(e) => CaseReport::failed(
                extra_path.file_name().and_then(|n| n.to_str()).unwrap_or("bundle"),
                e,
            ),
        });
    }

    if let Ok(json_out) = std::env::var("STUDIO_EVAL_JSON_OUT") {
        let summary: Vec<Value> = reports
            .iter()
            .map(|r| {
                json!({
                    "name": r.name,
                    "brief": r.brief,
                    "passed": r.passed,
                    "bundle_id": r.bundle_id,
                    "finding_count": r.finding_count,
                    "error_count": r.error_count,
                    "steps_run": r.steps_run,
                    "reload_checked": r.reload_checked,
                    "storage_faults_checked": r.storage_faults_checked,
                    "runtime_errors": r.runtime_errors,
                    "failure": r.failure,
                })
            })
            .collect();
        std::fs::write(
            &json_out,
            serde_json::to_string_pretty(&json!({"cases": summary})).unwrap(),
        )
        .expect("write STUDIO_EVAL_JSON_OUT");
    }

    for r in &reports {
        println!(
            "[studio-eval] {:18} pass={:<5} id={} findings={} errors={} steps={} reload={} faults={}",
            r.name,
            r.passed,
            r.bundle_id.as_deref().unwrap_or("-"),
            r.finding_count,
            r.error_count,
            r.steps_run,
            r.reload_checked,
            r.storage_faults_checked,
        );
        assert!(
            r.passed,
            "studio-eval case '{}' failed: {:?}",
            r.name, r.failure
        );
    }
    // Every canonical case stores something, and each must prove it.
    for r in reports.iter().take(dirs.len()) {
        assert!(r.reload_checked && r.storage_faults_checked == 3, "{r:?}");
    }
}

#[test]
fn studio_eval_negative_traps_and_contrast_gate_catch_defects() {
    let raw = std::fs::read_to_string(eval_root().join("negative_cases.json"))
        .expect("tools/studio-eval/negative_cases.json must exist");
    let cases: Vec<NegativeCase> = serde_json::from_str(&raw).expect("invalid negative_cases.json");
    assert!(cases.len() >= 4);

    for case in cases {
        // A trap that names nothing would be sprung by any failure at all.
        assert!(
            !case.expect_error_contains.is_empty(),
            "negative case '{}' must say which error it expects",
            case.name
        );
        let expected = case.expect_error_contains.to_lowercase();
        match case.stage.as_str() {
            "lint" => {
                let err = crate::host_tools::studio_bundles::check_authored_source(&case.source)
                    .expect_err(&format!("negative case '{}' unexpectedly passed lint", case.name));
                assert!(
                    err.to_lowercase().contains(&expected),
                    "negative case '{}' error mismatch: {err}",
                    case.name
                );
            }
            "vm" => {
                let mut cx = Cx::new(Box::new(|_, _| {}));
                cx.with_vm(|vm| makepad_widgets::script_mod(vm));
                crate::glance_card::ensure_vocabulary(&mut cx);
                match validate_source(&mut cx, &case.source, limits_without_storage()) {
                    Err(CheckError::Source(err)) => assert!(
                        err.to_lowercase().contains(&expected),
                        "negative case '{}' error mismatch: {err}",
                        case.name
                    ),
                    other => panic!("negative case '{}' expected a source error, got {other:?}", case.name),
                }
            }
            "runtime" => {
                let jail = Scratch::new("negative").unwrap();
                let mut app = Mounted::new(&case.source, &jail.0, limits_without_storage());
                let widget = case.tap_widget.as_deref().expect("tap_widget required");
                app.tap(widget).expect("tap negative widget");
                let errors = app.runtime_errors();
                assert!(
                    errors.join(" | ").to_lowercase().contains(&expected),
                    "negative case '{}' expected a runtime error containing {:?}, got {:?}",
                    case.name,
                    case.expect_error_contains,
                    errors
                );
            }
            other => panic!("unknown negative stage '{other}'"),
        }
    }

    // Verify contrast gate flags pale-on-cream and passes high-contrast dark-on-cream.
    let geometry = |ink: &str| {
        json!({"widgets":[
            {"i":0,"parent":-1,"kind":"Splash","x":0,"y":0,"w":100,"h":80},
            {"i":1,"parent":0,"kind":"View","bg":"#fffffdf9"},
            {"i":2,"parent":1,"kind":"Label","id":"title","text":"Expense",
             "x":20,"y":20,"w":60,"h":20,"cw":60,"ch":20,"fg":ink}
        ]})
    };
    let frame = |ink: [u8; 3]| {
        let mut pixels = [255u8, 253, 249, 255].repeat(200 * 160);
        for y in 40..80 {
            for x in 40..160 {
                if (x / 7) % 4 == 0 {
                    let o = (y * 200 + x) * 4;
                    pixels[o..o + 3].copy_from_slice(&ink);
                }
            }
        }
        pixels
    };
    let status = |ink: &str, rgb: [u8; 3]| {
        let geometry = geometry(ink);
        let mut snapshot = json!({"checks": check_geometry(&geometry), "geometry": geometry});
        contrast::inspect(&mut snapshot, 200, 160, &frame(rgb));
        snapshot["checks"]["label_contrast"]["status"].clone()
    };
    assert_eq!(status("#fff7fbff", [247, 251, 255]), "low_contrast");
    assert_eq!(status("#ff08111f", [8, 17, 31]), "no_low_contrast_found");
}

fn case_with(dir: &Path, edit: impl FnOnce(&mut Value, &mut String)) -> Scratch {
    let copy = Scratch::new("case").unwrap();
    let mut manifest: Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap()).unwrap();
    let mut source = std::fs::read_to_string(dir.join("main.splash")).unwrap();
    edit(&mut manifest, &mut source);
    std::fs::write(copy.0.join("manifest.json"), manifest.to_string()).unwrap();
    std::fs::write(copy.0.join("main.splash"), source).unwrap();
    copy
}

#[test]
fn a_case_file_that_checks_nothing_is_refused() {
    let spec = |extra: &str| {
        let text = format!(r#"{{"name":"n","storage_file":"state.json","steps":[{{"action":"tap","widget":"a"}}]{extra}}}"#);
        serde_json::from_str::<EvalSpec>(&text)
            .map_err(|e| e.to_string())
            .and_then(|spec| spec.validate())
    };
    let reload = r#","expected_after_reload":{"id":"total","equals":"1"}"#;
    assert_eq!(spec(reload), Ok(()));
    // Storage nobody reads back.
    assert!(spec("").unwrap_err().contains("expected_after_reload"));
    // A comparison with nothing to compare.
    assert!(spec(r#","expected_after_reload":{"id":"total"}"#).unwrap_err().contains("equals"));
    // A misspelt key is an error, not an ignored one.
    assert!(spec(&format!(r#"{reload},"expected_after_laod":{{"id":"total","equals":"1"}}"#)).is_err());
    let step = |step: &str| {
        serde_json::from_str::<EvalSpec>(&format!(r#"{{"name":"n","steps":[{step}]}}"#))
            .map_err(|e| e.to_string())
            .and_then(|spec| spec.validate())
    };
    assert_eq!(step(r#"{"action":"assert_text","widget":"a","contains":"1"}"#), Ok(()));
    assert_eq!(step(r#"{"action":"tick"}"#), Ok(()));
    assert!(step(r#"{"action":"assert_text","widget":"a"}"#).unwrap_err().contains("equals"));
    assert!(step(r#"{"action":"assert_text","widget":"a","equal":"1"}"#).is_err());
    assert!(step(r#"{"action":"text","widget":"a"}"#).is_err());
    assert!(step(r#"{"action":"swipe","widget":"a"}"#).is_err());
    // The storage file stays inside the app's storage.
    for outside in ["../state.json", "/tmp/state.json", "a/../../state.json", ""] {
        let text = format!(r#"{{"name":"n","storage_file":{}}}"#, json!(outside));
        let refused = serde_json::from_str::<EvalSpec>(&text).unwrap().validate();
        assert!(refused.is_err(), "{outside:?} was accepted");
    }
    let nested = serde_json::from_str::<EvalSpec>(r#"{"name":"n","storage_file":"data/state.json"}"#).unwrap();
    assert_eq!(nested.validate(), Ok(()));

    // A case file that cannot be parsed fails the bundle it belongs to.
    let dir = Scratch::new("spec").unwrap();
    assert!(matches!(load_spec(&dir.0), Ok(None)));
    std::fs::write(dir.0.join("eval.json"), "{not json").unwrap();
    assert!(load_spec(&dir.0).unwrap_err().contains("eval.json is not a valid case"));
}

#[test]
fn the_harness_catches_what_a_case_claims() {
    let counter = eval_root().join("cases/counter");
    let spec = load_spec(&counter).unwrap().unwrap();
    assert!(evaluate_bundle(&counter, Some(&spec)).passed);

    // A bundle that does not declare storage runs with no quota, as its
    // preview does: its first write fails.
    let undeclared = case_with(&counter, |manifest, _| manifest["capabilities"] = json!([]));
    let report = evaluate_bundle(&undeclared.0, Some(&spec));
    assert!(!report.passed, "{report:?}");
    assert!(
        report.runtime_errors.iter().any(|e| e.contains("write failed")),
        "{report:?}"
    );

    // An app that never writes shows the seeded value again on reload.
    let forgetful = case_with(&counter, |_, source| {
        let write = r#"fs.write("state.json", {count: count}.to_json())"#;
        assert!(source.contains(write));
        *source = source.replace(write, "let unsaved = {count: count}.to_json()");
    });
    let report = evaluate_bundle(&forgetful.0, Some(&spec));
    assert_eq!(
        report.failure.as_deref(),
        Some(r#"after reload total expected "0", got "7""#),
        "{report:?}"
    );
}

#[test]
fn layout_is_checked_on_the_frame_a_step_leaves_and_timers_fire_by_kind() {
    let jail = Scratch::new("jail").unwrap();
    let source = r#"
let rows = 0
let lost = 0
let ticks = 0
let late = 0
fn add(){
    rows = rows + 1
    ui.list.render()
}
fn lose(){
    lost = 1
    ui.lost_list.render()
}
fn tick(){
    ticks = ticks + 1
    ui.ticks_lbl.set_text("" + ticks)
}
fn later(){
    late = late + 1
    ui.late_lbl.set_text("" + late)
}
SolidView{width: Fill height: Fill flow: Down padding: 16 spacing: 12 draw_bg.color: #xffffff
    add_btn := ButtonFlat{width: 120 height: 48 text: "Add" on_click: || add()}
    lose_btn := ButtonFlat{width: 120 height: 48 text: "Lose" on_click: || lose()}
    arm_btn := ButtonFlat{width: 120 height: 48 text: "Arm" on_click: || start_timeout(30.0, || later())}
    ticks_lbl := Label{text: "0" draw_text.color: #x111111}
    late_lbl := Label{text: "0" draw_text.color: #x111111}
    list := View{width: Fill height: Fit flow: Down spacing: 8
        on_render: || {
            for i in 0..rows {
                Label{text: "row" draw_text.color: #x111111}
            }
        }
    }
    lost_list := View{width: Fill height: Fit flow: Down
        on_render: || {
            for i in 0..lost {
                Label{width: 0 text: "lost" draw_text.color: #x111111}
            }
        }
    }
}
start_interval(1.0, || tick())
"#;
    let mut app = Mounted::new(source, &jail.0, limits_without_storage());
    app.settle();
    let text = |app: &mut Mounted, id: &str| widget_text(&app.snapshot(), id).unwrap();
    let drawn_labels = |app: &mut Mounted| {
        app.snapshot()["geometry"]["widgets"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|node| node["kind"] == "Label")
            .count()
    };
    assert_eq!(app.snapshot()["checks"]["pass"], true, "{}", app.snapshot()["checks"]);
    // Settling does not run an interval; only a tick does, once.
    assert_eq!(text(&mut app, "ticks_lbl"), "0");
    app.run(0, &EvalStep::Tick).unwrap();
    app.run(1, &EvalStep::Tick).unwrap();
    assert_eq!(text(&mut app, "ticks_lbl"), "2");
    // A timeout fires once after the step that started it, and not again.
    app.tap("arm_btn").unwrap();
    assert_eq!(text(&mut app, "late_lbl"), "1");
    app.settle();
    assert_eq!(text(&mut app, "late_lbl"), "1");
    // The geometry is the frame the tap left, not the first one.
    let before = drawn_labels(&mut app);
    app.tap("add_btn").unwrap();
    assert_eq!(drawn_labels(&mut app), before + 1);
    assert_eq!(app.snapshot()["checks"]["pass"], true);
    // So a step that breaks the layout is caught.
    app.tap("lose_btn").unwrap();
    let checks = app.snapshot()["checks"].clone();
    assert_eq!(checks["pass"], false, "{checks}");
    assert!(checks["findings"].as_array().unwrap().iter().any(|f| f["code"] == "zero_size_widget"));
    assert!(app.runtime_errors().is_empty());
}
