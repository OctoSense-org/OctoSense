---
name: app-studio
description: App Studio: mockup, write, check, preview, test and install an offline Splash app (manifest.json + main.splash) on this device with studio tools. Read before writing any main.splash.
---

# App Studio

Build offline Splash apps (`manifest.json` + `main.splash`) on this device while developer mode is on.

`main.splash` is **Splash** (not SwiftUI, Kotlin, JS or Lua: no `VStack`, `struct`, `state {}`, `.padding()`). Only what `reference.md` lists exists. Read `reference.md` in chunks (`start_line`/`limit`, ~300 lines) and start from `template/main.splash` and `template/manifest.json`.

## A bundle

- `manifest.json`: `schema` 1; `id` `dev.studio.<name>` (lowercase/digits/`.`/`-`/`_`, <= 100 chars; last segment must not match a native app); `name` <= 64 chars; `version` `0.1.0`; `capabilities` `["storage"]` if saving files, else `[]`. Omit `integrity`.
- `main.splash`: non-empty, <= 64 KiB, offline (no `://`, `http_resource(`, `{{assets}}`). Limits: <= 128 files, 2 MiB total, 512 KiB/file.
- Pass the **folder** as `bundle_path`, never a file.

## Studio project previews

For a Studio preview request, skip the loop below. Write or refine both files in the specified folder with the given manifest ID. Call `render()` only on a view with its own `on_render`. Check, open by `bundle_path`, inspect and test a reversible action via `studio.input`. Verify the visible change via `studio.inspect`. Fix issues, undo test changes and leave the preview open. Skip delegation, images, installation and publishing.

## The loop for standalone app creation (Image-First UX -> >=95/100 Live Splash)

1. Generate a portrait mockup via `studio.image` (`"size": "1024x1536"`, `"class": "strong"`), poll `{job}` while `"running"`, then inspect it with `view_image` for palette, hero craft, icons, and full-screen layout.
2. Write `manifest.json` and `main.splash` following `reference.md` Apple-HIG recipes: balanced full-viewport layout (zero dead lower half), GPU shader hero, `GestureView` SDF-icon cards (no bare multi-line bordered button pills), iOS segmented control, `height: Fill` bottom log/list card, `uniform(...)` shaders, and frame-1 init.
3. `studio.bundle_check` on the folder until it returns `app_id`.
4. `studio.open` with `bundle_path` (disposable preview); keep `instance_id`.
5. `studio.inspect` + `view_image` on `path`: grade the live PNG side-by-side against the mockup on `reference.md`'s 100-point UX rubric. **Hard gate: NEVER call `studio.install` below 95/100.** Fix every deduction and re-inspect until score >= 95/100 with zero layout findings.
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

`studio.image {"prompt": "Apple Design Award iOS portrait UI mockup of a notes app, soft grouped canvas, elevated white cards, custom header pill, crisp typography", "size": "1024x1536", "class": "strong"}` -> poll if `running` -> `view_image` -> `write_file` -> `studio.bundle_check {"bundle_path": "my-notes"}` -> `studio.open` -> `studio.inspect` -> `view_image` (audit >= 95/100) -> `studio.input` -> `studio.close` -> `studio.install`.
