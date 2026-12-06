# ai-agents

MCP, tool schemas, Ferro Link, `run_python`, Python SDK, plugins, AI Console.

## Owns
- `crates/ferro-mcp/**`
- `crates/ferro-tools/**`
- `crates/ferro-app/src/{ai.rs,link.rs,app/python.rs,app/plugins.rs,ui/ai/**,local_ai/**}`
- `python/**`, `scripts/gen_python.py`, `docs/plugins/**`

## Read first
- Foundation 06 §6.2 and 04 §4.5 (`ferro.python.*`, `ferro.link.*`).
- D-17, D-26, D-44…D-47, D-61, D-65, D-80.
- ADR 0001 §14–17, ADR 0005 (with its notes), ADR 0009, ADR 0010 (AI panel,
  second and third amendments), ADR 0020 §2.5 (`with_default_workset`), §3.7 (agents
  use the user's ownership), §8.

## Rules
- Each command has one MCP tool with the same name, schema in `ferro_tools::list()`. Enforced by `every_command_has_a_tool_with_the_same_name` (`crates/ferro-mcp/src/main.rs`).
- Tool descriptions are written for an AI reader.
- Units are normalised at the edge: lengths in mm or as strings, angles in degrees.
- After any tool change, regenerate `python/ferro/tools.json` and `_tools.py`. Lint runs `gen_python.py --check`.
- Agents propose by default (D-26).
- The design-option target rule lives in one function only: `ferro_tools::with_default_design_option`.
- The SDK needs Python ≥ 3.9 and no third-party packages.

## Never
- Give agents a privileged internal API (D-44).
- Queue writes during a script run. Refuse them with `ferro.python.busy`.
- Pass the run token in argv.
- Let the plugin loader crash.
- Put AI settings on the Ribbon: it has one *AI* button; connecting is the guided setup in the chat.
- Load a downloaded model or runtime that does not match its manifest sha256, or use an unpinned URL.
- Touch the network in tests: downloads are tested with `file://` sources and a loopback server.

## Lessons
- M5-14.4.2/.7: how `run_python` runs a script.
  - The one-time token goes in environment variables and is valid only during the run.
  - The script runs in its own process group (`setsid`), and grandchildren and children that ignore SIGTERM are killed.
  - `ferro-mcp` reads stdin on its own thread, so `cancel_python` is never blocked.
  - Output is capped at 64 KB and written with LF on every OS (7251a65).
- M5-14.7: the user has priority over scripts.
  - Pressing Esc twice, or Stop, cancels a script.
  - A user action during a run is held, never dropped, and offered as "Stop script and continue".
- M5-14.8, be4837d: agents and scripts land in the option being edited unless they name one (`"shared"` means the shared model), and the proposal bar says where. An option set always has a primary.
- M5-28.2/.7: plugins.
  - Each broken plugin gets one clear error.
  - Built-in keys win over plugin keys.
  - Zip installs are guarded against zip-slip, with at most 10 000 entries.
  - Hot reload polls once per second.
- M5-14.6: every summary row carries `body`, so the SDK picks its wrapper in one call.
- M7-10.6–.9: the guided setup is a pure state machine (`ui::ai::setup::next`) with side effects in the panel. A route counts as connected only after a test call (Claude / Codex: the agent's first Ferro Link call). Local AI runs `llama-server` as a child process; small models get at most 16 tools a message without optional id arguments, at temperature 0.3, and text tool calls are recovered; a call that fails the same way three times ends the turn.
- M7-10.11–.14: a connection counts only after it is checked. `claude mcp add` refuses an existing entry, so remove first; `-e` takes several values, so `--env` goes after the server name; `claude mcp get ferro` starts the server and prints "Connected" or the spawn error. GUI apps don't get the shell's `PATH`: read the login shell's once, with a timeout. Pass `FERRO_HOME` to the registered server. Test with a scratch `HOME`, never the user's own Claude config.
- M7-25.2: a test run of the app wrote the user's real agent config. `scripts/ui-run` isolated only `FERRO_HOME`, so `qa/ui/ai_connect_claude.json` clicked *Add Ferro to Claude Desktop* / *Claude Code* and wrote the real `claude_desktop_config.json` and `~/.claude.json` with a dev `ferro-mcp` and the scratch `FERRO_HOME`; after the run the home was deleted and Claude Desktop silently fell back to `ferro-mcp`'s own document (`link_status` false), while the test passed because its link check used that same scratch home. Now `connect::register` refuses in a test or dev run (UI script, temporary `FERRO_HOME`, binary in a Cargo `target`) unless `HOME` is a scratch home; the panel checks every `ferro` entry (`connect::check_health`) and offers *Repair*; success waits for a call from that app's own MCP client (`AgentApp::is_client`), not any agent.
- M7-7.3.12: a read tool that needs IO (`list_library_families`, via `ferro_io::scan_library`) goes in `ferro_tools::call`, not in each host. MCP, Ferro Link and both `run_python` paths dispatch through it, so a host-only handler would be missing from scripts. `ferro-tools` depends on `ferro-io` for this.
- M7-10: subscriptions are reached only through MCP registration (`claude mcp add`, `codex mcp add`, Claude Desktop config); Ferro never captures claude.ai / ChatGPT OAuth tokens or runs `claude -p` / `codex exec` as its backend, because Anthropic's and OpenAI's terms don't allow third-party apps to offer consumer-subscription login.
- `run_python` cancel tests (flaky under parallel load, seen by bim-model): they cancelled after fixed sleeps (200–600 ms), so a slow run cancelled before the script got there or after it ended. Each script now writes a marker file when it has got far enough, the canceller waits for it (`cancel_when_marked`), the refused-cancel script holds until a "go" file, and the child-killed check polls. A test that waits on a script waits on a condition, never a fixed time.
- M7-24.11.4.1 (bim-model, corpus): `envelope::normalize` read every `edges` array as roof edge settings, so `move_geometry` / `rotate_geometry` / `scale_geometry` / `erase_edges` / `chamfer_edges` with edge ids failed through MCP and ferro-cli ("each edge must be an object"); the tool tests only used `faces`. Roof edges now convert in `envelope::roof_edges_to_core`, called for `create_roof` / `set_roof` only. A key shared by several tools with different shapes is converted per tool in `call`, never in the generic `normalize`; test each shape through `call`.
- M7-15.2.21: a nullable argument whose `null` means something (`create_central` `retain_compactions`: null keeps every archive) needs a schema `default`. The Python stubs never send an argument left as None, so without a default `None` meant "use the default 10" and a Python caller could not ask to keep everything. With `"default": 10`, `gen_python` writes `retain_compactions: Optional[int] = 10`, always sends it, and `None` goes out as null.
- M7-24.12.18: the edge tools said "get edge ids from get_element", but `get_element` listed only faces, so an agent could not soften, hide, fillet or erase an edge. `get_element` of a Form now lists `edges` (id, faces, vertices, ends in mm, soft, hidden), and `edge_tools_name_get_element_as_the_source_of_edge_ids` checks that every tool taking edge or vertex ids names the tool that returns them. A description that points at another tool needs a test proving that tool returns the thing. `gen_python.py` (plain or `--check`) writes and checks only `_tools.py`; `tools.json` needs `--refresh`, and only `ferro-mcp`'s `python_sdk_snapshot_is_current` catches a stale one.

## Interfaces
- [bim-model](bim-model.md): every command.
- [app-ui](app-ui.md): the proposal bar and the console.
- [interop](interop.md): the Ferro Link tools.
- [qa-release](qa-release.md): `ferro-cli` reuses `tools::Server`.

## Done
- [ ] Tool schema, an MCP scenario test, and the regenerated Python SDK.
- [ ] Python tests pass.
- [ ] Description reviewed for an AI reader: units, defaults, failure codes.

## Verify
```
cargo test -p ferro-mcp
cargo test -p ferro-tools
cargo test -p ferro-app local_ai
cargo test -p ferro-app setup
cargo test -p ferro-app ux_one_ai_button -- --ignored
FERRO_E2E_HOME=<scratch home, .local/bin/claude linked> cargo test -p ferro-app one_click_claude_code -- --ignored
FERRO_HOME=<scratch> FERRO_E2E_LOCAL=qwen3.5-2b-q4km cargo test -p ferro-app local_ai_end_to_end -- --ignored --nocapture
python3 -m unittest discover -s python/tests
python3 scripts/gen_python.py --check
cargo run -q -p ferro-mcp -- --tools-json
```
