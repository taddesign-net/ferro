# 0031. Local AI by default, and a Claude connection that stays working

- **Status:** Accepted (2026-11-30, owner decisions D1–D3 below)
- **Date:** 2026-11-30
- **Affects:** D-100 (this ADR, amends ADR 0010 third amendment §3–§4 and fourth
  amendment §1–§2, §6); 05-naming (*Local AI* wording, new term *AI status*);
  packaging; TREE M7-25

## Context

Owner request 2026-11-30, item 5 ("very important"):

a. Connecting Claude does not work. Find the cause, fix it, make connecting easy.
b. Local AI is the default with the installer: no weights in the installer; at
   install or first run the model downloads from the Hugging Face Hub and local is
   preferred.
c. Opening the app shows that local AI runs (status and a test message).

Today: Local AI exists but is opt-in from the guided setup (ADR 0010 third amendment
§4): pinned manifest of Qwen3.5 9B / 4B / 2B GGUF from `huggingface.co/.../resolve/<commit>`
with sha256, `llama-server` b12676 downloaded from GitHub releases, resumable verified
downloads into `$FERRO_HOME/models`.

Evidence for (a), found by the coordinator on the owner's Mac on 2026-11-30 (not yet
reproduced on a clean account; M7-25.1 confirms):

- `claude mcp get ferro` (Claude Code): connected, command
  `/Applications/Ferro.app/Contents/MacOS/ferro-mcp`, no env. Works.
- Claude Desktop's `claude_desktop_config.json` (modified 2026-11-30 22:47): `ferro`
  points to `~/Projects/ferro/target/release/ferro-mcp` with
  `env.FERRO_HOME=/var/folders/.../T/ferro-ui-home.1vupX8`, a scratch home made by
  `scripts/ui-run` that no longer exists. `ferro-mcp` there finds no `link.json`, so
  Claude Desktop never reaches the app.
- Likely cause: a dev or QA run of Ferro under `scripts/ui-run` (scratch `FERRO_HOME`,
  real `HOME`) executed *Add Ferro to Claude Desktop*, which writes the user's real
  Claude Desktop config with the scratch home and the dev binary (fourth amendment
  §2 writes `env.FERRO_HOME` whenever Ferro runs with one). Nothing later detects or
  repairs a registration that points at a missing binary or home.

## Decision

### 1. Registrations never go stale

1. A Ferro run that is not the user's own (`FERRO_UI_SCRIPT` set, a `FERRO_HOME` under
   the system temp folder, or a binary under a `target/` folder) never writes an agent's
   config or runs `mcp add`: the step shows "Test build: registration disabled" and the
   command behind *Advanced*. `scripts/ui-run` also runs with a scratch `HOME`.
2. On every start and when the AI panel opens, Ferro reads the `ferro` entry of Claude
   Code (`mcp get ferro`), Claude Desktop and Codex configs and checks: the command
   exists and is the installed `ferro-mcp` (or the running app's own), and its
   `FERRO_HOME` exists. A broken entry shows in the AI status (§3) as "Claude Desktop:
   needs repair" with one *Repair* button that re-registers (with `.bak`) and runs the
   link check.
3. Claude Desktop also gets a **Desktop Extension** (`ferro.mcpb`, Anthropic's bundle
   format) built by packaging and opened with one click (*Install in Claude Desktop*),
   as the preferred route when the installed Claude Desktop supports it; the config
   merge stays the fallback.
4. The success step is reached only after a real tool call from the agent (the first
   `link_status` or any tool call from that client), not just a config write.

### 2. Local AI is the default

1. **Installer** ships Ferro, `ferro-mcp` and the `llama-server` runtime for its platform
   (owner D1); never model weights. The runtime download of the third amendment is
   kept only as the repair path when the bundled binary is missing or fails its sha256.
2. **First run**: after the Start screen appears, Ferro probes memory, GPU and disk and
   starts downloading the recommended model (9B / 4B / 2B, fourth amendment §6) in the
   background, with a one-line notice in the AI status: size, "Pause", "Choose another",
   "Don't use local AI". No modal dialog; the download starts without a click (owner D2).
3. **Source**: the Hugging Face Hub, pinned `resolve/<commit>` URLs with size and sha256
   in the manifest (unchanged); resume, verify and pause as today. No new dependency: the
   existing downloader stays (no `hf-hub` crate). Each model has a **mirror** URL in the
   manifest (ModelScope, the same file pinned by revision, the same size and sha256),
   tried after three failed attempts on Hugging Face; a resumed `.part` continues from
   the mirror, and the checksum decides, never the source (owner D3).
4. **Preference**: when the local model is ready, the AI Console uses it by default for
   chat; a connected external agent (Claude, Codex) still drives Ferro through Ferro Link
   as before. The user picks the default model in Settings → AI; the choice is saved.
5. **Licences**: the manifest records each file's licence (Qwen3.5: Apache-2.0, read from
   the model card at the pinned commit; llama.cpp: MIT) and Settings → AI → *About models*
   shows them; packaging adds llama.cpp's licence to the installer's notices.

### 3. AI status at start

- A status chip at the right of the status bar: "Local AI · Qwen3.5 9B · ready",
  "downloading 42 % (2.4 / 5.7 GB)", "starting…", "error: <reason>", plus a second line
  per connected agent ("Claude Code · connected", "Claude Desktop · needs repair").
  Clicking opens the AI Console on the status card.
- Once ready, Ferro sends one **test message** ("Reply with OK") to the local server and
  shows the reply and its latency on the card ("Tested 12:04 · 0.8 s"); *Test again*
  repeats it. A failed test keeps the chip red with the reason and *Restart local AI*.

## Owner decisions (2026-11-30)

- **D1.** Bundle `llama-server` in the installer.
- **D2.** The model download starts automatically on first run.
- **D3.** Hugging Face first, with a mirror fallback (the owner wrote "b" with this
  description; the description is what was decided).

## Alternatives considered

- Ship weights in the installer. Rejected by the owner (installer size) and by update cost.
- Use Ollama as the default runtime. Rejected: an extra install for the user; Ollama stays
  detected and offered.

## Consequences

- ai-agents: registration guard, config health check and *Repair*, first-run download
  state machine, status card and test message, Desktop Extension manifest.
- qa-release: `scripts/ui-run` scratch `HOME`, packaging of `llama-server` and `ferro.mcpb`,
  licences, clean-account end-to-end test.
- app-ui: status bar chip layout.
- Lessons: ai-agents and qa-release (a test run wrote the user's Claude Desktop config).
