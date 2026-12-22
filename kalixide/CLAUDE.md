# Claude Development Notes

This file documents key implementation details and architectural decisions for the KalixIDE Java application.

## About Kalix

Kalix is an open source hydrological modeling platform with a Rust simulation engine and Java IDE. Key features:

- **Node-link architecture** for directional network-based hydrological modeling
- **Performance-first design** targeting 10x speed improvements over existing solutions
- **Visual model building** with synchronized graphical and text editing
- **Git-compatible formats** (TOML/JSON models, CSV data)
- **Cross-platform** support (Windows, macOS, Linux)

### Core Components
- **Simulation Engine**: Rust backend for performance and memory safety
- **IDE Application**: Java Swing with manager-based architecture
- **Model Formats**: Human-readable TOML/JSON with version control support
- **Communication**: JSON-based STDIO protocol between IDE and CLI

## Key Architecture Components

### Preference System (September 2025)
Hybrid preference system with portable configuration:
- **File-based preferences** (`kalix_prefs.json`): Shareable team settings
- **OS-based preferences**: Machine-specific UI state (window positions, etc.)
- **Pure Java JSON implementation**: No external dependencies
- **Cross-platform folder access**: System → Locate Preference File menu

Key files: `PreferenceManager.java`, `PreferenceKeys.java`

### Terminal Launcher (System → Terminal)
Cross-platform "open a terminal at this folder" feature, designed to be call-site agnostic so it can be driven from the System menu (current model's folder) or the file-tree context menu (any clicked path).
- **`TerminalLauncher`**: Swing-free, no app state — a pure function of its `File` argument. `openTerminalAt(File)` resolves the path via `resolveFolder` (file→parent, null→home) and dispatches on the `Platform` enum, returning the folder actually opened.
- **`TerminalActions.launchAsync(parent, pathOrFolder, status)`**: the reusable UI wrapper — runs the launcher off the EDT (`SwingWorker`), then reports status / shows an error dialog. Every call site uses this.
- **Availability**: `isOnPath` scans `$PATH` directly (no `which`/`where`/`--help` subprocess) — eliminates pipe-buffer deadlock and accidental GUI launches by construction.
- **macOS**: `osascript` with `on run argv` + `quoted form of` — the path/activation are passed as argv items, never interpolated into the script, so apostrophes/spaces are safe. Honors `FILE_MACOS_TERMINAL_APP` (Terminal/iTerm scripted; others via `open -a`).
- **Activation command**: per-platform `FILE_TERMINAL_ACTIVATION_{WINDOWS,MACOS,LINUX}` keys (e.g. `conda activate env`), resolved by `getActivationCommand()`. Windows falls back to the legacy `FILE_PYTHON_TERMINAL_COMMAND` (`extractLegacyActivation`) when unset. Linux `exec "${SHELL:-bash}"` respects the user's shell.

Key files: `TerminalLauncher.java`, `TerminalActions.java`; tests in `TerminalLauncherTest.java`

### Pixie Format (.pxy)
A Pixie file is one binary file of records, with a codec per block. The byte-level
reference is `docs/pixie-format.md` at the repository root.
- **`io.pixie` is the format**: `PixieFile` walks the records and reads one series at a
  time, `PixieFileWriter` writes them, `PixieFileWriter.writeAll` writes whole series as the engine's
  `write_file` does, and `PixieCodec` holds the codecs (`raw`, `px1`, `lz4s`). It mirrors the engine's `src/io/pixie/` and produces the same bytes for the same
  calls. `PixieFixtureTest` holds both directions to
  `src/tests/example_data/pixie/shared_fixture.pxy`, which an engine test pins, so a change
  to the format or an encoder on either side fails one of the two suites. Change both
  together.
- **`io.PixieReader` / `io.PixieWriter` are the IDE's boundary**: they turn the file's start
  and step (epoch SECONDS) into `TimeSeriesData` (epoch milliseconds per point) and back.
  A file holds one regular step, so the writer fills a series' dropped points with NaN and
  refuses a series with a point off its grid. It changes no value and moves none.
- **`PixieStore`** serves series lazily and keys them by `PixieSeriesKey` (file, generation,
  series number). A file stays open while any of its keys is held, and the garbage
  collector takes it once none is. So a caller that will ask again keeps its key, a caller
  that holds a file's series for a long time keeps its keys so that other windows share
  them, and nothing is ever closed.
- **A `.pxy` document is read-only**: the file is binary and has no text side.
- **`get_result` uses the same codecs**: the reply's `codec` field names one, the payload is
  one block of it, and the metadata gives the start, timestep and count
  (`TimeSeriesRequestManager.decodePixiePayload`).
- **The old pair (`.pxt` + `.pxb`) is not read or written by the IDE.** It is refused by
  name wherever data is opened, loaded, linted or saved (`PixieFormat.isOldPixieName`), with
  the `kalix convert` command that brings it into `.pxy`.

Key files: `io/pixie/PixieFile.java`, `io/pixie/PixieFileWriter.java`, `io/pixie/PixieCodec.java`, `PixieStore.java`

### Source Result CSV Format (.res.csv)
eWater Source result export: an extended header before a normal date-indexed CSV body, split by marker lines `EOM` / `EOC` (then series count + one attribute row per series) / `EOH` (data follows).
- **Marker-driven** (preamble varies by version); per-file `Missing data value` → NaN; header buffered, data streamed.
- **Double-extension trap**: test `.res.csv` *before* `.csv` everywhere (dispatch, file filters, `InputDataRegistry` reader order).
- **Write** is wired into the plot "Save Data" only; the Run Manager "Save Results" delegates to the kalixcli engine, so it can't emit `.res.csv`.

Key files: `SourceResCsvImporter/Exporter/Header`, `SourceResCsvHeaderReader`, `ResCsvSegmenter`, `SourceResCsvFormat`.

### Dataset Series Naming & Tree Hierarchy
`OutputsTreeBuilder` splits series names on `.` into tree levels. Two separated responsibilities:
- **Segmentation (per-format)**: importers emit raw hierarchy segments on `NamedSeries.path()` — flat formats use `NamedSeries.dotted()` (split on `.`); res.csv uses `ResCsvSegmenter` (`dedupeConsecutive([WaterFeatureType, Site] + Structure.split("@"))`).
- **Sanitise + join (generic)**: `DatasetLoaderManager.composeDatasetSeriesName` sanitises each segment (`[^a-zA-Z0-9]→_`) and joins with `.`; segments are opaque (no re-split).

Loaded names carry no `file.<filename>` prefix, so they collate with runs by name; the file stays distinct via `DatasetSeries.datasetId` (absolute path). Note: run output names are *not* sanitised (engine keys off them) but dataset names are — so collation matches for identifier-style names, not for node names with spaces/punctuation.

### Custom File Dialogs (July 2026)
`com.kalix.ide.filedialog` — `KalixFileDialog` replaces `JFileChooser` (builder API:
`openFile/saveFile/chooseFolder(window)…show()` returning `Optional<File>`).
- **Performance doctrine**: one batched background enumeration per directory
  (`DirectoryLister`: `walkFileTree` depth-1 harvests attributes from the listing itself,
  incremental sorted batches to the EDT, cancellable handles) and zero per-entry I/O at
  render time — this is the anti-`JFileChooser`, built for network drives.
- **Visual language**: entries render via `io.FileVisuals`, the shared glyph/colour mapping
  also used by the project tree (per `ADR-0007`).
- **Views**: list (table) and macOS-style Miller columns, user-switchable, persisted.
- **Sidebar**: pinned folders (file-based prefs — team-shareable), places, volumes
  (path-derived names only; no shell display-name calls), recents (OS prefs).
- **Multi-select**: `.multiSelect()` on open dialogs, shown with `showAll()` (returns
  every pick) rather than `show()`. Both views select multiply and preserve the whole
  selection across the incremental listing batches.
- **File types**: `.filters(…)` in both open and save mode, same footer slot. Both lists end
  with "All files"; opening *defaults* to it (modellers live among mixed inputs), saving
  leads with the caller's first type and offers it as an escape hatch — it declares no
  extension, so picking it leaves the typed name exactly alone. **The extension is the
  single source of truth for the format** — the save combo only ever *sets* it, so callers
  read the format off the chosen file's name and a deliberately typed extension always wins.
  `SaveNameExtensions` holds those rules as pure, tested functions (multi-part suffixes
  like `.res.csv` make this more than "cut at the last dot").
- **Where a dialog starts**: `.startIn(dir)` says which folder to show. `.startSelecting(entry)`
  opens on an entry selected among its siblings, so accepting at once gives it back; Open
  Folder uses it to reopen on the open folder.
- **Selecting by name**: a view asked to select a name keeps the request in a
  `PendingSelection` until the listing shows it. The request ends when the entry is found,
  the listing completes, the user selects something, or the view moves on. Both views use it;
  do not keep a pending name in a view's own field.
- **The columns' trail** ends at the folder the user last went to. A folder back along the
  trail is already selected, so clicking it fires no selection event; `endTrailAtSelection`
  handles that click, and Left.
- **Migration complete (August 2026)**: no `JFileChooser` remains outside this package.
  New file/folder pickers must use `KalixFileDialog` — its entry points take any
  `Component` and resolve the owning window themselves.

Key files: `KalixFileDialog.java`, `DirectoryLister.java`, `FileVisuals.java`

### Project folder (#512)
- `document/ProjectFolder` holds which folder is open, and is the only thing that does. It
  owns no window and reads no preference, so it exists before any UI is built.
- Everything else follows it by change listener: `ProjectTreePanel` shows the folder's tree,
  or `NoFolderPanel` when none is open; `DocumentTabPane` and `DocumentWorkspaceView` relabel,
  because same-named documents are told apart against the project folder; one listener in
  `KalixIDE` saves the folder for the next launch and lists it under Recent folders.
- A consumer that only needs the folder when it acts takes `projectFolder::get`. Do not read
  it through the tree.
- `KalixIDE.openProjectFolder` holds only what belongs to a folder the user asked for: showing
  the tree region, and the status line. The folder restored at launch leaves the region as
  the user left it, so that does not belong in a listener.
- The region is shown with no folder open (it follows `ui.treeCollapsed`), and File > Close
  Folder returns to that state.

Key files: `ProjectFolder.java`, `ProjectTreePanel.java`, `NoFolderPanel.java`

### Runs (ADR-0037)
- `runs/RunRegistry` owns every model run, and is built with the application in `KalixIDE`. A `Run` is created by `RunRegistry.launch` when the modeller presses Run, before any engine process exists. A launch that fails is a failed run.
- A run's id is a `RunId`: the uid of its engine session, which the IDE generates (`cli/SessionUid`) and passes as `kalix new-session --uid=<uid>`. The session key, the result cache's key and `RunSeries.runId` are that one id. A run's name (`Run_N`, or what the modeller typed) is a label and is never a key.
- A run's state is a `RunState`, stored on the run. `RunModelProgram` reports each transition to a `RunProgramListener`, and `SessionRunEngine` reports an engine that exits. Do not read a program or a session to learn how a run is going.
- Views are `RunListener`s on the registry, and its events arrive on the EDT. The Run Manager's tree (`RunTreeController`) is one. A view does not discover runs or keep a copy of a name or a state.
- The registry is EDT-confined. Engine reports cross to it through the executor it was built with. A report for a run that has ended or been removed is dropped, so nothing else guards against a late one.
- Rename, stop and remove go through the registry. Remove works in any state and ends the engine by `SessionManager.disposeSession`.
- "Last run" is the done run launched most recently. `RunRegistry.lastDone` is the one place that rule is written, and `LastRunTracker` is told which run it is. The node under "Last run" holds a `managers/LastRunAlias`; `LastRunAlias.runBehind` gives the run for either kind of node.
- A run's cached results stay good while the run is held, since a session carries one run. Clear them only when the run is removed.
- What happens to a session is reported by its owner: the registry for a run's (`RunStatusMessages`), the Optimiser for an optimisation's. `StdioTaskManager` reports nothing.
- `windows/RunManagerPresenter` is the main window's handle on the Run Manager window. It builds the window when first asked and keeps it. The window has no static entry points; give it what it needs through the presenter's constructor.
- A run records the model it came from as a `document/ModelOrigin`. `ModelOrigin.now` gives that model as it is now, which is what "Show model changes" compares a run with.
- A test builds a run in a given state with `TestRuns.inState`, and ids with `TestRunIds.of`.
- The Optimiser does not use the registry yet. It keeps `SessionTreeBookkeeping` until it does.
- `runs/RunAttention` owns which ended runs the modeller has yet to look at. It is view state, so it is not on the run (ADR-0037 §7). It tells its listeners after every change to a run or to what is seen, so a view of the runs wanting attention listens to it alone and not to the registry as well.
- `runs/RunActions` is the one implementation of stop, remove, copy error message and reveal. The Run Manager's menu, the rings and the run list each build their own items over it. It asks the modeller and reaches the clipboard through a `RunPrompts`, so a test drives it with `FakeRunPrompts`.
- A run state has one colour, `StatusColors.forRun`, for the tree and the rings alike.
- A component with both a click action and a context menu takes `components/PrimaryClickListener` beside `PopupTriggerListener`. On macOS a Ctrl+click is the primary button and the popup trigger, and `isPopupTrigger()` is never true on the click event itself.
- `statusbar/StatusBar` is the main window's status bar. `RunStrip` holds a ring (`RunRingIcon`) for each run wanting attention: every run that is going, and ended runs in what is left of `MAX_RINGS`. `RunListButton` opens the list of every run in a window of its own, which the button toggles. The list is a live view while open and not a context menu, so ADR-0025 does not apply to it. Its rows are `RunListPanel`, which is built without a window and so is tested. It makes new rows only when the runs themselves change: a row rebuilt on a progress report would lose a press on its button.
- There is no shared progress bar. Optimisation progress is shown in the Optimiser window only, until optimisations join the registry.

Key files: `runs/RunRegistry.java`, `runs/Run.java`, `runs/SessionRunEngine.java`, `cli/RunModelProgram.java`, `windows/RunTreeController.java`, `statusbar/RunStrip.java`, `statusbar/RunListButton.java`

### Manager Pattern Architecture
Comprehensive refactoring using manager pattern:

**Code Reductions:**
- PlotPanel: 910 → 246 lines (73% reduction)
- FlowVizWindow: 817 → 412 lines (50% reduction)

**Manager Classes:**
- `CoordinateDisplayManager` - Mouse hover display with binary search optimization
- `PlotInteractionManager` - Mouse interactions, zooming, panning, context menus
- `FlowVizMenuManager` - Menu system and keyboard shortcuts
- `FlowVizDataManager` - CSV/Pixie import/export with progress tracking

**Architecture Benefits:**
- Callback-based communication for loose coupling
- Performance optimizations (60 FPS throttling, O(log n) lookups)
- Enhanced testability through separation of concerns

### Text Editor Component Hierarchy
All text editor components extend a base class hierarchy for consistent behavior:

```
RSyntaxTextArea (library)
    └── KalixTextArea (abstract base)
            ├── KalixIniTextArea (INI file editing)
            └── KalixPlainTextArea (plain text/logs)
```

**KalixTextArea** (base class) provides:
- Monospace font configuration via FontManager
- Font metrics that follow the screen: `paintComponent` re-applies the font whenever the
  scale the cached metrics were measured at differs from the scale of the screen the editor
  is on, first paint included (issue #162). This is the one place metrics are kept in step
  with the screen; the Javadoc on `paintComponent` says why not `addNotify` or the
  `graphicsConfiguration` property.
- Common settings (anti-aliasing, tab handling)
- Theme colours from `themes/EditorTheme.java`, applied in `updateUI` and `addNotify`:
  one RSyntaxTextArea `Theme` built from the look-and-feel's keys, gutter and folds
  included, with the effective syntax palette for INI editors only (`hasSyntaxPalette`), so
  logs paint in the plain foreground. Look-and-feel colours are copied to plain `Color`s:
  a `UIResource` handed to the gutter is replaced by its own panel defaults later in the
  same walk. A theme or syntax-palette change is therefore just
  `FlatLaf.updateUI()`, which walks every window; no window, manager or registry keeps a
  list of editors to re-theme (#509 was the optimiser window's editors missing such a
  list). The library writes its own white defaults in its constructor, so the theme is
  applied at the end of `initializeBase`, not only in `updateUI`.
- One `WeakRegistry` of live instances (`utils/WeakRegistry.java`, shared with
  `VirtualTextArea`): `updateAllFontSizes` reaches every editor. Windows do not keep
  registries of their editors.
- A caret that opens the collapsed fold it is moved into, by a programmatic move or by
  undo/redo (see Folding below)

**KalixIniTextArea** adds:
- Kalix INI syntax highlighting
- Folding by `KalixIniFoldParser`, rebuilt as soon as text is set

**KalixPlainTextArea** adds:
- No syntax highlighting (SYNTAX_STYLE_NONE)
- Suitable for logs and plain text display

**Usage:**
- For INI editing: Use `KalixIniTextArea` or `KalixIniTextArea.createReadOnly()`
- For plain text: Use `KalixPlainTextArea` or `KalixPlainTextArea.createReadOnly()`
- Never instantiate raw `RSyntaxTextArea` directly

Key files: `KalixTextArea.java`, `KalixIniTextArea.java`, `KalixPlainTextArea.java`

### Text Editor with RSyntaxTextArea
Enhanced text editor using manager pattern:
- **Uses KalixIniTextArea**: Inherits the font configuration and screen-aware metrics
- **Manager classes**: `TextSearchManager`, `TextNavigationManager`, `FileDropManager`
- **Features**: Mark occurrences, current line highlighting, Ctrl+F/Ctrl+H shortcuts
- **Bracket matching**: RSyntaxTextArea matches only characters its token maker lists in
  `getBracketPairs()` and emits as `Token.SEPARATOR`, searching across lines.
  `KalixIniTokenMaker` lists `()` and makes them separators in values and continuation
  lines only, so headers, keys, comments and annotations never match; the CSV token maker
  lists none. `EditorTheme` paints separators in the value colour. `KalixIniTextArea` turns
  matching on, without the library's popup of an off-screen matched line.

### Node Styling and Navigation
Enhanced map visualization:
- **Theme-specific text styling**: Font size, colors, positioning per theme
- **Click-to-navigate**: Click nodes to scroll to definitions in editor
- **Smart interaction**: 5px tolerance for click vs drag detection
- **Mouse event fix**: Proper separation of click navigation and drag operations

Key files: `NodeTheme.java`, `TextCoordinateUpdater.java`

### Annotations (ADR-0010)
A `#@key = value` line at column zero is an annotation: a comment the IDE reads and
the engine never does. `IniSyntax.annotation()` is the only lexer for it, and to every
other `IniSyntax` rule the line is still a comment, so parsers that strip comments are
untouched. `ModelParser` attaches an `aka` above a `[node.*]` header to that node
(`ModelNode.getAka()`); a code line in between orphans it. `NodeLabelMode` owns what
the map draws per node (names / aka only / hidden, with the hover rule) and the label
button on the map's toolbar (`MapToolBar`) cycles it; `MapRenderer` draws the lines it
is given. The editor tokenises annotation lines as `Token.ANNOTATION`. `AnnotationKey`
owns which values a key accepts. A `cluster` attaches to a node as an `aka` does
(`ModelNode.getCluster()`); the cluster design, and which class owns each rule, is in
`docs/clusters.md`, Architecture. `MapContextMenuManager.buildMenu()` lets a test read
the real menu without a display.

Key files: `IniSyntax.java`, `AnnotationKey.java`, `ModelParser.java`, `NodeLabelMode.java`, `MapToolBar.java`, `ClusterIndex.java`, `ClusterCollapseManager.java`, `MapLayers.java`

### Names in a model file (ADR-0031)
A section header, a key, and a name the modeller defines (a node, a table, a constant,
an input alias) are matched ignoring case, as the engine matches them.
- Hold one as a `utils/Name`, not a `String`. Two `Name`s are equal when they differ
  only in case, and `written()` gives the spelling for messages and for edits to the text.
- A map keyed by names is a `utils/NameMap`, and a set is a `Set<Name>`. `NameMap` is
  not a `java.util.Map` on purpose: `Map.get` takes any object, so a lookup by `String`
  would compile and find nothing.
- The linter's parsed model (`INIModelParser`) holds its sections, keys and node names
  this way, so each reader has to choose: `written()` to show or edit, `name.is("type")`
  or `switch (name.folded())` to compare with one of Kalix's own lowercase words, and
  `equals` to compare two names.
- Never compare two names, or key a map or set by one, with a hand-folded `String`
  (`toLowerCase`, `equalsIgnoreCase`, two `folded()` strings). The next reader will not
  know to do the same. `Name.fold` is for comparing text with one of Kalix's own
  lowercase words, and for a name put into a message in lowercase.
- A `Name` never equals a `String`, and `Set<Name>.contains(aString)` compiles and finds
  nothing. Only `NameMap` refuses a `String` at compile time, so take care with sets.
- Three places hold names as `String`s on purpose:
  - The schematic's model (`HydrologicalModel`, `ModelNode`, `ModelLink`, selection sets,
    link ids) compares names exactly. That is sound because `ModelParser.spelledAsDefined`
    respells every link end as its node's header spells it, so each node has one spelling
    there.
  - `EditorPosition`, `ContextDetector` and the parameter sheet carry a section name
    already folded.
  - `NodeSectionLocator`'s records give names as written. Code that compares one makes
    a `Name` at the comparison (`Name.of(ref.target())`).

Key files: `Name.java`, `NameMap.java`, `INIModelParser.java`

### Map toolbar (#534)
- `MapView` is a model document's contextual view: a `JLayeredPane` with the `MapPanel` filling it and its `MapToolBar` floating over the top-right corner. The toolbar contains a point only where a button does, so its padding passes the mouse to the map, and the wheel over a button is forwarded to the map.
- Gridlines, node-label mode and cluster boxes are per-map view state. `MapPanel` owns them and fires them as bound properties; the toolbar's buttons and the View menu's items follow the map and change only that map.
- Nothing saves a map's gridlines, label mode or cluster boxes (ADR-0015 §3). The preferences `map.showGridlines`, `map.labelMode` and `map.showClusterBoxes` are only the defaults for new maps: Preferences > Node Diagram writes them and `KalixIDE.configureDocument` applies them once per document.

Key files: `MapView.java`, `MapToolBar.java`, `MapPanel.java`

### Node diagram image (#550)
- Copy image and Save image… in the map's context menu give the whole diagram at the map's zoom, with its gridlines, label mode and background ("what you see"), at two image pixels to the map pixel. PNG is the only format.
- `rendering/MapImage` measures the extent by drawing: one pass on a transparent image with gridlines off, then the box of painted pixels. It knows nothing of nodes or labels, so anything the renderer draws near the nodes is inside the image. Do not work the extent out from geometry.
- `MapRenderer.forImage()` is a renderer that draws nothing as selected and no zoom and location readout. `MapPanel.renderImage` is the one caller, and passes no hover or selection rectangle.
- An image holds at most `MapImage.MAX_PIXELS`. A diagram too large at two pixels is drawn at one, and one too large for that is refused with a message to zoom out. The search that measures the diagram is wider than the image, so it is drawn a strip at a time and has its own larger limit.
- The two items are not offered for a model with no nodes (ADR-0002 §4). `MapImageActions.writePng` writes beside the file and moves over it, so a failed save leaves the old file.
- A saved PNG records its pixels to the inch (`MapImage.Drawn.pixelsPerInch`: 192 at two image pixels to the map pixel, 96 at one), so a document places it at the size the map draws the diagram. It is written through PNG's own metadata; the JDK's PNG writer misreads the pixel size in the standard metadata. The clipboard carries no density.

Key files: `MapImage.java`, `MapImageActions.java`, `ImageSelection.java`

### Context menus on rows and cells (#533)
What a right-click selects is ADR-0002 §4 (amendment of 2026-12-02). The shared pieces:
- A menu that acts on rows or cells is opened from a listener: select, then show. It is not set as a component popup menu, which Swing opens before any mouse listener can move the selection. `components/PopupTriggerListener` is the one popup-trigger check (press and release); do not hand-roll the pair.
- `utils/TreeRows` hits tree rows across their full width (`fullWidthPathAt`), never `getPathForLocation`, and `selectForPopup` applies the selection rule. `selectOnlyForPopup` is for the source and Optimiser trees, whose actions read one selection path; it departs from the rule and goes when those actions take the whole selection.
- `components/TablePopupMenu.install(table, this::buildMenu)` gives a table its menu: the rule by `utils/TableCells.selectForPopup`, then a menu from the builder, with Shift+F10 and the Menu key bound for the current selection. The trees do not bind those keys yet.
- A context menu is built when it is shown (ADR-0025): select, build, show. Do not keep a menu in a field; a kept menu misses theme switches and needs listeners to stay current. Building reads state already in memory and nothing dearer (ADR-0025 §3): no file system, no scan of a model's text, no walk of a whole tree or dataset. The seasonal mask button keeps its menu, because its ticks are the user's choices, and restyles it in `updateUI` (§4).
- A tree in a scroll pane gets the hover wash by putting `TreeHoverHighlight.layerAround(scrollPane)` in the layout in the scroll pane's place.

Key files: `PopupTriggerListener.java`, `TreeRows.java`, `TableCells.java`, `TablePopupMenu.java`, `TreeHoverHighlight.java`

### Folding (#494)
`KalixIniFoldParser` is the one fold grammar, registered for the Kalix INI style beside
the token maker. Its `ranges()` is a pure function of the text and is what the tests
pin: a region (`#@region`), a section, or a multi-line value folds from its first line,
nested in that order and never overlapping. A section or value ends at its last line of
code, so a comment block keeps introducing the header below it; a region ends at its
last non-blank line, comments included. A section's fold ends where
`NodeSectionLocator.contentEnd` does, and an agreement test over every `.ini` in the
repository holds the two together. Fold state is view state: never written to the file,
never persisted (ADR-0015). The Edit menu's four fold items are RSyntaxTextArea's own editor-kit
actions, wired like Cut/Copy/Paste. The library opens a fold only for its own search, so
`KalixTextArea` does it for every programmatic caret move and for undo/redo: every
go-to, find, lint jump and undone edit lands on a visible line. A collapsed fold does not
grow over the line the caret is on, so typing below a collapsed section stays visible.

Key files: `KalixIniFoldParser.java`, `KalixTextArea.java`

### Plot axes (#505)
- `Axis` (X, Y, Y2) names the plot's axes; `Axis.label(rightAxisInUse)` is the one spelling ("Y axis", "Y axis (left)", "Y axis (right)") for menus, Key and dialog.
- Auto-range is a flag per value axis on `FlowVizState`. The right axis' flag is true whenever there is no right axis, so a new one is born auto-ranged and states compare equal through its absence. The toolbar toggle is `withAutoRangeAll`/`isAutoRangeAll`; the preference `flowviz.autoYMode` is only the default for new plots (ADR-0015).
- Every navigation (wheel, pan, zoom buttons, time-axis drag or paste, the dialog's time change) goes through `PlotInteractionManager.navigate`: auto-ranged axes refit to the window, manual ones move with the gesture, axes the dialog was given explicitly are left as typed. `show` is the one way a view lands.
- The plot's context menu offers one submenu per axis (Fit to data, Set range…, Copy range, Paste range, Rename…, and Auto-range on the Y axes), the right axis' only while it exists: ADR-0002 §6, third grammar.
- Axis titles (#542): `AxisTitles` on `FlowVizState` holds the user's title per axis (null follows the default: X by the axis shown, Y and Y2 by `PlotType`), so a rename is undoable and never saved (ADR-0015). A plot-type change that changes `PlotType.xAxisType()` drops the X title in the same step; the Y titles stay. They are resolved at paint time; the renderer records where each landed, and a double-click there renames instead of fitting.

### Code Quality Improvements
Systematic refactoring addressing code smells:

**Key Improvements:**
- **MapRenderer extraction**: Separated rendering from interaction logic (348 lines)
- **UIConstants class**: Centralized magic numbers with documentation
- **SLF4J logging**: Replaced System.out with structured logging framework
- **Import organization**: no wildcard imports (see below)
- **FlowVizActionManager**: Extracted action delegation logic (219 lines)

**Files Created:**
- `MapRenderer.java` - Stateless rendering operations
- `UIConstants.java` - Centralized constants with nested organization
- `FlowVizActionManager.java` - Action delegation and view management
- `logging.properties` - Logging configuration (SLF4J over java.util.logging, slf4j-jdk14)

### No Wildcard Imports (August 2026)
**Every import is a single type or a single static member — no `pkg.*`, no
`Facade.*`.** Enforced, not merely preferred:
- **`.editorconfig`** (repo root) puts IntelliJ's collapse thresholds out of reach
  (defaults are 5 classes / 3 static members). This is the half that matters — it
  prevents rather than reports, and those defaults are how ~70 files acquired
  wildcards without anyone deciding to.
- **Checkstyle `AvoidStarImport`** (`config/checkstyle/checkstyle.xml`, wired into
  `check`) fails the build on anything hand-written or from another editor.

Not a style preference: `javax.swing`, `java.awt` and `java.util` all export `List`,
so on-demand imports made the bare name ambiguous — 18 files carried a defensive
`import java.util.List;` and two had given up and written `java.util.List` in full at
every use site.

The Checkstyle config is the build's only static analysis and deliberately holds one
rule at error severity. Adding to it means adding build failures, so a new check has
to earn its place; opinionated doctrine belongs in the ADRs (`website/docs/code/design/adrs/`), not here.

### Display Capability & Headless Tests (August 2026)
**A display is a capability, queried in one place — not a condition guarded wherever a
test trips over it.** Production holds exactly two `GraphicsEnvironment.isHeadless()`
checks, and should keep holding two:
- **`AppShortcut.menuMask()`** — the only `getMenuShortcutKeyMaskEx()` call in the
  codebase. Everything needing the platform modifier (map key bindings, context-menu
  hints, table and parameter-sheet windows) calls it.
- **`FileDropManager.setupDragAndDrop`** — there is nothing to drag from without a
  display.

Do not add a third at a new call site. The mask was previously queried at seven sites
with two guarded, and the *same* guard was added independently twice
(`ac28666a`, then again) — each time for the call site a test happened to reach. That
is a ratchet with no terminating condition; route the new caller through `AppShortcut`
instead.

**Never do display work in a static initialiser.** A throw there is
`ExceptionInInitializerError`, which makes the class unloadable for the life of the JVM
— a missing cursor becomes a missing map. `MapPanel`'s rotate cursor is built on first
use for exactly this reason.

**Tests run with `java.awt.headless=true`** (`build.gradle.kts`), so a display-dependent
regression fails on the developer's machine rather than only on Linux CI. No test is
gated on a display at present (the last two, for tooltip placement, went when hover
tips moved to `ToolTipManager`). If a test truly needs a display, gate the **method**
and say why — never the class. A gate that silently skips is a coverage loss reported
as a pass: 24 tests were skipped that way and nobody noticed until they were counted.

## Build Commands

```bash
./gradlew build --no-daemon    # Build project (runs tests + Checkstyle)
./gradlew run --no-daemon      # Run application
./gradlew checkstyleMain --no-daemon   # Import rule only
```

## Development Notes

### Manager Pattern
Key architectural pattern throughout the application:
- **Separation of concerns**: Each manager handles specific functionality
- **Callback communication**: Loose coupling through function-based interfaces
- **Enhanced testability**: Isolated components for better testing

### Text Editor Configuration
- **Syntax highlighting**: INI format with RSyntaxTextArea
- **Search integration**: Custom dialogs using SearchEngine API
- **Manager structure**: TextSearchManager, TextNavigationManager, FileDropManager

## Pending Tasks

1. **File Loading Flicker** - Eliminate zoom flicker during file load operations
2. **Menu Separator** - Add separator before Exit in File menu

## Dependencies

- **RSyntaxTextArea**: Syntax highlighting and enhanced text editing
- **SLF4J over java.util.logging** (slf4j-jdk14): logging, configured by `logging.properties`
- **FlatLaf**: Look and feel themes

## KalixCLI Communication

### Overview
JSON-based STDIO protocol for communicating with Rust backend. For detailed protocol specifications, message formats, and examples, see `docs/kalixcli-stdio-spec.md`.

### Key Components
- `SessionManager.java` - Core session lifecycle management and JSON protocol
- `ProcessExecutor.java` - Process spawning and management
- `runs/SessionRunEngine.java` - Starts a session for each run and drives it

## Custom Themes

### Theme System
Themes live as `resources/themes/<id>.properties` files (see the README in that
folder), registered with stable ids in `ThemeRegistry`:

**Available Themes:**
- **Light**: Light, Keylime (lime green), Lapland (nordic blue), Nemo (ocean blue/orange), Sunset Warmth, Botanical (green-accented but a light theme)
- **Dark**: Dracula, One Dark, Obsidian (purple accents), Sanne, Kalix Dark

### Technical Implementation
- **Properties-based**: colours are data (`resources/themes/*.properties`), loaded into `UnifiedThemeDefinition` and handed to FlatLaf via `ThemeCompatibilityAdapter`/`FlatPropertiesLaf`
- **Snapshot-pinned**: `ThemePropertiesSnapshotTest` compares every generated theme byte-for-byte against `src/test/resources/themes/snapshots/`
- **Platform-aware**: Cross-platform title bar handling with `Platform` enum (macOS, Windows, Linux)
- **Custom properties**: MapPanel.background, MapPanel.gridlineColor, TitlePane.background, Kalix.plot.*, Kalix.editor.currentLine (the dark themes' designed current line, from the mocks; light themes blend the selection), Kalix.tree.* (file-tree icon accents for model files, input data, and Source .res.csv exports; muted colours for unrecognised rows)

Key files: `ThemeManager.java`, `ThemeRegistry.java`, `KalixTheme.java`, `ThemeCompatibilityAdapter.java`, `EditorTheme.java` (the editors' colours)

### Icon and status colours (#546)
- A `FontIcon` built with no colour paints black on every theme. It does not follow the theme, the `Graphics` colour or the component's foreground.
- An icon-font glyph in the icon grey (ADR-0007 §2.4) is `icons/ThemedIcon.of(ikon, size)`. It takes its colour each time it paints, from the background of the nearest opaque component at or above the one painting it, so it follows a theme switch with no rebuild and no listener.
- That walk sees only what a component fills. A tree paints the selection behind a row itself, so a tree renderer wraps its icon in `ThemedIcon.forTreeRow(icon, selected)`, which draws a selected row's glyph in the selection's text colour (ADR-0007 §2.6). Whether the tree counts as focused is FlatLaf's own test (`FlatUIUtils.isPermanentFocusOwner`), so the glyph agrees with the selection FlatLaf paints. The map toolbar is not opaque and paints its own face, so its icons are still given their colour in `updateUI`.
- A glyph that needs a colour of its own keeps `FontIcon.of(ikon, size, colour)`, built where the colour is read: when a menu is shown (`MenuIcons`, ADR-0025), on each render of a row, or in `updateUI`. One built once keeps the old theme's colour after a switch.
- Status colours for the session, run and Optimiser trees come from `themes/StatusColors`, read on each call. The accents are light and dark pairs in Java, not theme keys. No ADR covers them; ADR-0007 is the file tree's.
- A test that paints a whole tree with a `CheckboxTreeCellRenderer` draws empty rows headless, because the renderer is never laid out. Test the renderer's component (`TreeRowIconTest`).

Key files: `ThemedIcon.java`, `StatusColors.java`

## Interactive Map Features

### Node Interaction System
Complete interactive map with bidirectional text synchronization:

**Key Features:**
- **Node selection**: Visual feedback with blue borders, Ctrl+click multi-select
- **Node dragging**: Single and multi-node dragging with position preservation
- **Text synchronization**: Map changes update editor coordinates, editor changes update map
- **Smart interaction**: 5px click tolerance, preserved selection on already-selected nodes

**Implementation Classes:**
- `MapInteractionManager` - Drag state and coordinate transformations
- `TextCoordinateUpdater` - Regex-based INI coordinate replacement
- Enhanced `HydrologicalModel` - Selection tracking and change notifications

**User Flow:**
1. Load model → map displays nodes
2. Select nodes → visual feedback
3. Drag nodes → coordinates update in editor
4. Edit coordinates in text → map updates automatically

## Architecture Overview

**Clean separation of concerns:**
- `KalixIDE` - Application coordination
- `EnhancedTextEditor` - Text editing with manager pattern
- Manager classes - Specific functionality domains
- Builder classes - UI construction
- CLI Integration - Session management and STDIO communication