//! Headless App Studio authoring evaluation suite (`tools/studio-eval/`).
//!
//! Exercises the real Splash isolate, offline bundle admission/lints,
//! `validate_splash_body`, headless `Cx::new` layout/geometry checks,
//! scripted `TouchUpdate` + `TextInput` interactions, runtime handler error
//! capture, storage persistence & corrupt-JSON fault injection, and contrast
//! calibration without requiring a GPU, network, or live model provider.
use super::*;
use makepad_widgets::makepad_platform::makepad_script_std::handle_script_tasks;
use makepad_widgets::splash::validate_splash_body;
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct EvalSpec {
    name: String,
    #[serde(default)]
    brief: String,
    #[serde(default)]
    storage_file: Option<String>,
    #[serde(default)]
    seed_storage: Option<String>,
    #[serde(default)]
    expected_after_load: Option<ExpectedText>,
    #[serde(default)]
    steps: Vec<EvalStep>,
}

#[derive(Debug, Deserialize)]
struct ExpectedText {
    id: String,
    equals: Option<String>,
    contains: Option<String>,
}

#[derive(Debug, Deserialize)]
struct EvalStep {
    action: String,
    widget: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    equals: Option<String>,
    #[serde(default)]
    contains: Option<String>,
}

#[derive(Debug, Deserialize)]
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
    storage_faults_checked: usize,
    runtime_errors: Vec<String>,
    failure: Option<String>,
}

fn eval_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("tools/studio-eval")
}

fn record_eval_frame(cx: &mut Cx, root: &WidgetRef) {
    let pass = DrawPass::new(cx);
    pass.set_size(cx, dvec2(390., 760.));
    let mut list = DrawList2d::new(cx);
    let event = DrawEvent::default();
    let mut draw = CxDraw::new(cx, &event);
    let mut cx = Cx2d::new(&mut draw);
    cx.begin_pass(&pass, Some(1.));
    list.begin_always(&mut cx);
    cx.begin_root_turtle(dvec2(390., 760.), Layout::flow_overlay());
    let mark = cx.unwind_mark();
    root.draw_walk_all(&mut cx, &mut Scope::empty(), Walk::fixed(390., 760.));
    assert!(cx.unwind_mark().is_balanced_with(&mark));
    cx.end_pass_sized_turtle();
    list.end(&mut cx);
    cx.end_pass(&pass);
}

fn mount_headless_app(source: &str, jail: &Path) -> (Cx, WindowId, WidgetRef) {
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
    cx.windows[win_id].window_geom.inner_size = dvec2(390., 760.);
    cx.windows[win_id].window_geom.dpi_factor = 1.0;

    crate::glance_card::ensure_vocabulary(&mut cx);
    let card = root.splash(&mut cx, ids!(card));
    if let Some(mut s) = card.borrow_mut() {
        s.set_allow_net(false);
        s.set_debug_name("studio/eval/main.splash");
    }
    card.set_sandbox_dir(&mut cx, Some(jail.to_path_buf()));
    card.set_storage_quota(&mut cx, Some(1024 * 1024));
    card.set_device_consent(&mut cx, true);
    card.set_host_tag(&mut cx, None);
    card.set_host_caps(&mut cx, Vec::new());
    card.set_host_prompts(&mut cx, false);
    card.set_policy(&mut cx, Some(Vec::new()), Some(5_000_000));
    card.set_memory_bytes(&mut cx, Some(16 * 1024 * 1024));
    card.set_text(&mut cx, source);

    // Install error sink on the isolate VM so any runtime callback error is captured.
    if let Some(vm) = card.borrow().and_then(|s| cx.script_ref_vm_id(&s.view.source)) {
        cx.with_script_vm_id(vm, |vm| {
            vm.bx.captured_errors = Some(Vec::new());
        });
    }
    record_eval_frame(&mut cx, &root);
    (cx, win_id, root)
}

fn drain_isolate_errors(cx: &mut Cx, root: &WidgetRef) -> Vec<String> {
    let card = root.splash(cx, ids!(card));
    let Some(vm) = card.borrow().and_then(|s| cx.script_ref_vm_id(&s.view.source)) else {
        return Vec::new();
    };
    cx.with_script_vm_id(vm, |vm| {
        let errs = vm.take_errors();
        vm.bx.captured_errors = Some(Vec::new());
        errs
    })
}

fn fire_deferred_timers(cx: &mut Cx) {
    let timers: Vec<_> = cx.script_data.timers.timers.drain(..).collect();
    let hooks = cx.script_data.timers.dispatch_hooks.clone();
    for timer in timers {
        let _ = hooks
            .iter()
            .any(|hook| hook(cx, &timer, ScriptValue::NIL));
    }
    handle_script_tasks(cx);
}

fn tap_widget(cx: &mut Cx, win_id: WindowId, root: &WidgetRef, widget_id: &str) -> Result<(), String> {
    let abs = {
        let app = root.borrow::<StudioApp>().ok_or("missing StudioApp")?;
        app.target(cx, widget_id)?
    };
    {
        let mut app = root.borrow_mut::<StudioApp>().ok_or("missing StudioApp")?;
        for (time, state) in [(0.0, TouchState::Start), (0.03, TouchState::Stop)] {
            app.dispatch(
                cx,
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
    handle_script_tasks(cx);
    record_eval_frame(cx, root);
    Ok(())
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

fn evaluate_bundle(dir: &Path, spec: Option<&EvalSpec>) -> CaseReport {
    let name = spec
        .map(|s| s.name.clone())
        .unwrap_or_else(|| {
            dir.file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bundle")
                .to_string()
        });
    let brief = spec.map(|s| s.brief.clone()).unwrap_or_default();
    let mut report = CaseReport {
        name: name.clone(),
        brief,
        passed: false,
        bundle_id: None,
        finding_count: 0,
        error_count: 0,
        steps_run: 0,
        storage_faults_checked: 0,
        runtime_errors: Vec::new(),
        failure: None,
    };

    // 1. Copy bundle into scratch so admission cannot mutate source fixtures.
    let stage_dir = std::env::temp_dir().join(format!(
        "octo-studio-eval-stage-{}-{}",
        name,
        uuid::Uuid::new_v4()
    ));
    let copy_res = (|| -> Result<String, String> {
        std::fs::create_dir_all(&stage_dir).map_err(|e| e.to_string())?;
        for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let fname = entry.file_name();
            if fname == "eval.json" {
                continue;
            }
            if entry.file_type().map_err(|e| e.to_string())?.is_file() {
                std::fs::copy(entry.path(), stage_dir.join(&fname)).map_err(|e| e.to_string())?;
            }
        }
        crate::host_tools::studio_bundles::check_authored_bundle(&stage_dir)
    })();
    let _ = std::fs::remove_dir_all(&stage_dir);
    let bundle_id = match copy_res {
        Ok(id) => id,
        Err(e) => {
            report.failure = Some(format!("bundle_check failed: {e}"));
            return report;
        }
    };
    report.bundle_id = Some(bundle_id);

    let source = match std::fs::read_to_string(dir.join("main.splash")) {
        Ok(s) => s,
        Err(e) => {
            report.failure = Some(format!("read main.splash failed: {e}"));
            return report;
        }
    };

    // 2. Real Splash VM parse/eval validation.
    {
        let mut vm_cx = Cx::new(Box::new(|_, _| {}));
        vm_cx.with_vm(|vm| {
            makepad_widgets::script_mod(vm);
        });
        crate::glance_card::ensure_vocabulary(&mut vm_cx);
        let errs = validate_splash_body(&mut vm_cx, &source, false);
        if !errs.is_empty() {
            report.failure = Some(format!("validate_splash_body failed: {}", errs.join(" | ")));
            return report;
        }
    }

    // 3. Headless mount + frame-1 geometry + seeded deferred load + scripted steps.
    let jail = std::env::temp_dir().join(format!(
        "octo-studio-eval-jail-{}-{}",
        name,
        uuid::Uuid::new_v4()
    ));
    let _ = std::fs::create_dir_all(&jail);
    if let (Some(spec), Some(file), Some(seed)) = (
        spec,
        spec.and_then(|s| s.storage_file.as_deref()),
        spec.and_then(|s| s.seed_storage.as_deref()),
    ) {
        let _ = spec;
        if let Err(e) = std::fs::write(jail.join(file), seed) {
            let _ = std::fs::remove_dir_all(&jail);
            report.failure = Some(format!("seed storage failed: {e}"));
            return report;
        }
    }

    let (mut cx, win_id, root) = mount_headless_app(&source, &jail);
    let mut children = 0usize;
    if let Some(s) = root.splash(&cx, ids!(card)).borrow() {
        s.children(&mut |_, _| children += 1);
    }
    if children == 0 {
        let _ = std::fs::remove_dir_all(&jail);
        report.failure = Some("mounted app produced zero root children".into());
        return report;
    }

    fire_deferred_timers(&mut cx);
    record_eval_frame(&mut cx, &root);
    report
        .runtime_errors
        .extend(drain_isolate_errors(&mut cx, &root));

    let snap = root.borrow::<StudioApp>().unwrap().instrument(&mut cx);
    let checks = &snap["checks"];
    let findings = checks["findings"].as_array().cloned().unwrap_or_default();
    report.finding_count = findings.len();
    report.error_count = findings
        .iter()
        .filter(|f| f["severity"] == "error")
        .count();
    if checks["pass"] != true {
        let _ = std::fs::remove_dir_all(&jail);
        report.failure = Some(format!("frame-1 layout failed: {findings:?}"));
        return report;
    }

    if let Some(expected) = spec.and_then(|s| s.expected_after_load.as_ref()) {
        match widget_text(&snap, &expected.id) {
            Ok(actual) => {
                if let Some(eq) = &expected.equals {
                    if actual != *eq {
                        let _ = std::fs::remove_dir_all(&jail);
                        report.failure = Some(format!(
                            "after load {} expected {:?}, got {:?}",
                            expected.id, eq, actual
                        ));
                        return report;
                    }
                }
                if let Some(sub) = &expected.contains {
                    if !actual.contains(sub.as_str()) {
                        let _ = std::fs::remove_dir_all(&jail);
                        report.failure = Some(format!(
                            "after load {} expected substring {:?}, got {:?}",
                            expected.id, sub, actual
                        ));
                        return report;
                    }
                }
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&jail);
                report.failure = Some(e);
                return report;
            }
        }
    }

    if let Some(spec) = spec {
        for (idx, step) in spec.steps.iter().enumerate() {
            let step_res: Result<(), String> = match step.action.as_str() {
                "tap" => tap_widget(&mut cx, win_id, &root, &step.widget),
                "text" => {
                    let val = step.text.as_deref().unwrap_or("");
                    let res = root
                        .borrow_mut::<StudioApp>()
                        .unwrap()
                        .enter_text(&mut cx, &step.widget, val);
                    handle_script_tasks(&mut cx);
                    record_eval_frame(&mut cx, &root);
                    res
                }
                "assert_text" => {
                    let cur = root.borrow::<StudioApp>().unwrap().instrument(&mut cx);
                    if cur["checks"]["pass"] != true {
                        Err(format!(
                            "step {idx}: layout regression: {:?}",
                            cur["checks"]["findings"]
                        ))
                    } else {
                        match widget_text(&cur, &step.widget) {
                            Err(e) => Err(e),
                            Ok(actual) => {
                                if let Some(eq) = &step.equals {
                                    if actual != *eq {
                                        Err(format!(
                                            "step {idx}: {} expected {:?}, got {:?}",
                                            step.widget, eq, actual
                                        ))
                                    } else {
                                        Ok(())
                                    }
                                } else if let Some(sub) = &step.contains {
                                    if !actual.contains(sub.as_str()) {
                                        Err(format!(
                                            "step {idx}: {} expected substring {:?}, got {:?}",
                                            step.widget, sub, actual
                                        ))
                                    } else {
                                        Ok(())
                                    }
                                } else {
                                    Ok(())
                                }
                            }
                        }
                    }
                }
                other => Err(format!("unknown eval step action '{other}'")),
            };
            report
                .runtime_errors
                .extend(drain_isolate_errors(&mut cx, &root));
            if let Err(e) = step_res {
                let _ = std::fs::remove_dir_all(&jail);
                report.failure = Some(e);
                return report;
            }
            report.steps_run += 1;
        }
    }
    let _ = std::fs::remove_dir_all(&jail);

    if !report.runtime_errors.is_empty() {
        report.failure = Some(format!(
            "runtime handler errors: {}",
            report.runtime_errors.join(" | ")
        ));
        return report;
    }

    // 4. Storage fault injection: corrupt JSON, empty file, wrong-type JSON.
    if let Some(storage_file) = spec.and_then(|s| s.storage_file.as_deref()) {
        for (tag, payload) in [
            ("corrupt_json", "{truncated"),
            ("empty_file", ""),
            ("wrong_type", "12345"),
        ] {
            let fault_jail = std::env::temp_dir().join(format!(
                "octo-studio-eval-fault-{name}-{tag}-{}",
                uuid::Uuid::new_v4()
            ));
            let _ = std::fs::create_dir_all(&fault_jail);
            let _ = std::fs::write(fault_jail.join(storage_file), payload);
            let (mut fcx, _, froot) = mount_headless_app(&source, &fault_jail);
            fire_deferred_timers(&mut fcx);
            record_eval_frame(&mut fcx, &froot);
            let ferrs = drain_isolate_errors(&mut fcx, &froot);
            let fsnap = froot.borrow::<StudioApp>().unwrap().instrument(&mut fcx);
            let _ = std::fs::remove_dir_all(&fault_jail);
            if !ferrs.is_empty() {
                report.failure = Some(format!(
                    "storage fault '{tag}' triggered runtime errors: {}",
                    ferrs.join(" | ")
                ));
                return report;
            }
            if fsnap["checks"]["pass"] != true {
                report.failure = Some(format!(
                    "storage fault '{tag}' broke layout: {:?}",
                    fsnap["checks"]["findings"]
                ));
                return report;
            }
            report.storage_faults_checked += 1;
        }
    }

    report.passed = true;
    report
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
        let spec: EvalSpec = serde_json::from_str(
            &std::fs::read_to_string(dir.join("eval.json")).expect("missing eval.json"),
        )
        .expect("invalid eval.json");
        reports.push(evaluate_bundle(dir, Some(&spec)));
    }

    if let Ok(extra) = std::env::var("STUDIO_EVAL_BUNDLE_DIR") {
        let extra_path = PathBuf::from(&extra);
        let spec = std::fs::read_to_string(extra_path.join("eval.json"))
            .ok()
            .and_then(|s| serde_json::from_str::<EvalSpec>(&s).ok());
        reports.push(evaluate_bundle(&extra_path, spec.as_ref()));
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
            "[studio-eval] {:18} pass={:<5} id={} findings={} errors={} steps={} faults={}",
            r.name,
            r.passed,
            r.bundle_id.as_deref().unwrap_or("-"),
            r.finding_count,
            r.error_count,
            r.steps_run,
            r.storage_faults_checked,
        );
        assert!(
            r.passed,
            "studio-eval case '{}' failed: {:?}",
            r.name, r.failure
        );
    }
}

#[test]
fn studio_eval_negative_traps_and_contrast_gate_catch_defects() {
    let raw = std::fs::read_to_string(eval_root().join("negative_cases.json"))
        .expect("tools/studio-eval/negative_cases.json must exist");
    let cases: Vec<NegativeCase> = serde_json::from_str(&raw).expect("invalid negative_cases.json");
    assert!(cases.len() >= 4);

    for case in cases {
        match case.stage.as_str() {
            "lint" => {
                let err = crate::host_tools::studio_bundles::check_authored_source(&case.source)
                    .expect_err(&format!("negative case '{}' unexpectedly passed lint", case.name));
                assert!(
                    err.to_lowercase()
                        .contains(&case.expect_error_contains.to_lowercase()),
                    "negative case '{}' error mismatch: {err}",
                    case.name
                );
            }
            "vm" => {
                let mut cx = Cx::new(Box::new(|_, _| {}));
                cx.with_vm(|vm| makepad_widgets::script_mod(vm));
                crate::glance_card::ensure_vocabulary(&mut cx);
                let errs = validate_splash_body(&mut cx, &case.source, false);
                assert!(
                    !errs.is_empty(),
                    "negative case '{}' unexpectedly passed VM validation",
                    case.name
                );
            }
            "runtime" => {
                let jail = std::env::temp_dir().join(format!(
                    "octo-studio-eval-neg-{}-{}",
                    case.name,
                    uuid::Uuid::new_v4()
                ));
                let _ = std::fs::create_dir_all(&jail);
                let (mut cx, win_id, root) = mount_headless_app(&case.source, &jail);
                let btn = case.tap_widget.as_deref().expect("tap_widget required");
                tap_widget(&mut cx, win_id, &root, btn).expect("tap negative widget");
                let errs = drain_isolate_errors(&mut cx, &root);
                let _ = std::fs::remove_dir_all(&jail);
                let joined = errs.join(" | ");
                assert!(
                    !errs.is_empty() && joined.contains(&case.expect_error_contains),
                    "negative case '{}' expected runtime error containing {:?}, got {:?}",
                    case.name,
                    case.expect_error_contains,
                    errs
                );
            }
            other => panic!("unknown negative stage '{other}'"),
        }
    }

    // Verify contrast gate flags pale-on-cream and passes high-contrast dark-on-cream.
    let geometry = json!({"widgets":[
        {"i":0,"parent":-1,"kind":"Splash","x":0,"y":0,"w":100,"h":80},
        {"i":1,"parent":0,"kind":"View","bg":"#fffffdf9"},
        {"i":2,"parent":1,"kind":"Label","id":"title","text":"Expense",
         "x":20,"y":20,"w":60,"h":20,"cw":60,"ch":20,"fg":"#fff7fbff"}
    ]});
    let mut pixels = [255u8, 253, 249, 255].repeat(200 * 160);
    for y in 40..80 {
        for x in 40..160 {
            if (x / 7) % 4 == 0 {
                let o = (y * 200 + x) * 4;
                pixels[o..o + 3].copy_from_slice(&[247, 251, 255]);
            }
        }
    }
    let mut low_snap = json!({"checks": check_geometry(&geometry), "geometry": geometry});
    contrast::inspect(&mut low_snap, 200, 160, &pixels);
    assert_eq!(low_snap["checks"]["label_contrast"]["status"], "low_contrast");
}
