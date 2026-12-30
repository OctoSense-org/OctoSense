# Splash Visual Recipes, Palettes & Shader Hygiene

## Tested style palettes

Always paint root with `SolidView`. Each pairing here is >= 4.5:1: ink, muted, accent, ok, danger and cyan as text on page and card; hero ink and hero muted on hero; accent ink on accent. On a hero use only its hero colors, or ink and muted where none are listed.
- **Liquid Glass:** page `#x0b1024`, hero `#x161c3d`, card `#x1a2244`, border `#x2e3b6e`,
  ink `#xf8fafc`, muted `#x94a3b8`, accent `#x38bdf8` (ink `#x082f49`), ok `#x34d399`, danger `#xfb7185`.
- **Warm Atelier:** page `#xfbf6ee`, hero `#x4d1f47`, card `#xfffffd`, border `#xe6d8c5`,
  ink `#x1f1916`, muted `#x6e5f55`, accent `#xb4533c` (ink `#xffffff`), hero ink `#xfff7ed`, hero muted `#xd9c2d3`, ok `#x2f7d4e`, danger `#xc43c35`.
- **Swiss Press:** page `#xf4f5f7`, hero `#x0f172a`, card `#xffffff`, border `#xdbe2ea`,
  ink `#x0f172a`, muted `#x526071`, accent `#x2563eb` (ink `#xffffff`), hero ink `#xf8fafc`, hero muted `#x94a3b8`, ok `#x15803d`, danger `#xb91c1c`.
- **Obsidian Pro:** page `#x0c1118`, hero `#x121d24`, card `#x151e28`, border `#x263545`,
  ink `#xf1f5f9`, muted `#x94a3b8`, accent `#x10b981` (ink `#x052e16`), cyan `#x22d3ee`, danger `#xf87171`.

## Mobile viewport rhythm (`~412x860` pt)

Fill the screen cleanly (< 15% dead space):
1. **Header row** (`height: Fit`, `flow: Right`): bold 26–30pt title + muted subtitle left, compact status pill right.
2. **Hero summary card** (`RoundedView`, `height: 180–260`): bold metric (`40–52pt`) in hero ink, caption in hero muted, progress bar or status pill.
3. **Interactive controls** (`height: Fit`, `>= 44pt` tap targets):
   - Use `GestureView` wrapping `RoundedView` (icon badge + bold value + caption) instead of bare multiline `ButtonFlat` pills.
   - For segmented tabs, put buttons in one `RoundedView` track (`padding: 4`, `border_radius: 14.0`); elevate only the active segment.
4. **Content / Log list (`height: Fill`)**: section header (`Undo`/`Reset` right) over `RoundedView{height: Fill}` with `ScrollYView{width: Fill height: Fill on_render: || { … }}`.
5. **Frame-1 ready:** render non-empty default/empty state immediately, then `start_timeout(0.05, || load())`.

## `GestureView` + SDF icon card & `uniform(...)` shaders

Prefer `SolidView`/`RoundedView` over custom shaders. When writing `pixel: fn()` inside `draw_bg +:`:
- Always zero args `pixel: fn() { … }` (never `fn(x, y)`).
- Never use script `let` vars, `theme.*`, `time_now()`, `fs.*`, or `ui.*` inside `pixel: fn()`. Bind values with `uniform(...)` and read via `self.<name>`.
- Keep shaders branch-free (`sdf.box`, `sdf.circle`, `sdf.fill`, `sdf.stroke`) and use `mix(a, b, clamp(t, 0.0, 1.0))` (never add float to vec4).

```splash
GestureView{width: Fill height: 96 on_tap: |x, y| add_entry(250)
    RoundedView{width: Fill height: Fill flow: Down align: Align{x: 0.5 y: 0.5}
        padding: 10 spacing: 6
        draw_bg +: {color: #xffffff border_radius: 16.0 border_size: 1.0 border_color: #xdbe2ea}
        View{width: 36 height: 36 show_bg: true draw_bg +: {
            tint: uniform(#xe0f2fe) fg: uniform(#x0284c7)
            pixel: fn() {
                let sdf = Sdf2d.viewport(self.pos * self.rect_size)
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 10.0)
                sdf.fill(self.tint)
                sdf.circle(18.0, 18.0, 8.0)
                sdf.fill(self.fg)
                return sdf.result
            }
        }}
        Label{text: "+250 ml" draw_text +: {color: #x0f172a text_style: theme.font_bold{font_size: 15}}}
    }
}
```

## Visual verification rubric (standalone >=95/100)

Review `studio.inspect` `path` via `view_image` on populated state:
- **Layout & balance (25):** full viewport rhythm, zero `text_clipped` / `zero_size_widget` / `sibling_overlap`.
- **Contrast & type (25):** `label_contrast` passes on populated rows & buttons, crisp scale.
- **Visual craft (25):** cohesive palette, card elevation, no bare unstyled controls.
- **Interactivity (25):** frame-1 populated, >=44pt targets, zero `runtime_errors`.
