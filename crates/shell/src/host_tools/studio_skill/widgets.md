# Splash Widgets, Layout, Styling & Debugging

## Supported widgets

| Widget | Use |
| --- | --- |
| `View`, `SolidView`, `RoundedView` | containers (`SolidView`/`RoundedView` for filled surfaces) |
| `ScrollYView`, `ScrollXView`, `ScrollXYView` | scrollable containers (with `on_render`) |
| `Label`, `LinkLabel` | text; default ink is white — always set `draw_text.color` |
| `TextInput` | text entry; numeric `height` (>=44); `empty_text:` placeholder |
| `Button`, `ButtonFlat`, `ButtonFlatter` | `text:` + `on_click` (hold NO children) |
| `GestureView` | taps/swipes around rich child layouts (`RoundedView`, icons, labels) |
| `SheetView`, `SlidePanel`, `Html`, `Markdown` | sheets, drawers, rich text |
| `Hr`, `Vr`, `Icon`, `LoadingSpinner`, `Slider`, `CheckBox`, `CheckBoxFlat`, `Toggle`, `ToggleFlat`, `RadioButton`, `RadioButtonFlat`, `DropDown`, `PopupMenu`, `ScrollBar`, `ScrollBars` | controls |
| `Image` | jail bytes only: `ui.x.load_image_from_data_async(fs.read_bytes("pic.png"))` |

**Unsupported (rejected/silent):** `Stack`, `Divider`, `ProgressBar`, `IconButton`,
`ToggleButton`, `ListView`, `Grid`, `GridView`, `ColorPicker`, `ScrollPair`,
`TabBar`, `TextField`, `EditText`, `AppBar`, `Scaffold`, `FloatingActionButton`, `Spacer`.
Use `Hr{height: 1 width: Fill}` for dividers, `Slider{value: 0.65 is_read_only: true}` or
a filled `RoundedView` bar for progress, styled `ButtonFlat`/`GestureView` rows for tabs,
and `View{width: Fill height: 1}` for flex spacers.

## Unavailable in studio apps

No network (`net.*`, URLs), no `host.*`/`sys.*`, no `http_resource(`, no `{{assets}}`,
no `WebReader`/`CameraPreview`/`MapView`/GPS/mic, no password/PIN/OTP fields
(`is_password: true` or password `content_type`), and manifest capabilities allow only `"storage"`.

## Layout & styling rules

- Core props: `width`/`height` (`Fill`, `Fit`, or number), `flow: Down | Right | Overlay`,
  `spacing: n`, `padding: n` or `Inset{top: 8 bottom: 8 left: 12 right: 12}`,
  `align: Align{x: 0.5 y: 0.5}`, `margin`.
- **Root & scroll:** Root is `width: Fill height: Fill`. Inside a `Fit` parent,
  `height: Fill` collapses to 0: give `ScrollYView` a parent with real height (`Fill` or number).
  Control rows use `height: Fit`.
- **Text wrapping:** Put `wrap` on `flow`, never on `Label`:
  `Label{width: Fill height: Fit flow: Flow.Right { wrap: true } text: item.title}`.
- **Overrides & colors:** `draw_bg.color: #xffffff`, `draw_bg.border_radius: 12.0` (float),
  `draw_text.text_style: theme.font_bold{font_size: 24}`,
  `draw_bg +: {color: #x2563eb color_hover: #x1d4ed8 color_down: #x1e40af}`.
- **Paint surfaces explicitly:** Plain `View` exposes the host theme (possibly dark).
  Use `SolidView` on root whenever setting fixed text colors.
- **Buttons & panels:** Style `ButtonFlat` with BOTH `draw_bg +:` and `draw_text +:`.
  `ButtonFlat` holds no children — wrap a `RoundedView` in `GestureView` for rich cards.
  Add `new_batch: true` if text inside a filled container fails to show.
- **CheckBox / Toggle:** Visual `checked` does not persist across handlers; keep durable
  booleans in a top-level `let` and render via `ButtonFlat` or `GestureView` + `render()`.

## Common traps & fixes

- **Premature close:** Never close `View{flow: Down}` before indented child widgets.
- **Inert tap / `method render not found`:** Call `.render()` only on views declaring
  `on_render: || { … }`; use `ui.<id>.set_text(...)` for `Label`/`Button`.
- **Populated audit:** Add a sample row via `studio.input`, run `studio.inspect` before
  clearing, and fix every `snapshot.checks.findings` (`text_clipped`, `zero_size_widget`,
  `small_tap_target`, `sibling_overlap`), `label_contrast` (`low_contrast`), and `runtime_errors`.
