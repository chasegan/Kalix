---
title: "Running Python Notebooks with UV"
---

# Running Python notebooks with UV

This guide shows how to set up and run the Python notebooks from the Kalix Tutorials in VSCode on Windows. [UV](https://docs.astral.sh/uv/) manages the environment. Code autocomplete works after setup.

### 1) Install UV and VSCode (once per machine)

- Install UV by running this command in PowerShell. Then close and reopen PowerShell so UV is on your path.

```powershell
powershell -ExecutionPolicy ByPass -c "irm https://astral.sh/uv/install.ps1 | iex"
```

- Install VSCode. In its Extensions panel (`Ctrl+Shift+X`), add the **Python** extension by Microsoft, which bundles the Jupyter extension.

### 2) Set up an environment for the KalixTutorials project

- In VSCode, choose `File → Open Folder` and open the top-level Kalix Tutorials folder.

- Open a terminal (`Terminal → New Terminal`) and confirm you are in the project root.

- Create the environment:

```powershell
uv venv
```

- Install the packages:

```powershell
uv pip install --python .venv\Scripts\python.exe kalix ipykernel matplotlib
```

### 3) Run a notebook

- Open a notebook (`.ipynb`) and click the kernel selector in the top-right corner.

- Choose **Python Environments** and pick the `.venv` inside your project folder.

- If it does not appear, use `Ctrl+Shift+P` → **Python: Select Interpreter** → **Enter interpreter path...** and browse to `.venv\Scripts\python.exe`.

- Run a cell with `Shift+Enter`. Code execution and autocomplete both work.

### Troubleshooting

- **"Running cells requires ipykernel"** means `ipykernel` is not in the environment VSCode selected. Re-run the install command, and make sure it targets your project's local `.venv` and not a `.venv` under `C:\Users\...`.

- **Autocomplete does not work.** VSCode's language server points at the wrong interpreter. Use `Ctrl+Shift+P` → **Python: Select Interpreter** and pick the project's `.venv\Scripts\python.exe`. Then reload with `Ctrl+Shift+P` → **Developer: Reload Window**. Check that `kalix` installed by running `uv pip list --python .venv\Scripts\python.exe`.
