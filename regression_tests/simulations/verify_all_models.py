#!/usr/bin/env python3
"""
Automatically finds and verifies all Kalix model INI files against their mass balance reports.
"""

import difflib
import os
import re
import shutil
import subprocess
import sys
import tempfile
from datetime import datetime
from pathlib import Path

import numpy as np

# NOTE: `kalix` (the Python package) is imported lazily inside the package
# backend only, so the CLI backend works without the wheel installed.


# Suffix used for the debug artifact that verify_resave leaves on disk when it
# fails (see its docstring). Excluded from find_model_files so a leftover
# artifact from a previous failing run is never picked up as a model to
# verify in its own right.
_RESAVE_CHECK_SUFFIX = '.resave_check.ini'


def find_model_files(root_dir):
    """Find all .ini files in the directory tree, excluding debug artifacts."""
    ini_files = []
    for root, dirs, files in os.walk(root_dir):
        for file in files:
            if file.endswith('.ini') and not file.endswith(_RESAVE_CHECK_SUFFIX):
                ini_files.append(os.path.join(root, file))
    return sorted(ini_files)


def get_numerical_content(line: str):
    # Kalix writes a non-finite value as NaN, inf or -inf
    match = re.search(r'[=,]\s*(-?\d+\.?\d*|NaN|-?inf)\s*$', line)
    return float(match.group(1)) if match else None


def read_node_group(f, heading_line):
    """
    Read a group of node lines up to the blank line that ends it.

    Returns:
        tuple: (nodes, error) — nodes maps each lowercase node name to its value;
        error is '' when the group reads cleanly
    """
    nodes = {}
    line_num = heading_line
    while True:
        line = f.readline()
        line_num += 1
        if line.strip() == '':
            return nodes, ''
        name = line.strip().rsplit(', ', 1)[0].lower()
        num = get_numerical_content(line)
        if num is None:
            return nodes, f"line {line_num}: expected numerical content"
        if name in nodes:
            return nodes, f"line {line_num}: node '{name}' is listed twice"
        nodes[name] = num


def compare_mass_balance_files(file1, file2):
    """
    Compare two mass balance files for equality.

    Args:
        file1: Path to first mass balance file
        file2: Path to second mass balance file
        rtol: Relative tolerance (float comparison)
        atol: Absolute tolerance (float comparison)

    Returns:
        tuple: (match: bool, detail: str) — detail is '' on match, mismatch description otherwise
    """
    node_heading_pattern = re.compile(r'^\w+ NODES$')
    line_num = 0

    with open(file1, 'r') as f1, open(file2, 'r') as f2:
        while True:
            content1 = f1.readline()
            content2 = f2.readline()
            line_num += 1
            if not content1 and not content2:
                break  # end of both files
            if not content1 or not content2:
                return False, f"line {line_num}: files have different lengths"

            if node_heading_pattern.match(content1) and node_heading_pattern.match(content2):
                if content1 != content2:
                    return False, f"line {line_num}: {content1.rstrip()!r} != {content2.rstrip()!r}"
                # A group of nodes: match each node by name, ignoring case and order, as
                # `kalix simulate -v` does
                group_start = line_num
                nodes1, error = read_node_group(f1, group_start)
                if error:
                    return False, f"{file1}: {error}"
                nodes2, error = read_node_group(f2, group_start)
                if error:
                    return False, f"{file2}: {error}"
                line_num = group_start + max(len(nodes1), len(nodes2)) + 1
                heading = content1.strip()
                if nodes1.keys() != nodes2.keys():
                    unmatched = sorted(nodes1.keys() ^ nodes2.keys())
                    return False, f"{heading}: nodes differ: {', '.join(unmatched)}"
                for name, num1 in nodes1.items():
                    num2 = nodes2[name]
                    if not np.isclose(num1, num2, rtol=1e-5, atol=1e-8, equal_nan=True):
                        return False, f"{heading}: node '{name}': numerical mismatch {num1} vs {num2}"
            elif content1.startswith("TOTAL ="):
                num1 = get_numerical_content(content1)
                num2 = get_numerical_content(content2)
                if num1 is None or num2 is None:
                    return False, f"line {line_num}: expected numerical content"
                # TOTAL is what the nodes say they emitted less what left the
                # model. It is zero apart from rounding, and its digits differ
                # between platforms, so it gets the tolerance of a node's value
                # and no tighter: the check is that it is still negligible.
                if not np.isclose(num1, num2, rtol=1e-5, atol=1e-8, equal_nan=True):
                    return False, f"line {line_num}: numerical mismatch {num1} vs {num2}"
            else:
                if content1 != content2:
                    return False, f"line {line_num}: {content1.rstrip()!r} != {content2.rstrip()!r}"
        return True, ''


def find_repo_root(start):
    """Walk up from `start` to find the repository root (Cargo.toml / .git)."""
    p = Path(start).resolve()
    for parent in [p, *p.parents]:
        if (parent / 'Cargo.toml').exists() or (parent / '.git').exists():
            return parent
    return None


def find_cli_binary():
    """Return the path to a locally-built kalix CLI binary, or None.

    Presence of this binary is what distinguishes a developer machine (where
    `cargo build --release` produces it) from CI (which only builds the Python
    wheel via maturin and never produces the root `kalix` bin target).
    """
    repo_root = find_repo_root(__file__)
    if repo_root is None:
        return None
    exe = 'kalix.exe' if os.name == 'nt' else 'kalix'
    candidate = repo_root / 'target' / 'release' / exe
    return candidate if candidate.exists() else None


def resolve_backend(explicit=None):
    """Decide which simulation backend to use.

    Returns (backend, cli_bin) where backend is 'cli' or 'package'. `cli_bin`
    is the Path to the CLI binary for the 'cli' backend, else None.

    With no explicit choice, auto-detect: prefer a locally-built CLI (the
    artifact a developer just compiled), falling back to the installed Python
    package (CI, where only the wheel exists).
    """
    cli_bin = find_cli_binary()
    if explicit == 'cli':
        if cli_bin is None:
            raise SystemExit(
                "--backend cli requested but no binary was found at "
                "target/release/kalix; build it with `cargo build --release`"
            )
        return 'cli', cli_bin
    if explicit == 'package':
        return 'package', None
    # auto
    if cli_bin is not None:
        return 'cli', cli_bin
    return 'package', None


def _simulate(backend, cli_bin, model_path, mass_balance_path):
    """Run a simulation via the chosen backend, writing the mass balance file."""
    if backend == 'cli':
        result = subprocess.run(
            [str(cli_bin), 'simulate', model_path, '-m', mass_balance_path],
            capture_output=True, text=True,
        )
        if result.returncode != 0:
            detail = (result.stderr or result.stdout or '').strip()
            raise RuntimeError(detail or f"kalix exited with code {result.returncode}")
    else:
        import kalix
        kalix.simulate(model_path, mass_balance=mass_balance_path)


def _resave(cli_bin, model_path, resaved_path, save_method=None):
    """Run `kalix resave model_path resaved_path`, raising RuntimeError on failure.

    save_method picks the save path (the CLI defaults to standard when omitted);
    a model file has no say in it — see SaveMethod in src/misc/configuration.rs.
    """
    cmd = [str(cli_bin), 'resave', model_path, resaved_path]
    if save_method is not None:
        cmd += ['--save-method', save_method]
    result = subprocess.run(cmd, capture_output=True, text=True)
    if result.returncode != 0:
        detail = (result.stderr or result.stdout or '').strip()
        raise RuntimeError(f"resave failed: {detail or f'kalix exited with code {result.returncode}'}")


def _with_final_newline(text):
    """Text with exactly the final newline the serializer always emits.

    The serializer ends every file with a newline; a source file that happens to
    lack one is not a round-trip failure, so forgive that one byte — and only
    that one. Extra blank lines at EOF still show up as a difference.
    """
    return text if text.endswith('\n') else text + '\n'


def _write_diff(lines_a, lines_b, diff_path, fromfile, tofile):
    """Write a unified diff between two line lists to diff_path."""
    diff = difflib.unified_diff(lines_a, lines_b, fromfile=fromfile, tofile=tofile)
    with open(diff_path, 'w') as diff_f:
        diff_f.writelines(diff)
    return Path(diff_path).relative_to(Path.cwd()).as_posix()


def verify_resave_noop(model_path, backend, cli_bin):
    """
    Verify that saving a model with no changes reproduces it byte-for-byte.

    This is the promise of the standard save method (see SaveMethod in
    src/misc/configuration.rs): sections that did not change are kept verbatim,
    comments and formatting included. Nothing changed here, so nothing may move.
    A byte comparison catches what a simulate-and-compare never could — a lost
    comment, a reflowed table, a dropped empty section — since none of those
    alter the numbers.

    Args:
        model_path: Path to the .ini model file
        backend: 'cli' or 'package' (see resolve_backend)
        cli_bin: Path to the CLI binary when backend == 'cli', else None

    On failure the resaved model and a diff against the source are left on disk
    beside it, as `<stem>.noop.resave_check.ini` / `.diff` (gitignored).

    Returns:
        tuple: (success: bool, message: str)
    """
    if backend != 'cli':
        return True, "SKIPPED (resave needs the CLI backend)"

    model_dir = os.path.dirname(model_path)
    stem = Path(model_path).stem
    resaved_path = os.path.join(model_dir, f"{stem}.noop" + _RESAVE_CHECK_SUFFIX)
    ini_diff_path = os.path.join(model_dir, f"{stem}.noop.resave_check.diff")
    success = False
    try:
        _resave(cli_bin, model_path, resaved_path, save_method='standard')

        with open(model_path, 'r') as f:
            source = f.read()
        with open(resaved_path, 'r') as f:
            resaved = f.read()

        if _with_final_newline(source) == _with_final_newline(resaved):
            success = True
            return True, "VERIFIED! (no-op save is byte-identical)"

        rel_ini_diff = _write_diff(
            source.splitlines(keepends=True), resaved.splitlines(keepends=True),
            ini_diff_path, fromfile='source', tofile='resaved',
        )
        rel_ini = Path(resaved_path).relative_to(Path.cwd()).as_posix()
        return False, (f"No-op save is not byte-identical: resaved model kept at "
                       f"{rel_ini}, ini diff at {rel_ini_diff}")
    except Exception as e:
        return False, f"Error: {str(e)}"
    finally:
        # Only clean up on success — a failure leaves the artifacts for debugging.
        if success:
            if os.path.exists(resaved_path):
                os.unlink(resaved_path)
            if os.path.exists(ini_diff_path):
                os.unlink(ini_diff_path)


def verify_resave_canonical(model_path, backend, cli_bin, mbal_filename='mbal.txt'):
    """
    Verify that a model still simulates identically after a canonical save.

    Forces a canonical save (`--save-method canonical`), which re-renders every
    section from the model in memory rather than preserving the source text, and
    re-simulates the result. Catches load/save bugs a plain load-and-simulate
    check can't: a round-trip that silently drops or corrupts a property still
    simulates fine on the *original* file, but shows up here as a mass balance
    mismatch on the *resaved* one. Only supported on the CLI backend (`kalix
    resave`); the Python package backend has no equivalent entry point.

    Choosing the method from the command line keeps a save concern out of the
    model files and means every model is checked both ways (see also
    verify_resave_noop).

    Args:
        model_path: Path to the .ini model file
        backend: 'cli' or 'package' (see resolve_backend)
        cli_bin: Path to the CLI binary when backend == 'cli', else None
        mbal_filename: Name of the reference mass balance file to verify against

    On failure, the resaved model, an ini diff against the source, and (if the
    mismatch was in the mass balance) the generated mass balance are left on
    disk next to the source model — as `<stem>.canonical.resave_check.ini` /
    `.diff` / `.mbal.txt` — for manual debugging. They are cleaned up
    automatically on success. All are gitignored (see .gitignore).

    Returns:
        tuple: (success: bool, message: str) — success is True with a "SKIPPED"
        message on the package backend.
    """
    if backend != 'cli':
        return True, "SKIPPED (resave round-trip needs the CLI backend)"

    model_dir = os.path.dirname(model_path)
    mbal_path = os.path.join(model_dir, mbal_filename)
    if not os.path.exists(mbal_path):
        return False, f"Mass balance file not found: {mbal_path}"

    # Resave alongside the original (not a system temp dir) so the model's
    # relative input-file paths still resolve when we re-simulate it.
    stem = Path(model_path).stem
    resaved_path = os.path.join(model_dir, f"{stem}.canonical" + _RESAVE_CHECK_SUFFIX)
    ini_diff_path = os.path.join(model_dir, f"{stem}.canonical.resave_check.diff")
    tmp_mbal_path = None
    success = False
    try:
        _resave(cli_bin, model_path, resaved_path, save_method='canonical')

        # Diff the resave against the source up front, so it's available for
        # a mass balance mismatch below *and* for a simulate-time exception
        # (e.g. the resave silently dropped an input alias).
        with open(model_path, 'r') as f:
            source_lines = f.readlines()
        with open(resaved_path, 'r') as f:
            resaved_lines = f.readlines()
        rel_ini_diff = _write_diff(
            source_lines, resaved_lines, ini_diff_path, fromfile='source', tofile='resaved',
        )
        rel_ini = Path(resaved_path).relative_to(Path.cwd()).as_posix()

        with tempfile.NamedTemporaryFile(mode='w', suffix='.txt', delete=False) as tmp_mbal:
            tmp_mbal_path = tmp_mbal.name

        _simulate(backend, cli_bin, resaved_path, tmp_mbal_path)

        matched, detail = compare_mass_balance_files(tmp_mbal_path, mbal_path)
        if matched:
            success = True
            return True, "VERIFIED! (canonical resave round-trip)"

        kept_mbal_path = os.path.join(model_dir, f"{stem}.canonical.resave_check.mbal.txt")
        shutil.copy(tmp_mbal_path, kept_mbal_path)
        rel_mbal = Path(kept_mbal_path).relative_to(Path.cwd()).as_posix()
        return False, (f"Resaved model's mass balance mismatch ({detail}): "
                        f"resaved model kept at {rel_ini}, mass balance at {rel_mbal}, "
                        f"ini diff at {rel_ini_diff}")
    except Exception as e:
        detail = f"Error: {str(e)}"
        if os.path.exists(ini_diff_path):
            rel_ini_diff = Path(ini_diff_path).relative_to(Path.cwd()).as_posix()
            detail += f" (ini diff at {rel_ini_diff})"
        return False, detail
    finally:
        # Only clean up the resaved model and its diff on success — a failure
        # leaves them (and the mass balance above) on disk for manual debugging.
        if success:
            if os.path.exists(resaved_path):
                os.unlink(resaved_path)
            if os.path.exists(ini_diff_path):
                os.unlink(ini_diff_path)
        if tmp_mbal_path and os.path.exists(tmp_mbal_path):
            os.unlink(tmp_mbal_path)


def verify_model(model_path, backend, cli_bin, mbal_filename='mbal.txt'):
    """
    Verify a model against its mass balance report via the selected backend.

    Args:
        model_path: Path to the .ini model file
        backend: 'cli' or 'package' (see resolve_backend)
        cli_bin: Path to the CLI binary when backend == 'cli', else None
        mbal_filename: Name of the mass balance file to verify against

    Returns:
        tuple: (success: bool, message: str)
    """
    model_dir = os.path.dirname(model_path)
    mbal_path = os.path.join(model_dir, mbal_filename)

    # Check if reference mass balance file exists
    if not os.path.exists(mbal_path):
        return False, f"Mass balance file not found: {mbal_path}"

    try:
        # Create a temporary file for the new mass balance
        with tempfile.NamedTemporaryFile(mode='w', suffix='.txt', delete=False) as tmp_mbal:
            tmp_mbal_path = tmp_mbal.name

        try:
            # Run simulation to generate new mass balance
            _simulate(backend, cli_bin, model_path, tmp_mbal_path)

            # Compare the generated mass balance with the reference
            matched, detail = compare_mass_balance_files(tmp_mbal_path, mbal_path)
            if matched:
                return True, "VERIFIED!"
            else:
                # Copy the generated file and write a diff for inspection
                shutil.copy(tmp_mbal_path, mbal_path + '.log')
                with open(mbal_path, 'r') as ref_f, open(tmp_mbal_path, 'r') as gen_f:
                    rel_diff = _write_diff(
                        ref_f.readlines(), gen_f.readlines(),
                        mbal_path + '.diff', fromfile='reference', tofile='generated',
                    )
                return False, f"Mass balance mismatch ({detail}): diff saved to {rel_diff}"
        finally:
            # Clean up temporary file
            if os.path.exists(tmp_mbal_path):
                os.unlink(tmp_mbal_path)
    except Exception as e:
        return False, f"Error: {str(e)}"


def _run_tests():

    def _tmp(s):
        f = tempfile.NamedTemporaryFile(mode='w', suffix='.txt', delete=False)
        f.write(s)
        f.close()
        return f.name

    def cmp(a, b):
        fa, fb = _tmp(a), _tmp(b)
        try:
            return compare_mass_balance_files(fa, fb)
        finally:
            os.unlink(fa)
            os.unlink(fb)

    assert get_numerical_content("flow, 1.23") == 1.23
    assert get_numerical_content("count = 42") == 42.0
    assert get_numerical_content("deficit = -3.14") == -3.14
    assert get_numerical_content("Node count: 14") is None
    assert get_numerical_content("heading") is None
    assert get_numerical_content("") is None

    assert cmp("line A\n", "line A\n") == (True, '')
    m, d = cmp("line A\n", "line B\n")
    assert not m and 'line 1' in d and 'line A' in d
    assert cmp("INLET NODES\nflow =, 1.0000010\n\n", "INLET NODES\nflow =, 1.0000020\n\n") == (True, '')
    m, d = cmp("INLET NODES\nflow =, 1.0\n\n", "INLET NODES\nflow =, 2.0\n\n")
    assert not m and '1.0' in d and '2.0' in d
    m, d = cmp("INLET NODES\nnot a number\n\n", "INLET NODES\nnot a number\n\n")
    assert not m and 'numerical' in d
    # Node lines match by name, ignoring case and order
    assert cmp("GAUGE NODES\n  a, 1.0\n  B, 2.0\n\n", "GAUGE NODES\n  b, 2.0\n  A, 1.0\n\n") == (True, '')
    m, d = cmp("GAUGE NODES\n  a, 1.0\n  b, 2.0\n\n", "GAUGE NODES\n  a, 1.0\n  c, 2.0\n\n")
    assert not m and 'nodes differ: b, c' in d, d
    m, d = cmp("GAUGE NODES\n  a, 1.0\n  A, 2.0\n\n", "GAUGE NODES\n  a, 1.0\n  b, 2.0\n\n")
    assert not m and 'listed twice' in d, d
    m, d = cmp("GAUGE NODES\n  a, 1.0\n\n", "INFLOW NODES\n  a, 1.0\n\n")
    assert not m and 'GAUGE NODES' in d, d
    # Kalix writes a non-finite value as NaN, inf or -inf
    assert cmp("GAUGE NODES\n  a, NaN\n  b, -inf\n\n", "GAUGE NODES\n  a, NaN\n  b, -inf\n\n") == (True, '')
    m, d = cmp("GAUGE NODES\n  a, NaN\n\n", "GAUGE NODES\n  a, 1.0\n\n")
    assert not m and 'numerical mismatch' in d, d
    assert cmp("TOTAL = NaN\n", "TOTAL = NaN\n") == (True, '')
    m, d = cmp("line A\n", "line A\nline B\n")
    assert not m and 'lengths' in d
    assert cmp("", "") == (True, '')

    print("All tests passed.")


def main():
    argv = sys.argv[1:]

    if '--test' in argv:
        _run_tests()
        sys.exit(0)

    # Optional --backend cli|package|auto override (default: auto-detect).
    backend_choice = None
    if '--backend' in argv:
        i = argv.index('--backend')
        try:
            value = argv[i + 1]
        except IndexError:
            sys.exit("--backend requires a value: cli, package, or auto")
        if value not in ('cli', 'package', 'auto'):
            sys.exit(f"Invalid --backend '{value}': choose cli, package, or auto")
        backend_choice = None if value == 'auto' else value
        del argv[i:i + 2]

    backend, cli_bin = resolve_backend(backend_choice)

    # Get the script's directory as the root search directory
    script_dir = os.path.dirname(os.path.abspath(__file__))
    log_file = os.path.join(script_dir, 'verify_all_models_log.txt')

    # Delete log file if it exists - a failed run should leave no file
    if os.path.exists(log_file):
        os.remove(log_file)

    # Collect output lines to write to log file at the end
    output_lines = []

    def log(message=''):
        """Print to screen and collect for log file."""
        print(message)
        output_lines.append(message)

    # Allow optional command line argument for different root directory
    if argv:
        root_dir = argv[0]
    else:
        root_dir = script_dir

    if backend == 'cli':
        log(f"Backend: CLI ({cli_bin})")
    else:
        log("Backend: Python package (kalix)")
    log(f"Searching for model files in: {root_dir}")
    log("=" * 80)

    # Find all model files
    model_files = find_model_files(root_dir)

    if not model_files:
        log("No .ini files found!")
        sys.exit(1)

    log(f"Found {len(model_files)} model file(s)\n")

    # Verify each model. Each entry is (result label suffix, check function);
    # checks beyond the first are additional angles on the same model — the two
    # save paths, driven from the CLI so no model file has to declare a save
    # method for the sake of the harness.
    checks = [
        (None, lambda p: verify_model(p, backend, cli_bin)),
        ('no-op save', lambda p: verify_resave_noop(p, backend, cli_bin)),
        ('canonical resave', lambda p: verify_resave_canonical(p, backend, cli_bin)),
    ]

    results = []
    for model_path in model_files:
        rel_path = os.path.relpath(model_path, root_dir)
        log(f"Verifying: {rel_path}")

        for label, run in checks:
            success, message = run(model_path)
            result_key = rel_path if label is None else f"{rel_path} ({label})"
            results.append((result_key, success, message))
            log(f"  [{'PASS' if success else 'FAIL'}] {message}")
        log()

    # Summary
    log("=" * 80)
    log("SUMMARY")
    log("=" * 80)
    log(f"Timestamp: {datetime.now().isoformat()}")

    passed = sum(1 for _, success, _ in results if success)
    failed = len(results) - passed

    log(f"Total: {len(results)}")
    log(f"Passed: {passed}")
    log(f"Failed: {failed}")

    if failed > 0:
        log("\nFailed models:")
        for rel_path, success, message in results:
            if not success:
                log(f"  - {rel_path}")
                log(f"    {message}")
    else:
        log("\n[PASS] All models verified successfully!")

    # Write log file at the end (only if we got this far)
    with open(log_file, 'w') as f:
        f.write('\n'.join(output_lines) + '\n')

    sys.exit(1 if failed > 0 else 0)


if __name__ == '__main__':
    main()
