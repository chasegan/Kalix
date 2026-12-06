"""Round-trip tests for kalix.read_pixie / kalix.write_pixie."""
from __future__ import annotations

import subprocess
import sys
import warnings

import numpy as np
import pandas as pd
import pytest

import kalix

# pylint: disable=import-outside-toplevel


def _make_df(n: int = 100,
             *,
             unit:str="s"
             ) -> pd.DataFrame:
    idx = pd.date_range("2020-01-01",
                        periods=n,
                        freq="h",
                        tz="UTC",
                        unit=unit) # type: ignore
    idx.name = "datetime"
    return pd.DataFrame(
        {
            "flow": np.sin(np.arange(n) * 0.1) * 10.0,
            "level": np.cos(np.arange(n) * 0.05) * 5.0 + 100.0,
        },
        index=idx,
    )


def _build_pxy(path, step, names, chunks):
    """Write a Pixie file by hand from docs/pixie-format.md, with raw blocks.

    `chunks` is a list of (start_unix_seconds, {series_number: values}). This is
    for files `write_pixie` cannot produce, such as one with an empty series.
    """
    import struct
    import zlib

    def with_crc(record: bytes) -> bytes:
        return record + struct.pack("<I", zlib.crc32(record))

    out = with_crc(b"PIXIE\x00" + struct.pack("<HQ", 1, step))
    for name in names:
        encoded = name.encode("utf-8")
        out += with_crc(b"\x01" + struct.pack("<I", len(encoded)) + encoded)
    for start, blocks in chunks:
        steps = len(next(iter(blocks.values())))
        table, data = b"", b""
        for number in sorted(blocks):
            block = struct.pack(f"<{steps}d", *blocks[number])
            table += struct.pack("<IBII", number, 0, len(block), zlib.crc32(block))
            data += block
        out += with_crc(b"\x02" + struct.pack("<qII", start, steps, len(blocks)) + table) + data
    path.write_bytes(out)


def test_roundtrip_basic(tmp_path):
    df = _make_df(1000)
    path = tmp_path / "test.pxy"

    kalix.write_pixie(path, df)
    assert path.exists()
    assert sorted(p.name for p in tmp_path.iterdir()) == ["test.pxy"]

    df2 = kalix.read_pixie(path)
    pd.testing.assert_frame_equal(df, df2,
                                  check_freq=False)


@pytest.mark.parametrize("codec", ["raw", "px1", "lz4s"])
def test_roundtrip_under_each_codec(tmp_path, codec):
    df = _make_df(500)
    path = tmp_path / "test.pxy"
    kalix.write_pixie(path, df, codec=codec)
    pd.testing.assert_frame_equal(df, kalix.read_pixie(path), check_freq=False)


def test_append_extends_the_columns_the_file_holds(tmp_path):
    df = _make_df(60)
    path = tmp_path / "grow.pxy"
    kalix.write_pixie(path, df.iloc[:40], append=True)  # no file yet: it is written
    # The columns are matched by name, in whatever order they are given.
    kalix.write_pixie(path, df.iloc[40:][["level", "flow"]], codec="px1", append=True)
    pd.testing.assert_frame_equal(kalix.read_pixie(path), df, check_freq=False)


def test_append_adds_a_column_the_file_does_not_hold(tmp_path):
    df = _make_df(60)
    path = tmp_path / "wider.pxy"
    kalix.write_pixie(path, df[["flow"]])
    kalix.write_pixie(path, df[["level"]], append=True)
    pd.testing.assert_frame_equal(kalix.read_pixie(path), df, check_freq=False)


def test_append_a_row_at_a_time(tmp_path):
    df = _make_df(12)
    path = tmp_path / "rows.pxy"
    kalix.write_pixie(path, df.iloc[:2])
    for row in range(2, 12):
        kalix.write_pixie(path, df.iloc[row:row + 1], append=True)
    pd.testing.assert_frame_equal(kalix.read_pixie(path), df, check_freq=False)


def test_a_file_written_from_one_row_cannot_be_extended_and_the_refusal_says_why(tmp_path):
    df = _make_df(3)
    path = tmp_path / "one_row.pxy"
    kalix.write_pixie(path, df.iloc[:1], append=True)
    for more in (df.iloc[1:2], df.iloc[1:3]):
        with pytest.raises(ValueError, match="Write it again from two or more values to give it one"):
            kalix.write_pixie(path, more, append=True)
    # Two rows show the step, and the file is then extended a row at a time.
    kalix.write_pixie(path, df.iloc[:2])
    kalix.write_pixie(path, df.iloc[2:3], append=True)
    pd.testing.assert_frame_equal(kalix.read_pixie(path), df, check_freq=False)


def test_append_replaces_nothing_and_leaves_no_gap(tmp_path):
    df = _make_df(30)
    path = tmp_path / "fixed.pxy"
    kalix.write_pixie(path, df.iloc[:20])
    before = path.read_bytes()

    with pytest.raises(ValueError, match="2020-01-01T19:00:00. A Pixie file is only extended, and no value in it is replaced"):
        kalix.write_pixie(path, df.iloc[19:], append=True)
    with pytest.raises(ValueError, match="2020-01-01T21:00:00, which leaves a gap. They must start at 2020-01-01T20:00:00"):
        kalix.write_pixie(path, df.iloc[21:], append=True)
    daily = pd.DataFrame(
        {"other": [1.0, 2.0]}, index=pd.date_range("2020-01-01", periods=2, freq="D", tz="UTC")
    )
    with pytest.raises(ValueError, match="the file has a step of 3600s"):
        kalix.write_pixie(path, daily, append=True)
    assert path.read_bytes() == before

    # Without append, the same call replaces the file.
    kalix.write_pixie(path, df.iloc[19:])
    assert len(kalix.read_pixie(path)) == 11


def test_list_pixie_lists_the_series_without_their_values(tmp_path):
    df = _make_df(60)
    path = tmp_path / "listed.pxy"
    kalix.write_pixie(path, df[["flow"]])
    kalix.write_pixie(path, df[["level"]].iloc[10:50], append=True)

    listing = kalix.list_pixie(path)
    assert list(listing.columns) == ["name", "values", "start", "end"]
    assert listing["name"].tolist() == ["flow", "level"]
    assert listing["values"].tolist() == [60, 40]
    assert listing["start"].tolist() == [df.index[0], df.index[10]]
    assert listing["end"].tolist() == [df.index[59], df.index[49]]
    assert listing.attrs["step_seconds"] == (df.index[1] - df.index[0]).total_seconds()

    # The values are not read: a file whose values are damaged still lists.
    data = bytearray(path.read_bytes())
    data[-1] ^= 0xFF
    path.write_bytes(bytes(data))
    with pytest.raises(ValueError, match="checksum does not match"):
        kalix.read_pixie(path)
    pd.testing.assert_frame_equal(kalix.list_pixie(path), listing)


def _assert_listing_dtypes(listing):
    assert listing["name"].dtype == object
    assert listing["values"].dtype == "int64"
    assert str(listing["start"].dtype) == "datetime64[s, UTC]"
    assert str(listing["end"].dtype) == "datetime64[s, UTC]"


def test_list_pixie_has_the_same_columns_whatever_the_file_holds(tmp_path):
    """The dtypes are the same for a full file, an empty series and no series."""
    full, empty, none = tmp_path / "full.pxy", tmp_path / "empty.pxy", tmp_path / "none.pxy"
    kalix.write_pixie(full, _make_df(5))
    _build_pxy(empty, 3600, ["nothing"], [])
    _build_pxy(none, 3600, [], [])
    for path in (full, empty, none):
        listing = kalix.list_pixie(path)
        _assert_listing_dtypes(listing)
        assert listing.attrs["step_seconds"] == 3600
    assert len(kalix.list_pixie(none)) == 0
    with pytest.raises(ValueError, match="holds no series"):
        kalix.read_pixie(none)


def test_list_pixie_keeps_dates_that_nanoseconds_cannot_hold(tmp_path):
    """Dates before 1677 and after 2262 are listed, and read, as they are."""
    day = 86400
    year_1500 = int(np.datetime64("1500-01-01", "s").astype("int64"))
    year_9000 = int(np.datetime64("9000-01-01", "s").astype("int64"))
    path = tmp_path / "far.pxy"
    _build_pxy(path, day, ["early"], [(year_1500, {0: [1.0, 2.0, 3.0]})])
    listing = kalix.list_pixie(path)
    _assert_listing_dtypes(listing)
    assert listing["start"].dt.tz_localize(None).to_numpy()[0] == np.datetime64("1500-01-01", "s")
    assert listing["end"].dt.tz_localize(None).to_numpy()[0] == np.datetime64("1500-01-03", "s")
    assert len(kalix.read_pixie(path, series="early")) == 3
    # pandas before 2.1 could not print these dates, which is why 2.1 is the
    # oldest that Kalix takes.
    assert "1500-01-01" in listing.to_string()

    late = tmp_path / "late.pxy"
    _build_pxy(late, day, ["late"], [(year_9000, {0: [1.0]})])
    assert kalix.list_pixie(late)["start"].dt.tz_localize(None).to_numpy()[0] == np.datetime64("9000-01-01", "s")


def test_list_pixie_of_a_file_with_no_step(tmp_path):
    """A file written from one row has no timestep, and each series ends where it starts."""
    path = tmp_path / "one_row.pxy"
    with warnings.catch_warnings():
        warnings.simplefilter("ignore")
        kalix.write_pixie(path, _make_df(1))
    listing = kalix.list_pixie(path)
    assert listing.attrs["step_seconds"] == 0
    assert listing["values"].tolist() == [1] * len(listing)
    assert listing["start"].tolist() == listing["end"].tolist()


def test_list_and_read_refuse_an_old_pixie_pair_by_name(tmp_path):
    for call in (kalix.list_pixie, kalix.read_pixie):
        with pytest.raises(ValueError, match="which read_pixie and list_pixie do not read. Convert it with: kalix.convert"):
            call(tmp_path / "old.pxt")
    with pytest.raises(OSError):
        kalix.list_pixie(tmp_path / "missing.pxy")


def test_read_pixie_keeps_both_of_two_series_with_one_name(tmp_path):
    """Read whole, a file with a name twice gives two columns of that name."""
    path = tmp_path / "twins.pxy"
    _build_pxy(path, 3600, ["twin", "twin", "only"], [(0, {0: [1.0, 2.0], 1: [3.0, 4.0], 2: [5.0, 6.0]})])
    frame = kalix.read_pixie(path)
    assert list(frame.columns) == ["twin", "twin", "only"]
    assert frame.to_numpy().T.tolist() == [[1.0, 2.0], [3.0, 4.0], [5.0, 6.0]]
    assert kalix.list_pixie(path)["name"].tolist() == ["twin", "twin", "only"]


def test_read_pixie_of_named_series_from_a_daily_file(tmp_path):
    index = pd.date_range("2020-01-01", periods=30, freq="D", tz="UTC", unit="s", name="date")
    df = pd.DataFrame({"a": np.arange(30.0), "b": np.arange(30.0) * 2}, index=index)
    path = tmp_path / "daily.pxy"
    kalix.write_pixie(path, df)
    pd.testing.assert_frame_equal(kalix.read_pixie(path, series=["b"]), df[["b"]], check_freq=False)


def test_list_pixie_shows_a_series_with_no_values(tmp_path):
    path = tmp_path / "empty.pxy"
    _build_pxy(path, 3600, ["nothing"], [])
    listing = kalix.list_pixie(path)
    assert listing["name"].tolist() == ["nothing"]
    assert listing["values"].tolist() == [0]
    assert listing["start"].isna().all() and listing["end"].isna().all()


def test_read_pixie_reads_the_series_asked_for(tmp_path):
    df = _make_df(60)
    path = tmp_path / "some.pxy"
    kalix.write_pixie(path, df, codec="raw")
    names = kalix.list_pixie(path)["name"].tolist()
    assert names == list(df.columns) and len(names) >= 2
    first, last = names[0], names[-1]

    # In the order asked for, which need not be the file's order.
    pd.testing.assert_frame_equal(
        kalix.read_pixie(path, series=[last, first]), df[[last, first]], check_freq=False
    )
    # One name on its own is taken as one series.
    pd.testing.assert_frame_equal(kalix.read_pixie(path, series=first), df[[first]], check_freq=False)
    # Any iterable of names will do.
    pd.testing.assert_frame_equal(
        kalix.read_pixie(path, series=(name for name in [first])), df[[first]], check_freq=False
    )

    # Only those series are read. With the last series' values damaged, the
    # first still reads, and the whole file and the last series do not.
    whole = path.read_bytes()
    data = bytearray(whole)
    data[-1] ^= 0xFF
    path.write_bytes(bytes(data))
    pd.testing.assert_frame_equal(kalix.read_pixie(path, series=[first]), df[[first]], check_freq=False)
    with pytest.raises(ValueError, match=f"series '{last}': a block's checksum does not match"):
        kalix.read_pixie(path, series=[last])
    with pytest.raises(ValueError, match="checksum does not match"):
        kalix.read_pixie(path)

    # And the other way about. The blocks are raw, of 8 bytes a value, and the
    # last series' block ends the file, so this byte is in the block before it.
    data = bytearray(whole)
    data[-(len(df) * 8) - 1] ^= 0xFF
    path.write_bytes(bytes(data))
    pd.testing.assert_frame_equal(kalix.read_pixie(path, series=[last]), df[[last]], check_freq=False)
    with pytest.raises(ValueError, match="checksum does not match"):
        kalix.read_pixie(path, series=[names[-2]])


def test_read_pixie_indexes_by_the_series_asked_for(tmp_path):
    """The index covers the series that were read, not every series in the file."""
    df = _make_df(60)
    path = tmp_path / "ranges.pxy"
    kalix.write_pixie(path, df[["flow"]])
    kalix.write_pixie(path, df[["level"]].iloc[10:50], append=True)
    pd.testing.assert_frame_equal(
        kalix.read_pixie(path, series=["level"]), df[["level"]].iloc[10:50], check_freq=False
    )
    both = kalix.read_pixie(path, series=["level", "flow"])
    assert len(both) == 60 and both["level"].isna().sum() == 20


def test_read_pixie_refuses_names_it_cannot_read(tmp_path):
    path = tmp_path / "names.pxy"
    kalix.write_pixie(path, _make_df(10))
    with pytest.raises(kalix.KalixKeyError, match="has no series named 'flwo'"):
        kalix.read_pixie(path, series=["flow", "flwo"])
    with pytest.raises(KeyError):
        kalix.read_pixie(path, series="flwo")
    with pytest.raises(ValueError, match="Series 'flow' was asked for twice"):
        kalix.read_pixie(path, series=["flow", "flow"])
    with pytest.raises(ValueError, match="No series were asked for"):
        kalix.read_pixie(path, series=[])
    for not_names, shown in ([0], "0 (int)"), (0, "0 (int)"), (b"flow", "b'flow' (bytes)"), ([b"flow"], "b'flow' (bytes)"):
        with pytest.raises(TypeError) as refusal:
            kalix.read_pixie(path, series=not_names)
        assert str(refusal.value) == f"series must be a name or names, not {shown}"

    # A name that is not there is refused before any values are read, so the
    # refusal is the same when the values of the other series are damaged.
    data = bytearray(path.read_bytes())
    data[-1] ^= 0xFF
    path.write_bytes(bytes(data))
    with pytest.raises(kalix.KalixKeyError, match="has no series named 'flwo'"):
        kalix.read_pixie(path, series=["level", "flwo"])

    twins = tmp_path / "twins.pxy"
    _build_pxy(twins, 3600, ["twin", "twin", "only"], [])
    with pytest.raises(ValueError, match="holds two series named 'twin'"):
        kalix.read_pixie(twins, series=["twin"])
    assert list(kalix.read_pixie(twins, series=["only"]).columns) == ["only"]


def test_list_and_read_warn_of_a_file_that_ends_inside_a_record(tmp_path):
    df = _make_df(200)
    path = tmp_path / "cut.pxy"
    kalix.write_pixie(path, df.iloc[:100])
    whole = path.stat().st_size
    kalix.write_pixie(path, df.iloc[100:], append=True)
    path.write_bytes(path.read_bytes()[: whole + 20])
    with pytest.warns(UserWarning, match="ends inside a record. Its last 20 bytes"):
        listing = kalix.list_pixie(path)
    assert listing["values"].tolist() == [100] * len(df.columns)
    with pytest.warns(UserWarning, match="ends inside a record. Its last 20 bytes"):
        some = kalix.read_pixie(path, series=["flow"])
    pd.testing.assert_frame_equal(some, df[["flow"]].iloc[:100], check_freq=False)


def test_append_refuses_a_name_the_file_holds_twice(tmp_path):
    path = tmp_path / "twins.pxy"
    _build_pxy(path, 3600, ["twin", "twin"], [])
    with pytest.raises(ValueError, match="more than one series named 'twin'"):
        kalix.write_pixie(path, _make_df(3).rename(columns={"flow": "twin"}), append=True)


def test_write_rejects_an_unknown_codec(tmp_path):
    with pytest.raises(ValueError, match="unknown codec 'gorilla'"):
        kalix.write_pixie(tmp_path / "test.pxy", _make_df(5), codec="gorilla")
    assert not (tmp_path / "test.pxy").exists()


def test_write_requires_the_pxy_extension(tmp_path):
    df = _make_df(5)
    with pytest.raises(ValueError, match="named .pxy"):
        kalix.write_pixie(tmp_path / "x.dat", df)
    for old in ["x.pxt", "x.pxb"]:
        with pytest.raises(ValueError, match="no longer writes"):
            kalix.write_pixie(tmp_path / old, df)
    assert list(tmp_path.iterdir()) == []


def test_read_refuses_the_old_pair_with_the_conversion(tmp_path):
    for old in ["x.pxt", "x.pxb"]:
        with pytest.raises(ValueError, match=r"kalix\.convert\('.*x\.pxt', '.*x\.pxy'\)"):
            kalix.read_pixie(tmp_path / old)


def test_read_of_a_missing_file_is_an_oserror(tmp_path):
    with pytest.raises(OSError, match="missing.pxy") as refused:
        kalix.read_pixie(tmp_path / "missing.pxy")
    assert str(refused.value).count("missing.pxy") == 1, "the file is named once"


def test_simulate_refuses_an_old_pixie_output_name_before_the_run(tmp_path):
    """The name is refused before the model is looked for, so no run is lost to it."""
    with pytest.raises(RuntimeError, match="no longer writes"):
        kalix.simulate(tmp_path / "no_such_model.ini", output_file=tmp_path / "out.pxb")


def test_read_of_a_damaged_file_is_a_valueerror(tmp_path):
    path = tmp_path / "damaged.pxy"
    kalix.write_pixie(path, _make_df(50))
    data = bytearray(path.read_bytes())
    data[-1] ^= 0xFF  # inside a block, whose checksum then does not match
    path.write_bytes(bytes(data))
    with pytest.raises(ValueError, match="damaged.pxy"):
        kalix.read_pixie(path)


def test_a_file_that_ends_inside_a_record_reads_as_its_whole_records_with_a_warning(tmp_path):
    df = _make_df(50)
    path = tmp_path / "cut.pxy"
    kalix.write_pixie(path, df.iloc[:30])
    whole = len(path.read_bytes())
    kalix.write_pixie(path, df.iloc[30:40], append=True)
    path.write_bytes(path.read_bytes()[:-5])  # the append was stopped five bytes short
    part = len(path.read_bytes()) - whole

    with pytest.warns(UserWarning, match=f"ends inside a record. Its last {part} bytes"):
        back = kalix.read_pixie(path)
    pd.testing.assert_frame_equal(back, df.iloc[:30], check_freq=False)

    # An append does not cut the part record off. The file is left as it is.
    cut = path.read_bytes()
    with pytest.raises(ValueError, match=f"the file ends inside a record, and its last {part} bytes"):
        kalix.write_pixie(path, df.iloc[30:], append=True)
    assert path.read_bytes() == cut

    # convert writes the whole records to a whole file and says what it left out.
    with pytest.warns(UserWarning, match=f"Its last {part} bytes are part of that record and were not converted"):
        kalix.convert(path, path)
    kalix.write_pixie(path, df.iloc[30:], append=True)
    with warnings.catch_warnings():
        warnings.simplefilter("error")
        pd.testing.assert_frame_equal(kalix.read_pixie(path), df, check_freq=False)


def test_an_ordinary_file_of_one_long_and_many_short_series_reads(tmp_path):
    """One gauge of 135 years and 120 gauges of 10 years is a frame of 6 million values."""
    day = 86400
    names = ["long"] + [f"g{i}" for i in range(120)]
    chunks = [(0, {0: [1.0] * 49308})] + [(45000 * day, {i: [2.0] * 3652}) for i in range(1, 121)]
    path = tmp_path / "gauges.pxy"
    _build_pxy(path, day, names, chunks)
    df = kalix.read_pixie(path)
    assert df.shape == (49308, 121)
    assert df["g7"].count() == 3652


@pytest.mark.skipif(sys.platform == "win32", reason="needs a file size limit")
def test_an_append_that_fails_part_way_cuts_the_file_back(tmp_path):
    """The write is stopped by a file size limit, in another process so the limit ends with it."""
    path = tmp_path / "limited.pxy"
    kalix.write_pixie(path, _make_df(100))
    before = path.read_bytes()
    script = (
        "import resource, signal, sys\n"
        "import numpy as np, pandas as pd, kalix\n"
        "signal.signal(signal.SIGXFSZ, signal.SIG_IGN)\n"
        "path, size = sys.argv[1], int(sys.argv[2])\n"
        "idx = pd.date_range('2020-01-05 04:00', periods=200000, freq='h', tz='UTC')\n"
        "rng = np.random.default_rng(1)\n"
        "df = pd.DataFrame({'flow': rng.random(200000), 'level': rng.random(200000)}, index=idx)\n"
        "resource.setrlimit(resource.RLIMIT_FSIZE, (size + 40000, resource.RLIM_INFINITY))\n"
        "try:\n"
        "    kalix.write_pixie(path, df, codec='raw', append=True)\n"
        "except OSError:\n"
        "    sys.exit(7)\n"
    )
    done = subprocess.run([sys.executable, "-c", script, str(path), str(len(before))], check=False)
    assert done.returncode == 7, "the append should fail with an OSError"
    assert path.read_bytes() == before


def test_pre1970_timestamps(tmp_path):
    """1889-01-01 round-trip — the case that exposed the wrap_to_i64 bug earlier."""
    idx = pd.date_range("1889-01-01",
                        periods=24,
                        freq="h",
                        tz="UTC",
                        unit="s")
    idx.name = "datetime"
    df = pd.DataFrame({"v": np.arange(24, dtype=float)}, index=idx)
    path = tmp_path / "old.pxy"

    kalix.write_pixie(path, df)
    df2 = kalix.read_pixie(path)
    pd.testing.assert_frame_equal(df, df2,
                                  check_freq=False)


def test_one_row_writes_no_timestep(tmp_path):
    """One row gives no timestep. The file records 0, not an assumed day, so the
    Pixie is refused at run as a one-row CSV is; the row still round-trips."""
    import struct

    idx = pd.DatetimeIndex(["2020-01-01"], tz="UTC")
    idx.name = "datetime"
    df = pd.DataFrame({"v": [1.5]}, index=idx)
    path = tmp_path / "one.pxy"

    kalix.write_pixie(path, df)
    (step,) = struct.unpack_from("<Q", path.read_bytes(), 8)
    assert step == 0
    df2 = kalix.read_pixie(path)
    assert list(df2["v"]) == [1.5]
    assert list(df2.index) == list(idx)


def test_empty_series_is_a_nan_column(tmp_path):
    """A file mixing a full series with an empty one reads: the empty series has no
    timestamps of its own and comes back as NaN on the full series' timestamps."""
    path = tmp_path / "mixed.pxy"
    _build_pxy(path, 86400, ["v", "empty"], [(1577836800, {0: [1.0, 2.0, 3.0]})])

    df = kalix.read_pixie(path)
    assert list(df.columns) == ["v", "empty"]
    assert list(df["v"]) == [1.0, 2.0, 3.0]
    assert df["empty"].isna().all() and len(df["empty"]) == 3
    assert df.index[0] == pd.Timestamp("2020-01-01", tz="UTC")


def test_series_over_different_dates_share_an_index_with_nan_where_one_has_no_value(tmp_path):
    path = tmp_path / "starts.pxy"
    day = 86400
    _build_pxy(path, day, ["a", "b", "empty"], [
        (1577836800, {0: [1.0, 2.0, 3.0]}),
        (1577836800 + day, {1: [4.0, 5.0, 6.0]}),
    ])
    df = kalix.read_pixie(path)
    assert list(df.index) == list(pd.date_range("2020-01-01", periods=4, freq="D", tz="UTC"))
    np.testing.assert_array_equal(df["a"].to_numpy(), [1.0, 2.0, 3.0, np.nan])
    np.testing.assert_array_equal(df["b"].to_numpy(), [np.nan, 4.0, 5.0, 6.0])
    assert df["empty"].isna().all()


def test_read_refuses_series_that_cannot_share_an_index(tmp_path):
    day = 86400
    off = tmp_path / "off.pxy"
    _build_pxy(off, day, ["a", "b"], [(0, {0: [1.0, 2.0]}), (3600, {1: [4.0, 5.0]})])
    with pytest.raises(ValueError, match="series 'b' is not on the same steps as the earliest series, so one DataFrame cannot hold them"):
        kalix.read_pixie(off)

    sparse = tmp_path / "sparse.pxy"
    _build_pxy(sparse, 1, ["a", "b"], [(0, {0: [1.0]}), (10**10, {1: [4.0]})])
    with pytest.raises(ValueError) as refusal:
        kalix.read_pixie(sparse)
    assert str(refusal.value).startswith(
        f"The series of '{sparse}' are too sparse to read as one DataFrame. They hold 2 values"
    )

    # With names, the refusal speaks of the series asked for, and each reads alone.
    _build_pxy(sparse, 1, ["a", "b", "c"], [(0, {0: [1.0]}), (0, {2: [7.0, 8.0, 9.0]}), (10**10, {1: [4.0]})])
    with pytest.raises(ValueError) as refusal:
        kalix.read_pixie(sparse, series=["a", "b"])
    assert str(refusal.value).startswith(
        f"The series asked for from '{sparse}' are too sparse to read as one DataFrame. They hold 2 values"
    )
    assert len(kalix.read_pixie(sparse, series=["a"])) == 1 and len(kalix.read_pixie(sparse, series=["b"])) == 1

    # Many series make the frame wide, so the limit is on its cells and not its rows.
    wide = tmp_path / "wide.pxy"
    names = [f"s{i}" for i in range(60)]
    chunks = [(i, {i: [1.0]}) for i in range(59)] + [(1_000_000, {59: [1.0]})]
    _build_pxy(wide, 1, names, chunks)
    with pytest.raises(ValueError, match="They hold 60 values, and a frame of the 60 series over 1000001 steps would hold 60000060 values"):
        kalix.read_pixie(wide)

    no_step = tmp_path / "no_step.pxy"
    _build_pxy(no_step, 0, ["a", "b"], [(0, {0: [1.0]}), (day, {1: [4.0]})])
    with pytest.raises(ValueError, match="has no step size and series 'b' is at another time than the first, so one DataFrame cannot hold them"):
        kalix.read_pixie(no_step)


def test_append_of_a_later_column_reads_back_with_nan_before_it(tmp_path):
    df = _make_df(60)
    path = tmp_path / "later.pxy"
    kalix.write_pixie(path, df.iloc[:40])
    later = df.iloc[40:].assign(extra=np.arange(20.0))
    kalix.write_pixie(path, later, append=True)
    back = kalix.read_pixie(path)
    pd.testing.assert_frame_equal(back[["flow", "level"]], df, check_freq=False)
    assert back["extra"].iloc[:40].isna().all()
    np.testing.assert_array_equal(back["extra"].iloc[40:].to_numpy(), np.arange(20.0))


def test_nan_preserved(tmp_path):
    n = 10
    idx = pd.date_range("2020-01-01", periods=n, freq="h", tz="UTC")
    idx.name = "datetime"
    vals = np.arange(n, dtype=float)
    vals[3] = np.nan
    vals[7] = np.nan
    df = pd.DataFrame({"v": vals}, index=idx)
    path = tmp_path / "nan.pxy"

    kalix.write_pixie(path, df)
    df2 = kalix.read_pixie(path)
    np.testing.assert_array_equal(df["v"].values, df2["v"].values)


def test_write_rejects_irregular_timestep(tmp_path):
    # Build irregular index by stitching together two ranges.
    idx = pd.DatetimeIndex(
        ["2020-01-01 00:00", "2020-01-01 01:00", "2020-01-01 03:00"],
        tz="UTC",
        name="datetime",
    )
    df = pd.DataFrame({"v": [1.0, 2.0, 3.0]}, index=idx)
    with pytest.raises(ValueError, match="Irregular timestep"):
        kalix.write_pixie(tmp_path / "bad.pxy", df)


def test_write_naive_datetime_index_treated_as_utc(tmp_path):
    n = 24
    idx = pd.date_range("2020-01-01", periods=n, freq="h")  # naive
    df = pd.DataFrame({"v": np.arange(n, dtype=float)}, index=idx)

    kalix.write_pixie(tmp_path / "out.pxy", df)
    df2 = kalix.read_pixie(tmp_path / "out.pxy")

    np.testing.assert_array_equal(df2["v"].to_numpy(), df["v"].to_numpy())
    assert df2.index[0] == pd.Timestamp("2020-01-01", tz="UTC")
    assert df2.index.tz is not None # type: ignore


def test_write_promotes_zeroth_string_column_with_warning(tmp_path):
    df = pd.DataFrame({
        "time": ["2020-01-01", "2020-01-02", "2020-01-03"],
        "flow": [1.0, 2.0, 3.0],
    })
    with pytest.warns(UserWarning, match="auto-converted"):
        kalix.write_pixie(tmp_path / "out.pxy", df)

    df2 = kalix.read_pixie(tmp_path / "out.pxy")
    assert list(df2.columns) == ["flow"]
    assert df2.index[0] == pd.Timestamp("2020-01-01", tz="UTC")
    np.testing.assert_array_equal(df2["flow"].to_numpy(), [1.0, 2.0, 3.0])


def test_write_converts_string_index_with_warning(tmp_path):
    df = pd.DataFrame(
        {"v": [1.0, 2.0, 3.0]},
        index=pd.Index(["2020-01-01", "2020-01-02", "2020-01-03"]),
    )
    with pytest.warns(UserWarning, match="auto-converted"):
        kalix.write_pixie(tmp_path / "out.pxy", df)

    df2 = kalix.read_pixie(tmp_path / "out.pxy")
    assert df2.index[0] == pd.Timestamp("2020-01-01", tz="UTC")
    np.testing.assert_array_equal(df2["v"].to_numpy(), [1.0, 2.0, 3.0])


def test_write_rejects_integer_zeroth_column(tmp_path):
    df = pd.DataFrame({
        "epoch_ish": [0, 1, 2],
        "flow": [1.0, 2.0, 3.0],
    })
    with pytest.raises(TypeError, match="Integer/float"):
        kalix.write_pixie(tmp_path / "bad.pxy", df)


def test_write_rejects_float_zeroth_column(tmp_path):
    # Original failing case: a frame with default RangeIndex and a float
    # zeroth column should error (was the old "requires DatetimeIndex" path).
    df = pd.DataFrame({"v": [1.0, 2.0, 3.0]})
    with pytest.raises(TypeError, match="Integer/float"):
        kalix.write_pixie(tmp_path / "bad.pxy", df)


def test_write_rejects_integer_index(tmp_path):
    df = pd.DataFrame(
        {"v": [1.0, 2.0, 3.0]},
        index=pd.Index([100, 200, 300]),
    )
    with pytest.raises(TypeError, match="Integer/float"):
        kalix.write_pixie(tmp_path / "bad.pxy", df)


def test_write_does_not_mutate_input(tmp_path):
    df = pd.DataFrame({
        "time": ["2020-01-01", "2020-01-02"],
        "v": [1.0, 2.0],
    })
    original = df.copy(deep=True)

    with pytest.warns(UserWarning):
        kalix.write_pixie(tmp_path / "out.pxy", df)

    pd.testing.assert_frame_equal(df, original)


def test_simulate_roundtrip(tmp_path):
    """End-to-end: run an example model in-process and read its outputs back."""
    from pathlib import Path

    # Resolve relative to this test file → portable across machines and CI.
    repo_root = Path(__file__).resolve().parents[2]
    model_ini = repo_root / "src/tests/example_models/4/linked_model.ini"
    if not model_ini.exists():
        pytest.skip(f"example model not found at {model_ini}")

    out_base = tmp_path / "sim"
    kalix.simulate(model_ini, output_file=str(out_base) + ".pxy")

    assert (tmp_path / "sim.pxy").exists()

    df = kalix.read_pixie(str(out_base) + ".pxy")
    assert len(df) > 0
    assert len(df.columns) > 0


def test_model_input_from_pixie(tmp_path):
    """Pixie as a model *input*, closing the loop: write a file from pandas,
    name it in `[data]`, run, and read the results back."""
    idx = pd.date_range("2020-01-01", periods=5, freq="D", tz="UTC", unit="s")
    idx.name = "date"
    df = pd.DataFrame({"flow": [1.0, 2.0, 3.0, 4.0, 5.0]}, index=idx)
    kalix.write_pixie(tmp_path / "climate.pxy", df)

    model_ini = tmp_path / "model.ini"
    model_ini.write_text(
        "[kalix]\n"
        "start = 2020-01-01\n"
        "end = 2020-01-05\n"
        "\n"
        "[data]\n"
        "climate.pxy\n"
        "\n"
        "[node.a]\n"
        "loc = 0, 0\n"
        "type = inflow\n"
        "inflow = data.climate_pxy.by_name.flow\n"
        "ds_1 = sink\n"
        "\n"
        "[node.sink]\n"
        "loc = 1, 1\n"
        "type = blackhole\n"
        "\n"
        "[outputs]\n"
        "node.a.dsflow\n"
    )

    out_base = tmp_path / "out"
    kalix.simulate(model_ini, output_file=str(out_base) + ".pxy")

    results = kalix.read_pixie(str(out_base) + ".pxy")
    assert results["node.a.dsflow"].sum() == pytest.approx(15.0)


def test_model_input_old_pixie_pair_raises(tmp_path):
    """`[data]` does not read the old Pixie pair. Either half is refused by name,
    with the conversion to run."""
    for half in ["climate.pxt", "climate.pxb"]:
        model_ini = tmp_path / "model.ini"
        model_ini.write_text(
            "[kalix]\n"
            "start = 2020-01-01\n"
            "end = 2020-01-05\n"
            "\n"
            "[data]\n"
            f"{half}\n"
            "\n"
            "[node.bh]\n"
            "loc = 1, 2\n"
            "type = blackhole\n"
        )

        with pytest.raises(kalix.ModelParseError, match=r"kalix convert .*climate\.pxy"):
            kalix.Model.from_file(str(model_ini))


def test_model_input_missing_pixie_file_raises(tmp_path):
    """A named .pxy that is absent is a filesystem problem, so it is an OSError
    that names the file."""
    model_ini = tmp_path / "model.ini"
    model_ini.write_text(
        "[kalix]\n"
        "start = 2020-01-01\n"
        "end = 2020-01-05\n"
        "\n"
        "[data]\n"
        "climate.pxy\n"
        "\n"
        "[node.bh]\n"
        "loc = 1, 2\n"
        "type = blackhole\n"
    )

    with pytest.raises(OSError, match=r"climate\.pxy"):
        kalix.Model.from_file(str(model_ini))


def test_convert_takes_a_codec_for_a_pixie_output(tmp_path):
    csv = tmp_path / "flows.csv"
    csv.write_text("date,q\n2020-01-01,1.5\n2020-01-02,2.5\n2020-01-03,2.5\n")
    pxy = tmp_path / "flows.pxy"

    assert kalix.convert(csv, pxy) == [str(pxy)]
    default_bytes = pxy.read_bytes()
    assert kalix.convert(csv, pxy, codec="lz4s") == [str(pxy)]
    assert pxy.read_bytes() == default_bytes, "lz4s is the default"
    kalix.convert(csv, pxy, codec="raw")
    assert pxy.read_bytes() != default_bytes
    assert list(kalix.read_pixie(pxy)["q"]) == [1.5, 2.5, 2.5]

    with pytest.raises(ValueError, match="only to a .pxy output"):
        kalix.convert(pxy, tmp_path / "back.csv", codec="raw")
    with pytest.raises(ValueError, match="unknown codec"):
        kalix.convert(csv, pxy, codec="zstd")
    with pytest.raises(ValueError, match="no longer writes"):
        kalix.convert(csv, tmp_path / "flows.pxt")


def test_convert_reads_an_old_pixie_pair():
    from pathlib import Path
    import tempfile

    old = Path(__file__).resolve().parents[2] / "src/tests/example_data/oldpixie/doubles.pxt"
    if not old.exists():
        pytest.skip(f"old Pixie fixture not found at {old}")
    with tempfile.TemporaryDirectory() as folder:
        pxy = Path(folder) / "doubles.pxy"
        kalix.convert(old, pxy)
        df = kalix.read_pixie(pxy)
    assert list(df.columns) == ["flow", "storage", "gaps"]
    assert len(df) == 200
    assert df.index[0] == pd.Timestamp("1890-01-01", tz="UTC")


def test_simulate_streams_the_results_of_a_whole_run(tmp_path):
    """stream_steps writes the same values and the same mass balance report."""
    from pathlib import Path

    repo_root = Path(__file__).resolve().parents[2]
    model_ini = repo_root / "src/tests/example_models/4/linked_model.ini"
    if not model_ini.exists():
        pytest.skip(f"example model not found at {model_ini}")

    kalix.simulate(model_ini, output_file=tmp_path / "whole.pxy", mass_balance=tmp_path / "whole.txt")
    # The run is 62 steps, so 10 gives six full writes and a part one.
    kalix.simulate(
        model_ini,
        output_file=tmp_path / "streamed.pxy",
        mass_balance=tmp_path / "streamed.txt",
        stream_steps=10,
    )

    whole = kalix.read_pixie(tmp_path / "whole.pxy")
    streamed = kalix.read_pixie(tmp_path / "streamed.pxy")
    assert len(whole) == 62
    pd.testing.assert_frame_equal(streamed, whole, check_exact=True)
    assert (tmp_path / "streamed.txt").read_text() == (tmp_path / "whole.txt").read_text()
    # The values are the same and the files are not: a streamed file has a
    # chunk for each write.
    assert (tmp_path / "streamed.pxy").read_bytes() != (tmp_path / "whole.pxy").read_bytes()


def test_simulate_refuses_to_stream_without_a_pixie_file(tmp_path):
    """Streaming needs an output file, a Pixie one, and 1 or more steps."""
    from pathlib import Path

    repo_root = Path(__file__).resolve().parents[2]
    model_ini = repo_root / "src/tests/example_models/4/linked_model.ini"
    if not model_ini.exists():
        pytest.skip(f"example model not found at {model_ini}")

    with pytest.raises(ValueError, match="needs an output_file to stream results to"):
        kalix.simulate(model_ini, mass_balance=tmp_path / "mb.txt", stream_steps=30)
    for not_a_number in ("5", 2.0, 0.5, True):
        with pytest.raises(TypeError, match="stream_steps must be a whole number"):
            kalix.simulate(model_ini, output_file=tmp_path / "out.pxy", stream_steps=not_a_number)
    with pytest.raises(ValueError, match="stream_steps must be 1 or more"):
        kalix.simulate(model_ini, output_file=tmp_path / "out.pxy", stream_steps=0)
    with pytest.raises(RuntimeError, match="Results are streamed to a Pixie file"):
        kalix.simulate(model_ini, output_file=tmp_path / "out.csv", stream_steps=30)
    assert not (tmp_path / "out.pxy").exists()
    assert not (tmp_path / "out.csv").exists()


def test_simulate_requires_keyword_output_file(tmp_path):
    """output_file must be passed by name, not position."""
    with pytest.raises(TypeError):
        # pylint: disable=E1121
        kalix.simulate("m.ini", str(tmp_path / "out.pxy"))  # type: ignore


def test_simulate_raises_on_missing_model(tmp_path):
    with pytest.raises(RuntimeError):
        kalix.simulate(
            str(tmp_path / "does_not_exist.ini"),
            output_file=str(tmp_path / "out.pxy"),
        )


def test_simulate_rejects_no_outputs():
    with pytest.raises(ValueError, match="at least one"):
        kalix.simulate("m.ini")


def test_simulate_with_mass_balance(tmp_path):
    from pathlib import Path

    repo_root = Path(__file__).resolve().parents[2]
    model_ini = repo_root / "src/tests/example_models/4/linked_model.ini"
    if not model_ini.exists():
        pytest.skip(f"example model not found at {model_ini}")

    out = tmp_path / "sim.pxy"
    mb = tmp_path / "mass_balance.txt"
    kalix.simulate(model_ini, output_file=out, mass_balance=mb)

    assert out.exists()
    assert mb.exists()
    assert mb.stat().st_size > 0


def test_simulate_mass_balance_only(tmp_path):
    """Mass-balance-only run: no output_file, just the mass-balance report."""
    from pathlib import Path

    repo_root = Path(__file__).resolve().parents[2]
    model_ini = repo_root / "src/tests/example_models/4/linked_model.ini"
    if not model_ini.exists():
        pytest.skip(f"example model not found at {model_ini}")

    mb = tmp_path / "mass_balance.txt"
    kalix.simulate(model_ini, mass_balance=mb)

    assert mb.exists()
    assert not (tmp_path / "sim.pxy").exists()


def test_cli_pixie_output_is_readable(tmp_path):
    """If the kalix CLI produces a .pxy file, we can read it.

    Skipped if the kalix binary or example model isn't available; this is a
    smoke check, not a strict requirement.
    """
    import shutil
    import subprocess
    from pathlib import Path

    repo_root = Path(__file__).resolve().parents[2]
    # The repository's own build first, newest of the two: a released kalix on
    # the PATH may be older than this package and not write .pxy.
    built = [p for p in (repo_root / "target/debug/kalix", repo_root / "target/release/kalix") if p.exists()]
    kalix_bin = str(max(built, key=lambda p: p.stat().st_mtime)) if built else shutil.which("kalix")
    model_ini = repo_root / "src/tests/example_models/4/linked_model.ini"

    if not model_ini.exists() or not kalix_bin or not Path(kalix_bin).exists():
        pytest.skip("kalix binary or example model unavailable")

    out_base = tmp_path / "sim"
    result = subprocess.run(
        [kalix_bin, "simulate", str(model_ini), "-o", str(out_base) + ".pxy"],
        capture_output=True,
        text=True,
        timeout=60,
        check=True,
    )
    assert result.returncode == 0, result.stderr
    assert (tmp_path / "sim.pxy").exists()

    df = kalix.read_pixie(str(out_base) + ".pxy")
    assert len(df) > 0
    assert len(df.columns) > 0


def test_read_names_the_index_date_or_datetime(tmp_path):
    """The index name follows the engine's CSV heading rule: bare dates are a
    "date", anything carrying a time of day a "datetime"."""
    daily = pd.date_range("2020-01-01", periods=3, freq="D", tz="UTC", unit="s")
    kalix.write_pixie(tmp_path / "daily.pxy", pd.DataFrame({"v": [1.0, 2.0, 3.0]}, index=daily))
    assert kalix.read_pixie(tmp_path / "daily.pxy").index.name == "date"

    nine_am = pd.date_range("2020-01-01 09:00", periods=3, freq="D", tz="UTC", unit="s")
    kalix.write_pixie(tmp_path / "nine.pxy", pd.DataFrame({"v": [1.0, 2.0, 3.0]}, index=nine_am))
    assert kalix.read_pixie(tmp_path / "nine.pxy").index.name == "datetime"

    hourly = pd.date_range("2020-01-01", periods=3, freq="h", tz="UTC", unit="s")
    kalix.write_pixie(tmp_path / "hourly.pxy", pd.DataFrame({"v": [1.0, 2.0, 3.0]}, index=hourly))
    assert kalix.read_pixie(tmp_path / "hourly.pxy").index.name == "datetime"
