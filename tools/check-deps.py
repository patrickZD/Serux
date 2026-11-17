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
    "serux-agent": {"serux-types", "serux-llm", "serux-console", "serux-term", "serux-store"},
    "serux-store": {"serux-types"},
}

# The Tauri wiring crate may depend on every library crate and holds no logic.
APP_CRATE = "serux-app"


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
