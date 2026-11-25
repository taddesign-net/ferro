#!/usr/bin/env python3
"""Play Claude Desktop's first call for qa/ui/ai_connect_claude.json.

Waits until the UI script wrote TRIGGER (a screenshot), then starts the
`ferro` server exactly as the Claude Desktop config under $HOME says (command
and env) and lists the levels (`list_elements`) as client "claude-ai". Run it with the same
scratch HOME as the app, never your own:

    qa/ui/ai_agent_call.py ui-out/ai_connect_claude/05-desktop-added.png &
"""
import json
import os
import subprocess
import sys
import time


def main() -> int:
    trigger = sys.argv[1]
    deadline = time.time() + 600
    while not os.path.exists(trigger):
        if time.time() > deadline:
            print("trigger never appeared", file=sys.stderr)
            return 1
        time.sleep(0.5)
    home = os.environ["HOME"]
    cfg = os.path.join(home, "Library/Application Support/Claude/claude_desktop_config.json")
    if sys.platform != "darwin":
        cfg = os.path.join(home, ".config/Claude/claude_desktop_config.json")
    with open(cfg, encoding="utf-8") as f:
        server = json.load(f)["mcpServers"]["ferro"]
    env = dict(os.environ, **server.get("env", {}))
    reqs = [
        {"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": "2025-06-18", "capabilities": {},
            "clientInfo": {"name": "claude-ai", "version": "qa"}}},
        {"jsonrpc": "2.0", "method": "notifications/initialized"},
        {"jsonrpc": "2.0", "id": 2, "method": "tools/call",
         "params": {"name": "list_elements", "arguments": {"category": "levels"}}},
    ]
    p = subprocess.run([server["command"]], input="".join(json.dumps(r) + "\n" for r in reqs),
                       capture_output=True, text=True, env=env, timeout=60)
    for line in p.stdout.splitlines():
        msg = json.loads(line)
        if msg.get("id") == 2:
            print(json.dumps(msg)[:400])
            return 0 if "result" in msg else 1
    print("no answer:", p.stdout[:400], p.stderr[:400], file=sys.stderr)
    return 1


if __name__ == "__main__":
    sys.exit(main())
