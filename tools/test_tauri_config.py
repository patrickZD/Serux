"""DESIGN.md 4.14: strict CSP and only Serux's own commands for the WebView.

The checks are plain functions over parsed JSON so they can be tested with
bad inputs. A final test runs them against the real configuration files.
"""

import json
import pathlib
import unittest

SRC_TAURI = pathlib.Path(__file__).resolve().parent.parent / "src-tauri"
BANNED_PERMISSION_PREFIXES = ("shell:", "fs:", "http:", "opener:", "dialog:")


def csp_problems(conf):
    csp = conf.get("app", {}).get("security", {}).get("csp")
    if not isinstance(csp, str):
        return ["app.security.csp must be a string"]
    problems = []
    if "default-src 'self'" not in csp:
        problems.append("csp must contain default-src 'self'")
    for token in ("http:", "https:", "unsafe-eval", "*"):
        if token in csp:
            problems.append(f"csp must not contain {token}")
    return problems


def capability_problems(cap):
    problems = []
    if cap.get("windows") != ["main"]:
        problems.append("capability must apply to the main window only")
    for permission in cap.get("permissions", []):
        name = permission if isinstance(permission, str) else permission.get("identifier", "")
        if name.startswith(BANNED_PERMISSION_PREFIXES):
            problems.append(f"capability grants {name}, which DESIGN.md 4.14 forbids")
    return problems


def conf_with_csp(csp):
    return {"app": {"security": {"csp": csp}}}


class CspTest(unittest.TestCase):
    def test_strict_csp_passes(self):
        self.assertEqual(csp_problems(conf_with_csp("default-src 'self'; img-src 'self' data:")), [])

    def test_missing_csp_is_reported(self):
        self.assertTrue(csp_problems({"app": {"security": {"csp": None}}}))

    def test_remote_source_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("default-src 'self' https://cdn.example")))

    def test_eval_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("default-src 'self'; script-src 'unsafe-eval'")))

    def test_wildcard_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("default-src *")))

    def test_csp_without_default_src_self_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("img-src 'self'")))


class CapabilityTest(unittest.TestCase):
    def test_empty_main_window_capability_passes(self):
        self.assertEqual(capability_problems({"windows": ["main"], "permissions": []}), [])

    def test_shell_permission_is_reported(self):
        cap = {"windows": ["main"], "permissions": ["shell:allow-execute"]}
        self.assertTrue(capability_problems(cap))

    def test_fs_permission_object_form_is_reported(self):
        cap = {"windows": ["main"], "permissions": [{"identifier": "fs:default"}]}
        self.assertTrue(capability_problems(cap))

    def test_other_window_is_reported(self):
        self.assertTrue(capability_problems({"windows": ["main", "popup"], "permissions": []}))


class RealConfigTest(unittest.TestCase):
    def load(self, relative):
        return json.loads((SRC_TAURI / relative).read_text(encoding="utf-8"))

    def test_real_tauri_conf_passes(self):
        self.assertEqual(csp_problems(self.load("tauri.conf.json")), [])

    def test_real_capability_passes(self):
        self.assertEqual(capability_problems(self.load("capabilities/default.json")), [])

    def test_main_window_minimum_width_allows_the_760_fold_point(self):
        window = self.load("tauri.conf.json")["app"]["windows"][0]
        self.assertEqual(window["label"], "main")
        self.assertLessEqual(window["minWidth"], 760)  # ADR-0028 / AC-41


if __name__ == "__main__":
    unittest.main()
