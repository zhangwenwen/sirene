# Keys

Secondary is Cmd on macOS and Ctrl elsewhere. Keys marked "drawing" act only while the drawing
has the keyboard (click it first); while the source pane or a label field has it, Undo, Redo, and
Select All act on that text instead.

## Files and windows

| Keys | Action |
|---|---|
| secondary-, | Open [Settings](settings.md) |
| secondary-n | Add a flowchart to the project, or create a standalone document outside a project |
| secondary-alt-n | New Project (single .sirene file) |
| secondary-alt-shift-n | New Workspace (folder) |
| secondary-o | Open |
| secondary-s | Save |
| secondary-shift-f | Toggle full-screen canvas (Escape to exit) |
| secondary-b | Show or hide the Project sidebar |
| secondary-shift-m | Show or hide the minimap |
| n (project drawing) | New Markdown card attached to a selected node or subgraph |
| secondary-alt-shift-p | Save as Folder Project |
| secondary-shift-p | Save Project As |
| secondary-shift-s | Save As |
| secondary-r | Reload from disk |
| secondary-shift-e | Export as PNG |
| secondary-shift-c | Copy the drawing as an image |
| secondary-w | Close the window |
| secondary-q | Quit |
| cmd-h, cmd-alt-h | Hide sirene, hide the other apps (macOS) |
| secondary-e | Show or hide the source pane |
| secondary-i | Show or hide the styles panel |
| secondary-shift-] | Next diagram block of a Markdown file |
| secondary-shift-[ | Previous diagram block of a Markdown file |

## Editing

| Keys | Action |
|---|---|
| secondary-c / secondary-v (drawing) | Copy selected Mermaid flowchart nodes and paste as new nodes |
| secondary-shift-n | Add a node, linked from the selected node |
| enter (drawing) | Edit the selected item's label |
| backspace, delete (drawing) | Delete selected items. Click empty space inside a Mermaid subgraph to delete it with all its contents, or click a project tile title to remove the entire diagram or card and its links. The last tile and external files are kept. Escape cancels selection. Undo restores the deletion. |
| escape (drawing) | Clear the selection |
| secondary-z | Undo |
| secondary-shift-z | Redo |
| secondary-a | Select every node and edge (drawing), or all text |
| tab, shift-tab (drawing) | Select the next or previous node |
| secondary-g (drawing) | Group the selected nodes in a subgraph |
| alt-up, alt-down (drawing) | Move the selected statement earlier or later |
| ctrl-space (source pane) | Show completions; they also show as you type |
| secondary-click (source pane) | Go to the first mention of the name clicked |

## View

| Keys | Action |
|---|---|
| secondary-= or secondary-+ | Zoom in |
| secondary-- | Zoom out |
| secondary-0 | Actual size |
| secondary-9 | Fit the window |
| secondary-8 | Fit the selection |
| arrows (drawing) | Pan; shift for further |
| secondary-scroll | Zoom by default, or pan when Scrolling is Zoom |

## Mouse

| Gesture | Action |
|---|---|
| click | Select a node or edge, or clear the selection on empty space |
| shift-drag from empty space | Add enclosed flowchart nodes to selection |
| alt-drag a node | Move selected nodes with alignment guides |
| double-click a project title bar or an expanded Mermaid subgraph title | Rename in place. Enter saves, Escape cancels |
| Cmd/Ctrl + double-click an expanded subgraph title | Focus the group, Escape returns |
| shift-click | Add to or remove from the selection |
| double-click | Edit a label; on empty space, add a node |
| right-click | The menu for the item under the pointer or the selection |
| drag from a node to a node | Connect them |
| drag from a node to empty space | Add a node linked from it |
| drag a node onto a subgraph | Move it into the subgraph |
| drag empty space, or scroll | Pan by default. See [Settings](settings.md) to swap scrolling and secondary-scroll. |
