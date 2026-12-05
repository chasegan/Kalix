"""Simulation entry points equivalent to the Kalix CLI.

Currently: file-to-file `simulate()`. Future entry points (e.g. running a
loaded `Model` object) will live alongside, but the file-to-file convenience
is expected to remain at this layer indefinitely.
"""
from __future__ import annotations

from kalix._native import _simulate_from_file
from kalix._util import PathLike

__all__ = ["simulate"]


def simulate(
    model_file: PathLike,
    *,
    output_file: PathLike | None = None,
    mass_balance: PathLike | None = None,
    stream_steps: int | None = None,
) -> None:
    """Run a Kalix model from an INI file and write requested outputs to disk.

    The Python equivalent of ``kalix sim <model_file> [-o ...] [-m ...]``,
    but in-process — no separate CLI binary required.

    Parameters
    ----------
    model_file
        Path to the model ``.ini`` file.
    output_file
        If given, path to write the simulation outputs to. Format is inferred
        from the extension (``.pxy`` for Pixie, ``.csv`` for CSV,
        ``.csv.zip`` or ``.csv.gz`` for compressed CSV).
    mass_balance
        If given, path to write the mass-balance report to (plain text).
    stream_steps
        If given, the results are written to ``output_file`` every
        ``stream_steps`` steps as the run goes, and released from memory.
        This keeps the memory a large model needs over a long run small. The
        results are the same as without it. ``output_file`` must be a Pixie
        file.

    Raises
    ------
    ValueError
        If neither ``output_file`` nor ``mass_balance`` is provided, or if
        ``stream_steps`` is given with no ``output_file`` or is less than 1.
    TypeError
        If ``stream_steps`` is not a whole number.
    RuntimeError
        If ``stream_steps`` is given and ``output_file`` is not a Pixie file.

    Notes
    -----
    Both output kwargs are keyword-only, mirroring the CLI's flag style.
    Calling with no outputs is rejected up front — a simulation with no
    visible result is almost always a bug.
    """
    if output_file is None and mass_balance is None:
        raise ValueError(
            "simulate() needs at least one of output_file or mass_balance"
        )
    if stream_steps is not None:
        # bool is an int in Python, and True would otherwise mean 1.
        if isinstance(stream_steps, bool) or not isinstance(stream_steps, int):
            raise TypeError(
                f"stream_steps must be a whole number, not {type(stream_steps).__name__}"
            )
        if output_file is None:
            raise ValueError("simulate() needs an output_file to stream results to")
        if stream_steps < 1:
            raise ValueError("stream_steps must be 1 or more")
    _simulate_from_file(
        str(model_file),
        str(output_file) if output_file is not None else None,
        str(mass_balance) if mass_balance is not None else None,
        stream_steps,
    )
