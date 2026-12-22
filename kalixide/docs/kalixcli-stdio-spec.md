# KalixCLI JSON Protocol Specification

## 1. Overview

This specification defines the JSON-based communication protocol over STDIO for interaction between a frontend application and the kalixcli hydrological modeling engine. The protocol enables the frontend to initiate modeling tasks, monitor progress, retrieve results, and interrupt long-running operations while keeping computational data resident in kalixcli memory.

## 2. Design Principles

### 2.1 Core Principles
- **Stateful Session**: kalixcli maintains model state, data, and results in memory throughout the session
- **Single Task Execution**: kalixcli processes one command at a time, executing tasks sequentially
- **Interruptible Operations**: Long-running tasks can be interrupted by the frontend
- **JSON Message Format**: All communication uses structured JSON for clarity and extensibility
- **Line-Delimited**: Each message is a complete JSON object on a single line
- **Compact Structure**: Minimized field names for efficient communication
- **Flattened Design**: Message data is directly embedded without nested structures

### 2.2 Communication Flow
1. Frontend spawns kalixcli process
2. kalixcli takes the session UID given as `new-session --uid <UID>`, or generates one, and sends ready signal. A UID is 9 random bytes as unpadded base64url (12 characters); kalixcli exits with an error on a `--uid` of any other form
3. Frontend receives the session UID on every message. KalixIDE supplies the UID, so it identifies a run before the process starts (ADR-0037 §2)
4. Frontend sends command
5. kalixcli sends busy signal indicating task has started
6. kalixcli executes command, sending progress updates while listening for interrupts
7. kalixcli sends result or error (or stopped if interrupted)
8. kalixcli sends ready signal for next command
9. Session continues until explicit termination

## 3. Message Structure

### 3.1 Base Message Format
All messages follow this structure with flattened fields:

```json
{
  "m": "message_type",
  "uid": "session_identifier",
  ...additional_fields
}
```

**Core Fields:**
- `m` (string, required): Message type identifier
- `uid` (string, optional): Session identifier for kalixcli→frontend messages

### 3.2 Message Types

**From kalixcli → frontend:**
- `rdy` - Ready for commands
- `bsy` - Busy executing command
- `prg` - Progress update
- `res` - Command result
- `stp` - Command stopped/interrupted
- `err` - Error occurred

**From frontend → kalixcli:**
- `cmd` - Execute command
- `stp` - Stop current operation
- `query` - Query system state
- `term` - Terminate session

## 4. Message Formats

### 4.1 Ready Message (kalixcli → frontend)
Sent when kalixcli starts and after each command completion/interruption.

```json
{
  "m": "rdy",
  "uid": "sess_20250908_103000_a7b9",
  "rc": 0
}
```

**Fields:**
- `rc` (integer): Return code (0=success, 1=error, 2=interrupted)

### 4.2 Busy Message (kalixcli → frontend)
Sent when a command begins execution.

```json
{
  "m": "bsy",
  "uid": "sess_20250908_103000_a7b9",
  "cmd": "run_simulation",
  "int": true
}
```

**Fields:**
- `cmd` (string): Command being executed
- `int` (boolean): Whether command is interruptible

### 4.3 Command Message (frontend → kalixcli)
Requests execution of a specific command.

```json
{
  "m": "cmd",
  "c": "load_model_file",
  "p": {
    "model_path": "/path/to/model.ini"
  }
}
```

**Fields:**
- `c` (string): Command name
- `p` (object): Command parameters

### 4.4 Stop Message (frontend → kalixcli)
Requests interruption of the current operation.

```json
{
  "m": "stp",
  "reason": "User requested cancellation"
}
```

**Fields:**
- `reason` (string, optional): Reason for stopping

A stop message sent while no command is running (session is ready) is answered
with an error message ("No task is running"); the session stays ready.

### 4.5 Progress Message (kalixcli → frontend)
Progress updates during long-running operations.

```json
{
  "m": "prg",
  "uid": "sess_20250908_103000_a7b9",
  "i": 500,
  "n": 1000,
  "t": "sim"
}
```

**Fields:**
- `i` (integer): Current progress count
- `n` (integer): Total count for completion
- `t` (string): Task type ("sim", "cal", "load", "proc", "build")

### 4.6 Result Message (kalixcli → frontend)
Command execution result.

```json
{
  "m": "res",
  "uid": "sess_20250908_103000_a7b9",
  "cmd": "run_simulation",
  "exec_ms": 1250.75,
  "ok": true,
  "r": {
    "ts": {
      "len": 48824,
      "start": "1889-01-01",
      "end": "2022-09-04",
      "o": ["timeseries_data", "summary_statistics"],
      "outputs": ["node.output1", "node.output2"]
    }
  }
}
```

**Fields:**
- `cmd` (string): Command that was executed
- `exec_ms` (number): Execution time in milliseconds
- `ok` (boolean): Whether command succeeded
- `r` (object): Command result data

### 4.7 Stopped Message (kalixcli → frontend)
Sent when a command is interrupted.

```json
{
  "m": "stp",
  "uid": "sess_20250908_103000_a7b9",
  "cmd": "run_simulation",
  "exec_ms": 750.25
}
```

**Fields:**
- `cmd` (string): Command that was stopped
- `exec_ms` (number): Execution time before stopping

### 4.8 Error Message (kalixcli → frontend)
Error during command execution or system operation.

```json
{
  "m": "err",
  "uid": "sess_20250908_103000_a7b9",
  "cmd": "load_model_file",
  "p": {"model_path": "/invalid/path/model.ini"},
  "msg": "File not found: /invalid/path/model.ini"
}
```

**Fields:**
- `cmd` (string, optional): Command that caused the error
- `p` (object, optional): The command's parameters as sent (same content;
  key order is not preserved). Present whenever `cmd` is: an error that
  answers a command echoes the request, so the frontend can match it to the
  request without relying on reply order. An error that answers no command
  (malformed input, a `cmd` without `c` or `p`, a bad query) has neither.
- `msg` (string): Error message

### 4.9 Query Message (frontend → kalixcli)
Request system state information.

```json
{
  "m": "query",
  "q": "get_state"
}
```

**Fields:**
- `q` (string): Query type ("get_state", "get_session_id")

### 4.10 Terminate Message (frontend → kalixcli)
End the session and exit.

```json
{
  "m": "term"
}
```

## 5. Available Commands

### 5.1 Core Commands

**load_model_file**
- Description: Load a hydrological model from a file path. The model's shape and references are checked at once, so a bad name or reference is an ERROR on this command, and no model is kept
- Parameters: `model_path` (string, required)

**load_model_string**
- Description: Load a hydrological model from an INI string. The model's shape and references are checked at once, so a bad name or reference is an ERROR on this command, and no model is kept
- Parameters: `model_ini` (string, required)

**run_simulation**
- Description: Execute simulation with loaded model and data
- Parameters: None

**get_result**
- Description: Retrieve timeseries result data
- Parameters: `series_name` (string, required), `format` (string, default "pixie")
- Supported formats:
  - `"pixie"` (recommended): the series' values as one block of a Pixie codec, base64-encoded into `r.data`. `r.codec` names the codec (`lz4s`, `px1` or `raw`; see `docs/pixie-format.md`). The block holds values only. `r.metadata` gives what is needed to place them in time: `start_timestamp`, `timestep_seconds` and `total_points`, which is the count the decoder needs. `start_timestamp` is UTC in the form `2020-01-01T00:00:00.000Z`. An empty series has an empty `r.data`. A decoder that meets a codec name it does not know must fail and name it.
  - `"csv"`: Comma-separated `start_timestamp,timestep_seconds,value1,value2,…` ASCII string in `r.data`. Retained for human inspection / external consumers.

**save_results**
- Description: Save all of the run's output timeseries to file
- Parameters: `path` (string, optional), `format` (string, optional, default "csv")
- Supported formats:
  - `"csv"` (default): single wide CSV with a `date` column (`datetime` when the timestamps carry a time of day) and one column per output series.
  - `"csv.zip"`, `"csv.gz"`: the same CSV, zip-compressed (a one-entry archive) or gzip-compressed. The `path`'s own extension decides the bytes; `format` only picks the default file name's extension.
  - `"pixie"`: writes a Pixie file (`.pxy`). A `path` that does not end in `.pxy` gains it, and `r.path` reports the file written. A `path` that ends in `.pxy` is written as Pixie under any format, and `r.format` reports `pixie`. A `path` ending in `.pxt` or `.pxb` is refused under any format, since those name the old Pixie pair.

**get_version**
- Description: Get kalixcli version information
- Parameters: None

**echo**
- Description: Echo back provided text (testing/debugging)
- Parameters: `string` (string, required)

### 5.2 Utility Commands

**test_progress**
- Description: Generate test progress updates
- Parameters: `duration_seconds` (integer, optional)

## 6. Session Management

### 6.1 Session Lifecycle
- kalixcli generates unique session IDs when it starts using timestamp + random component
- Session ID is included in all kalixcli → frontend messages
- Frontend does not need to include session ID in outgoing messages
- Session ID remains constant for the entire lifetime of the kalixcli process
- State machine: ready ↔ busy

### 6.2 Error Handling
- Malformed JSON triggers error response
- Unknown commands trigger error response
- Commands sent while busy are rejected (except stop, query and term)
- Every `err` that answers a well-formed command names it in `cmd` and
  echoes its parameters in `p`; the frontend matches replies by content,
  never by the order they arrive in
- Error messages include context and suggested fixes where possible

### 6.3 Interruption Handling
- Frontend can send stop message during command execution
- Only interruptible commands respond to stop messages
- Interruption is cooperative: simulations stop at the next timestep,
  optimisations at the next generation/shuffle
- **Stopped simulations** send the `stp` message with partial execution time
  (`stp` only — never `res` or `err` as well), then `rdy` with `rc: 2`
- **Stopped optimisations return the best solution found so far as a normal
  result**: a full `res` message (same shape as an uninterrupted run — best
  objective, parameters, optimised model INI) with `"interrupted": true` in
  `r`, followed by `rdy` with `rc: 0`. The work already done is delivered,
  not discarded.

## 7. Implementation Notes

### 7.1 Message Parsing
- Each message is a complete JSON object on a single line, terminated by `\n`
- One message is one write: a sender writes the whole line, terminator
  included, in one call to its writer, under one lock. Writing the text and
  the terminator separately lets concurrent senders interleave into
  `{A}{B}\n\n`, two lines kalixcli rejects as malformed
- Messages must be parsed as they arrive (line-buffered)
- Invalid JSON should be logged but not crash the session
- Flattened structure eliminates nested data parsing

### 7.2 Progress Reporting
- Progress uses integer counters instead of percentages
- Calculation: `percentage = (i / n) * 100`
- Progress messages have no guaranteed frequency
- Frontend should implement progress smoothing if needed

### 7.3 Result Formats
- Results are command-specific structured data
- Simulation results use compact timeseries format in `r.ts`
- Large data results may reference external files
- Binary data is base64 encoded within JSON

### 7.4 Performance Considerations
- Compact field names reduce message size by ~95%
- Flattened structure improves parsing performance
- No timestamps reduce overhead for high-frequency progress updates
- Single-line JSON enables efficient streaming

## 8. Example Session

```json
// 1. kalixcli starts and sends ready
{"m":"rdy","uid":"sess_20250908_103000_a7b9","rc":0}

// 2. Frontend loads model
{"m":"cmd","c":"load_model_string","p":{"model_ini":"[model configuration...]"}}

// 3. kalixcli acknowledges and processes
{"m":"bsy","uid":"sess_20250908_103000_a7b9","cmd":"load_model_string","int":false}
{"m":"res","uid":"sess_20250908_103000_a7b9","cmd":"load_model_string","exec_ms":45.2,"ok":true,"r":{"status":"loaded"}}
{"m":"rdy","uid":"sess_20250908_103000_a7b9","rc":0}

// 4. Frontend runs simulation
{"m":"cmd","c":"run_simulation","p":{}}

// 5. kalixcli executes with progress updates
{"m":"bsy","uid":"sess_20250908_103000_a7b9","cmd":"run_simulation","int":true}
{"m":"prg","uid":"sess_20250908_103000_a7b9","i":250,"n":1000,"t":"sim"}
{"m":"prg","uid":"sess_20250908_103000_a7b9","i":500,"n":1000,"t":"sim"}
{"m":"prg","uid":"sess_20250908_103000_a7b9","i":1000,"n":1000,"t":"sim"}
{"m":"res","uid":"sess_20250908_103000_a7b9","cmd":"run_simulation","exec_ms":1250.75,"ok":true,"r":{"ts":{"len":48824,"outputs":["node.output1"]}}}
{"m":"rdy","uid":"sess_20250908_103000_a7b9","rc":0}

// 6. Frontend retrieves results
{"m":"cmd","c":"get_result","p":{"series_name":"node.output1","format":"pixie"}}
{"m":"res","uid":"sess_20250908_103000_a7b9","cmd":"get_result","exec_ms":23.1,"ok":true,"r":{"series_name":"node.output1","format":"pixie","codec":"lz4s","metadata":{"start_timestamp":"2020-01-01T00:00:00.000Z","timestep_seconds":86400,"total_points":3653,"units":"unknown"},"data":"<base64 of one codec block>"}}

# CSV (alternative human-readable format)
{"m":"cmd","c":"get_result","p":{"series_name":"node.output1","format":"csv"}}
{"m":"res","uid":"sess_20250908_103000_a7b9","cmd":"get_result","exec_ms":23.1,"ok":true,"r":{"series_name":"node.output1","format":"csv","data":"631152000,86400,10.5,11.2,9.8"}}

// 7. Frontend saves results to file
{"m":"cmd","c":"save_results","p":{"path":"simulation_output.csv","format":"csv"}}
{"m":"res","uid":"sess_20250908_103000_a7b9","cmd":"save_results","exec_ms":67.4,"ok":true,"r":{"path":"simulation_output.csv","format":"csv","n_series":3,"len":48824}}

// 8. Frontend terminates session
{"m":"term"}
```

This protocol provides efficient, reliable communication for hydrological modeling workflows while maintaining simplicity and extensibility.