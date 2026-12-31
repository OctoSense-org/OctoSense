# Splash Syntax, `ui.<id>`, Events & Timers

A studio app's `main.splash` runs in an offline, storage-only Splash isolate.
Do not invent widgets, methods or modifiers outside these reference files.

## Program shape

```splash
let notes = []                       // top-level let persists for the session

fn load(){                           // functions may use ui.* after body eval
    if fs.exists("notes.json") {
        let v = fs.read("notes.json").parse_json()
        if v != nil { notes = v }
    }
    ui.list.render()
}

start_timeout(0.05, || load())       // ui is injected AFTER body eval

SolidView{width: Fill height: Fill flow: Down padding: 16 draw_bg.color: #xffffff
    list := ScrollYView{width: Fill height: Fill flow: Down on_render: || {
        if notes.len() == 0 { Label{text: "No notes yet." draw_text.color: #x8e8e93} }
        for i in notes.len() { Label{text: notes[i] draw_text.color: #x1c1c1e} }
    }}
}
```

- Declarations (`let`, `fn`) first, then **one** root widget (`width: Fill height: Fill`).
- `ui` is injected after body eval: use `ui.*` in functions/handlers, not top-level.
- `name := Widget{…}` binds `ui.name` on its direct parent only: in `Card{ inner := View{ b := Label{} } }` override `Card{inner.b.text: "x"}`. Never declare `ui`.

## Syntax essentials

- Values: numbers, double-quoted strings, `true`/`false`/`nil`, arrays `[1 2]`,
  objects `{a: 1 b: "x"}`, colors `#x1c1c1e` (always `#x` so digits+`e` aren't
  exponents). Whitespace, newlines or commas separate items.
- `let x = 1`; `x = 2`; `+= -= *= /=` on numbers; `+=` merges objects (`items[i] += {done: true}`).
- `fn add(t){ … }`, closures `|| expr`, `|x, y| expr`, `|t| { … }`.
- `if a { } elif b { } else { }`, `for i in n` (`0..n-1`), `for v in arr`, `for i v in arr`, `for k v in obj`, `a..b`, `while`, `loop {}`, `break`, `continue`. No `range()`.
- Operators: `+ - * / % == != < <= > >= && || !`. Format numbers with `"" + n`.
  Never use `as int` (`NaN`); use `floor(n)` / `round(n)`.
- Reuse styles via `let Chip = ButtonFlat{…}` then `Chip{text: "10%"}`. Missing names/fields error at runtime (not `nil`).
- **Reserved words** (never use as `let`/`fn` names): `me scope self nil true false ok let var mut fn if elif else for in while loop match return break continue and or is do try use`. Avoid shadowing prelude names or `fn tick(` (implicit 1 Hz timer).

## `ui.<id>` methods

Lookup searches subtree then whole app (`ui.root` is root).

| Call | On | Notes |
| --- | --- | --- |
| `ui.x.text()` / `ui.x.set_text(s)` | Label, LinkLabel, TextInput, buttons | string arg: `set_text("" + n)` |
| `ui.x.set_visible(b)` / `ui.x.visible()` | any widget | bool only |
| `ui.x.render()` | View/SolidView/RoundedView/Scroll*View | only with `on_render` |
| `ui.x.value()` / `ui.x.set_value(n)` | Slider | no script callback |
| `ui.x.checked()` / `ui.x.on_click()` | CheckBox / Button family | |
| `open() close() toggle() is_open()` | SlidePanel | |

## Events

| Handler | Widget | Args |
| --- | --- | --- |
| `on_click: \|\| …` | Button, ButtonFlat, ButtonFlatter | none |
| `on_click: \|active\| …` | CheckBox | `active` |
| `on_change` / `on_return: \|text\| …` | TextInput | text |
| `on_tap` / `on_double_tap` / `on_long_press: \|x, y\|` | GestureView | point |
| `on_swipe: \|dx, dy\|` | GestureView | >=60pt / 0.45s |
| `on_pan: \|dx, dy, phase\|` / `on_pinch: \|scale, x, y, phase\|` | GestureView | phase 0/1/2 |
| `on_detent: \|d\|` | SheetView | 0 peek, 1 half, 2 full |
| `on_render: \|\| { … }` | View family | child widgets |

## Timers, time & math

Bare names: `start_timeout(s, fn)`, `start_interval(s, fn)`, `stop_timer(id)`,
`time_now()` (Unix float sec), `local_time(epoch?)` (`{year month day hour minute second weekday}`, 0=Sun),
`random()`, `random_u32()`, `floor ceil round abs min max clamp pow sqrt sin cos`.
