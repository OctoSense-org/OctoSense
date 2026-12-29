# Splash Storage (`fs.*`), CRUD Lists, Currency & Limits

## Storage jail (`fs.*`)

Declare `"capabilities": ["storage"]` in `manifest.json` when saving files.
Paths stay inside the app's private jail (`..` escapes and symlinks are refused).

| Call | Returns |
| --- | --- |
| `fs.read(path)` / `fs.read_bytes(path)` | string / byte array |
| `fs.write(path, text)` / `fs.append(path, text)` | `nil` (UTF-8 text only) |
| `fs.exists(path)` / `fs.list(dir)` | `bool` / sorted names (dirs end in `/`) |
| `fs.mkdir(path)` / `fs.remove(path)` | `nil` (recursive mkdir / file or empty dir) |

Store state in one JSON file: `fs.write("state.json", state.to_json())` and
`fs.read("state.json").parse_json()`. `parse_json()` never throws and corrupt/empty
JSON can return `{}` (missing fields throw on dot access) — wrap field reads in
`try { … } catch { nil }`.

## Deferred load + refresh rule

The body builds widgets **before** `start_timeout(0.05, || load())` runs. Updating
a `let` leaves existing `Label`s stale. Call one shared `refresh()` after load AND
after every mutation (add, toggle, delete, reset):

```splash
let count = 0
fn refresh(){ ui.total.set_text("" + count) }
fn save(){ fs.write("state.json", {count: count}.to_json()) }
fn load(){
    if fs.exists("state.json") {
        let v = try { fs.read("state.json").parse_json().count } catch { nil }
        if v != nil { count = v }
    }
    refresh()
}
start_timeout(0.05, || load())
```

## Tested dynamic CRUD list (`on_render`)

Write empty state as a standalone `if`, followed by `for` (never `if … else { for … }`,
which can leave stale rows):

```splash
let items = []
let next_id = 1
fn save(){ fs.write("items.json", {items: items next_id: next_id}.to_json()) }
fn refresh(){ ui.summary.set_text("" + items.len() + " items"); ui.list.render() }
fn add_item(){
    let title = ui.title_in.text().trim()
    if title.len() == 0 { return }
    items.push({id: next_id title: title done: false})
    next_id += 1
    ui.title_in.set_text("")
    save(); refresh()
}
fn toggle_item(id){
    for i in items.len() { if items[i].id == id { items[i] += {done: !items[i].done} } }
    save(); refresh()
}
fn remove_item(id){ items.retain(|it| it.id != id); save(); refresh() }
// list := ScrollYView{width: Fill height: Fill flow: Down spacing: 8 on_render: || {
//     if items.len() == 0 { Label{text: "Nothing yet." draw_text.color: #x64748b} }
//     for it in items { ... }
// }}
```

## Currency (integer cents) & safe `to_f64`

`to_f64()` returns `NaN` (not `nil`) on empty/invalid/untrimmed strings; `NaN`
compares false with everything. Keep money in integer **cents** and guard with `!(v > 0)`:

```splash
fn parse_cents(raw){
    let v = raw.trim().replace("$", "").replace(",", "").to_f64()
    if !(v > 0) { return -1 }
    return round(v * 100)
}
fn format_cents(cents){
    let a = abs(cents)
    let rem = a % 100
    let pad = if rem < 10 { "0" + rem } else { "" + rem }
    return (if cents < 0 { "-$" } else { "$" }) + floor(a / 100) + "." + pad
}
```

## Data, strings & limits

- **Strings:** `len trim split(p) search(p) replace(p, r) strip_prefix strip_suffix to_f64 match_str match_all`
  (`search` -> index or `-1`; `replace` changes first match only — use `regex(p, "g")`;
  no `to_lower`/`contains`/`starts_with` — use `search(p) >= 0` or `regex(p, "i").test(s)`).
- **Arrays:** `push pop clear len remove(i) retain(fn)` (no `sort`/`map`/`filter`/`join`/`slice`).
- **Objects:** `o.k`, `o[k]`, `delete`, `extend`, `o += {k: v}`.
- **Limits:** 200k instructions & 64 ms per handler/body; 5M instructions/session;
  16 MiB heap; 1 MiB jail (256 entries, depth 16, 128-char names); 64 KiB `main.splash`.
