"""Check workspace crate dependency direction against DESIGN.md 4.2.

Usage: python -I tools/check-deps.py
Exit code is non-zero when a forbidden edge or an unexpected crate is found.
"""

import json
import subprocess
import sys

# DESIGN.md 4.2: the only workspace-internal dependencies a crate may declare.
ALLOWED = {
    "serux-types": set(),
    "serux-network": {"serux-types"},
    "serux-transport": {"serux-types", "serux-network"},
    "serux-term": {"serux-types"},
    "serux-policy": {"serux-types"},
    "serux-console": {"serux-types", "serux-transport", "serux-term", "serux-policy"},
    "serux-llm": {"serux-types", "serux-network"},
    "serux-web": {"serux-types", "serux-network"},
    # DESIGN.md 4.2 (v0.3): serux-console is allowed for the execution engine, but
    # serux-transport and serux-policy stay off the list so the agent has no
    # direct write path to a connection (RL-01, AC-161).
    "serux-agent": {
        "serux-types",
        "serux-llm",
        "serux-term",
        "serux-store",
        "serux-web",
        "serux-console",
        # DESIGN.md 4.2 (v0.3.1, ADR-0070): the `read_pdf` tool reads through serux-pdf.
        "serux-pdf",
    },
    # DESIGN.md 4.2 (v0.3.1, ADR-0070): PDF reading holds no network code and no agent logic.
    "serux-pdf": {"serux-types"},
    "serux-store": {"serux-types"},
    # DESIGN.md 4.2, ADR-0049: no other crate lists serux-pty, so only serux-app
    # may depend on it.
    "serux-pty": {"serux-types", "serux-transport"},
}

# The Tauri wiring crate may depend on every library crate and holds no logic.
APP_CRATE = "serux-app"

# DESIGN.md 4.18.1 (RL-13, RL-24): crates that open network connections. Only
# these workspace crates may depend on one; everything else reaches the
# network through them, behind `serux-network::check`.
#
# `tokio` is not in the list: it is also the async runtime the app uses without
# any socket. What turns it into a network client is its `net` feature, which is
# a feature of the library, not a crate of its own.
NETWORK_ALLOWED = {"serux-network", "serux-transport", "serux-llm", "serux-web"}
# Test-only exceptions (approved 2026-11-26): the app's `exec_e2e` test runs an
# in-process SSH server, so the app may list `russh` as a dev-dependency. A normal
# dependency still fails: no network code ships outside the crates above.
DEV_NETWORK_ALLOWED = {"serux-app": {"russh"}}
NETWORK_CRATES = {
    "reqwest",
    "hyper",
    "hyper-util",
    "ureq",
    "isahc",
    "surf",
    "attohttpc",
    "curl",
    "russh",
    "ssh2",
    "tungstenite",
    "tokio-tungstenite",
    "async-tungstenite",
    "websocket",
    "socket2",
    "mio",
    "tonic",
    "quinn",
}


def check(metadata):
    """Return a list of violation messages for a `cargo metadata` document."""
    packages = {pkg["name"]: pkg for pkg in metadata["packages"]}
    errors = []

    for required in ALLOWED:
        if required not in packages:
            errors.append(f"{required}: required crate is missing from the workspace")

    for name, pkg in packages.items():
        if name == APP_CRATE:
            allowed = set(ALLOWED)
        elif name in ALLOWED:
            allowed = ALLOWED[name]
        else:
            errors.append(f"{name}: unknown workspace crate, add it to DESIGN.md 4.2 first")
            continue
        for dep in pkg["dependencies"]:
            dep_name = dep["name"]
            dev_only = dep.get("kind") == "dev" and dep_name in DEV_NETWORK_ALLOWED.get(name, ())
            if dep_name in NETWORK_CRATES and name not in NETWORK_ALLOWED and not dev_only:
                errors.append(
                    f"{name} -> {dep_name}: network crate outside serux-network "
                    "and serux-transport (DESIGN.md 4.18.1, RL-24)"
                )
            internal = dep_name in ALLOWED or dep_name == APP_CRATE
            if internal and dep_name not in allowed:
                errors.append(
                    f"{name} -> {dep_name}: dependency not allowed by DESIGN.md 4.2"
                )
    return errors


def main():
    # cargo prints UTF-8 regardless of the system locale (GBK on Chinese Windows).
    out = subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--no-deps"],
        check=True,
        capture_output=True,
    )
    errors = check(json.loads(out.stdout.decode("utf-8")))
    for error in errors:
        print(f"ERROR: {error}", file=sys.stderr)
    if errors:
        return 1
    print("dependency direction: ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
