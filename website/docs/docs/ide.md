---
title: "Kalix IDE"
---

# Kalix IDE

<figure markdown>
![](../assets/docs-using-ide/Screenshot_2025-10-10_at_12.16.40_pm.png)
<figcaption>Kalix IDE, with the model text on the left and the schematic on the right.</figcaption>
</figure>

## Interactions

**Rename node** is in the schematic map context menu.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image.png)
<figcaption>Rename in the schematic's context menu.</figcaption>
</figure>

**Show on Map** in the model editor's context menu selects the node you are working on and centres it in the schematic map.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_1.png)
<figcaption>Show on Map in the editor's context menu.</figcaption>
</figure>

Click and drag to select nodes on the schematic map. Then drag to move or Ctrl+drag to rotate.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_2.png)
<figcaption>A rectangle selection on the schematic.</figcaption>
</figure>

**Select nodes** in the schematic map context menu grows the selection from the nodes already selected. With no nodes selected, a selected link counts as the nodes at its two ends. Once a node is selected, the command ignores selected links. It adds nodes to the selection and never removes them. It never adds links.

- **All** selects every node in the model.
- **Upstream** selects every node that flows to the selection.
- **Downstream** selects every node the selection flows to.
- **Connected** selects every node joined to the selection by any chain of links, in either direction.
- **Connected downstream** selects everything joined to the selection without passing through the river above it: the river below, its tributaries, and whatever leaves them.
- **Connected upstream** selects everything joined to the selection without passing through the river below it. In a braided network this adds the branches that leave the upstream reach, and whatever joins those branches.

With nothing selected, the menu shows only **All**.

**Draw a link** by hovering just outside a node until a ring appears, then dragging to the downstream node. The cursor shows when a drop is not allowed (the same node, an existing link or a loop). Esc cancels and Ctrl+Z undoes.

The IDE writes the link as `ds_N = <downstream>` at the first free outlet. If every outlet the node type allows is taken, it re-points the last one instead (`ds_1` for most nodes, `ds_2` for a splitter, `ds_4` for storage). To use a different outlet, edit the `ds_N` numbers in the text.

Press Ctrl+f in the model editor for **find**, or Ctrl+h for **find-and-replace**.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_3.png)
<figcaption>The Find and Replace dialog.</figcaption>
</figure>

**Folding** collapses part of the model text to its first line. Every section folds from its `[header]` and every multi-line value folds from its first line. A `#@region = Title` annotation folds everything down to the next region (see [Annotations](conventions.md#annotations)). Click the markers in the editor's margin, or use **Fold**, **Unfold**, **Fold All** and **Unfold All** on the Edit menu (Ctrl+minus, Ctrl+equals, and the same with Shift). Going to a node, a line, a find result or a lint issue inside a fold opens it, as does undoing an edit made there. Folds are not saved with the file.

**Bracket matching** boxes both brackets of a `()`, `[]` or `{}` pair when the caret is beside one of them. A pair can span the lines of a multi-line value. An unclosed bracket can match a bracket in a later value. Brackets in headers, keys, comments and annotations are not matched.

**Table View** edits node parameters that accept tabular values. Find it in the editor's context menu, or press Ctrl+t.

<figure markdown>
![](../assets/docs-using-ide/image_5.png)
<figcaption>Table View editing a storage node's level-volume-area-spill table.</figcaption>
</figure>

Right-click a location on the map and choose **Copy Location** from the context menu.

<figure markdown>
![](../assets/docs-using-ide/image_6.png)
<figcaption>Copy Location in the schematic's context menu.</figcaption>
</figure>

**Copy image** and **Save image…** in the schematic map context menu give an image of the whole schematic for a report or a presentation. Copy image puts the image on the clipboard, and Save image… writes it to a PNG file. The image holds every node and label, including those outside the window. It is drawn at the current zoom, so zoom in first to spread the nodes out, or zoom out to bring them together. It is drawn with the map's gridlines, node labels and theme as they are set, and without the selection. Each [cluster](#clusters) is drawn as the map shows it, collapsed or expanded, with or without its box. The IDE refuses a schematic too large to draw at the current zoom and shows a message. Zooming out makes it smaller.

Use the **Navigate Back** and **Navigate Forward** buttons to move between locations you have visited in the model file.

<figure markdown>
![](../assets/docs-using-ide/image_7.png)
<figcaption>The Navigate Back and Navigate Forward arrows in the toolbar. The tooltip gives the keyboard shortcut.</figcaption>
</figure>

**Undo and redo in plots.** Buttons in the Run Manager's plotting toolbar undo and redo your plotting actions (data selection, zoom, plot type).

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_8.png)
<figcaption>Undo and redo in the Run Manager's plot toolbar.</figcaption>
</figure>

**Shift + click + drag to zoom** into part of the plot. Use this rectangular lasso zoom to focus on particular events in the hydrograph.

<figure markdown>
![](../assets/docs-using-ide/image_9.png)
<figcaption>A shift-drag zoom rectangle across part of a hydrograph.</figcaption>
</figure>

**Plot on a second Y axis** to compare series of very different sizes. Ctrl+click a series in the plot's key (Cmd+click on macOS), or right-click it and choose **Move to right Y axis**. The series is drawn against its own axis on the right of the plot. The key then lists series under **Y axis (left)** and **Y axis (right)**. Move the last one back and the right axis goes away.

**Each axis has its own menu.** Right-click the plot and open **X axis**, **Y axis (left)** or **Y axis (right)** for **Fit to data**, **Set range…**, **Copy range**, **Paste range** and **Rename…**. The Y axes also have **Auto-range**. An auto-ranged Y axis refits itself to its own series whenever you zoom or pan along the time axis. A manual one keeps the range you gave it. A new right axis starts auto-ranged. The toolbar's auto-range button (the up-and-down arrows) sets every Y axis at once. It is on while every Y axis is auto-ranged. **Set range…** opens one dialog with a row for every axis, and starts on the row of the axis you chose.

**Drag an axis to set its range.** Grab the bottom half of a Y axis to move its minimum, or the top half to move its maximum. On the time axis, the left half moves the start and the right half moves the end. The value you grabbed follows the mouse while the other end stays fixed. Dragging a Y axis, or pasting or typing a range for it, turns off that axis' **Auto-range**. Double-click a Y axis to fit it to the data in view, or the time axis to show the whole record.

**Rename an axis title.** Double-click an axis title, or choose **Rename…** from that axis' menu, and type a new title. An empty title returns the axis to its default. The X axis' default names what it shows, such as **Time**. The Y axes' default names what the plot type draws, such as **Cumulative Value**. A Y axis title you type stays when you change the plot type. An X axis title stays too, unless the new plot type changes what the X axis shows, such as from time to exceedance probability. Then the X axis returns to its default. In the Run Manager, each plot tab has its own titles. Undo reverses a rename. **Duplicate** on the tab's right-click menu copies the titles to the new tab. **Reset** on the same menu clears them. Titles are not saved when the IDE closes.

The **Parameter Sheet** shows node properties in a table. Filter by node type and name. It suits model review and bulk edits. Find it in the Tools menu.

<figure markdown>
![](../assets/docs-using-ide/image_10.png)
<figcaption>The Parameter Sheet, filtered to unregulated_user nodes.</figcaption>
</figure>

Open **Auto-complete** from the context menu, or press Ctrl+space. Suggestions include data references and model result references. The list filters as you type and is context aware.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_11.png)
<figcaption>Auto-complete suggesting data references for an inflow node.</figcaption>
</figure>

**Cut/copy/paste** nodes in the schematic map using the context menu or keyboard shortcuts. Paste puts the nodes on the schematic at the coordinates where you opened the context menu. They appear in the model text immediately below the section that holds the cursor. To paste below a particular node, click that node first to place the cursor there.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_12.png)
<figcaption>The schematic's context menu on a selection of nodes: Cut, Copy and Paste.</figcaption>
</figure>

Press Ctrl+f to **Find node** on the map, or use the button in the toolbar.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_13.png)
<figcaption>The Find Node dialog.</figcaption>
</figure>

**Linting** warnings and errors highlight issues with the model file before it runs.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_14.png)
<figcaption>A lint error: a link to a node that does not exist.</figcaption>
</figure>

**Undo and redo** are in the Edit menu.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/image_15.png)
<figcaption>Undo and Redo in the Edit menu.</figcaption>
</figure>

Right-click a downstream link and use **Go to Node Definition** to go to that node.

<figure markdown>
![](../assets/docs-using-ide/image_16.png)
<figcaption>Go to Node Definition on a ds_1 line.</figcaption>
</figure>

To edit a model from a terminal, **launch the IDE from the terminal** and pass in the name of the model file.

<figure markdown>
![](../assets/docs-using-ide/image_17.png)
<figcaption>Launching the IDE from a terminal with a model file: kalixide model.ini.</figcaption>
</figure>

Create custom colour palettes with the **Plot Palettes** button in the plotting toolbar. Click the line sample in the key to change the colour and style of that line. The key grows as wide as the plot to fit a long series name. Hover over a name that is still cut short to read it in full.

<figure markdown>
![](../assets/docs-using-ide/image_18.png)
<figcaption>The Plot Palettes dialog. A palette is a numbered list of colours and strokes.</figcaption>
</figure>

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/92a32e80-6483-4366-ad2c-563768393bbd.png)
<figcaption>Picking a line colour from the plot key.</figcaption>
</figure>

## Clusters

A **cluster** groups nodes on the schematic. You can shrink a cluster to one icon (**collapsed**) and open it again (**expanded**), like a minimised window. This makes a large model easier to read. A cluster is a name in a `#@cluster` [annotation](conventions.md#annotations) above the header of each node in it. Only the IDE reads the annotation.

**Make and change clusters** from the schematic's context menu. Select some nodes and choose **Create cluster…**. The same menu offers **Add to "x"** (or **Add to cluster ▸** when there is more than one cluster to choose from), **Remove from cluster**, **Rename "x"…** and **Disband cluster**. Disband keeps the nodes and removes only their `#@cluster` lines. An item says **clusters** when it acts on more than one. Each is one edit to the model text. None asks for confirmation, and Ctrl+Z undoes it. A node is in at most one cluster, so Create and Add move it out of its old cluster. Renaming a cluster to a name already in use merges the two. You can also type or edit the `#@cluster` lines in the text.

**A collapsed cluster** is drawn as one icon at the centre of its members. The icon is a small stack of cards showing how many members the cluster has, with the cluster's name below. Links to its members are drawn to the icon. An expanded cluster draws its members as usual, on a grey box with its name and a small copy of the icon at the top left. Every cluster is collapsed when a file is opened, and so is a new one. Right-click for **Collapse cluster**, **Expand cluster**, **Collapse all clusters** and **Expand all clusters**. The expanded state of each cluster is not saved.

<figure markdown class="kx-figure--plain">
![](../assets/docs-using-ide/clusters.png)
<figcaption>The farm cluster collapsed into one icon, and the dam cluster expanded on its box, with its name and a small icon at the top left.</figcaption>
</figure>

**Select, move and delete a cluster.** To select a whole cluster, click its icon when it is collapsed, or its name or small icon when it is expanded. The editor goes to its first member. Shift-click adds the cluster to the selection, or takes it away. Drag to move every member. While you drag or rotate, the members of a collapsed cluster show as dotted outlines. A rectangle selection takes a collapsed cluster whose icon's centre lies inside it. **Select nodes ▸ Cluster** adds the rest of a selected node's cluster. Delete, Cut, Copy and rotate act on every member of a selected cluster. Rotate needs two things selected, and a collapsed cluster counts as one. If a selection takes only some of a collapsed cluster's nodes (by **Find node** or **Show on Map**, for example), the cluster expands so they can be seen.

With node labels or cluster boxes hidden, an expanded cluster has no name or small icon to click. Select one of its nodes and use **Select nodes ▸ Cluster** instead. The links drawn to a collapsed cluster cannot be selected, and a link cannot be drawn from or to its icon. Expand the cluster first.

**Paste** on the map keeps the `#@cluster` line. A pasted node joins the cluster of that name, which expands to show it. Text pasted into the editor joins the cluster too, but does not expand it.

**Show or hide cluster boxes** with the button beside the node-label button on the map's own toolbar, or with View > Show Cluster Boxes. With boxes hidden, an expanded cluster shows only its nodes, and collapsed clusters are unchanged. Each open map keeps its own setting, which is not saved. File > Preferences > Editor > Node Diagram sets whether a new map starts with boxes shown. A cluster's name shows and hides with the node-label button. With labels hidden, a collapsed cluster shows its name when the mouse is over it.

Cluster names follow the [node name](conventions.md#node-names) rule. Matching ignores case, so `teemburra` and `Teemburra` are one cluster. The linter warns about an invalid cluster name, a node with two `#@cluster` lines, and one cluster spelled with different capitals.

## Themes

You can set separate themes for the Editor Syntax, the Node Palette and the Application Window.

<figure markdown>
![](../assets/docs-using-ide/Screenshot_2025-10-10_at_12.16.40_pm.png)
<figcaption>The Light theme, the default.</figcaption>
</figure>

<figure markdown>
![](../assets/docs-using-ide/Screenshot_2025-10-10_at_12.15.30_pm.png)
<figcaption>The Keylime application theme with the Nemo syntax theme.</figcaption>
</figure>

<figure markdown>
![](../assets/docs-using-ide/Screenshot_2025-10-10_at_12.18.17_pm.png)
<figcaption>The Nemo theme, with a warm editor and map in a blue application window.</figcaption>
</figure>

<figure markdown>
![](../assets/docs-using-ide/Screenshot_2025-10-10_at_12.17.05_pm.png)
<figcaption>The Dracula theme, a dark editor and map with its own node colours.</figcaption>
</figure>

## Run Manager

The Run Manager lists runs and loaded datasets and plots their time series.

<figure markdown>
![](../assets/docs-using-ide/image_19.png)
<figcaption>The Run Manager, with runs and loaded datasets at top left, time series below and the plot on the right.</figcaption>
</figure>

**Load a data file** by dragging it into the Run Manager window, from the file tree or from your system's file explorer. It appears as a dataset beside the runs. A [Pixie file](input-data.md#pixie-binary-files-pxy) is read one series at a time, when each series is plotted, so a large results file opens quickly.

### Runs in the status bar

Each run you start gets a ring at the right-hand end of the main window's status bar. You can start a second run while the first is still going, and each has its own ring. Starting a run opens no window and leaves the keyboard in the editor.

- The ring fills clockwise as the simulation progresses.
- A finished run shows a full green ring with a tick.
- A failed run shows a red ring with a cross.
- A stopped run shows a grey ring with a square.

Hover over a ring to see the run's name, model, state, elapsed time and id. A failed run's tooltip also gives the error. Click a ring to open the Run Manager with that run selected.

Right-click a ring for its menu. The menu holds only the items that apply to the run:

- **Stop** stops a run that is still going. The results up to that point stay available.
- **Copy error message** copies a failed run's error to the clipboard.
- **Remove** closes the run's engine, discards its results and removes it from the Run Manager. Removing a run frees the memory its results held.

The ring of a finished or failed run stays until you next look at the runs. Bringing the Run Manager forward or opening the run list counts as looking, and clears every such ring. Using a ring's menu does not count. A run you stop yourself leaves no ring, and neither does a run that ends while the run list is open.

A run that is still going always has its ring. Finished runs share the rest of six places, and the oldest finished ring goes first.

The button beside the rings opens the run list, which holds every run the Run Manager holds, newest first. The number on the button is the count of runs still going. Each row has **Stop** and **Remove** buttons, and clicking a row opens the Run Manager with that run selected. Right-click a row for the same menu as its ring. A long model name is cut short in the list. Click the button again to close the list.

A status message too long for the status bar is cut short so that the rings stay visible. Hover over the message to read all of it.

**Last run** in the Run Manager is the finished run that you started most recently. A stopped or failed run is never the last run.

### Plot, Stats and Data views

Each plot tab has three views. Switch between them with the toggles at the left of the tab's toolbar:

- **Plot** (the default) draws the ticked series.
- **Stats** gives one row of statistics per series.
- **Data** shows the plotted values as a table in export format, with one row per timestamp and one column per series.

The three views show the same tab. They share its ticked series, aggregation, masks and plot type, so switching view changes none of them. Undo and redo cover changes made in any view.

In the Data view the first column is the row's date. For an exceedance plot it is the percentile, and for a double-mass plot it is the cumulative reference. A cell is blank where a series has no value on that row, as `Save Data` writes it. Right-click the table for **Find…** (Ctrl+f, then F3 or Shift+F3 for the next or previous match) and **Copy**, which copies the selected cells tab-separated for pasting into a spreadsheet. `Save Data` here saves what the table shows, in the same formats as from the Plot view.

### Filtering the Timeseries tree

Type in the box above the **Timeseries** tree to show only the series you want. Each series is matched on its full name (such as `node.inflow_3.ds_1`) and on its source (such as `Run_2` or `flows.csv`). Case is ignored.

| You type | Shows |
|----------|-------|
| `inflow` | Every series whose name or source contains `inflow`. |
| `inflow_*.ds_1` | `ds_1` of every node named `inflow_…`. `*` matches anything, dots included. `?` matches one character other than a dot. |
| `inflow *.ds_1` | `ds_1`, and not `ds_10`, of every inflow node. Spaces separate terms, and a series shows only if it matches all of them. |
| `inflow !dummy` | Every inflow series except those with `dummy` in the name. `!` excludes whatever a term matches. `!dummy` on its own shows everything else. |
| `"qu art"` | A name with a space in it. Quotes keep it one term. Wildcards still work inside quotes. |
| `/inflow_[34]\.ds_1$/` | A regular expression (regex), written between slashes. It may contain spaces. Write `\/` for a slash. |
| `Run_2` | Series whose name or source contains `Run_2`, so the run `Run_20` too. `/^Run_2$/` picks Run_2 alone, and `Run_2 inflow` narrows to its inflow series. |

A term with `*` or `?` must match whole parts of the name, between dots. `inflow_*.ds_1` matches `node.inflow_3.ds_1` but not `node.inflow_3.ds_10`. A term without them matches anywhere, so `ds_1` matches both.

If the filter cannot be read (a quote or regex left open, a `!` with a space after it, or an unclosed bracket in a regex), the box turns red and its tooltip gives the reason. The tree keeps the last filter that worked until you fix it. A valid filter that matches nothing shows "No series match the filter".

The filter only changes what the tree shows. Ticking a folder while filtering ticks only the series you can see, which makes it quick to plot every match. Series you ticked before filtering stay plotted even when the filter hides them.

### Derived series

A **derived series** is the point-by-point sum of series from one source: a run, the **Last run**, or a loaded dataset. Use one to total the flows through several nodes, or the demands of a group of users.

**Make a derived series** in the **Timeseries** tree. Either select the series to sum and right-click **Sum selected…**, or tick them and right-click **Sum checked…**. Then give it a name of letters, digits and underscores. A suggestion such as `sum_1` is filled in. Both items are greyed until there are at least two series to sum. Ticking suits summing all but a few series. Tick everything, then untick the ones to leave out.

- Selecting (or ticking) a folder such as `node.mygr4j` sums every series under it, as the tree shows it. Use the filter to narrow what is summed, for example to every `ds_1`. Only the series the tree shows are summed.
- When the selected series come from several sources (for example `Run_1` and `Run_2`), Kalix makes one derived series per source, each summing that source's series, so totals can be compared across runs. Every source must include every selected series, so series from a run and from a loaded dataset cannot be summed together.
- A derived series can be an input to another derived series of the same source.
- The series must have identical timestamps. A point missing in any input is missing in the sum.

Derived series appear under **Derived series** in the Run Manager's source tree, grouped by source, and as `derived.<name>` in the **Timeseries** tree, where they plot like any other series. A new series is ticked and plotted. If the filter would have hidden it, the filter is cleared. Hover over a derived series in the source tree to see what it sums.

`derived.` is a Run Manager label and not a model namespace, so a model expression cannot refer to `derived.sum_1`. To have the model itself record a total, define it in a [`[var.*]` block](vars.md).

**Derived series of Last run** are recomputed whenever a new run completes. Inputs are recomputed before anything made from them. If the new run cannot supply an input (for example, a series is missing), the derived series is cleared and its row in the Stats view gives the reason. It comes back when a later run can supply it. If the run that is Last is removed, Last moves to the newest remaining run and its derived series follow.

**A derived series lasts as long as its source.** Removing a run or a dataset removes its derived series too, as it does the run's other series. To keep a total past its source, save it first. Derived series also last only for the session.

**Manage derived series** from the source tree. Right-click a derived series to **Copy inputs** (its inputs to the clipboard, one per line), or to **Save…**, **Rename…** or **Delete** it. Right-click a group to save or delete all of its derived series, or **Derived series** itself to delete every derived series. Derived series save as CSV, compressed CSV (`.csv.zip` or `.csv.gz`) or Pixie, with one column per derived series.

## Error log

A message in the status bar is replaced by the next one, and an error dialog is gone once you close it. The IDE keeps every error it has shown you this session in an **error log**. Once there is an error, an info icon appears at the left of the status bar, with the number of errors beside it. Click the icon to open the log in a tab. Each error is one line with the time it was shown, and the tab fills in as more arrive. Select and copy from it like any other text.

The log is read-only and lasts only for the session. It is not saved anywhere, so copy out what you want to keep. Right-click the icon to **Clear** the log. The icon goes until the next error.

## Docking

Fn+F9 reveals the docking features of the main window. While holding Fn+F9, look for the blue handles at the top left of the schematic editor and the text editors. This feature is in alpha.

## Kalix IDE preferences

Preferences are saved automatically in the `./app/kalix_prefs.json` file, relative to your KalixIDE executable. Some can be set at File > Preferences, and the others are settings remembered from your last session.
