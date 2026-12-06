# The Pixie file format (.pxy)

A Pixie file holds one or more timeseries of 64-bit values on a regular
timestep. It is a single binary file with the extension `.pxy`. This page is
the byte-level reference for readers and writers. The engine implementation is
in `src/io/pixie/` and the IDE implementation is in
`kalixide/src/main/java/com/kalix/ide/io/pixie/`.

## Design

- The file is a sequence of records. A reader walks them from the first byte
  and needs no index.
- Values are stored in blocks. A block holds a run of consecutive values of
  one series.
- Blocks are grouped into chunks. A chunk holds one block for each of several
  series over the same steps. The layout lets a file grow by whole chunks.
- Each block names its codec. A file may mix codecs.
- Every record carries a CRC-32, and so does every block.

## Conventions

- All integers are little-endian.
- A timestamp is a signed 64-bit count of seconds since 1970-01-01T00:00:00Z.
- A CRC-32 is the checksum used by zip and gzip (polynomial `0xEDB88320`).
- Series are numbered from 0 in the order their `define` records appear.

## File header

The file starts with a 20-byte header.

| Offset | Size | Field |
| --- | --- | --- |
| 0 | 6 | The bytes `50 49 58 49 45 00`, which are `PIXIE` and a zero byte. |
| 6 | 2 | Format version, unsigned. This page describes version 1. |
| 8 | 8 | Step size in seconds, unsigned. |
| 16 | 4 | CRC-32 of bytes 0 to 15. |

Every series in the file has the step size given in the header. A step size
of 0 means the step is unknown. In that case no series may hold more than one
value.

## Records

Records follow the header until the end of the file. Each record starts with
a one-byte tag. A reader refuses a tag it does not know.

There is no closing record. A file is valid after the header or after any
whole record, so a file is extended by appending records to it.

The engine's `pixie::append_file` extends a file, and the Python package's
`write_pixie` reaches it with `append=True`. A series whose name the file
holds is extended, and a series whose name the file does not hold gets a
`define` record after the records already there. Nothing in the file is
replaced. Values that overlap what a series holds are refused, and so are
values that would leave a gap after it. A name that the file holds twice is
refused, because the series to extend is not known.

A refused append leaves the file as it was. If the write fails part-way, the
file is cut back to the length it had. If there was no file, one is written,
and it is removed if the write fails. A process that is killed part-way
through an append leaves a file that ends inside a record. That file reads as
its whole records, as described below. An append to it is refused, and the
file is left as it is. `kalix convert` writes its whole records to a whole
file, which can then be appended to.

One writer appends to a file at a time. Nothing locks the file. An append
refuses a file whose length changed between reading its records and writing
to it, which catches some overlapping writers and not all.

A run that streams its results writes its file a chunk at a time. It writes
the header and a `define` record for each series, and then one chunk each time
the run has a number of new steps to release, with the last chunk after the
last step. Each chunk goes to the file when it is written. A run that stops
early leaves the chunks it wrote, and a run that is killed part-way through
a chunk leaves a file that ends inside a record.
`kalix simulate --stream-steps` is what asks for this.

A file whose step size is 0 was written from one value at most for each
series. A series in it cannot be extended, because the header holds the step
and a second value needs one. A new series of one value can be added.

A file that was cut off between two records reads as the records it holds,
and the format cannot tell it from a finished file. The software that writes
a file reports whether the write finished. A write that failed may leave such
a file under the name asked for.

A file that stops inside a record was cut off while that record was being
written. A reader reads the whole records before it and leaves the part
record out. The rules for a chunk are checked on whole records only. A file
that stops inside its header is refused.

The reader counts the bytes of the part record. `kalix list` prints the
count. `kalix convert` converts the whole records and warns with the count.
The Python package's `read_pixie` and `convert` warn with it. The IDE shows
the whole records and writes the count to its log. A model is not run on
such a file, and the refusal gives the count.

A reader cannot tell a part record from a whole record whose length was
damaged. If a damaged length makes a record seem to run past the end of the
file, the file reads as the whole records before that record, and everything
after is counted as the part record. Stray bytes after the last record read
the same way when the first of them is a tag. A stopped writer leaves one
record at most, so a count larger than one record is a sign of damage. This
is why an append does not cut a part record off.

Tags 1 and 2 are the only tags. Tag 3 was an end record in an unreleased
version of the format and is not used again.

### Define record (tag 1)

A define record introduces one series and gives its name.

| Size | Field |
| --- | --- |
| 1 | Tag, the value 1. |
| 4 | Length of the name in bytes, unsigned. |
| n | The name, in UTF-8. |
| 4 | CRC-32 of the record from the tag to the end of the name. |

Names need not be unique, and a name may be empty. A series is identified by
its number. A define record may come after chunk records, so a series can be
added to a file that already holds values.

### Chunk record (tag 2)

A chunk record holds blocks for one or more series over the same steps.

| Size | Field |
| --- | --- |
| 1 | Tag, the value 2. |
| 8 | Timestamp of the first step, signed. |
| 4 | Step count, unsigned. It is at least 1 and at most 16,777,216. |
| 4 | Block count, unsigned. It is at least 1. |
| 13 × block count | The block table, one entry per block. |
| 4 | CRC-32 of the record from the tag to the end of the block table. |
| | The blocks, in table order, with no padding. |

A block table entry is 13 bytes.

| Size | Field |
| --- | --- |
| 4 | Series number, unsigned. |
| 1 | Codec id. |
| 4 | Length of the block in bytes, unsigned. |
| 4 | CRC-32 of the block's bytes. |

The following rules apply to chunks.

- A chunk refers only to series defined earlier in the file.
- Table entries are in increasing order of series number, so a series appears
  at most once in a chunk.
- The end of a chunk is the first timestamp plus the step count times the
  step size. It is the timestamp one step after the chunk's last value, and
  it must fit a signed 64-bit integer.
- The chunks that hold a given series are in time order and are contiguous.
  Each one starts at the end of the previous one.

A series is the concatenation of its blocks. A series may start and end at
different times from the other series in the file. A series with no blocks is
empty.

## Codecs

A codec turns the values of one block into bytes and back. The number of
values is the chunk's step count. Every codec returns each value bit for bit,
including NaN payloads and negative zero. A block is decoded on its own, with
no state from any other block. A decoder fails unless the block yields the
step count of values and no bytes are left over.

| Id | Name | Summary |
| --- | --- | --- |
| 0 | `raw` | The values are stored unchanged. |
| 1 | `px1` | Each value is stored as its difference from the previous value. |
| 2 | `lz4s` | The bytes of the values are regrouped and then compressed with LZ4. |

A reader that meets an unknown codec id reports the series and the id. The
other series can still be read one at a time. Reading the whole file fails.

No block is shorter than its codec can produce. For a block of `n` values the
shortest lengths are as follows, and a reader may refuse a shorter block
without reading it.

| Codec | Shortest block in bytes |
| --- | --- |
| `raw` | `8n`, which is also its only length |
| `px1` | `8 + (n - 1) / 8`, rounded up |
| `lz4s` | `8n / 255`, rounded down |

### raw (id 0)

The block is the values in order. Each value is the 8 bytes of its IEEE 754
bit pattern, little-endian.

### px1 (id 1)

The block is a stream of bits. Bits fill each byte from the most significant
bit down. A field of several bits is written most significant bit first. The
last byte is padded with zero bits.

The first value is written as its 64-bit pattern. Each later value is XORed
with the value before it, and the result `x` is written as one of three
cases.

| Bits | Meaning |
| --- | --- |
| `0` | `x` is zero. The value repeats the previous one. |
| `10`, then `w` bits | `x` is written within the current window. |
| `11`, then 5 bits, 6 bits and `m` bits | A new window is set and `x` is written within it. |

A window is a run of bit positions in the 64-bit pattern. It is described by
`lead`, the number of bits above it, and `trail`, the number of bits below it.
Its width is `w = 64 - lead - trail`.

- In the third case the 5-bit field is `lead` and the 6-bit field is `m - 1`,
  where `m` is the new width. Then `trail = 64 - lead - m`. The `m` bits are
  `x` shifted right by `trail`. This window becomes the current window.
- In the second case the `w` bits are `x` shifted right by the current
  window's `trail`. The second case is not valid before the first use of the
  third case in the block.

`lead` is at most 31. A value whose XOR has more than 31 leading zero bits is
written with `lead` of 31.

An encoder may choose either case whenever both are valid. The Kalix encoders
compare the current window's width `w` with `m`, the width of the window the
third case would set for `x`. That window's `lead` is the number of leading
zero bits of `x`, capped at 31, and its `trail` is the number of trailing zero
bits of `x`. The encoders use the current window when
`x` fits within it and `w` is at most `m + 11`. Eleven bits is the cost of
setting a new window.

A decoder refuses a window with `lead + m` greater than 64, and a block whose
padding bits are not zero.

The scheme follows the value compression of
[Gorilla](https://www.vldb.org/pvldb/vol8/p1816-teller.pdf). The rule for
keeping a window differs from the paper's.

### lz4s (id 2)

The values are first written as in `raw`, giving `8n` bytes for `n` values.
The bytes are then regrouped. The regrouped buffer holds byte 0 of every
value, then byte 1 of every value, and so on to byte 7. Byte 0 is the least
significant byte.

The regrouped buffer is compressed as one
[LZ4 block](https://github.com/lz4/lz4/blob/dev/doc/lz4_Block_format.md). The
block has no frame, no size prefix and no checksum of its own. The decoder
knows the decompressed size, which is `8n`.

Any valid LZ4 block is accepted. The Kalix encoders in the engine and the IDE
use the same matching rules, so they produce the same bytes for the same
values.

## Errors

A reader checks a file in two stages, and names the file and the byte offset
when it refuses.

When it walks the records, a reader refuses the file in the following cases.

- The header does not start with the expected bytes, or its version is not
  known.
- The checksum of the header or of a record does not match.
- A record's tag is not known.
- The file ends inside its header.
- A series name is not valid UTF-8.
- A chunk breaks one of the rules above, or a series holds more than one
  value when the step size is 0.
- A block is shorter than its codec can produce.

When it reads a series, a reader refuses that series in the following cases.

- The checksum of one of its blocks does not match.
- One of its blocks uses a codec the reader does not know.
- One of its blocks does not decode to its chunk's step count.

A reader that only walks the records, as `kalix list` does, does not find
damage inside a block.

## Limits of the Kalix readers

The engine's reader holds every limit stated above and no others. The IDE's
reader also refuses the following, because of what its series can hold.

- A step size of 2^63 seconds or more.
- A series of more than about 2^31 values.
- A series name, or any other single record, of 2 GB or more.
- A timestamp more than about 292 million years from 1970, which is the range
  of a signed 64-bit count of milliseconds.

The Python package's `read_pixie` puts every series it reads in one
DataFrame, on one index from the earliest start to the latest end of those
series. It reads every series of the file unless it is given names. A series
is NaN where the file holds no value for it, so a value the file does not
hold and a NaN it does hold read the same. `read_pixie` refuses a file whose
series do not start on the same steps as each other. It refuses a file with
no step size whose series are at different times. It refuses a file whose
frame would hold more than 8 times the values the file holds, when that is
more than 50,000,000 values.
