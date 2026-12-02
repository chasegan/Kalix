---
title: "ADR-0025: Build a context menu when it is shown"
---

# ADR-0025: Build a context menu when it is shown

- **Status**: Proposed
- **Date**: 2026-12-02
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: ide

## Context and problem statement

Some of the IDE's context menus were built once and kept: the Run Manager's
trees, the Optimiser's tree, the plot, the plot tabs and the data tables. A
theme switch restyles each window's components, and with a component its own
popup menu. A kept menu shown from a mouse listener belongs to no component,
so it opened in the colours of the theme it was built in. The kept menus also
carried fields and listeners whose only job was to bring the items up to date
just before the menu showed.

Other menus, the file tree's, the map's, the editor's and the file dialog's,
were already built for each click and had neither problem. The question is
which way every context menu goes.

## Decision drivers

- Manifesto §2.6 — clarity and idiomatic architecture off the hot path. A
  menu that is correct by construction beats one kept correct by repair.
- Manifesto §2.8 — less is more. One way to make a context menu, not two.
- Manifesto §2.5 — predictable features. A right-click must answer at once.
- [ADR-0002](0002-context-menu-style.md) §4 — an item that cannot apply is
  left out, and the menu acts on a selection that is settled first.

## Considered options

1. **A component popup menu** (`setComponentPopupMenu`). Swing restyles it
   with its component and opens it from the keyboard.
2. **Keep the menu, with a listener that restyles it when its owner's style
   changes.**
3. **Keep the menu and restyle it just before it is shown.**
4. **Build the menu when it is shown.**

## Decision

Chosen option: **4**. A menu that does not outlive its showing has nothing to
go stale.

1. **A context menu is built when it is shown.** It is then in the current
   theme, icons included, and each item is added, ticked or greyed from the
   state as it stands. No field holds a menu item, and no listener re-syncs
   one.
2. **Select, build, show, in that order.** The selection is settled first
   (ADR-0002 §4), the menu is built from it, and the menu is shown from the
   listener. A menu that acts on rows or cells is not a component popup menu,
   which Swing opens before a listener can move the selection.
3. **Building a menu does only cheap work.** It reads state already in
   memory. It does not touch the file system, parse or scan a model's text,
   walk a whole model, tree or dataset, read series values, or wait on the
   engine. Where knowing whether an item applies would cost that, the item is
   shown and its action reports that it cannot apply.
4. **A component that owns a menu holding the user's choices keeps it**, and
   restyles it in its own `updateUI`. The seasonal mask button is the case:
   its ticks say more than its mode can give back.
5. **A fixed menu on a control that acts on no selection may stay a component
   popup menu.** Swing restyles it, and there is nothing to decide when it
   opens.

### Consequences

- ✅ A theme switch needs no menu code. A new menu cannot have the defect.
- ✅ The plot's menu lost eight fields and a listener; the CSV data view's
  menu is built in one method where it was assembled in two.
- ❌ Each right-click builds a few dozen components. Accepted: that is well
  under a millisecond, and §3 keeps anything dearer out of the build.
- ❌ A test can no longer reach into a kept menu. Accepted: it asks for the
  menu a click would build, which is the thing worth testing.

## Pros and cons of the options

### Option 1: A component popup menu

- ✅ Restyled by Swing; opens from the keyboard.
- ❌ The menu is chosen and opened before the click's position is known, so
  it cannot select first, vary by row, or stay closed on empty space.

### Option 2: A listener on the owner's style

- ✅ One line where the menu is built.
- ❌ Tried and withdrawn. The listener hears the owner's `UI` property
  change. A panel or a button shares one style object, so the property does
  not change and the menu is not restyled. A component's own `updateUI`
  always runs, which is why §4 uses that.
- ❌ The fields and listeners that keep the items up to date remain.

### Option 3: Restyle before showing

- ✅ Works for colours and fonts.
- ❌ Tried and withdrawn. It does not rebuild icons coloured when the menu
  was built, every kept menu must remember to use it, and the fields and
  listeners that keep the items up to date remain.

### Option 4: Build when shown

- ✅ Correct by construction, and already what most menus did.
- ❌ The cost of building is paid on every right-click, hence §3.

## Worked example

The plot's menu. Before: `setupContextMenu` ran once, kept the axis submenus,
the scale submenu, the line-shape radio items, the two missing-data
checkboxes and the Key's axis move in fields, and a
`popupMenuWillBecomeVisible` listener renamed, hid, ticked and greyed them as
the menu opened. After: `buildContextMenu(keySeries)`
makes the menu from the plot's state. The right axis' submenu is added only
while the plot has a right axis, and `Move to right Y axis` only over a Key
entry.

## Enforcement

- **Structural**: `TablePopupMenu.install` takes a builder, not a menu, so a
  table is not handed one to keep. The trees, the plot and the plot tabs hold no menu
  field. `PlotContextMenuTest`, `RunContextMenuManagerTest`,
  `OptimisationTreeManagerTest` and `TablePopupMenuTest` test the menu a click
  builds.
- **Advisory**: §3 is held by review. Three menus do not meet it and are to
  be brought to it:
    - A document tab's menu lists unloaded parent folders from the disk
      (`ProjectTree.showTabContextMenu`). On a network drive this can take
      seconds.
    - The editor's menu copies and scans the whole document two or three
      times, and parses it if the parse is stale.
    - The plot's menu asks the system clipboard whether it holds text, to
      grey `Paste range` as ADR-0002 §4 asks. This is usually instant and can
      wait on another application.

## Links and references

- Related: [ADR-0002](0002-context-menu-style.md) — what a menu holds, and
  what a right-click selects.
- Related: [ADR-0016](0016-one-owner-pages-are-projections.md) — the same
  preference for agreement by construction over synchronisation.
- Pull request: [#533](https://github.com/chasegan/Kalix/pull/533), where the
  data tables first showed the defect.

## Amendments
