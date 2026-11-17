"""Unit tests for tools/check-deps.py (crate dependency direction, DESIGN.md 4.2)."""

import importlib.util
import pathlib
import subprocess
import sys
import unittest

TOOLS_DIR = pathlib.Path(__file__).resolve().parent
_SPEC = importlib.util.spec_from_file_location("check_deps", TOOLS_DIR / "check-deps.py")
check_deps = importlib.util.module_from_spec(_SPEC)
_SPEC.loader.exec_module(check_deps)

LIBRARY_CRATES = [
    "serux-types",
    "serux-network",
    "serux-transport",
    "serux-term",
    "serux-policy",
    "serux-console",
    "serux-llm",
    "serux-agent",
    "serux-store",
]

# Every edge the DESIGN.md 4.2 table allows, written out by hand.
DESIGN_TABLE_EDGES = {
    "serux-network": ["serux-types"],
    "serux-transport": ["serux-types", "serux-network"],
    "serux-term": ["serux-types"],
    "serux-policy": ["serux-types"],
    "serux-console": ["serux-types", "serux-transport", "serux-term", "serux-policy"],
    "serux-llm": ["serux-types", "serux-network"],
    "serux-agent": ["serux-types", "serux-llm", "serux-console", "serux-term", "serux-store"],
    "serux-store": ["serux-types"],
}


def metadata(edges=None, extra=None, omit=()):
    """Build a minimal `cargo metadata` document.

    edges maps a crate name to a list of (dependency, kind) pairs, where kind
    is None for a normal dependency or "dev" / "build".
    """
    edges = edges or {}
    packages = []
    for name in LIBRARY_CRATES:
        if name in omit:
            continue
        deps = [{"name": dep, "kind": kind} for dep, kind in edges.get(name, [])]
        packages.append({"name": name, "dependencies": deps})
    for name, deps in (extra or {}).items():
        packages.append(
            {"name": name, "dependencies": [{"name": d, "kind": k} for d, k in deps]}
        )
    return {"packages": packages}


def normal(*names):
    return [(name, None) for name in names]


class CheckDepsTest(unittest.TestCase):
    def assert_violation(self, errors, crate, dep):
        hit = [e for e in errors if crate in e and dep in e]
        self.assertTrue(hit, f"expected a violation {crate} -> {dep}, got {errors}")

    def test_workspace_without_internal_edges_passes(self):
        self.assertEqual(check_deps.check(metadata()), [])

    def test_every_edge_in_the_design_table_passes(self):
        edges = {c: normal(*deps) for c, deps in DESIGN_TABLE_EDGES.items()}
        self.assertEqual(check_deps.check(metadata(edges)), [])

    def test_transport_must_not_depend_on_agent(self):
        errors = check_deps.check(metadata({"serux-transport": normal("serux-agent")}))
        self.assert_violation(errors, "serux-transport", "serux-agent")

    def test_term_must_not_depend_on_llm(self):
        errors = check_deps.check(metadata({"serux-term": normal("serux-llm")}))
        self.assert_violation(errors, "serux-term", "serux-llm")

    def test_term_must_not_depend_on_policy(self):
        errors = check_deps.check(metadata({"serux-term": normal("serux-policy")}))
        self.assert_violation(errors, "serux-term", "serux-policy")

    def test_llm_must_not_depend_on_transport(self):
        errors = check_deps.check(metadata({"serux-llm": normal("serux-transport")}))
        self.assert_violation(errors, "serux-llm", "serux-transport")

    def test_llm_must_not_depend_on_console(self):
        errors = check_deps.check(metadata({"serux-llm": normal("serux-console")}))
        self.assert_violation(errors, "serux-llm", "serux-console")

    def test_policy_may_only_depend_on_types(self):
        errors = check_deps.check(metadata({"serux-policy": normal("serux-store")}))
        self.assert_violation(errors, "serux-policy", "serux-store")

    def test_network_may_only_depend_on_types(self):
        errors = check_deps.check(metadata({"serux-network": normal("serux-transport")}))
        self.assert_violation(errors, "serux-network", "serux-transport")

    def test_dev_dependency_violation_is_reported(self):
        edges = {"serux-transport": [("serux-agent", "dev")]}
        errors = check_deps.check(metadata(edges))
        self.assert_violation(errors, "serux-transport", "serux-agent")

    def test_external_dependencies_are_ignored(self):
        edges = {"serux-types": normal("serde", "thiserror")}
        self.assertEqual(check_deps.check(metadata(edges)), [])

    def test_unknown_workspace_crate_is_reported(self):
        errors = check_deps.check(metadata(extra={"serux-extra": []}))
        self.assertTrue(any("serux-extra" in e for e in errors), errors)

    def test_missing_required_crate_is_reported(self):
        errors = check_deps.check(metadata(omit=("serux-network",)))
        self.assertTrue(any("serux-network" in e for e in errors), errors)

    def test_app_crate_may_depend_on_every_library(self):
        app = {"serux-app": [(name, None) for name in LIBRARY_CRATES]}
        self.assertEqual(check_deps.check(metadata(extra=app)), [])


class CheckDepsCliTest(unittest.TestCase):
    def test_cli_succeeds_on_the_real_workspace(self):
        # Regression: `cargo metadata` prints UTF-8, and the repository path on
        # the maintainer's machine contains Chinese characters. Decoding with the
        # system locale (GBK) crashed the script before it checked anything.
        repo_root = TOOLS_DIR.parent
        result = subprocess.run(
            [sys.executable, "-I", str(TOOLS_DIR / "check-deps.py")],
            cwd=repo_root,
            capture_output=True,
        )
        self.assertEqual(
            result.returncode,
            0,
            result.stderr.decode("utf-8", errors="replace")[-600:],
        )


if __name__ == "__main__":
    unittest.main()
