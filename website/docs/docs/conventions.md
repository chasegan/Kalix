---
title: "Conventions"
---

# Conventions

## Sections

Each section header may appear only once in a model, and each key only once in its section, in any case. The engine refuses a repeated header, key or `[data]` entry when it loads the model, with an error naming both lines. Examples are two `[node.dam]` sections, two `inflow =` lines in one node, and the same entry listed twice in `[data]`. A result listed twice in `[outputs]` is recorded once.

## Case

Kalix reads its own words in any case. Section headers such as `[Kalix]` or `[NODE.dam]`, keys such as `Type =` and keywords such as `Every_Step` or `BY_SIZE` all work. Kalix ignores spaces between a header's brackets and its name, so `[ node.dam ]` is `[node.dam]`.

Kalix also matches the names you define in any case, so `Dam` and `dam` name the same node, and `const.TV` and `const.tv` the same constant. It refuses two definitions whose names differ only in case, and it stores every name in lowercase. A standard save leaves the sections you did not change as you wrote them. A canonical save writes Kalix's own words and every name in lowercase, so `[node.Weir]` is saved as `[node.weir]`. It writes expressions and `[fn]` bodies in lowercase too, as they read the same in any case. `[outputs]` entries keep the text you typed, because each one heads a column in the output file.

Values that are not names keep their case. Kalix passes a file path in `[data]` to the file system as written, so whether `Rain.csv` and `rain.csv` name one file depends on the system. Kalix refuses a model that lists both as bare paths, because each bare line in `[data]` is a key and keys are matched in any case.

## Node names

The node declaration defines the node name. Node names follow these rules:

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

When the engine loads a model with a node name that breaks these rules, it refuses the model with an error naming the line.

## Outlets

A node sends water down its outlets, `ds_1` to `ds_4`. A line such as `ds_2 = some_node` gives the outlet a link to the node below it.

- Every node has `ds_1`. Its result can always be recorded, and it always counts in `dsflow`. If `ds_1` has no link, the water at it leaves the model there.
- `ds_2` and above exist only where they have a link. Without one, the node has no result for that outlet.
- Water that a node would send down an outlet it does not have leaves the model at the node. It shows in the node's mass balance.
- `dsflow` is the sum of the outlets the node has.

For example, a [splitter](splitter.md) with no link on `ds_2` still takes its effluent off the main channel. That water leaves the model at the splitter, and the splitter's `dsflow` equals its `ds_1`. To carry the water on, or to record it as `ds_2`, give the outlet a link, even if only to a [blackhole](blackhole.md).

The table below lists the node types with outlets above `ds_1` and the water each outlet carries.

| Node | Outlet | Water |
| --- | --- | --- |
| [splitter](splitter.md) | `ds_2` | The effluent. The `effluent` result records it with or without the outlet |
| [storage](storage.md) | `ds_2`, `ds_3`, `ds_4` | Releases to orders, and forced releases. The `ds_N_force_release` result records the release asked for, with or without the outlet |
| [field](field.md) | `ds_2` | The runoff the farm catches. The `return_flow` result records it with or without the outlet |
| [regulated user](regulated-user.md), [unregulated user](unregulated-user.md) | `ds_2`, `ds_3`, `ds_4` | Water ordered by the node below, and on `ds_2` the user's own take |

## Tables

A table in Kalix typically sits in the model file. A table is a list of elements, which you can format across multiple lines for readability. Here is a dimensions table for a 100ML waterhole:

```ini
dimensions = Level, Volume, Area, Spill,
             90,    0,      0,    0, 
             91,    100,    1,    0, 
             91.1,  101,    1,    1e8, 
             92,    102,    1,    1e8
```

In the example, each row except the last ends with a comma. You may distribute the values across rows as you like, because Kalix ignores the line breaks. The context (where the table is used) sets the number of columns, and Kalix interprets the values on that basis.

Kalix interprets the table below the same as the one above (scroll left-right):

```ini
dimensions = Level,Volume,Area,Spill,90,0,0,0,91,100,1,0,91.1,101,1,1e8,92,102,1,1e8
```

The column headers are optional. If the first value is text (e.g. “Level” above), Kalix expects a column name for each table column. You can also start with the values:

```ini
dimensions = 90,0,0,0,91,100,1,0,91.1,101,1,1e8,92,102,1,1e8
```

Kalix reads the first value as data if it is a number, such as `-2.5`, `.5` or `nan`. It also does so if the value starts with a digit, a sign or a decimal point. Kalix therefore refuses a mistyped number such as `9O`, and does not read it as a column name.

## Comments

A `#` starts a comment that runs to the end of the line. Every kind of line may carry a comment. A comment may sit on a line of its own, or after a section header, a `key = value` pair, a continuation line, or a bare entry in `[data]` or `[outputs]`:

```ini
# A whole-line comment.

[node.uaw]          # a section header may carry a comment
type = gr4j         # so may a property ...
params = 350, 0.5,  # ... and each line of a multi-line value
         40, 2.5

[outputs]
node.uaw.dsflow     # and so may a list entry
```

Two things are not comments:

- **`;` is not a comment character.** Some INI dialects use it, but in Kalix a semicolon is ordinary text. Inside a `{ ... }` expression block it terminates a statement (see [dynamic expressions](dynamic-expressions.md)), so `; note` at the start of a line is an error, not a comment. The Kalix IDE linter reports it.
- **A `#` inside double quotes is text.** It does not start a comment, so `"weird # name.csv"` is a file name.

Kalix keeps your comments when it rewrites a model, for example after a calibration or a `kalix resave` with the standard save method. They are thus a safe place for the notes that make a model legible to the next person.

## Annotations

An annotation is a comment that Kalix IDE reads. The simulation never reads it, so an annotation changes what the IDE shows and never what runs. An annotation is a line that starts with `#@` in the first column, followed by `key = value`, placed directly above the section it describes:

```ini
#@aka = Teemburra Dam (gauge 125001)
[node.teemburra]
type = storage
```

- **`aka`** gives a node a readable name for the schematic. [Node names](#node-names) are restricted to letters, digits and underscores, but an `aka` is any text. The map's node-label button cycles through names, akas only, and hidden, so a large model can label just the nodes that matter.
- **`region`** titles a stretch of the file that the editor can fold away. A region runs from its line to the next `#@region` line or the end of the file, comments included, so regions do not nest. A region changes nothing about the model, so node order is still execution order. The title is any text.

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

Anything else in front of the `#@`, such as a second `#` or a space, makes the line an ordinary comment. This switches the annotation off. The value runs to the end of the line and is kept as written, so `#` and `=` inside it are text.

## Multi-line values

Any line that begins with whitespace continues the value of the property above it. Kalix joins the pieces with a single space, so you can lay out a long table or expression for readability (see [Tables](#tables) above). A blank line, a section header, or a line that starts flush-left ends the value.
