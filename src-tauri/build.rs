fn main() {
    // Test executables get no manifest from tauri-build. With tauri's `test` feature they
    // import `TaskDialogIndirect`, which exists only in Common Controls v6, so without this
    // manifest the integration tests fail to start (STATUS_ENTRYPOINT_NOT_FOUND). Only the
    // integration tests get it; the shipped binary keeps the manifest tauri-build embeds.
    // The file is written under the temp directory because `mt.exe` rejects the non-ASCII
    // path of some checkouts.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let path = std::env::temp_dir().join("serux-test.manifest");
        let xml = concat!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n",
            "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">",
            "<dependency><dependentAssembly>",
            "<assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" ",
            "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>",
            "</dependentAssembly></dependency></assembly>\n",
        );
        if std::fs::write(&path, xml).is_ok() {
            println!("cargo:rustc-link-arg-tests=/MANIFEST:EMBED");
            println!(
                "cargo:rustc-link-arg-tests=/MANIFESTINPUT:{}",
                path.display()
            );
        }
    }
    tauri_build::build();
}
