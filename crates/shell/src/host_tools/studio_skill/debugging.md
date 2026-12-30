# Splash State, Quiet Failures & Reading the Checks

What goes wrong without an error on screen, and how to read `studio.inspect`.

## State and redrawing

- Top-level `let` values persist across handlers for the session:
  `let count = 0`, then `count += 1` in `on_click` counts 1, 2, 3.
- A `for` in the body draws its widgets **once**, at build time: changing the
  array later draws nothing new. For a list that changes, draw it inside
  `ScrollYView{on_render: || { … }}` and call `ui.<list>.render()` after every
  change (`storage.md` has the tested list).
- Assigning to a `let` leaves a drawn `Label` at its old text: call
  `ui.<id>.set_text(...)` after every change.

## Failures that stay quiet

- A runtime error in a handler is **logged by the host**: nothing shows on
  screen and the script is not told. Read `runtime_errors` in the
  `studio.input` reply and `checks.runtime_errors` in `studio.inspect`, and
  confirm that each control changes what is drawn before `studio.install`.
- A failed `fs.*` call **stops its handler at that line**: nothing after it
  runs, and `runtime_errors` gets `main.splash:4:14: file not found` (or
  `path escapes the app's storage`, `file too large`, `app storage is full`,
  `too many files`, `data must be a string`, `not a directory`, and `write
  failed` when the manifest does not declare `"storage"`). At the top level
  the body goes on with an error value, which is not `nil`. Test
  `fs.exists(path)` before a read, and wrap a call that may fail:
  `let v = try { fs.read("state.json").parse_json() } catch { nil }`.

## Reading `label_contrast`

`studio.inspect` returns `checks.label_contrast`:
`{status, checked, low, unknown, first_low?, controls_unmeasured?}`.

- `status: "low_contrast"`: `low` texts are under 3:1 against what is drawn
  behind them. `first_low` (`{ratio, text}`) names the first: find that text
  in `main.splash`, give it and its surface contrasting colors
  (`draw_text.color: #x08111f` on `draw_bg.color: #xfffdf9`), inspect again.
- `status: "unknown"`: no label was measured, or `unknown` of them could not
  be. Report their contrast as unverified.
- `controls_unmeasured: n`: `n` buttons or text fields with text could not be
  measured (a control that keeps the theme's face has no plain colors to
  read), so `no_low_contrast_found` does not cover them. Check them with
  `view_image`.
- A layout pass, or a clean status on an empty screen, does not establish
  readability: add a row with `studio.input` and inspect the populated state.

## Host style

- Detect Apple phone style without failing elsewhere:
  `let ui_apple = try { theme.ui_apple == true } catch { false }`, then
  `let radius = if ui_apple { 14.0 } else { 8.0 }`.
- Pass such a value to a shader with `uniform(...)`; never name it inside
  `pixel: fn()` (`recipes.md`).
