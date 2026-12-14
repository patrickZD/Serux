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
    "serux-web",
    "serux-agent",
    "serux-store",
    "serux-pty",
    "serux-pdf",
]

# Every edge the DESIGN.md 4.2 table allows, written out by hand.
DESIGN_TABLE_EDGES = {
    "serux-network": ["serux-types"],
    "serux-transport": ["serux-types", "serux-network"],
    "serux-term": ["serux-types"],
    "serux-policy": ["serux-types"],
    "serux-console": ["serux-types", "serux-transport", "serux-term", "serux-policy"],
    "serux-llm": ["serux-types", "serux-network"],
    "serux-web": ["serux-types", "serux-network"],
    "serux-agent": [
        "serux-types",
        "serux-llm",
        "serux-term",
        "serux-store",
        "serux-web",
        "serux-console",
        "serux-pdf",
    ],
    "serux-store": ["serux-types"],
    "serux-pty": ["serux-types", "serux-transport"],
    "serux-pdf": ["serux-types"],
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

    # RL-01, AC-161: the agent can reach the execution engine, and nothing that
    # writes to a connection or signs an approval.
    def test_agent_may_depend_on_the_console_engine(self):
        errors = check_deps.check(metadata({"serux-agent": normal("serux-console")}))
        self.assertEqual(errors, [])

    def test_agent_must_not_depend_on_the_transport_that_writes_bytes(self):
        errors = check_deps.check(metadata({"serux-agent": normal("serux-transport")}))
        self.assert_violation(errors, "serux-agent", "serux-transport")

    def test_agent_must_not_depend_on_the_policy_that_signs_approvals(self):
        errors = check_deps.check(metadata({"serux-agent": normal("serux-policy")}))
        self.assert_violation(errors, "serux-agent", "serux-policy")

    def test_agent_must_not_depend_on_the_local_terminal(self):
        errors = check_deps.check(metadata({"serux-agent": normal("serux-pty")}))
        self.assert_violation(errors, "serux-agent", "serux-pty")

    def test_agent_must_not_reach_the_writers_even_as_a_dev_dependency(self):
        for dep in ("serux-transport", "serux-policy"):
            errors = check_deps.check(metadata({"serux-agent": [(dep, "dev")]}))
            self.assert_violation(errors, "serux-agent", dep)

    def test_only_the_app_and_the_engine_may_depend_on_the_policy(self):
        for crate in ("serux-llm", "serux-web", "serux-store", "serux-term", "serux-transport"):
            errors = check_deps.check(metadata({crate: normal("serux-policy")}))
            self.assert_violation(errors, crate, "serux-policy")
        self.assertEqual(
            check_deps.check(metadata({"serux-console": normal("serux-policy")})), []
        )

    def test_dev_dependency_violation_is_reported(self):
        edges = {"serux-transport": [("serux-agent", "dev")]}
        errors = check_deps.check(metadata(edges))
        self.assert_violation(errors, "serux-transport", "serux-agent")

    def test_the_app_may_use_russh_only_as_a_dev_dependency(self):
        dev = {"serux-app": [("russh", "dev")]}
        self.assertEqual(check_deps.check(metadata(extra=dev)), [])
        normal_dep = {"serux-app": [("russh", None)]}
        errors = check_deps.check(metadata(extra=normal_dep))
        self.assert_violation(errors, "serux-app", "russh")

    def test_the_dev_exception_is_for_russh_in_the_app_only(self):
        other_crate = check_deps.check(metadata({"serux-agent": [("russh", "dev")]}))
        self.assert_violation(other_crate, "serux-agent", "russh")
        other_dep = {"serux-app": [("reqwest", "dev")]}
        errors = check_deps.check(metadata(extra=other_dep))
        self.assert_violation(errors, "serux-app", "reqwest")

    def test_only_the_app_may_depend_on_the_pty_crate(self):
        # DESIGN.md 4.17.3 (RL-20): no other crate can reach a local terminal.
        for crate in LIBRARY_CRATES:
            if crate == "serux-pty":
                continue
            with self.subTest(crate=crate):
                errors = check_deps.check(metadata({crate: normal("serux-pty")}))
                self.assert_violation(errors, crate, "serux-pty")

    def test_the_pty_crate_may_not_depend_on_the_agent(self):
        errors = check_deps.check(metadata({"serux-pty": normal("serux-agent")}))
        self.assert_violation(errors, "serux-pty", "serux-agent")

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


class NetworkCrateRuleTest(unittest.TestCase):
    """DESIGN.md 4.18.1: only serux-network and serux-transport may depend on a
    crate that opens network connections. Everything else goes through them."""

    def errors_for(self, crate, dep, kind=None):
        extra = {"serux-app": []} if crate == "serux-app" else None
        edges = {crate: [(dep, kind)]} if crate != "serux-app" else None
        if crate == "serux-app":
            extra = {"serux-app": [(dep, kind)]}
        return check_deps.check(metadata(edges, extra))

    def assert_network_violation(self, errors, crate, dep):
        hit = [e for e in errors if crate in e and dep in e and "network" in e.lower()]
        self.assertTrue(hit, f"expected a network violation {crate} -> {dep}, got {errors}")

    def test_transport_may_use_the_ssh_library(self):
        self.assertEqual(self.errors_for("serux-transport", "russh"), [])

    def test_transport_may_use_tokio_net(self):
        self.assertEqual(self.errors_for("serux-transport", "tokio"), [])

    def test_llm_may_use_an_http_client(self):
        # ADR-0043 D-F: HttpTransport in serux-llm is the single model egress.
        self.assertEqual(self.errors_for("serux-llm", "reqwest"), [])

    def test_network_may_use_a_network_crate(self):
        self.assertEqual(self.errors_for("serux-network", "reqwest"), [])

    def test_the_store_must_not_use_an_http_client(self):
        self.assert_network_violation(self.errors_for("serux-store", "reqwest"), "serux-store", "reqwest")

    def test_the_agent_must_not_use_an_http_client(self):
        self.assert_network_violation(self.errors_for("serux-agent", "hyper"), "serux-agent", "hyper")

    def test_the_app_must_not_use_an_http_client_directly(self):
        self.assert_network_violation(self.errors_for("serux-app", "reqwest"), "serux-app", "reqwest")

    def test_the_app_must_not_use_the_ssh_library_directly(self):
        self.assert_network_violation(self.errors_for("serux-app", "russh"), "serux-app", "russh")

    def test_a_dev_dependency_counts_too(self):
        self.assert_network_violation(
            self.errors_for("serux-policy", "ureq", "dev"), "serux-policy", "ureq"
        )

    def test_each_listed_network_crate_is_caught(self):
        for dep in check_deps.NETWORK_CRATES:
            if dep in ("tokio",):
                continue
            errors = self.errors_for("serux-term", dep)
            self.assert_network_violation(errors, "serux-term", dep)

    def test_tokio_is_not_a_network_crate_on_its_own(self):
        # tokio is also the async runtime the app and the store use. Its `net`
        # feature is what opens sockets, and that is checked separately.
        self.assertNotIn("tokio", check_deps.NETWORK_CRATES)

    def test_the_names_are_a_real_list_not_empty(self):
        for name in ("reqwest", "hyper", "ureq", "russh", "tungstenite", "isahc", "surf", "attohttpc"):
            self.assertIn(name, check_deps.NETWORK_CRATES)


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
