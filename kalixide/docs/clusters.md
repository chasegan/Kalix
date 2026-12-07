# Node Clusters

Status: **built.** The user docs are `website/docs/docs/ide.md`, Clusters. Issue
[#476](https://github.com/chasegan/Kalix/issues/476). A few choices are open to change once
modellers have used clusters (see Context menu); what waits is under Later.

Clusters group nodes on the schematic map, so a modeller can collapse part of a large model
into one icon and expand it again. A cluster has no section of its own: it is a name, in
a `#@cluster` annotation above the header of each node in it (ADR-0010 §3, §6.2). It is
IDE-only: no simulation code reads it (ADR-0010 §1).

```ini
#@cluster = teemburra
[node.teemburra_dam]
type = storage

#@cluster = teemburra
[node.teemburra_offtake]
type = regulated_user
```

A modeller works with clusters through the map's context menu: create, add to, remove
from, rename, disband, collapse and expand, one cluster or all. A collapsed cluster can be
dragged like a node, and an expanded one by its name or proxy. A button on the map's toolbar
hides cluster boxes.

A collapsed cluster draws as one icon at its members' centroid, a small stacked-card
shape with its member count on it and its name below. Links to its members are drawn to the
icon. An expanded cluster draws its members as usual on a translucent grey box, with a
small copy of its icon and its name at the box's top left.

## Terms

- **Member:** a node carrying `#@cluster = <name>`.
- **Loose node:** a node in no cluster.
- **Visible node:** a loose node, or a member of an expanded cluster.
- **Collapsed cluster:** a cluster drawn as one icon.
- **Expanded cluster:** a cluster drawn as its members on a box.
- **Icon:** the shape drawn for a collapsed cluster.
- **Member count:** the number of members, drawn on the icon.
- **Icon label:** the cluster's name, drawn under the icon.
- **Box:** the translucent grey rectangle under an expanded cluster's members.
- **Box name:** the cluster's name, drawn at the box's top left, after the proxy, looking
  like a node label.
- **Proxy:** a small copy of the icon, member count included, drawn before the box name. The
  user docs don't use "proxy": they say "a small copy of the icon", then "small icon".

## Settled decisions

### Rules every case answers to

1. **Clusters are transparent to edits.** An edit to nodes in a cluster either gives
   the result it would give with no cluster there (disband, edit, put the cluster
   back), or isn't offered at all. Never a third result. This covers edits only; how
   clusters are shown is separate. Check any new case against this rule first.

2. **Every edit is one atomic text edit,** so one Ctrl+Z undoes it. Collapse and expand
   aren't edits and aren't undoable.

3. **No confirmations, and every edit shows.** Every edit is one undo away, so nothing
   asks first, including Delete on a collapsed cluster. In return, the modeller must be
   able to see what an edit did, or they won't know to undo it. The one exception is
   with boxes hidden: the modeller has chosen not to see clusters, so a membership edit
   on an expanded cluster doesn't show on the map.

4. **The text is the truth.** Every reparse rebuilds clusters from the text. A cluster
   with no members doesn't exist, so removing the last member removes the cluster
   without any warning. Only nodes are members; a node is in at most one cluster.
   Clusters don't nest (ADR-0010 §6.2 reserves `.` in names for hierarchy later).

### Showing clusters

5. **Which clusters are collapsed is never saved** (ADR-0015 §3, which is
   Proposed). Everything starts collapsed on load, and so does a new cluster, even one
   just made from the map, since people may make several in a row. The nodes turning
   into an icon shows it worked. A three-state collapse button with a remembered
   arrangement was dropped; it may return if modellers miss it. "Load" means
   opening a file: a reload in place keeps the state, as undo does. That is the
   auto-reload of a file changed on disk, and the optimiser's `Copy to Main Window`; both
   usually bring back the same clusters.

6. **Showing or hiding boxes is view state built like node-label mode:** each map holds
   its own (`MapPanel`'s bound property), changed by a button on its `MapToolBar` or by
   View > Show Cluster Boxes, and never saved (ADR-0015 §3). The preference is only the
   default for new maps, set in File > Preferences > Editor > Node Diagram.
   With boxes hidden, an expanded cluster has no box, box name or proxy, so only its
   members draw and only they can be clicked. Collapsed icons still show. The context
   menu doesn't change: those members still offer `Remove from cluster`.

7. **One box colour.** Fill grey `#808080`, 72% transparent, on all themes, with no theme
   key until Kalix themes are customisable. The border is derived from the fill, moved 35%
   towards black on light themes and white on dark, so the box keeps an edge.

8. **Cluster text follows the map's node-label mode.** In the "names" and "akas only"
   modes, the box name, proxy and icon label show. In the "hidden" mode there is no box
   name or proxy, and the icon label shows on hover, like a node's. The member count is
   always on the icon, like the text inside a node's shape.

9. **No markers for overlapping boxes.** Numbered markers showing which box a node
   belongs to were designed and set aside: telling things apart without colour should be
   solved for Kalix as a whole.

### Selecting

10. **A collapsed cluster is selected when all its members are, and an action on it acts
    on all of them equally.** One rule runs after every selection change and reparse: for
    each collapsed cluster, *all* members selected means the cluster is selected and stays
    collapsed; *some* selected means it expands, so the modeller sees what they selected.
    This covers `Select nodes ▸`, Find…, Show on map, hand edits and undo. The selection is
    never widened to the other members. A selected cluster's icon has a selected node's
    border. Collapsing a partly selected cluster deselects its members: they were selected
    some other way, and the modeller may not have intended it; a wholly selected one stays
    selected. Find… and Show on map expand the cluster of the node they select, even a
    cluster of one, since the modeller asked for that node.

    **Links:** a selected link with an end in a collapsed cluster is deselected whenever the
    rule runs. It can't be shown there (rule 12), and nothing is lost: deleting the members
    deletes their links. Links never decide whether a cluster expands.

11. **The box name and proxy stand for the cluster** and behave like the icon: a click
    selects (all the members, when expanded) and takes the editor to the section of the
    cluster's first member in the file; Shift-click adds the cluster, or takes it away if
    it is already selected; a drag moves.

12. **Not offered:**
    - selecting a link drawn to an icon (several real links can share the line; expand
      the cluster instead);
    - drawing a link from or to an icon (a link joins one node to one node);
    - renaming a node through a selected cluster;
    - double-click (nothing on the map uses it, and an accidental one could rewrite the
      model).

### Editing

13. **Rename to an existing name merges** the clusters, as Add of the renamed cluster's
    members to the other one would (rule 15); the merged cluster keeps the target's
    collapse state. Renaming a *node* to an existing name stays refused: a node name is
    identity, a cluster is a grouping.

14. **Disband keeps the nodes; Delete deletes them.** Delete on a collapsed cluster deletes
    its members and their links.

15. **Create and Add move members out of their old cluster,** so Create on part of a
    cluster splits it in one step. Create with an existing name joins that cluster.
    Joining a collapsed cluster leaves it collapsed; if it isn't selected, the added nodes
    are deselected, so rule 10 doesn't expand it. Insert node never joins a cluster, even
    inside an expanded box.

16. **Paste keeps the annotation,** so a pasted node joins the cluster of that name. Cut
    then Paste, or a paste into another model, recreates a cluster; Copy then Paste in the
    same model adds to it; a model that already has the name joins it. A paste on the map
    expands every cluster it pastes into, so the new nodes can be seen (rule 3): a collapsed
    one, and one the paste recreates, which would otherwise start collapsed (rule 5).

17. **Rotate moves locations only,** as if the cluster were disbanded, the nodes rotated
    and the cluster put back. The rotation centre is computed from every member, not from
    the icon. Shapes, boxes and icons stay upright. Rotate needs at least two selected
    nodes, and a collapsed cluster counts as one, so alone it doesn't rotate.

## Context menu

The menu acts on the existing selection: a right-click doesn't change it. Each cluster
item sits in its ADR-0002 §1 block and is absent when it can't apply (§4).

| Block | Item | Shown when |
|---|---|---|
| ③ Clipboard | Cut, Copy | As without clusters; they act on a collapsed cluster's members |
| ④ Selection | `Select nodes ▸ Cluster` | A selected member of an expanded cluster |
| ⑤ Create | `Create cluster…` | Visible nodes selected, and no collapsed cluster selected |
| ⑥ Modify | `Rename` (a node) | Always shown; enabled only when the one selected thing is a visible node |
| ⑥ Modify | `Add to "x"`, or `Add to cluster ▸` with several targets | Visible nodes selected, and a target exists |
| ⑥ Modify | `Remove from cluster` | A selected member of an expanded cluster, across any number of clusters |
| ⑥ Modify | `Rename "x"…` | The selection is exactly one whole cluster |
| ⑥ Modify | `Disband cluster(s)`, at the foot of the block | The selection holds a collapsed cluster, or a member of an expanded one |
| ⑦ Destructive | Delete | As without clusters; it acts on a collapsed cluster's members |
| ⑧ View / state | `Collapse cluster(s)` | A selected member of an expanded cluster |
| ⑧ View / state | `Expand cluster(s)` | A collapsed cluster selected |
| ⑧ View / state | `Collapse all clusters`, `Expand all clusters` | Every map menu while the model has a cluster. All collapsed: Expand all only. All expanded: Collapse all only. Mixed: both |

Add's targets are the selected collapsed clusters if there are any, otherwise every
cluster except one that already holds all the selected nodes. Add and Remove act on the
visible nodes only: the members of a selected collapsed cluster stay where they are. When
a label names a cluster and a node has the same name, the label adds `(cluster)` after the
name: `Rename "farm_3" (cluster)…`. One helper makes every label that names or counts
clusters (ADR-0003 §2.3).

Open to change once modellers have used clusters: the word "Disband"; leaving "cluster"
out of labels; Add across clusters; Create moving members; the `Cluster` child label; the
wording of the "all" items.

## Architecture

Nothing is stored that isn't derived from the text at each reparse, except view state:
which clusters are collapsed, and whether boxes show. Parsing, edits, menu rules, the
cluster items the real menu holds, drawing and interaction are headless-tested.

**Parsing** (`ModelParser`, `ModelNode`, `AnnotationKey`). `#@cluster` is read as `#@aka`
is. With two lines on a node the last counts, and the linter says so. Unlike an empty
`#@aka`, an empty or invalid last line counts too: there is no falling back to an earlier
line. A name follows the node-name rule (ADR-0010 §6.2, amended 2026-11-10): ASCII
letters in either case, digits and underscores. `AnnotationKey` checks it for the parser,
the linter and the edits alike, and words the one message that refuses a name; a node with
an invalid name is drawn loose, and the linter says why. A last line with no `=` isn't an
annotation (ADR-0010 §2): the lexer reads it as a comment, so the earlier line counts, and
the linter reports it as malformed. Everything after the `=` is the value (ADR-0010 §2), so
`#@cluster = north # main catchment` names an invalid cluster, not `north` with a comment:
the node is loose, and an edit that puts it in a cluster rewrites the line without the
trailing text.

**The cluster index** (`ClusterIndex`, on `HydrologicalModel`). The model's node map has no
order, so the order of first mention has to be kept from the parse. The index holds each
cluster's members in file order, and is replaced whole at every reparse, so it is a snapshot
of the text. Only complete nodes (with a `type` and a `loc`) count, as only they are on
the map. Names are matched ignoring case, as node names are, so `teemburra` and
`Teemburra` are one cluster, shown with the spelling of its first mention. Each of those
two choices is made in one place. Names are compared by `ClusterKey` (in `utils`), a typed
key that every map of clusters is keyed by, so a spelling can't be used as a key by mistake
(ADR-0003 §2.1, §2.4). The spelling shown is chosen by the index, and so is which clusters
share a node's name, which `ClusterLabels` reads for the `(cluster)` suffix rather than
comparing node names on each menu build (ADR-0025 §3). The linter warns on each
mention spelled differently from the first, naming it, so a stray spelling is found.

**Edits** (`ClusterEdits`, `CommandExecutor`). Each is a pure function from text to text
edits; `CommandExecutor` is the one place that applies them, once inside
`beginAtomicEdit()`/`endAtomicEdit()`. Create is Add after a lookup of the existing
spelling. They read the text through `NodeSectionLocator`, not the model, so Rename and
Disband reach a section that isn't on the map. An invalid name is refused with an error
stating the rule, and never corrected. Edits match a cluster by its key. Create with a name that exists with other
capitalisation joins that cluster and writes its existing spelling, not the typed one, so
mistyped capitals never rewrite a whole cluster. A Rename that merges into another cluster
does the same. The existing spelling is the index's, so it is found only among clusters
on the map; a name used only on incomplete nodes isn't found, and the typed spelling is
written. A Rename within one cluster changes its spelling by rewriting every member, and
renaming to the spelling already shown tidies any member spelled otherwise. A cluster edit
leaves a node with at most one `#@cluster` line, so a node with two can't fall back to the
earlier cluster: it rewrites the last line in place and deletes any others. Rewriting in
place keeps a comment below the line inside the section, where a delete and re-insert
would push it out. A node with no line gets one directly above its header, below any
comments; those comments belong to the section above, with or without the new line
(ADR-0010 §3), so a later Cut takes the same text plus the annotation. A section starts at
its first annotation (`NodeSectionLocator`), so the clipboard and Delete already carry
`#@cluster`.

**Menu** (`ClusterMenuRules`, `ClusterLabels`, `MapContextMenuManager`). `ClusterMenuRules`
decides, as a pure function of the selection and the collapse state, which cluster items
are offered and which nodes Add and Remove act on. It also says whether a rotation can
start (rule 17). `ClusterLabels` makes the labels that name or count clusters.
`MapContextMenuManager.buildMenu()` places the items in their blocks, and is what the tests
read.

**Collapse state** (`ClusterCollapse`, one per map panel, since only the map shows it) is
a session map keyed by `ClusterKey`, not by a spelling, so a rename that changes only
capitalisation keeps its state; entries are **never removed when a cluster vanishes**. Undo
is the editor's own text undo followed by a reparse, so a cluster that undo brings back
finds its old state. Create and Rename write entries explicitly: a new name starts
collapsed, a rename to a new name copies the old name's state, and joining an existing
cluster leaves its state alone. A paste on the map expands the clusters it pastes into
(rule 16).

**The state has one writer**, `ClusterCollapseManager` on the map panel: every collapse or
expand, from the menu or from the selection rule, goes through it. It listens to the model
and runs rule 10 after every selection event and reparse. A command writes the state,
keeps the selection to rule 10, and tells the map once, after the selection is final; the
menu only issues commands. Add is the exception: it writes no state, so it only deselects
(rule 15). A command that changes several nodes' selection does it in one batch
(`HydrologicalModel.selectNodes`, `deselectNodes`), so the rule never sees it half made;
rectangle selection is one such batch. Create and Rename hand it the index as it was before
the edit, since only that says whether a name is new.

**Drawing order** (`MapRenderer`): links; loose nodes; for each cluster in order of its
first mention in the file, its box and then its members; collapsed icons. Loose nodes draw
before all boxes, so one lying inside a box takes its tint; a member draws after its own
box, so its label stays clean of that box, which helps tell the two apart. A member of an
earlier cluster inside a later box is tinted too. Within each layer every shape is drawn
before any label, so no shape covers a label in its own layer; a loose node's label can
still lie under a member's shape, the cost of keeping loose nodes under the boxes.
`MapLayers` decides this order. Icons come after every layer: all their cards, then all
their names. In the two label modes where hovering shows a label (akas only, hidden), that
label is held back and drawn last, over everything, so the label being read is never
covered. In names mode no label is held back.

**Box bounds** are computed in screen space on every repaint. Nodes and labels are drawn at
a fixed screen size and only positions scale, so a box's size relative to the map changes
with zoom. Padding has to: keep selection halos clear of the border; keep rounded corners
clear of the contents; cover each member's drawn label, with a small gap; and stay
symmetric about the members. The room kept for a shape is the greater of two reaches. One
is the shape renderer's own stated reach, the furthest any node's selected border extends
(the water drop's mitred tip), not a figure guessed elsewhere. The other is the link
ring's. Labels shown only on hover don't widen a box. The proxy and then
the box name sit in a band along the top, as tall as the taller of the two and mirrored at
the bottom to keep the symmetry; a long name widens the box, and in hidden label mode there
is no band. The proxy is 22 × 15 px with a 2 px stack and a 9 px count: about a name's
height, so the band barely grows. One switch, `ClusterBox.showsProxy`, turns the proxy off
everywhere it is used, so boxes can be compared with and without it; it has no menu or
button, and goes once review decides whether to keep the proxy.

**Links.** A link with one end on a member of a collapsed cluster is drawn to that
cluster's icon. A link between two collapsed clusters runs icon to icon; a link within one
collapsed cluster isn't drawn. Links with the same drawn ends in the same direction are
drawn once: solid if any of them is primary, and highlighted if any of them is selected
(`MapLinks`).

**The diagram image** (`MapPanel.renderImage`, #550) is drawn by the same renderer, so it
shows clusters as that map does: collapsed or expanded, with boxes if the map shows them,
and cluster text by its label mode (rule 8). Like the rest of the image it leaves out what
belongs to the moment: no icon or proxy is drawn as selected, and no icon's name is shown
by hover.

**A member with no place on the map** has a location that is not a finite number: the
parser reads `loc = 1e999, 0` as infinity. It is left out of the icon's position and of the
box (`MapLayers.hasPlace`), so the other members stay on the map, and it still counts as a
member. No link is drawn to a node with no place, in a cluster or not. A cluster with no placed member has no icon and no box.

**Hit-testing** (`MapPanel`), in order: icon; node; proxy or box name, topmost first; a
node's link ring (#435); link; empty space. Members of a collapsed cluster and their links
drop out of every hit-test, hover and rectangle selection included. Rectangle selection
picks an icon if the point it is drawn at lies inside. Where node shapes overlap, a click
picks the one drawn on top. Icons, box names and proxies are found where they are drawn:
`ClusterHandles` lays them out from the same `ClusterIcon` and `ClusterBox` geometry as
`MapRenderer`, so a proxy that isn't drawn, or a box name with boxes hidden or in hidden
label mode, is never hit. The panel measures text with its own font metrics, not the
paint's, so a name's edge may differ by a pixel, and cards are hit as rectangles though
drawn with rounded corners. No link ring is offered over an icon, box name or proxy.

**Locations** (`TextCoordinateUpdater.updateNodeCoordinates`). A drag moves each member by
the same offset, as one atomic edit. It starts from a selected node, or from the icon, box
name or proxy of a selected cluster, and the release after it doesn't move the editor. While
dragging or rotating, members hidden in a collapsed cluster show as dotted ghosts in their
shapes; an expanded cluster's members are visible, so they need none. Until the IDE
implements ADR-0010 §8, a drag writes the `loc` property; after that, whichever form each
member has.

## Limitations (known, accepted)

- A collapsed icon sits at the centroid, even when its members are far apart. Leave far-off
  nodes out of the cluster.
- Opposite-direction links to an icon overlap as two arrows on one line.
- Where expanded boxes overlap, nothing says which box a node in the overlap belongs to; the
  modeller judges from the shape of the boxes and the network.
- Undo can restore the wrong collapse state: disband an expanded `farm`, create a new `farm`,
  undo twice, and the old `farm` returns collapsed, because the new one wrote over its entry.
- Hand edits change how clusters show: renaming a cluster by find-and-replace makes a name
  with no entry, so it shows collapsed; typing a name passes through partial names at each
  reparse; swapping two names swaps how they show. Text pasted into the editor is a hand
  edit too: a node pasted there into a collapsed cluster joins it hidden. Only a paste on the
  map expands (rule 16).
- A `#@region` above a member is cut or deleted with it, invisibly when the cluster is
  collapsed. True for single nodes today.
- The linter and the index can disagree on a cluster's first spelling when an earlier
  section is malformed or incomplete: the index skips it, the linter doesn't.
- Mouse moves and paints cost more with clusters, since each move lays out every collapsed
  cluster's icon and every expanded cluster's box again, and each paint does the same. On a
  5,000-node model with 50 clusters of 50, that is at most about 0.1 ms a move and 9 ms a
  paint, with every cluster expanded; it grows with the clusters.

## Later

Overlap markers; box colour per theme; a remembered arrangement for collapse; lint hints
(near-duplicate names, a cluster named like a node); a per-cluster +/− toggle on the map;
nested clusters.
