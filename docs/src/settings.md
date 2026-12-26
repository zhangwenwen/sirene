# Settings

Open **sirene > Settings…** with **Cmd+,** on macOS or **Ctrl+,** elsewhere.
Search by name or choose a page. Changes apply immediately to all open windows
and are saved across launches. Reset a page to return its controls to the defaults.
The preferences belong to this installation and are separate from your diagrams.

## Canvas and project preferences

- **Canvas** changes the space behind project tiles. Paper and Slate leave the
  diagrams' own themes intact. The grid follows the camera. Snapping aligns
  the upper left corner of a header on drop, even when the grid is hidden.
  At low zoom, some grid lines are skipped. Zoom Speed affects scrolling and pinching.
- **Connections** changes links between cards and diagrams. Choose Curve,
  Straight or Elbow. Arrowheads apply to references and dashes to annotations.
  These options do not rewrite Mermaid edges.
- **Notes** selects a font, size and default Markdown card width. Manually
  resized cards retain their width. Put `$x^2$` or `$$\frac{a}{b}$$` on a line
  of its own, or put a display formula between two lines containing only `$$`.
  Fenced code, incomplete formulas and formulas too wide for the card stay as
  text. The source stays unchanged.
- **Project** can reopen the latest available project when you launch without
  a file. Auto Save checks edited projects every 30 seconds and pauses for
  conflicts or errors. Resolve them with Save or Reload. Both options start
  off. First Diagram chooses the starter for **New Project** and **New Workspace**.
  **New Flowchart** still adds a flowchart to an open project.

**General**, **Editor**, **Diagram** and **Export** control appearance and
scrolling, source editing, diagram fonts, and output colors and PNG quality.
For example, use Dark in General and Light in Export to edit on a dark canvas
and export light figures for a paper. Transparent removes the page background
while preserving shapes and card fills. The editor grid stays out of exports.

## Settings file

You can edit the `settings` file by hand. Each line uses `key = value`.

| Platform | Path |
|---|---|
| Linux and others | `$XDG_CONFIG_HOME/sirene/settings`, else `~/.config/sirene/settings` |
| macOS | `~/Library/Application Support/sirene/settings` |
| Windows | `%APPDATA%\sirene\settings` |

`SIRENE_CONFIG_DIR` overrides the directory. The bottom of the Settings window shows the path, and
Open Settings File opens the file in the system's text editor, first writing one that lists the keys
when there is none.

| Key | Values | Default |
|---|---|---|
| `appearance` | `system`, `light`, `dark` | `system` |
| `scroll` | `pan`, `zoom`: what scrolling does to the drawing; with secondary held it does the other | `pan` |
| `editor_font` | an installed font family | a monospace font |
| `editor_font_size` | pixels, 6 to 72 | 13 |
| `line_numbers` | `on`, `off` | `on` |
| `wrap` | `on`, `off`: wrap long lines | `on` |
| `tab_size` | spaces, 1 to 8 | 2 |
| `completion` | `on`, `off`: complete while typing (ctrl-space works either way) | `on` |
| `diagram_font` | an installed font family | the system's font |
| `diagram_font_size` | pixels, 6 to 72 | 14 |
| `export_theme` | `window`, `light`, `dark`: the colors of exports and copied images | `window` |
| `export_background` | `theme`, `transparent`: what exports and copied images are drawn on | `theme` |
| `png_quality` | `draft`, `normal`, `fine`: as `sirene png --quality` | `fine` |
| `note_font` | installed font family for Markdown cards | diagram font |
| `note_font_size` | body text in pixels, 6 to 72 | 15 |
| `canvas_background` | theme, paper, slate | `theme` |
| `canvas_grid` | on or off | `off` |
| `grid_spacing` | a whole number from 8 to 128 | `24` |
| `snap_grid` | on or off | `off` |
| `zoom_speed` | a whole number from 25 to 300 | `100` |
| `link_route` | curve, straight, elbow | `curve` |
| `link_color` | accent, blue, teal, orange, purple | `accent` |
| `link_arrows` | on or off | `on` |
| `link_dashes` | on or off | `on` |
| `note_width` | a whole number from 160 to 1200 | `320` |
| `note_math` | on or off | `on` |
| `restore_project` | on or off | `off` |
| `autosave` | on or off | `off` |
| `project_start` | flowchart, sequence, class, state, mindmap, dot | `flowchart` |

For example:

```text
# Exports go into documents with a white page.
export_theme = light
diagram_font = Inter
```

- Lines starting with `#` are comments. The Settings window changes only the lines of the settings
  changed in it, and leaves comments and the rest of the file as they are.
- A saved file is applied to open windows within a second.
- A line that cannot be used is skipped and named in the Settings window, e.g.
  `line 3: wrap takes on or off`. A setting without a line has its default.
- The settings are the editor's. The commands (`sirene svg`, `sirene png`, ...) take options instead.

## State

On upgrade, Sirene migrates window and recent-file entries from older combined settings files after saving the state successfully.

The window size, the source pane's width and whether it is shown, and the recent files are in a
`state` file, which sirene writes by itself: in `$XDG_STATE_HOME/sirene`, else
`~/.local/state/sirene`, and on macOS and Windows, or with `SIRENE_CONFIG_DIR`, beside `settings`.
Deleting it forgets them. Its contents may change in any version.
