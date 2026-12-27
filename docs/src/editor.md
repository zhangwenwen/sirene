# The editor

`sirene FILE` opens a window with the source on the left and a live drawing on the right.
Secondary below is Cmd on macOS and Ctrl elsewhere. Every action is also in the menus: the menu
bar on macOS, a bar at the top of each window elsewhere. [Keys](keys.md) lists them all. Help
opens these docs or the issue tracker, and sirene > About sirene shows the version.

## Starting Sirene

Open [Settings](settings.md) with **Cmd+,** on macOS or **Ctrl+,** elsewhere.

In an open project or workspace, **File > New Flowchart** (secondary-n) adds a flowchart
to the current canvas. **File > New Diagram** adds a template from Mermaid,
PlantUML or Graphviz DOT. Type a title and press Enter. In full-screen mode,
the new diagram receives focus and the canvas stays full-screen. New diagrams and
Markdown cards follow the active item's directory. Right-click a directory
to choose a different destination. Save the project to persist the new items.

Outside a project, a template opens as a standalone document. Save As
suggests `.mmd`, `.puml` or `.dot` according to the language.

Launch Sirene without a file to see **Recent Projects**. Click a project
to resume it. Workspaces named `project.sirene` show their parent folder
name and path. Choose **New Workspace** for a folder, **New Project** for
a single file, or **Open** to browse. **File > Open Recent** also lists
individual diagrams. Outside a project, **File > New Flowchart** creates a scratch diagram.
Opening a file directly goes straight to the editor.

## Source and drawing

- Mermaid, DOT, PlantUML, and TeX source is syntax highlighted, in light or dark colors.
- Every change to the source redraws the diagram. Errors and warnings are underlined in the
  source and the first one is shown in the status bar (red for an error, yellow for a warning),
  with the zoom. Click it to put the cursor there.
- The source pane completes as you type (ctrl-space asks): diagram headers, keywords, the names
  the diagram defines, shapes, `classDef` names, themes, DOT attributes and values, PlantUML
  directives and settings, colors, and TeX commands in formulas. Hovering a word describes it,
  and secondary-click on a name (or Go to Definition in the right-click menu) jumps to its first
  mention. Other editors get the same through [`sirene lsp`](language-server.md).
- Secondary-e shows or hides the source pane; the divider between the panes drags.
- Click the drawing to give it the keyboard. It shows a frame in the accent color while it has
  it; keys such as enter, backspace, the arrows, and tab go to the drawing only then.

## Editing on the drawing

Each change on the drawing is written to the source as one ordinary text edit: comments,
spacing, and statement order are kept, and secondary-z undoes it.

- Select: click a node or edge; shift-click adds or removes. Escape or a click on empty space
  clears the selection. Selecting one item highlights its source.
- Rename: double-click an item, or press enter with one selected, to edit its label in place.
  `<br>` is a line break. Click elsewhere or press Enter to apply. Escape cancels.
  Leaving an unchanged label makes no edit. An empty edge label removes it.
- Add: secondary-shift-n adds a node labeled `New node`, linked from the selected node when
  there is one, and opens its label. Double-click empty space to add a node there.
- Shape bar: in a flowchart, the buttons at the top left of the drawing add a node of that
  shape, linked from the selected node when there is one.
- Connect: drag from one node to another (or to itself). Drag from a node to empty space to add
  a new node linked from it.
- Delete: backspace or delete removes the selection, with the edges that touch removed nodes.
  A chain such as `A --> B --> C` that loses its middle is split, and `class`, `style`,
  `click`, and `linkStyle` statements are updated to match.

New nodes get the first unused id of `A` to `Z`, then `n1`, `n2`, ..., and are appended at the
end of the document (or of the subgraph they were added in).

## Diagrams other than flowcharts

Flowcharts take every edit on this page. These take some of them:

| Diagram | Edits on the drawing |
|---|---|
| [Sequence](sequence.md) | add, rename, move, and delete participants and messages; set message arrows |
| [State](state.md) | add, rename, connect, and delete states and transitions; drag a state into a composite state |
| [Class](class.md) | add, rename, connect, and delete classes and relations; set relation kinds; add and remove members |
| [ER](er.md) | add, rename, connect, and delete entities and relationships; set cardinalities |
| [Requirement](requirement.md) | add, rename, connect, and delete requirements, elements, and relationships; set relationship types |
| [Mindmap](mindmap.md) | add, rename, and delete nodes |
| [Timeline](timeline.md) | add, rename, and delete time periods and events |
| [Pie](pie.md), [quadrant](quadrant.md), [journey](journey.md), [gantt](gantt.md), [kanban](kanban.md), [packet](packet.md) | add, rename, and delete slices, points, tasks, cards and columns, or fields |
| [DOT](dot.md) | add, rename, connect, and delete nodes and edges |
| [PlantUML](plantuml.md) use case, component, and deployment | add, rename, connect, and delete elements and links |

The others are edited in the source pane, with the drawing following. An edit a diagram does not
take is disabled in the menus, with the reason.

## The right-click menu

Right-click the drawing for a menu of what applies to the selection, or to what is under the
pointer:

- Nodes: Shape, Add Node Before or After, Connect To and Connect From any other node, and the
  layout hints below.
- Edges: Line (solid, thick, dotted, invisible), Arrows (at either end, both, none, or a circle
  or cross head), Reverse, Longer and Shorter, Move Earlier and Move Later.
- A subgraph: Add Node inside it, its Direction, Ungroup.
- Empty space: Add Node, the diagram's Direction, Select All, Fit Window.
- Rename and Delete, for the selection.

With several items selected, the menu applies to all of them. An item that would change nothing
is disabled with the reason after it, such as `Move Earlier (nothing before it to swap with)`;
from a key, the status bar says `Can't move earlier: ...` instead.

## Layout hints

Mermaid has no positions, so sirene changes the layout through the source:

- Direction sets `flowchart TD`, `LR`, and so on, or a subgraph's `direction` line.
- Group (secondary-g) puts the selected nodes in a new subgraph; Ungroup removes one and keeps
  its contents. An edge to the subgraph then goes to each of its members (`A & B --> C`).
- Drag a flowchart subgraph by its title, frame, or empty interior to move its contents
  together. Escape cancels a drag. Sirene saves the displacement in a Mermaid comment
  such as `%% sirene-offset 40 -20`. Remove the comment to restore automatic placement.
- Move To moves a node into another subgraph, or out to the top level. Dragging a node onto a
  subgraph does the same. A statement such as `A --> B` moves with the node, and B keeps a
  mention in the subgraph it was in.
- Keep Together adds an invisible `~~~` edge between two nodes, which places them next to each
  other.
- Move Earlier and Move Later (alt-up, alt-down) swap a statement with its neighbor; the layout
  follows statement order. Edge `linkStyle` numbers are updated to match.

## Styles

View > Show or Hide Styles (secondary-i) opens a panel listing the document's classes:

- Check a class to give it to the selected nodes, uncheck to take it away.
- New Class defines a class with a light fill and a blue stroke, gives it to the selected nodes,
  and opens it for editing.
- Edit shows a class's fill, stroke, and text color pickers, the stroke width, and solid or
  dashed lines.

The panel writes `classDef` and `class` statements, so one change restyles every node with that
class.

With edges selected, an Edge section sets their line color, label color, width, and dashes. It
writes one `linkStyle N ...` per edge, replacing any other `linkStyle` that named it (except
`linkStyle default`).

## Moving around

Choose **View > Full Screen Canvas**, click the maximize button in the status bar
or press **secondary-shift-f** to hide the panels and work on the drawing.
You can still pan, zoom and edit. Press **secondary-9** to fit the diagrams.
Click **Esc** in the top right or press Escape to restore the previous panels,
zoom and position. During a drag or label edit, Escape cancels that action first.
If the window was already full screen, it stays full screen when you return.

- Scroll or drag empty space to pan; the arrow keys pan by a step, shift for further.
- On a Mac trackpad, spread two fingers over the drawing to zoom in or pinch to zoom out.
  The point under the pointer stays fixed. No modifier key is required.
- Secondary-scroll zooms. Secondary-= and secondary-- zoom in and out, secondary-0 is 100%,
  secondary-9 fits the window, secondary-8 fits the selection.
- Tab and shift-tab step through the nodes in source order: participants, mindmap nodes,
  timeline periods, and chart items too.
- A drawing larger than the window is zoomed to fit when it is first shown.

### Canvas tools

Click **Canvas** at the lower left of the drawing. Try the two diagrams
in `examples/architecture-diff.sirene`.

- Double-click a project diagram or card title bar, or the title of an
  expanded Mermaid subgraph, to edit the title in place. Click elsewhere or press Enter
  to apply the new title. Escape cancels. Renaming a project
  object leaves the linked filename and document contents unchanged.
- Cmd-double-click (Ctrl-double-click on other platforms) an expanded
  subgraph title to work inside it. Repeat on a
  nested title to go deeper. Click a breadcrumb, **All**, or press Escape
  to go back. **Select All** in focus mode selects only visible items.
- Shift-drag from empty space to add fully enclosed nodes to the selection.
  Option-drag (Alt-drag) a selected node to move the selection as one undoable
  edit. Guides snap to edges, centers and equal gaps between neighbors.
  **Align X/Y** centers nodes on one axis. **Space X/Y** distributes three
  or more nodes horizontally or vertically.
- **Save view 1–3** replaces a camera slot for the current diagram. **Go**
  restores its zoom and position on the shared canvas.
- **Auto fold** temporarily collapses groups below 50% zoom. Zoom back in
  to recover manual folds. Clicking a plus in this overview leaves auto mode.
- **Link nodes** highlights matching nodes on the other diagrams as you select.
  All diagrams already pan and zoom together. Matching uses labels and
  connections and skips ambiguous matches.
- Select a node and click **Note**. Enter saves up to 120 characters.
  Clear the text and press Enter to remove the note. Notes follow node IDs.
- Click **SVG** or **PNG** to export a selected subgraph or selected nodes
  with their internal links and notes. With nothing selected in focus mode,
  these buttons export the focused group.

Save as a Sirene project to keep notes and camera slots. Plain text files
keep them in the window only. Older readers with a strict schema may reject
projects with the optional `extras` field.

## Files

- Secondary-s saves, secondary-shift-s saves as. A save replaces the file through a temporary
  file, keeping its permissions and owner, and a symlink stays a symlink.
- The window title says `(edited)` while there are unsaved changes, and closing or quitting asks
  whether to save them.
- A file changed on disk is reloaded when there are no unsaved edits. Otherwise the status bar
  says so until the file goes back to the saved text; Reload (secondary-r) asks before
  discarding the edits, and Save asks before overwriting the newer file. Untitled documents
  have nothing to reload.
- File > Open Recent lists the last 10 files.

## Create a workspace or project

Choose **File > New Workspace** to start a folder with separate source files.
Give the folder a new name. Reopen it later with **File > Open** and select
`project.sirene` inside the folder. Choose **File > New Project** for a
single self-contained `.sirene` file.

Both commands start with a Mermaid flowchart unless you change **First Diagram** in [Settings > Project](settings.md). When a project
is open, Sirene switches projects in the same window. If you have unsaved edits,
choose Save, Don't Save or Cancel before the new project is created. Sirene also
reuses the welcome screen and untouched Untitled windows. Standalone files stay open.
To bring the current diagrams into a project, use **Save Project As** or
**Save as Folder Project** instead.

You can also open **Project** in the status bar and use the two New
buttons. In an existing project, right-click its root for the same commands.

### Organize the current project

The **File** menu and project right-click menus offer **New Flowchart**,
**New Diagram**, **New Markdown Card** and **New Directory**. For example,
right-click a directory and choose **New Diagram > Sequence** to put a
sequence diagram there. Right-click a diagram title to create a sibling,
or right-click empty canvas space to place a diagram or card at the pointer.

The **Project** menu acts on the active diagram. Use it to rename, duplicate
or delete the diagram, lay out its subgraphs, or fold and expand them.
**Arrange All Diagrams** lays out the whole canvas. To work on another
diagram, right-click its title or its row in the explorer.

**New Workspace** and **New Project** open independent canvases. To organize
the current canvas, use **File > New Directory**, the folder button next to
**Links**, or right-click the project root. Type one name and press Enter.
Click the directory to collapse or expand it. Right-click it to add a
subdirectory, flowchart or Markdown card. To move an existing file, select
its diagram or card, right-click the destination and choose **Move active
file here**. Linked instances move together. The root menu can move the
file back. Use **Remove empty directory** to remove an unused group.

Save to persist changes. A standalone project keeps the tree inside its file.
In a workspace, empty directories live in the manifest. Files create matching
subfolders under `diagrams/`, `notes/` or `assets/` on save. For example, a
note and diagram under **Encoder** use `notes/Encoder/` and `diagrams/Encoder/`.
Moving a file leaves its previous disk copy in place.

## Folder projects and Markdown cards

Open `examples/research-board/project.sirene` for a board with two Mermaid
diagrams and a Markdown note. All three share the same camera. Press
**secondary-9** to see the whole board.

1. Choose **File > Save as Folder Project** and provide a new folder name.
   The folder contains `project.sirene` for layout and relationships,
   `diagrams/` for diagram sources, `notes/` for Markdown and `assets/`
   for PNG and JPEG originals. Open the manifest to return to the board.
2. With the drawing focused, press **N** to create a card and type in the
   source pane. Select a node or subgraph first to attach the card with a
   dotted line. Double-click the body to edit again. Drag the body or title
   to move it. Right-click its Explorer row to collapse, expand or resize it.
   Headings, lists and code fences have lightweight previews. Very long
   notes show a bounded preview and remain complete in the editor.
3. Right-click the project name and choose **Import Files** to copy files
   onto the board. Save to persist them. Later edits to the original imports
   do not change the copies. Use **Add linked instance** on an item for a
   second view of shared content, or **Duplicate Diagram** for a separate copy.
4. Select a source diagram, node, group or card, then right-click another
   Explorer item and choose **Link from selection**. Repeat to unlink.
   Arrows point to diagrams. Dotted lines point to notes and images.
   **Canvas** lists all instances, **Files** groups shared files, and **Links**
   lists incoming and outgoing neighbors. The filter also searches note text.
5. Save with **secondary-s**. If a managed file changes externally while the
   project has unsaved edits, pack a copy before reloading. Removing an
   instance leaves its external file on disk. Renaming changes its display
   name. Keep the managed files at their recorded relative paths.
6. To share a self-contained copy, right-click the root and choose
   **Pack as single file** with a different .sirene filename. Save the
   original folder project first to keep its files up to date.

Folder projects currently allow 64 MiB of content counting repeated instances.
A packed file must also fit the 64 MiB file limit after encoding images.
Full-canvas SVG and PNG exports omit photo pixels and project relationship lines.
Selection exports can include project links but still omit photo pixels.
Use the packed project to retain these. Earlier builds with strict schemas
may reject the new fields.

### Editing directly on the canvas

- In a project, drag the circled **+** on a title bar onto another card,
  image or diagram. Drop on a title bar to link the entire object, or on
  a Mermaid flowchart node or group to follow that part of the drawing.
  The target outline lights up during the drag.
- Drag a flowchart node onto a different diagram to make a project link.
  Option-drag (Alt-drag) a group title to link from that group. Connecting
  nodes within a single diagram still edits the diagram itself.
- Escape cancels a drag. Repeating a project link selects it. Click a curve
  to select it in orange. Backspace or Delete removes it. Right-click it
  to reverse direction, switch between a reference and an annotation, or
  delete it. Drawing undo and redo work until you change the active object.
- Right-click empty canvas space to create a note or flowchart at that
  position, import files, arrange objects or fit the view. Right-click a
  title bar or a card for the Explorer commands, including duplication,
  linked instances and removal. Card menus also offer width and folding.

### Select and export several objects

1. Click a diagram title, then Shift-click other titles or Markdown cards.
   Shift-click again to remove one. Shift-drag from blank canvas to add
   every object touched by the box. Inside a flowchart the same gestures
   still select nodes.
2. Check the selected count beside **Canvas**. Click **PNG** or **SVG**
   there for a cropped image with 16 units of space around the selection.
   **File > Export** and **Copy Image** also use the selected objects.
   When the image contains two or more objects, each keeps its frame and
   title. A single object has no frame or title, including when filtering
   out notes leaves only one diagram.
3. Right-click a selected object and open **Export Selection**. Choose
   **Include Notes** for cards and **Include Connections** for links with
   both ends in the exported set. **Transparent Background** clears the
   page and diagram backgrounds, keeping card fills. These switches apply
   in this window only. Reopen the menu to choose the format.
4. **Export Individually** writes separate PNG or SVG files in a chosen
   folder. Duplicate names receive numbered suffixes. Existing files are
   preserved. Individual files contain only the object body.

Drag one selected header to move the whole group. Right-click a selection
of two or more for **Align Left**, **Align Top**, **Auto Layout Selection**,
**Duplicate Selection** or **Delete Selection**. Duplicated objects link to
their new peers. Backspace and Delete remove selected objects from the
project, which must retain at least one object. Undo reverses a batch in
one step. Escape or the selected count clears the selection.

### Reconnect a line

Click one Mermaid flowchart edge or project link. Drag the hollow circle
to change its start, or the solid circle to change its end. Release over
the highlighted target. Escape or releasing outside a valid target cancels.
Undo and redo treat a reconnection as one edit.

- Within a flowchart, drop on a node or subgraph. The original nodes,
  direction, label and line style are kept. A chain may split into separate
  statements so the other connections stay intact.
- Between project objects, drop on a title bar to attach to the entire object,
  on a note card, or on a flowchart node or group for a precise anchor.
  The link retains its reference or annotation type. Both ends must belong
  to different objects. Duplicate links are refused.

### Project link curves

Links between canvas objects use smooth curves. Drag a card above, below
or beside a diagram to change the connection sides automatically. Dashed
curves lead to notes and images. Solid curves with arrows lead to diagrams.
This also applies to existing project links, including those that start at
a selected node or subgraph. Mermaid keeps its own internal routing.

## Sirene projects

Open `sirene examples/attention.sirene` to compare a baseline with a depth attention variant.

1. Open an existing diagram, a Mermaid file with several flowcharts, or a Markdown file.
2. Choose **File > Save Project As** (secondary-shift-p) and keep the `.sirene` extension.
   This copies the diagrams into a standalone file. Markdown prose stays in the original.
3. The **Explorer** sidebar opens automatically. Click a diagram to center it and edit its
   source. The toolbar beside **Items** lets you add a Mermaid flowchart, duplicate the
   selected architecture, rename it or delete it. Hover over an icon for its label.
   Double-click a diagram name to edit it in place. Click elsewhere or press Enter to finish.
4. Drag the title bars to arrange the diagrams. Click a diagram to edit its source.
5. Save to store all diagrams, their positions, the active diagram and the current view.
   Panning, zooming or switching alone does not trigger a save prompt on close.

Use the magnifying glass to filter diagrams by name or language. A blue dot marks an edited
entry. Expand **Outline** to see nodes in the active graph. Clicking a node selects it on the
canvas and highlights its source. Click the project name to collapse the diagram list.

Toggle the sidebar with **Project** in the status bar, **View > Show or Hide Project**,
or secondary-b. In a regular document the panel lists recent projects and offers
**Save Project As**. In a project, **Fit all** shows the whole canvas and **Delete**
asks before removing the selected diagram. A project keeps at least one diagram.

**Save As** to Markdown writes the diagrams in separate blocks. Saving to a single diagram
format writes only the selected source. Neither conversion keeps project names or layout.
Use the editor's canvas buttons to export the arrangement as PNG or SVG.

### One-click layout

Click **Layout** in the status bar. On a board with several diagrams it arranges
all diagrams. On a single Mermaid flowchart with groups it lays out the groups.

- **Arrange All Diagrams** is also available on the Explorer toolbar and by
  right-clicking the project name. It compares horizontal, vertical and multi-row
  arrangements using the visible canvas size and object dimensions. Project
  links favor nearby notes and a left-to-right or top-to-bottom reading order.
  Resize the window and click **Layout** again to adapt the arrangement. It includes
  filtered-out diagrams and preserves each diagram's source and folds.
  Save a project to keep the positions. Markdown and multi-flowchart files
  keep positions only in the current window.
- **Layout Subgraphs** is available from the diagram's context menu or the
  **Layout** button under **Outline**. It acts on one flowchart, clearing
  manual node and group offsets. Connected groups use Mermaid's graph layout.
  If all nodes belong to independent outer groups, Sirene packs the groups in
  rows or columns and records the new offsets in Mermaid comments. Nested groups stay
  inside their parents. Try it on `examples/attention-groups.mmd`.

Use drawing **Undo** or **Redo** before switching diagrams to restore or
reapply a layout. **Fit All Diagrams** adjusts only the view.

### Explorer context menus

Right-click a project name, the **Diagrams** heading or empty list space to
create a flowchart, open a file, save the project, filter the list, fit the
canvas or collapse the project tree.

Right-click a diagram to focus, rename, duplicate or delete it. The command
applies to the clicked diagram even when the list is filtered. Canceling the
menu leaves your selection unchanged. Deleting a diagram asks for confirmation
and the last diagram cannot be removed.

For Mermaid flowcharts, choose **Set as Baseline** on one diagram and
**Compare with Baseline** on another. The diagram menu also offers **Fold All**,
**Expand All** and **Paste Module** when a module has been copied.
In **Outline**, right-click a group to fold, expand, copy or compare it.
Right-click a node to locate it on the canvas, rename it, copy it or trace
its inputs or outputs.

### Inspecting architectures

Open `examples/architecture-diff.sirene`. In **Explorer**, select **Baseline**.

- **Fold** — Click **−** in the upper-right corner of **Decoder** on the active
  canvas diagram. Click **+** to expand it. You can also double-click the folded node, or click **Decoder** in **Outline**. Canvas controls also
  work in ordinary Mermaid files, where folds last only for the current window.
  **Outline** follows the group hierarchy. **Fold all** and **Expand all** set every
  level at once. Toggling a single parent retains the nested settings. Save
  the project to keep folds. Source text is unchanged. Older readers with a
  strict project schema may reject projects containing the optional `folds` field.
- **Trace** — Select **Self Attention** on the canvas or in **Outline**, then
  click **Up** for inputs or **Down** for outputs. Blue highlights follow all
  reachable connections, including cycles, in the chosen direction. Select
  another node to change the starting point. Unrelated nodes and links fade.
  Click the same button to stop.
- **Path** — Click **Self Attention**, then Shift-click **FFN** in the drawing
  or Outline. Click **Path** to highlight links reachable from the first selection
  that can reach the second, including loops. Order matters.
- **Diff** — Click **Diff** to pin the current diagram, then select **Depth
  attention**. Use **Fit all** to see both diagrams. Green (+) marks additions
  in the active diagram, red (−) marks removals in the baseline, orange (~)
  indicates changed shapes or links, and purple (?) marks uncertain matches.
  Counts include nodes, groups and links. Uncertain items count both sides.
  In the sample, the old direct connection is red and the new depth branch
  is green. Click **Clear** to leave comparison mode.
- **Compare Subgraph** — Right-click the frame or title of **Decoder** and
  choose **Compare Subgraph**. Repeat on the other diagram's **Decoder**.
  Only members and links inside the two groups count. Expand the groups to see
  their contents. Choose **Align modules** for a temporary preview of either
  comparison. It inserts space before matched rows (columns for horizontal
  diagrams) when their order agrees. Crossed or ambiguous matches may remain
  unaligned. Click **Back to canvas** or click the preview to return. The
  original layout and source are preserved.

By default, Diff compares the full Mermaid flowcharts, including folded contents. Expand
groups to inspect internal changes. Unique names match across local IDs,
ignoring case, spaces, hyphens and underscores. Repeated names require unique
incoming and outgoing neighbor names. Renaming a module can appear as removal
and addition. Layout, styling and group membership alone do not determine
matches. Trace and Diff colors are temporary and excluded from exports.

### Arranging and reusing modules

- Hold **Option** (Alt) while dragging a Mermaid node to move it. Attached
  links reconnect and surrounding groups grow if needed. Normal drag still
  creates a connection. Escape cancels the drag. Undo restores the previous
  position. Delete the corresponding `%% sirene-node ID X Y` comment to reset
  a node to automatic layout. Routes may intersect unrelated nodes.
- Click a Mermaid flowchart node. Shift-click to add others. Press **Cmd+C**
  (Ctrl+C on other platforms) or choose **Copy Module**. To copy a whole
  group, right-click its frame and choose **Copy Subgraph**.
- Click the destination flowchart, even in another window. Press **Cmd+V**
  (Ctrl+V) or choose **Paste Module**. Each paste selects the new nodes,
  assigns fresh IDs and can be undone in one step. The system clipboard
  holds Mermaid text with labels, shapes, nested groups and internal links.
  External links, custom styles and manual offsets are omitted.
- You can also paste Mermaid flowchart text such as `A[Input] --> B[Output]`
  directly on the drawing. In source and label fields the shortcuts edit text.
- Click or drag in the bottom-right minimap to navigate a board or a drawing
  larger than the viewport. The outlined rectangle shows the visible area.
  Use **View > Show or Hide Minimap** (secondary-shift-m) to move it out of
  the way. The map hides automatically in small windows.

## Multiple flowcharts in one source pane

In the Sirene editor, paste consecutive Mermaid flowcharts into an untitled document or open
`sirene examples/editor/attention.mmd`. Start each chart on its own line with a header such as
`flowchart LR` or `graph TD`. Each chart has its own node IDs. Click a diagram to jump to
its source. Saving keeps the complete buffer.

This is an editor feature. For use with other Mermaid renderers or Sirene's command line,
put each diagram in a separate fenced Mermaid block as in `examples/attention.md`.

## Markdown files

Open `sirene examples/canvas.md` to try a canvas with Mermaid, DOT and PlantUML diagrams.
Markdown files with two or more diagram blocks open on a shared canvas.

- Click a diagram to show its code in the source pane. Edits apply to the selected block.
  Save writes the whole Markdown file and preserves the surrounding text.
- Drag a diagram's title bar or blank background to move it. Drag between diagrams to pan.
  Hold the secondary modifier while scrolling to zoom around the pointer.
  Fit Window brings the diagrams back into view.
- Positions stay in the current window. Reopening the file lays out the diagrams in source order.
- Use **Canvas SVG** or **PNG** in the status bar to export all diagrams in their current positions.
  File > Export and Copy Image use the selected diagram.
- The status bar shows `Diagram N of M (line L)` with buttons for the previous and next block;
  secondary-shift-] and secondary-shift-[ do the same.
- In a file with no diagram blocks, the first edit adds one at the end, named for the
  language typed (`mermaid`, `plantuml`, or `dot`).
- Save As to a diagram file writes the current block on its own, and Save As of a diagram to a
  Markdown file writes it in a block named for its language.
- Export suggests `notes-N.png`, the name `sirene png notes.md` gives block N.

## Export

- File > Export as PNG (secondary-shift-e) and Export as SVG write the drawing in the window's
  colors, as `sirene png` and `sirene svg` would.
- Secondary-shift-c copies the drawing to the clipboard as a PNG.

## Appearance

View > Appearance follows the system's light or dark mode by default, or forces Light or Dark
for every window. See [Settings](settings.md).

## Fonts

View > Show or Hide Fonts opens a panel with a searchable list of installed families and a text
size, for the source pane and for the diagram. The diagram's font also applies to exports and
copied images. An exported SVG only names the family, so its viewer needs it installed. See
[Settings](settings.md).
