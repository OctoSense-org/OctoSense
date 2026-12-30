# App Studio Splash Reference Index

Each reference file fits in a single `read_file` call (< 4 KiB). Read only the
topic you need:

- `syntax.md` — Program shape, Splash syntax, reserved words, `ui.<id>` calls,
  widget events, timers, local time, and math.
- `widgets.md` — Supported and unsupported widgets, layout/styling rules,
  light/dark surface contrast, and troubleshooting common failures.
- `storage.md` — `fs.*` jail API, deferred load + refresh pattern, dynamic
  `on_render` CRUD lists, integer-cents currency & `to_f64` guards, and sandbox
  limits.
- `recipes.md` — Tested Splash style palettes, Apple HIG viewport rhythm,
  `GestureView` + SDF vector icon cards, iOS segmented control, branch-free
  `uniform(...)` shaders, and the visual verification rubric.
- `debugging.md` — What fails without an error on screen: a body `for` that
  never redraws, handler and `fs.*` failures, how to read `label_contrast`
  (`first_low`, `controls_unmeasured`), and the `theme.ui_apple` check.
- `template/main.splash` & `template/manifest.json` — Minimal working starter
  bundle.
