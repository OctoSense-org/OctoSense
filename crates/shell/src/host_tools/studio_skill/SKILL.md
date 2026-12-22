---
name: app-studio
description: Read before writing main.splash. Use Studio tools to design, write, check, preview, test and install offline Splash apps.
---

# App Studio

Build offline Splash apps in a Studio preview. Standalone tools require Developer Mode.

Use **Splash** in `main.splash`. Avoid SwiftUI, Kotlin, JS, Lua, `VStack`, `struct`, `state {}` and `.padding()`. Read `reference.md` in chunks. In an empty folder, use `write_file` to create both files from `template/main.splash` and `template/manifest.json`. Read a saved copy before editing.

## A bundle

- `manifest.json`: `schema` 1; `id` `dev.studio.<name>` (lowercase/digits/`.`/`-`/`_`, <= 100 chars; last segment must not match a native app); `name` <= 64 chars; `version` `0.1.0`; `capabilities` `["storage"]` if saving files, else `[]`. Omit `integrity`.
- `main.splash`: non-empty, <= 64 KiB, offline (no `://`, `http_resource(`, `{{assets}}`). Limits: <= 128 files, 2 MiB total, 512 KiB/file.
- Pass the **folder** as `bundle_path`, never a file.

## Studio project previews

Skip the standalone loop. Edit both files in the assigned folder with the given ID. Refresh labels after loading saved state and after edits. Call `render()` only on views with their own `on_render`.

Wait for `studio.bundle_check` to pass before calling `studio.open` by `bundle_path` in a separate batch. On an extra brace, check earlier Views for a closing brace before their children. Reread the block, match unique surrounding lines in the edit and recheck.

Test a reversible action via `studio.input`. For lists, tap Add. Verify the change with `studio.inspect` before clearing. Read `snapshot.checks.label_contrast`. Layout and warning counts cannot prove readability. Fix, retest, undo test changes and leave the preview open. Skip delegation, images, installation and publishing.

## Standalone app creation (Image-First UX -> >=95/100 Live Splash)

1. Generate a portrait mockup via `studio.image` as below. Poll `{job}` while running. Review palette, hero, icons and layout via `view_image`.
2. Follow the Apple-HIG recipes in `reference.md` for both files. Use the full viewport, GPU shader hero, `GestureView` SDF-icon cards, iOS segmented control, `height: Fill` bottom list, `uniform(...)` shaders and frame-1 init. Avoid bare multiline button pills.
3. `studio.bundle_check` on the folder until it returns `app_id`.
4. `studio.open` with `bundle_path` (disposable preview); keep `instance_id`.
5. Use `studio.inspect` and `view_image` on `path` to compare the PNG to the mockup. Follow the UX rubric in `reference.md`. Fix and retest. **Require >=95/100 and zero layout findings before `studio.install`.**
6. Exercise controls via `studio.input`, verify live updates with `studio.inspect` + `view_image`, then `studio.close` and `studio.install`. `studio.uninstall` removes an install (close it first).

## Tools

- `studio.bundle_check {bundle_path}`: stages, lints and admits copy; returns `app_id` or first error.
- `studio.open {bundle_path}` or `{app_id}`: opens preview/install; returns `instance_id`.
- `studio.inspect {instance_id, offset?}`: PNG `path`, selectors, `next_offset`, `snapshot_path`.
- `studio.input {instance_id, widget_id, action, text?, delta_y?}`: `tap`, `text` or `scroll`.
- `studio.close {instance_id}`: closes your instance.
- `studio.install {bundle_path}`: installs the bundle under its `dev.studio.*` id.
- `studio.uninstall {app_id}`: removes one of your installs, data included.
- `studio.image {prompt, size?, seed?, class?}` or `{job}`: generates mockup PNG or polls `job`.
- `studio.render {source_path, data_path?, dark?}`: renders L0 glance card to PNG (not app bundles).

## Examples

`studio.image {"prompt": "iOS notes app, elevated cards, crisp typography", "size": "1024x1536", "class": "strong"}` -> poll if `running` -> `view_image` -> `write_file` -> `studio.bundle_check {"bundle_path": "my-notes"}` -> `studio.open` -> `studio.inspect` -> `view_image` (audit >= 95/100) -> `studio.input` -> `studio.close` -> `studio.install`.
