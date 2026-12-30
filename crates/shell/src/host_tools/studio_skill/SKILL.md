---
name: app-studio
description: Read before writing main.splash. Use Studio tools to design, write, check, preview, test and install offline Splash apps.
---

# App Studio

Build offline Splash apps in a Studio preview. Standalone tools require Developer Mode.

Use **Splash** in `main.splash` (never SwiftUI, Kotlin, JS, Lua, `VStack`, `struct`, `state {}`, `.padding()`). In an empty folder, use `write_file` to create both files from `template/main.splash` and `template/manifest.json`. Read a saved copy before editing.

## References (each < 4 KiB; one read each)

Start at `reference.md` or read only the topic file needed:
- `syntax.md`: program shape, syntax, reserved words, `ui.<id>`, events, timers, math
- `widgets.md`: widgets, layout, colors, contrast, common traps
- `storage.md`: `fs.*` jail, deferred load + refresh, `on_render` CRUD, cents, limits
- `recipes.md`: palettes, viewport rhythm, `GestureView` SDF cards, shaders, rubric
- `debugging.md`: stale lists, quiet `fs.*`/handler errors, `label_contrast` fields

## A bundle

- `manifest.json`: `schema` 1; `id` `dev.studio.<name>` (lowercase/digits/`.`/`-`/`_`, <= 100 chars; last segment != native app); `name` <= 64 chars; `version` `0.1.0`; `capabilities` `["storage"]` if saving files, else `[]`. Omit `integrity`.
- `main.splash`: non-empty, <= 64 KiB, offline (no `://`, `http_resource(`, `{{assets}}`). Max 128 files, 2 MiB total, 512 KiB/file.
- Pass the **folder** as `bundle_path`, never a file.

## Studio project previews

When the turn note assigns a Studio preview folder, **follow only this section**; skip standalone creation, `studio.image`, delegation, installation and publishing.

1. Edit `manifest.json` (assigned `id`) and `main.splash` in the assigned folder. Refresh labels after deferred load and edits; call `render()` only on views with `on_render`.
2. Wait for `studio.bundle_check` to pass before calling `studio.open` by `bundle_path` in a separate batch. On a brace error, check earlier containers for premature closure and recheck.
3. Run `studio.inspect`, drive a reversible action via `studio.input` (for lists, add a sample row), run `studio.inspect` on the populated state before clearing, and call `view_image` on `path` when vision is available.
4. Fix all `snapshot.checks.findings`, `label_contrast` (`low_contrast`), and `runtime_errors`, retest, undo test changes and leave the preview open.

## Standalone creation (Developer Mode only)

Outside a Studio project preview:
1. Optional blueprint: `studio.image` (`"size": "1024x1536"`, `"class": "strong"`), poll `{job}`, review via `view_image`.
2. Follow `recipes.md`, pass `studio.bundle_check`, then `studio.open` (`bundle_path`).
3. Test via `studio.input` + `studio.inspect` + `view_image` (`>=95/100` in `recipes.md`, zero error findings), then `studio.close` and `studio.install`. Close before `studio.uninstall`.

## Tools

- `studio.bundle_check {bundle_path}`: stages, lints and VM-validates copy; returns `app_id` or first error.
- `studio.open {bundle_path}` or `{app_id}`: opens preview/install; returns `instance_id`.
- `studio.inspect {instance_id, offset?}`: PNG `path`, selectors, `checks.findings`, `label_contrast`, `next_offset`, `snapshot_path`.
- `studio.input {instance_id, widget_id, action, text?, delta_y?}`: `tap`, `text` (replaces; `""` clears) or `scroll`; reports `runtime_errors`.
- `studio.close {instance_id}`: closes your instance.
- `studio.install {bundle_path}`: installs bundle under `dev.studio.*`.
- `studio.uninstall {app_id}`: removes your install and data.
- `studio.image {prompt, size?, seed?, class?}` or `{job}`: generates mockup PNG or polls `job`.
- `studio.render {source_path, data_path?, dark?}`: renders L0 glance card PNG (not bundles).

## Examples

`studio.bundle_check {"bundle_path": "my-notes"}` -> `studio.open {"bundle_path": "my-notes"}` -> `studio.inspect {"instance_id": "inst-1"}` -> `studio.input {"instance_id": "inst-1", "widget_id": "add", "action": "tap"}` -> `studio.close {"instance_id": "inst-1"}` -> `studio.install {"bundle_path": "my-notes"}`.
