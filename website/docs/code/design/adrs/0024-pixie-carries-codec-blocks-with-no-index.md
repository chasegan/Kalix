---
title: "ADR-0024: A Pixie file is one sequence of records that carries codec blocks, with no index"
---

# ADR-0024: A Pixie file is one sequence of records that carries codec blocks, with no index

- **Status**: Proposed
- **Date**: 2026-11-30
- **Deciders**: Chas Egan (@chasegan)
- **Tags**: engine, io, ide, python, cli

## Context and problem statement

Pixie is Kalix's binary timeseries format. Until now a Pixie dataset was a
pair of files. The `.pxb` held one block of values per series, in one codec.
The `.pxt` was a text index that gave each series' name, length and byte
offset.

Three things were wrong with that shape.

- A series was one block, so a file could not grow in time. Kalix is to
  write results during a run and free the memory they held. That feature is
  planned and not yet built. It needs a file that takes values a slice at a
  time.
- The data could not be read without the index. An index that was missing,
  stale or edited wrongly lost the data or misread it. An earlier appendable
  design recorded every block's offset in the index, which made the index
  larger and the dependence worse.
- The format had one codec built in. Measurement showed that no one codec is
  smallest on all data, and that the codec in use was the largest on all the
  data measured.

## Decision drivers

- Manifesto §2.2 — nothing is hidden from the modeller. The text index was
  the readable half of a Pixie dataset.
- Manifesto §2.3 — a damaged file must fail in a way that can be traced,
  and values must come back as they went in.
- Manifesto §2.4 — once results are written during a run, the cost of a
  write is part of the run.
- Manifesto §2.6 — the format is implemented twice, in the engine and the
  IDE, and must be simple enough to keep the two in step.
- Manifesto §2.8 — every codec is carried forever by every reader.

## Considered options

1. **LZ4-compressed CSV** (`.csv.lz4`) — a third compressed form of CSV.
2. **The pair, with chunked blocks and their offsets in the index** — the
   earlier appendable design.
3. **One binary file of self-describing records, a codec per block, and no
   index.**

## Decision

Chosen option: **3**, because it is the only one that lets a file grow in
time, be read from its own bytes, and change codec without changing shape.

1. **A Pixie file is one binary file, named `.pxy`.** It is a header and
   then a sequence of records. A `define` record names a series and a `chunk`
   record holds values. The byte-level reference is `docs/pixie-format.md`.
2. **A reader walks the records. There is no index, in the file or beside
   it.** Each record gives its own length, so a reader finds every series
   and every block by reading record headers only. Nothing can go stale,
   and no second file can be missing or disagree.
3. **Values are stored in blocks, and blocks are grouped into chunks.** A
   block holds a run of consecutive values of one series. A chunk holds one
   block for each of several series over the same steps. A file grows by
   whole chunks, which is how results will be written during a run. One
   series is read by taking its block from each chunk, so the rest of the
   file is not read.
4. **Pixie is a carrier for codecs.** Each block names its codec by an id.
   The shape of the file does not depend on which codecs exist.
    1. A codec turns the values of one block into bytes and back, bit for
       bit, including NaN payloads and negative zero. A lossy codec is not
       allowed.
    2. A block is decoded on its own, with no state from any other block.
       This is what keeps reading one series, and appending, independent of
       the codec.
    3. An id means one fixed algorithm with no parameters. A variant is a
       new id.
    4. A codec stores no times. The file gives the step, and the
       chunk gives its first timestamp and its step count.
5. **There are three codecs, and `lz4s` is the default.** `raw` stores the
   values unchanged. `px1` stores each value as its difference from the
   previous one, after Gorilla. `lz4s` regroups the bytes of the values and
   compresses them with LZ4. The table gives bits per value, where
   uncompressed is 64, for results of four speed-suite models and one
   Source export.

    | Data | Old codec | `px1` | `lz4s` |
    | --- | --- | --- | --- |
    | `1_sacramento_long` | 31.9 | 28.5 | 25.7 |
    | `4_regulated_system` | 35.6 | 27.9 | 16.3 |
    | `10_regulated_system_accounts` | 32.6 | 25.7 | 13.8 |
    | `7_fields` | 39.5 | 35.8 | 32.9 |
    | Source export, 249 series | 19.5 | 17.2 | 17.5 |

    Speed does not separate them. In memory on one machine, `px1` wrote 5
    to 6 GB of uncompressed values per second and `lz4s` wrote 2 to 5, where
    the old codec wrote about 1. So size decides the default. `px1` is kept
    because its speed varied least and it was the smaller on one data set.
    `raw` is kept because it costs almost nothing and gives a baseline.
6. **A codec is added only when it earns its place.** A new codec is
   written twice, in the engine and the IDE, with the same bytes from both.
   Writers may stop using a codec, but readers carry it for as long as
   files exist. Room for more codecs is the point of §4, and it is not a
   reason to add them.
7. **The LZ4 in `lz4s` is our own, in both stacks.** The block format is
   small, Java has none built in, and one algorithm in both languages gives
   identical bytes that a shared fixture can pin. Measured against the
   `lz4_flex` crate on the data of §5, it was within 1% on size and wrote at
   about half the speed.
8. **Every series in a file has the same step size.** Series may start and
   end at different times. The old pair gave each series its own step.
   CSV could not hold that, and the lead knows of no model that used it.
9. **Every record and every block carries a CRC-32, and there is no closing
   record.** A record with a bad checksum is refused when the records are
   walked. A block with a bad checksum is refused when its series is read.
    1. A file is valid after the header or after any whole record. A file
       cut off between two records therefore reads as a shorter result, and
       the format cannot tell it from a finished one. This gives up part of
       Manifesto §2.3 at the level of the format. Plain CSV has the same
       gap. The compressed CSV forms do not, since a cut-short `.csv.gz` is
       refused.
    2. The software that writes a file reports whether the write finished.
       The CLI exits with an error, the Python package raises, and the IDE
       shows the failure. A write that failed may leave a shorter file
       under the name asked for, and that file reads without error.
    3. The writers do not write under another name and rename. That was
       built and then removed, because the report in part 2 is judged
       enough and the rename could not cover a file written a chunk at a
       time during a run. `kalix convert` keeps its own rename, which it
       needs to convert a file onto itself.
    4. A file that stops inside a record reads as the whole records before
       it. This is what a writer leaves when it is stopped part-way, and a
       reader that refused the file would lose everything written before.
       The reader counts the bytes of the part record. `kalix list`,
       `kalix convert` and the Python package report the count, and the
       IDE logs it. A model is not run on such a file, because data that
       stops early would go unnoticed (Manifesto §2.3). The cost is that a
       record whose length is damaged can look like a part record. The
       file then reads as shorter, with a count, where it would have been
       refused. This gives up a further part of Manifesto §2.3.
    5. An end record that marked a finished file was built and then
       removed. It had to be removed again before a file could be extended.
       A file could not be read while it was being written. An interrupted
       run left a file that could not be read at all.
10. **The text index is dropped, and `kalix list` and the IDE show what a
    file holds.** The index made a Pixie dataset readable in a text editor,
    and that is lost. It is dropped because the index was the format's weak
    point (see the context), and because a second file that also carries
    names can disagree with the first. In the lead's experience modellers
    used the index for one thing, which was renaming a series by hand. That
    is not replaced here.
11. **The old pair is read only by `kalix convert`.** Nothing writes it, and
    it is refused by name everywhere else (ADR-0021 §6). The conversion
    places each value by the timestamp the old format stored with it. When
    to remove the old reader is a later decision.
12. **`get_result` sends a series as one block of a codec.** The reply names
    the codec and gives the start, the step and the count, so files and the
    STDIO protocol share one set of codecs.
13. **A file is appended to by name, and it is only ever extended.** The
    engine's `pixie::append_file` adds whole series to a file, and the
    Python package reaches it with `write_pixie(..., append=True)`.
    1. A series whose name the file holds extends that series. A series
       whose name the file does not hold is added. A chunk still refers to
       a series by its number. The name is used here because it is what
       the caller has. A second series of the same name over later dates
       is not a case the lead has met.
    2. Nothing a file holds is replaced. Values that overlap what a series
       holds are refused, and so are values that would leave a gap after
       it. A caller who wants a gap writes NaN.
    3. A name that the file holds twice is refused, because the series to
       extend is not known.
    4. A refused append leaves the file as it was. A write that fails
       part-way cuts the file back to the length it had. A process that is
       killed part-way leaves a file that ends inside a record (§9.4). An
       append to that file is refused. Cutting the part record off would
       also cut whole records that a damaged length had made look like
       one, so that step is left to `kalix convert`, which writes a new
       file and says what it left out.
    5. One writer appends at a time. Nothing locks the file.

### Consequences

- ✅ A file can take results a chunk at a time during a run.
- ✅ A file is read from its own bytes. A damaged file is refused, but
  for the case of §9.4.
- ✅ A file is extended by appending records, and can be read after any
  whole record that has reached the disk.
- ✅ At full precision, result files are half the size or less on the
  regulated models.
- ✅ The default codec can change, and a codec can be added, without a new
  format.
- ❌ A file cut off between two records reads as a shorter result with no
  error, which gives up part of Manifesto §2.3. This is accepted because
  the software that writes the file reports whether it finished (§9.2).
- ❌ A record with a damaged length can read as a file cut short, with
  the records after it left out and counted, where a strict reader would
  refuse the file (§9.4).
- ❌ A Pixie file cannot be read or edited in a text editor. This is
  accepted because the listing shows the contents and the index was the
  fragile part.
- ❌ A series cannot be renamed by hand. This is accepted for now. An
  optional names file beside the `.pxy` is the likely answer if it is
  missed.
- ❌ Existing `.pxt` and `.pxb` files must be converted, and a model that
  named one must be edited. This is accepted as the cost of a clean break.
- ❌ Three codecs and an LZ4 are each implemented twice. This is accepted
  because the fixture in the enforcement section holds the two
  implementations together.

## Pros and cons of the options

### Option 1: LZ4-compressed CSV

- ✅ It is small to add, and the decompressed file is plain CSV.
- ❌ Every value is turned into text and back, which costs more than the
  compression.
- ❌ One series cannot be read without reading every row.
- ❌ pandas does not read `.lz4` by name, unlike `.zip` and `.gz`.

### Option 2: The pair, with chunked blocks and offsets in the index

- ✅ It keeps the readable index.
- ✅ A file can grow in time.
- ❌ The index grows with the run and must be rewritten or appended at
  every flush.
- ❌ The data still cannot be read without the index.

### Option 3: One file of records, a codec per block, no index

- ✅ A file can grow in time, is read from its own bytes, and is checked.
- ✅ Codecs are separate from the file's shape.
- ❌ The readable index is lost.
- ❌ A reader walks one small record per chunk to find a series.

## Worked example

`kalix list` shows the series of a file and the codec of each.

```
results.pxy: 2 series, step 86400 s
series  values  start       end         codec  bytes   name
0       36525   1925-01-01  2024-12-31  lz4s   243881  node.outlet_gauge.ds_1
1       36525   1925-01-01  2024-12-31  lz4s   75415   node.v0_headwater_dam.volume
```

`kalix convert results.pxy results.pxy --codec px1` rewrites the file with
another codec. The values read back the same. `kalix convert old.pxt
new.pxy` brings an old pair into the format.

## Enforcement

- **Structural**: §1 to §3, §4.2, §4.4, §8 and the refusals of §9 are the
  format, which both readers enforce. A file has one step because its
  header holds one, and both writers refuse series on different steps. §9.4
  is pinned in both readers by a test that cuts a file at every length and
  a test that changes every byte. §13 is held by `pixie::append_file` and
  pinned by the tests under "Appending whole series to a file" in
  `src/io/pixie/tests.rs`. The engine's tests in `src/io/pixie/tests.rs` and the IDE's
  `PixieFileRefusalTest` hold the two readers to the same refusals, on
  files built by hand from the format page. §4.1 is pinned by round-trip
  tests on bit patterns for every codec in both stacks. For §7 and the
  "same bytes" of §6, `src/tests/example_data/pixie/shared_fixture.pxy` is
  reproduced byte for byte by an engine test and by the IDE's
  `PixieFixtureTest`, so a change on either side fails one of the two. §11
  is held by the tests named in ADR-0021 and by the tests in
  `src/io/oldpixie.rs`. §12 is pinned by
  `get_result_names_its_codec_and_carries_the_time_axis`, which also pins
  the default codec of §5.
- **Advisory**: §4.3 and §6 are held by review. §9.2 is held by each entry
  point reporting its own failures. The Run Manager's Save Results does not
  wait for the engine's reply, so its report of a failure is the weakest of
  these. §10 is the absence of an
  index, held by this record. The figures in §5 and §7 were measured once,
  in memory, on one machine, with a benchmark that is not in the
  repository. The sizes can be reproduced from `kalix list`.

## Links and references

- Format reference: `docs/pixie-format.md`
- Related: [ADR-0021](0021-data-file-extensions.md), which says how a file's
  name decides its format and how the old pair is refused.
- Related: [ADR-0003](0003-identity-and-labels.md). A series is identified
  by its number in the file, and its name is a label.
- Related: [ADR-0014](0014-stdio-whole-lines-replies-by-content.md), for the
  protocol that `get_result` belongs to.
- Gorilla: [Pelkonen et al., 2015](https://www.vldb.org/pvldb/vol8/p1816-teller.pdf)

## Amendments

*None yet.*
