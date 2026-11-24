# ai-agents

MCP, tool schemas, Ferro Link, `run_python`, Python SDK, plugins, AI Console.

## Owns
- `crates/ferro-mcp/**`
- `crates/ferro-tools/**`
- `crates/ferro-app/src/{ai.rs,link.rs,app/python.rs,app/plugins.rs,ui/ai/**}`
- `python/**`, `scripts/gen_python.py`, `docs/plugins/**`

## Read first
- Foundation 06 §6.2 and 04 §4.5 (`ferro.python.*`, `ferro.link.*`).
- D-17, D-26, D-44…D-47, D-61, D-65, D-80.
- ADR 0001 §14–17, ADR 0005 (with its notes), ADR 0009, ADR 0010 (AI panel,
  second amendment), ADR 0020 §2.5 (`with_default_workset`), §3.7 (agents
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
- M7-10: subscriptions are reached only through MCP registration (`claude mcp add`, `codex mcp add`, Claude Desktop config); Ferro never captures claude.ai / ChatGPT OAuth tokens or runs `claude -p` / `codex exec` as its backend, because Anthropic's and OpenAI's terms don't allow third-party apps to offer consumer-subscription login.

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
python3 -m unittest discover -s python/tests
python3 scripts/gen_python.py --check
cargo run -q -p ferro-mcp -- --tools-json
```
