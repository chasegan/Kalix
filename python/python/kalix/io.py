"""Pandas-friendly I/O for Kalix data formats.

Currently: read/write of Pixie (`.pxy`) timeseries files, and engine-backed
file conversion between CSV and Pixie (`convert`).
Future readers/writers will live alongside.
"""
from __future__ import annotations

import warnings

import numpy as np
import pandas as pd

from kalix._native import (
    _convert_file_raw,
    _list_pixie_raw,
    _read_pixie_raw,
    _write_pixie_raw,
)
from collections.abc import Iterable
from typing import Optional

from kalix._util import PathLike, build_time_indexed_df, index_name

__all__ = ["convert", "list_pixie", "read_pixie", "write_pixie"]


def list_pixie(path: PathLike) -> pd.DataFrame:
    """List the series in a Pixie file (``.pxy``) without reading their values.

    This reads the file's records and none of its values, so it is quick and
    needs far less memory than the values would. The memory grows with the
    number of chunks the file was written in. Use it to find the names to
    give :func:`read_pixie` as ``series``.

    Parameters
    ----------
    path
        Path to the ``.pxy`` file. An old Pixie pair (``.pxt`` and ``.pxb``)
        is refused; ``convert`` brings one into ``.pxy``.

    Returns
    -------
    DataFrame
        One row for each series, in the order the file holds them. The
        columns are ``name``, ``values`` (the number of values), and
        ``start`` and ``end`` (the UTC timestamps of the first and last
        values, or ``NaT`` for a series with no values). The file's timestep
        in seconds is in ``DataFrame.attrs["step_seconds"]``, and is 0 for a
        file that was written from one value at most for each series.

    Warns
    -----
    UserWarning
        The file ends inside a record, which a writer leaves when it is
        stopped part-way. The whole records before it are listed.

    Raises
    ------
    ValueError
        The file is damaged or is not a Pixie file.
    OSError
        The file could not be opened or read.

    Examples
    --------
    >>> listing = kalix.list_pixie("results.pxy")
    >>> names = listing["name"].tolist()
    """
    step, names, counts, starts, ends = _list_pixie_raw(str(path))

    def as_times(seconds: list[int | None]) -> pd.DatetimeIndex:
        # Through datetime64[s], as build_time_indexed_df does, so that dates
        # outside 1677 to 2262 are kept.
        whole = np.array(
            [np.datetime64("NaT") if one is None else np.datetime64(one, "s") for one in seconds],
            dtype="datetime64[s]",
        )
        return pd.DatetimeIndex(whole).tz_localize("UTC")

    listing = pd.DataFrame(
        {
            "name": pd.Series(names, dtype=object),
            "values": pd.Series(counts, dtype="int64"),
            "start": as_times(starts),
            "end": as_times(ends),
        }
    )
    listing.attrs["step_seconds"] = step
    return listing


def read_pixie(
    path: PathLike, series: str | Iterable[str] | None = None
) -> pd.DataFrame:
    """Read a Pixie file (``.pxy``) into a pandas DataFrame.

    Parameters
    ----------
    path
        Path to the ``.pxy`` file. An old Pixie pair (``.pxt`` and ``.pxb``)
        is refused; ``convert`` brings one into ``.pxy``.
    series
        The names of the series to read, or one name. Only those series are
        read from the file, so a few series of a large file need the memory
        of those few and of the file's records. The columns come back in the
        order the names are given, which for a set is no particular order.
        Without it, every series is read, in the file's order.
        :func:`list_pixie` gives the names a file holds.

    Returns
    -------
    DataFrame
        Index is a UTC ``DatetimeIndex`` named ``"date"``, or ``"datetime"``
        when the timestamps carry a time of day (the engine's CSV heading
        rule); columns are series names with float64 values. The index runs
        from the earliest start to the latest end of the series that were
        read, and a series is NaN where the file holds no value for it. A
        value the file does not hold and a NaN it does hold look the same in
        the frame.

    Warns
    -----
    UserWarning
        The file ends inside a record, which a writer leaves when it is
        stopped part-way. The whole records before it are read.

    Raises
    ------
    KalixKeyError
        A name in ``series`` is not in the file. No values are read.
    ValueError
        The file is damaged, is not a Pixie file, or holds no series. This is
        also raised when the series read cannot share one index. That is the
        case when one starts off the steps of the earliest, and when the file
        has no timestep and they are at different times. It is also the case
        when the frame would hold more than 8 times the values of the series
        read and more than 50 million values. None of these reads any values.
        It is raised too when ``series`` is empty, names a series twice, or
        names a series the file holds twice.
    TypeError
        ``series`` is not a name or names.
    OSError
        The file could not be opened or read.

    Examples
    --------
    >>> kalix.read_pixie("results.pxy", series=["node.dam.volume", "node.gauge.ds_1"])
    """
    def not_names(what: object) -> TypeError:
        return TypeError(
            f"series must be a name or names, not {what!r} ({type(what).__name__})"
        )

    if series is None:
        names = None
    elif isinstance(series, str):
        names = [series]
    elif isinstance(series, (bytes, bytearray)):
        # These iterate as numbers, which would be a puzzling thing to refuse.
        raise not_names(series)
    else:
        try:
            names = list(series)
        except TypeError:
            raise not_names(series) from None
        for name in names:
            if not isinstance(name, str):
                raise not_names(name)
    timestamps_sec, columns = _read_pixie_raw(str(path), names)
    return build_time_indexed_df(timestamps_sec, columns)


def _is_default_range_index(idx: pd.Index) -> bool:
    return (
        isinstance(idx, pd.RangeIndex)
        and idx.start == 0
        and idx.step == 1
    )


def _coerce_to_datetime_index(df: pd.DataFrame) -> pd.DataFrame:
    """Return a df with a tz-aware UTC DatetimeIndex, shallow-copying if needed.

    Heuristics for non-DatetimeIndex inputs:
      * default ``RangeIndex(0, n, 1)``: promote and drop the zeroth column;
      * otherwise: convert the existing index in place.

    Integer/float dtypes are never auto-interpreted as datetimes (avoids
    silently treating values as epoch nanoseconds). A ``UserWarning`` is
    emitted on any auto-conversion path.
    """
    idx = df.index

    if isinstance(idx, pd.DatetimeIndex):
        if idx.tz is None:
            df = df.copy(deep=False)
            df.index = idx.tz_localize("UTC")
        return df

    if _is_default_range_index(idx):
        if df.shape[1] == 0:
            raise ValueError(
                "DataFrame has no DatetimeIndex and no columns to promote"
            )
        column_name = df.columns[0]
        candidate = df.iloc[:, 0]
        source_desc = f"column '{column_name}'"
    else:
        column_name = None
        candidate = pd.Series(idx)
        source_desc = "index"

    # Reject numerics outright — pd.to_datetime would silently treat them as ns.
    if candidate.dtype.kind in "iufb":
        raise TypeError(
            f"Cannot interpret {source_desc} as datetimes: dtype is "
            f"{candidate.dtype}. Integer/float values are not auto-converted "
            "(this avoids silently misinterpreting them as epoch nanoseconds). "
            "Set a DatetimeIndex explicitly before calling write_pixie."
        )

    try:
        new_index = pd.to_datetime(candidate, utc=True, errors="raise")
    except (ValueError, TypeError) as e:
        raise TypeError(
            f"Cannot convert {source_desc} to a DatetimeIndex: {e}"
        ) from e

    new_index = pd.DatetimeIndex(new_index)
    new_index.name = index_name(new_index)

    df = df.copy(deep=False)
    if column_name is not None:
        df = df.drop(columns=[column_name])
    df.index = new_index

    warnings.warn(
        f"write_pixie: auto-converted {source_desc} to a UTC DatetimeIndex.",
        UserWarning,
        stacklevel=3,
    )
    return df


def write_pixie(
    path: PathLike,
    df: pd.DataFrame,
    codec: Optional[str] = None,
    append: bool = False,
) -> None:
    """Write a pandas DataFrame to a Pixie file (``.pxy``).

    Values are stored bit for bit, whichever codec is used. A file already at
    ``path`` is replaced, unless ``append`` is given.

    Parameters
    ----------
    path
        Output path. It must end in ``.pxy``.
    df
        Data to write. Preferred form: a ``DatetimeIndex`` (tz-aware UTC) with
        a regular timestep, one series per column.

        If the index is not a ``DatetimeIndex``, two heuristics are tried
        (each emits a ``UserWarning``):

        * default ``RangeIndex(0, n, 1)``: the zeroth column is promoted and
          dropped from the body;
        * any other non-default index: the index itself is converted.

        Conversion uses ``pd.to_datetime(..., utc=True)``. Integer or float
        dtypes are rejected to avoid silently misinterpreting values as
        epoch nanoseconds.

        A naive ``DatetimeIndex`` is localised to UTC silently.
    codec
        How the values are compressed: ``"lz4s"`` (the default), ``"px1"`` or
        ``"raw"``. The codecs differ in file size and speed only.
    append
        Add ``df`` to the file at ``path`` and replace nothing in it. If
        there is no file at ``path``, it is written.

        A column whose name the file holds extends that series, and its first
        row must be the step after the last value the file holds. A column
        whose name the file does not hold is added as a new series. Rows that
        overlap what the file holds are refused, and so are rows that would
        leave a gap. ``df`` must be on the file's timestep. A ``df`` of one
        row shows no timestep, so it is accepted on any. A new column is not
        checked against the times of the others, and ``read_pixie`` refuses
        a file whose series start off each other's steps.

        A file that was first written from one row has no timestep and cannot
        be extended. Write the first two rows together.

        Only one process may append to a file at a time.

        A file that ends inside a record is refused and left as it is.
        ``kalix.convert(path, path)`` writes what it holds to a whole file.

        The codec applies to the values being added, and may differ from the
        codec of the values the file holds.

    Raises
    ------
    ValueError
        ``df`` cannot be written as asked. With ``append``, the file is left
        as it was.
    OSError
        The file could not be written. With ``append``, the file is cut back
        to the length it had, and a file that was not there is removed.
    """
    df = _coerce_to_datetime_index(df)
    if df.empty:
        raise ValueError("DataFrame is empty")

    # Explicit unit conversion: pandas 3.0 defaults to µs (was ns in 2.x), so
    # don't assume astype("int64") gives nanoseconds.
    timestamps_sec = np.asarray(
        df.index.tz_convert("UTC").as_unit("s").asi8, dtype=np.int64
    )

    series_names = [str(col) for col in df.columns]
    values_per_series = [
        np.ascontiguousarray(df[col].to_numpy(), dtype=np.float64)
        for col in df.columns
    ]

    _write_pixie_raw(
        str(path),
        series_names,
        timestamps_sec,
        values_per_series,
        codec,
        append,
    )


def convert(
    input_path: PathLike,
    output_path: PathLike,
    codec: Optional[str] = None,
) -> list[str]:
    """Convert a timeseries file between formats (CSV, compressed CSV, Pixie).

    Mirrors the CLI's ``kalix convert INPUT OUTPUT`` — both call the same
    engine conversion, so they can never disagree.

    Parameters
    ----------
    input_path
        Path to the input file: ``.csv`` (date-indexed CSV), ``.csv.zip``
        (the same CSV zip-compressed, one file per archive — the convention
        pandas reads and writes), ``.csv.gz`` (the same CSV
        gzip-compressed) or ``.pxy`` (Pixie). An old Pixie pair is also
        read, named by its ``.pxt`` or its ``.pxb``.
    output_path
        Path to the output file: ``.csv``, ``.csv.zip``, ``.csv.gz`` or
        ``.pxy``. Converting within a format re-encodes. The old Pixie pair
        cannot be written.
    codec
        The codec of a ``.pxy`` output: ``"lz4s"`` (the default), ``"px1"``
        or ``"raw"``. It is an error with any other output format.

    Returns
    -------
    list of str
        The files written.

    Raises
    ------
    ValueError
        Unrecognised extension, an unknown codec, an unreadable input, or a
        failed write. ``.res.csv`` is refused by name (the engine has no
        reader or writer for it — Source result files are handled on the IDE
        side only).

    Warns
    -----
    UserWarning
        A Pixie input ends inside a record, which a writer leaves when it is
        stopped part-way. The whole records before it are converted.
    """
    _n_series, _n_points, outputs = _convert_file_raw(str(input_path), str(output_path), codec)
    return list(outputs)
