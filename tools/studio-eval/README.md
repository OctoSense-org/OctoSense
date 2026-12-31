# App Studio Headless Evaluation Suite

Repeatable local evaluation harness for OctoSense App Studio bundles. Runs
headlessly (no GPU, network, or live LLM credentials required) inside isolated
temporary `OCTOSENSE_HOME` and `RINX_DATA_DIR` directories.

## What It Checks

For every canonical case under `tools/studio-eval/cases/` (and any optional
`--bundle-dir` target):

1. **Bundle admission & static lints**: `manifest.json` schema, `dev.studio.*`
   ID rules, offline constraints, size caps, and Splash authoring lints.
2. **The VM check**: the check `studio.bundle_check` runs, under the limits
   the bundle's manifest gives its preview.
3. **Headless mount & layout geometry**: the app is seated the way the preview
   seats it, with the same storage folder, quota and memory limit. A bundle
   that does not declare `storage` gets no quota here either. The first frame
   must have content and pass `check_geometry`.
4. **Deferred storage restore & scripted interactions**: seeds storage JSON,
   fires the app's `start_timeout` load without a wall-clock sleep, verifies
   the UI before the first tap, then runs the `eval.json` steps. Every frame
   is drawn again after a step, so the layout checks an `assert_text` step
   runs see what that step left on screen. No step may raise a runtime error.
5. **Storage read back**: a second run of the app on the storage the steps
   left must show `expected_after_reload`.
6. **Storage fault injection**: re-mounts each persistent app against corrupt
   JSON (`{truncated`), an empty file, and wrong-type JSON (`12345`). The app
   must still show content, pass the layout checks and raise no error.
7. **Negative regression traps & contrast gate**: each defect in
   `negative_cases.json` (unbalanced braces, script variables inside shaders,
   Splash syntax errors, runtime handler errors) must be rejected with the
   error it names, and the contrast check must flag a pale label and pass a
   dark one on a fixture frame.

## What It Does Not Check

- **Time.** The harness has no clock. A `start_timeout` fires once after the
  step that started it, whatever its delay. A `start_interval` fires only on a
  `tick` step, once per step.
- **Contrast of the cases.** That needs a rendered frame; only the fixture in
  step 7 exercises the contrast check.
- **A device.** Nothing here runs on a phone or against a live model.

## Canonical Corpus

- `cases/counter` — Stateful counter with `+1`, `-1`, `Reset`, and persistence.
- `cases/task_planner` — `TextInput`, `ScrollYView` `on_render` CRUD list, and wrapping titles.
- `cases/expense_tracker` — Integer-cents currency parsing (`to_f64` NaN guard) and totals.
- `cases/habit_grid` — Dark-mode `GestureView` cards with branch-free `uniform(...)` SDF shader.
- `cases/focus_timer` — Preset chips, `MM:SS` formatting, and `start_interval`/`stop_timer`.

## Case File

A bundle's `eval.json` is optional for `--bundle-dir`; without one only steps
1 to 3 run. A file that is present but cannot be used fails the bundle.
Unknown keys and unknown actions are errors.

| Key | Meaning |
| --- | --- |
| `name`, `brief` | The case's name and the brief it answers. |
| `storage_file` | The app's storage file, a relative path inside its storage folder. |
| `seed_storage` | What that file holds before the first run. |
| `expected_after_load` | `{ "id", "equals" or "contains" }`: a widget's text once the seed is restored. |
| `steps` | The actions below, in order. |
| `expected_after_reload` | The same form, checked on a second run. Required when a case has `storage_file` and steps. |

| Action | Keys | Does |
| --- | --- | --- |
| `tap` | `widget` | Taps the widget's centre. |
| `text` | `widget`, `text` | Replaces a `TextInput`'s content. |
| `assert_text` | `widget`, `equals` or `contains` | Runs the layout checks, then compares the widget's text. |
| `tick` | | Fires every running interval once. |

## Usage

```bash
# Run the canonical corpus and negative regression suite
python3 tools/studio-eval/run.py

# Also evaluate a newly generated Studio app bundle and save JSON results
python3 tools/studio-eval/run.py --bundle-dir /path/to/my-bundle --json-out /tmp/studio-eval.json
```
