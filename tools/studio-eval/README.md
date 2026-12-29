# App Studio Headless Evaluation Suite

Repeatable local evaluation harness for OctoSense App Studio bundles. Runs
headlessly (no GPU, network, or live LLM credentials required) inside isolated
temporary `OCTOSENSE_HOME` and `RINX_DATA_DIR` directories.

## What It Checks

For every canonical case under `tools/studio-eval/cases/` (and any optional
`--bundle-dir` target):

1. **Bundle admission & static lints**: `manifest.json` schema, `dev.studio.*`
   ID rules, offline constraints, size caps, and Splash authoring lints.
2. **Real Splash VM validation**: `validate_splash_body` with Studio vocabulary.
3. **Headless mount & layout geometry**: Frame-1 `Cx::new` draw, non-empty root
   tree, and `check_geometry` (`pass == true`, zero clipping/empty errors).
4. **Deferred storage restore & scripted interactions**: Seeds storage JSON,
   dispatches `start_timeout` load without wall-clock sleep, verifies UI updates
   before the first tap, then executes `eval.json` touch/text/assertion steps
   and verifies zero isolate VM runtime errors.
5. **Storage fault injection**: Re-mounts each persistent app against corrupt
   JSON (`{truncated`), empty files, and wrong-type JSON (`12345`) to ensure
   graceful recovery with zero runtime errors.
6. **Negative regression traps & contrast gate**: Validates that
   `negative_cases.json` defects (unbalanced braces, script vars inside shaders,
   Splash syntax errors, runtime handler errors) and low-contrast labels are
   rejected.

## Canonical Corpus

- `cases/counter` — Stateful counter with `+1`, `-1`, `Reset`, and persistence.
- `cases/task_planner` — `TextInput`, `ScrollYView` `on_render` CRUD list, and wrapping titles.
- `cases/expense_tracker` — Integer-cents currency parsing (`to_f64` NaN guard) and totals.
- `cases/habit_grid` — Dark-mode `GestureView` cards with branch-free `uniform(...)` SDF shader.
- `cases/focus_timer` — Preset chips, `MM:SS` formatting, and `start_interval`/`stop_timer`.

## Usage

```bash
# Run the canonical corpus and negative regression suite
python3 tools/studio-eval/run.py

# Also evaluate a newly generated Studio app bundle and save JSON results
python3 tools/studio-eval/run.py --bundle-dir /path/to/my-bundle --json-out /tmp/studio-eval.json
```
