"""DESIGN.md 4.14: strict CSP and only Serux's own commands for the WebView.

The checks are plain functions over parsed JSON so they can be tested with
bad inputs. A final test runs them against the real configuration files.
"""

import json
import pathlib
import re
import unittest

SRC_TAURI = pathlib.Path(__file__).resolve().parent.parent / "src-tauri"
BANNED_PERMISSION_PREFIXES = ("shell:", "fs:", "http:", "opener:", "dialog:")

UPDATER_MANIFEST = "https://github.com/patrickZD/Serux/releases/latest/download/latest.json"


def updater_problems(conf):
    """ADR-0073, DESIGN.md 4.18.3: one fixed manifest, a real public key, passive NSIS."""
    problems = []
    updater = conf.get("plugins", {}).get("updater", {})
    if updater.get("endpoints") != [UPDATER_MANIFEST]:
        problems.append("plugins.updater.endpoints must be the one fixed latest.json address")
    pubkey = updater.get("pubkey", "")
    if not isinstance(pubkey, str) or not pubkey or "REPLACE_WITH" in pubkey:
        problems.append("plugins.updater.pubkey must hold the minisign public key")
    install_mode = updater.get("windows", {}).get("installMode")
    if install_mode != "passive":
        problems.append("plugins.updater.windows.installMode must be passive")
    return problems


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
    # blob: is for the thumbnails and previews of attached images, pixels the
    # app read from the person's own file (ADR-0063); no remote source.
    if img_sources(csp) != {"'self'", "data:", "blob:"}:
        problems.append("csp img-src must be exactly 'self' data: blob: (ADR-0063, DESIGN.md 3.6)")
    return problems


def img_sources(csp):
    """The source list of img-src, or None when the directive is missing."""
    for directive in csp.split(";"):
        parts = directive.split()
        if parts and parts[0] == "img-src":
            return set(parts[1:]) if len(parts) == len(set(parts)) else None
    return None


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
        self.assertEqual(csp_problems(conf_with_csp("default-src 'self'; img-src 'self' data: blob:")), [])

    def test_missing_csp_is_reported(self):
        self.assertTrue(csp_problems({"app": {"security": {"csp": None}}}))

    def test_remote_source_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("default-src 'self' https://cdn.example")))

    def test_eval_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("default-src 'self'; script-src 'unsafe-eval'")))

    def test_wildcard_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("default-src *")))

    def test_img_src_with_extra_sources_is_reported(self):
        # T58: the chat never loads an image from outside; a model cannot make it try.
        for bad in ("img-src 'self' data:", "img-src 'self' data: blob: https://x.test", "img-src 'self' blob:", "img-src data: blob:"):
            self.assertTrue(csp_problems(conf_with_csp(f"default-src 'self'; {bad}")), bad)

    def test_missing_img_src_is_reported(self):
        self.assertTrue(csp_problems(conf_with_csp("default-src 'self'")))

    def test_img_src_order_and_spacing_do_not_matter(self):
        self.assertEqual(csp_problems(conf_with_csp("default-src 'self';  img-src  blob: data:   'self' ;")), [])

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

    def test_the_page_has_no_inline_style_or_script_for_tauri_to_hash(self):
        # A release build hashes every inline <style> and <script> of index.html into
        # the CSP. A hash in style-src makes the browser ignore 'unsafe-inline', and
        # xterm.js then cannot add the styles it makes at run time: no cursor, no
        # selection colour, and the font falls back to a proportional one. In
        # `tauri dev` nothing is hashed, so it only shows in the installed app.
        html = (SRC_TAURI.parent / "ui" / "index.html").read_text(encoding="utf-8")
        self.assertNotRegex(html, r"(?is)<style[\s>]")
        # A script tag that loads a file is fine; one with code inside is not.
        for tag in re.findall(r"(?is)<script([^>]*)>", html):
            self.assertRegex(tag, r"(?is)\ssrc=", "inline <script> in index.html")

    def test_tauri_is_told_not_to_rewrite_style_src(self):
        # The same thing, from the other side: whatever inline style gets into the page
        # later, the CSP that is written here is the one the browser gets.
        security = self.load("tauri.conf.json")["app"]["security"]
        self.assertIn("'unsafe-inline'", security["csp"])
        self.assertIn("style-src", security.get("dangerousDisableAssetCspModification", []))

    def test_the_installer_brings_webview2_when_the_machine_has_none(self):
        # AC-15: a clean Windows 10 has no WebView2 runtime. The bootstrapper is
        # downloaded and run silently; "skip" would leave the app unable to start.
        windows = self.load("tauri.conf.json")["bundle"]["windows"]
        mode = windows["webviewInstallMode"]
        self.assertEqual(mode["type"], "downloadBootstrapper")
        self.assertTrue(mode["silent"])

    def test_the_installer_needs_no_administrator_rights(self):
        nsis = self.load("tauri.conf.json")["bundle"]["windows"]["nsis"]
        self.assertEqual(nsis["installMode"], "currentUser")

    def test_the_main_window_is_made_in_code_so_it_can_read_the_clipboard(self):
        # DESIGN.md 3.1.10: lib.rs builds it from this entry and enables clipboard
        # access. With "create" true Tauri would make a second window without it.
        window = self.load("tauri.conf.json")["app"]["windows"][0]
        self.assertIs(window["create"], False)
        lib = (SRC_TAURI / "src" / "lib.rs").read_text(encoding="utf-8")
        self.assertIn("enable_clipboard_access()", lib)

    def test_file_drops_are_handled_in_rust_and_the_window_never_gets_a_path(self):
        # DESIGN.md 4.14.8, ADR-0064: Tauri's drag-drop handler stays on, Rust
        # registers the dropped paths and gives the window tokens only.
        lib = (SRC_TAURI / "src" / "lib.rs").read_text(encoding="utf-8")
        self.assertNotIn("disable_drag_drop_handler", lib)
        self.assertIn("DragDrop", lib)
        window = self.load("tauri.conf.json")["app"]["windows"][0]
        self.assertIsNot(window.get("dragDropEnabled"), False)
        attach = (SRC_TAURI / "src" / "attach_commands.rs").read_text(encoding="utf-8")
        # No command of the module takes a path argument from the window.
        self.assertNotIn("path: String", attach)
        self.assertNotIn("paths: Vec<String>", attach)

    def test_the_window_gets_no_dialog_or_file_permission_of_its_own(self):
        # The save dialog is opened from the Rust side (DESIGN.md 4.14.6); the
        # plugin is linked but the window is granted nothing from it.
        permissions = self.load("capabilities/default.json")["permissions"]
        names = [p if isinstance(p, str) else p.get("identifier", "") for p in permissions]
        self.assertEqual([n for n in names if n.startswith(("dialog:", "fs:"))], [])

    def test_the_window_gets_no_opener_permission_and_links_go_through_one_command(self):
        # Links open from the Rust command open_external_url, which checks the
        # URL (DESIGN.md 4.9.15, ADR-0047). A general opener permission would let
        # the page open any path or URL itself.
        permissions = self.load("capabilities/default.json")["permissions"]
        names = [p if isinstance(p, str) else p.get("identifier", "") for p in permissions]
        self.assertEqual([n for n in names if "opener" in n], [])
        cap = {"windows": ["main"], "permissions": ["opener:default"]}
        self.assertTrue(capability_problems(cap))
        cap = {"windows": ["main"], "permissions": [{"identifier": "opener:allow-open-url"}]}
        self.assertTrue(capability_problems(cap))

    def test_main_window_minimum_width_allows_the_760_fold_point(self):
        window = self.load("tauri.conf.json")["app"]["windows"][0]
        self.assertEqual(window["label"], "main")
        self.assertLessEqual(window["minWidth"], 760)  # ADR-0028 / AC-41

    def test_the_updater_has_one_fixed_manifest_and_a_real_public_key(self):
        self.assertEqual(updater_problems(self.load("tauri.conf.json")), [])

    def test_updater_a_placeholder_key_or_another_address_is_reported(self):
        good = {"plugins": {"updater": {
            "endpoints": [UPDATER_MANIFEST],
            "pubkey": "dW50cnVzdGVkIGNvbW1lbnQ6",
            "windows": {"installMode": "passive"},
        }}}
        self.assertEqual(updater_problems(good), [])
        bad_key = {"plugins": {"updater": {**good["plugins"]["updater"], "pubkey": "REPLACE_WITH_TAURI_SIGNER_PUBLIC_KEY"}}}
        self.assertTrue(updater_problems(bad_key))
        bad_url = {"plugins": {"updater": {**good["plugins"]["updater"], "endpoints": ["https://example.test/latest.json"]}}}
        self.assertTrue(updater_problems(bad_url))
        bad_mode = {"plugins": {"updater": {**good["plugins"]["updater"], "windows": {"installMode": "quiet"}}}}
        self.assertTrue(updater_problems(bad_mode))

    def test_the_window_gets_no_updater_permission(self):
        # ADR-0073: only Rust calls the updater; the window has no capability for it.
        permissions = self.load("capabilities/default.json")["permissions"]
        names = [p if isinstance(p, str) else p.get("identifier", "") for p in permissions]
        self.assertEqual([n for n in names if "updater" in n], [])


if __name__ == "__main__":
    unittest.main()
