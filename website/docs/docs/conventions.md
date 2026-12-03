---
title: "Conventions"
---

# Conventions

## Sections

Each section header may appear only once in a model, and each key only once in its section, in any case. A repeated header, such as two `[node.dam]` sections, a repeated key, such as two `inflow =` lines in one node, or the same entry listed twice in `[data]`, is refused when the engine loads the model, with an error naming both lines. A result listed twice in `[outputs]` is recorded once.

## Case

Kalix reads its own words in any case. Section headers such as `[Kalix]` or `[NODE.dam]`, keys such as `Type =` and keywords such as `Every_Step` or `BY_SIZE` all work. Spaces between a header's brackets and its name are ignored, so `[ node.dam ]` is `[node.dam]`.

Names you define are also matched in any case, so `Dam` and `dam` name the same node, and `const.TV` and `const.tv` the same constant. Two definitions whose names differ only in case are refused. Kalix stores every name in lowercase. A standard save leaves the sections you did not change as you wrote them. A canonical save writes Kalix's own words and every name in lowercase, so `[node.Weir]` is saved as `[node.weir]`. It writes expressions and `[fn]` bodies in lowercase too, as they read the same in any case. `[outputs]` entries keep the text you typed, because each one heads a column in the output file.

Values that are not names keep their case. A file path in `[data]` is passed to the file system as written, so whether `Rain.csv` and `rain.csv` name one file depends on the system. Listing both as bare paths is refused, because each bare line in `[data]` is a key and keys are matched in any case.

## Node Names

Node names are defined as part of the node declaration. Node naming follows the conventions below:

- Node names are not case sensitive, so `Dam` and `dam` are the same node and cannot both be declared.
- They may only contain:
    - alphabetical characters `a`–`z` and `A`–`Z`
    - numerical characters `0`–`9` (including as the first character, e.g. `0001_inflow`)
    - underscores `_`
- They must not contain:
    - spaces or other whitespace characters
    - punctuation, including full stops, commas, question marks, exclamation points and quotation marks
    - symbols, including `#`, `$` and `%`
    - mathematical symbols `+`, `-`, `*`, `^`, `=` and `/`
    - brackets

A model with a node name that breaks these rules is refused when the engine loads it, with an error naming the line.

## Outlets

A node sends water down its outlets, `ds_1` to `ds_4`. A line such as `ds_2 = some_node` gives the outlet a link to the node below it.

- Every node has `ds_1`. Its result can always be recorded, and it always counts in `dsflow`. If `ds_1` has no link, the water at it leaves the model there.
- `ds_2` and above exist only where they have a link. Without one, the node has no result for that outlet.
- Water that a node would send down an outlet it does not have leaves the model at the node. It shows in the node's mass balance.
- `dsflow` is the sum of the outlets the node has.

For example, a [splitter](splitter.md) with no link on `ds_2` still takes its effluent off the main channel. That water leaves the model at the splitter, and the splitter's `dsflow` equals its `ds_1`. To carry the water on, or to record it as `ds_2`, give the outlet a link, even if only to a [blackhole](blackhole.md).

Which node types have outlets above `ds_1`, and what they send down them:

| Node | Outlet | Water |
| --- | --- | --- |
| [splitter](splitter.md) | `ds_2` | The effluent. The `effluent` result records it with or without the outlet |
| [storage](storage.md) | `ds_2`, `ds_3`, `ds_4` | Releases to orders, and forced releases. The `ds_N_force_release` result records the release asked for, with or without the outlet |
| [field](field.md) | `ds_2` | The runoff the farm catches. The `return_flow` result records it with or without the outlet |
| [regulated user](regulated-user.md), [unregulated user](unregulated-user.md) | `ds_2`, `ds_3`, `ds_4` | Water ordered by the node below, and on `ds_2` the user's own take |

## Tables

Tables in Kalix are typically embedded in the model file itself. Tables are represented by a list of elements, although you can format across multiple lines for readability. Here is a dimensions table for a simple 100ML waterhole:

```ini
dimensions = Level, Volume, Area, Spill,
             90,    0,      0,    0, 
             91,    100,    1,    0, 
             91.1,  101,    1,    1e8, 
             92,    102,    1,    1e8
```

Notice the commas at the end of each row except for the last. It’s entirely up to you how you want to distribute the values across rows. Kalix pays no attention to the line-breaks. It knows how many columns to expect, given the context (where the table is being used) and simply interprets the values on that basis.

The table below will be interpreted exactly the same as the one above (scroll left-right):

```ini
dimensions = Level,Volume,Area,Spill,90,0,0,0,91,100,1,0,91.1,101,1,1e8,92,102,1,1e8
```

The column headers are entirely optional. If the first value is not a number (e.g. above “Level”) then Kalix will expect a column name for each of the table columns. But you can launch straight into the values if you want:

```ini
dimensions = 90,0,0,0,91,100,1,0,91.1,101,1,1e8,92,102,1,1e8
```

A first value such as `-2.5` or `.5` is a number, so the table starts with data. Any first value that starts with a digit, sign or decimal point is read as data, so a mistyped number such as `9O` is refused rather than taken for a header. A first value of `nan`, `inf` or `infinity` is read as a number and refused, so a header cannot start with one. A header is all text: a header row with a number in it is refused.

A table cell, a `[const]` value, or a property that takes a plain number (such as `area`, `loc` or `params`) must be a finite number. Kalix refuses `nan`, `inf` and `infinity` there when the model loads.

## Comments

A `#` starts a comment that runs to the end of the line. Comments are allowed on every kind of line — on a line of their own, after a section header, after a `key = value` pair, after a continuation line, and after a bare entry in `[data]` or `[outputs]`:

```ini
# A whole-line comment.

[node.uaw]          # a section header may carry a comment
type = gr4j         # so may a property ...
params = 350, 0.5,  # ... and each line of a multi-line value
         40, 2.5

[outputs]
node.uaw.dsflow     # and so may a list entry
```

Two things are *not* comments:

- **`;` is not a comment character.** Some INI dialects use it, but in Kalix a semicolon is ordinary text. Inside a `{ ... }` expression block it terminates a statement (see [dynamic expressions](dynamic-expressions.md)), so `; note` at the start of a line is an error, not a comment, and KalixIDE's linter will say so.
- **A `#` inside double quotes is text**, not a comment: `"weird # name.csv"` is a file name.

Kalix keeps your comments when it rewrites a model — for example after a calibration, or a `kalix resave` with the standard save method — so they are a safe place for the notes that make a model legible to the next person.

## Annotations

An annotation is a comment that KalixIDE reads. The simulation never does: an annotation changes what the IDE shows, never what runs. It is a line that starts with `#@` in the first column, followed by `key = value`, placed directly above the section it describes:

```ini
#@aka = Teemburra Dam (gauge 125001)
[node.teemburra]
type = storage
```

- **`aka`** gives a node a readable name for the schematic. [Node names](#node-names) are restricted to letters, digits and underscores; an `aka` is any text. The map's node-label button cycles through names, akas only, and hidden, so a large model can label just the nodes that matter.
- **`region`** titles a stretch of the file that the editor can fold away. A region runs from its line to the next `#@region` line or the end of the file, comments included, so regions do not nest, and it changes nothing about the model: node order is still execution order. The title is any text.

```ini
#@region = Catchment
[node.upper]
...

#@region = Outputs
[outputs]
...
```

- **`cluster`** puts a node in a cluster, a group the schematic can collapse into one icon (see [Clusters](ide.md#clusters)). The value is the cluster's name, which follows the [node name](#node-names) rule. Case is ignored, so `teemburra` and `Teemburra` are the same cluster. Nodes that give the same cluster name are in one cluster:

```ini
#@cluster = teemburra
[node.teemburra_dam]
type = storage
...

#@cluster = teemburra
[node.teemburra_offtake]
type = regulated_user
...
```

Anything else in front of the `#@`, such as a second `#` or a space, makes the line an ordinary comment, which is how to switch an annotation off. The value runs to the end of the line and is kept as written, so `#` and `=` inside it are just text.

## Multi-line values

Any line that begins with whitespace continues the value of the property above it. Kalix joins the pieces with a single space, so a long table or expression can be laid out for readability (see [Tables](#tables) above). A blank line, a section header, or a line that starts flush-left ends the value.
