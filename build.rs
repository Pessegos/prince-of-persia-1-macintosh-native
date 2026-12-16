//! Give the Windows executable its icon and a readable name in Task
//! Manager. SDL takes the first icon resource for the game window.
fn main() {
    println!("cargo:rerun-if-changed=icons/pop1.ico");
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        resource();
    }
}

#[cfg(windows)]
fn resource() {
    let var = |name: &str| std::env::var(name).unwrap();
    let icon = format!("{}/icons/pop1.ico", var("CARGO_MANIFEST_DIR")).replace('\\', "/");
    let version = var("CARGO_PKG_VERSION");
    let numbers = format!(
        "{},{},{},0",
        var("CARGO_PKG_VERSION_MAJOR"),
        var("CARGO_PKG_VERSION_MINOR"),
        var("CARGO_PKG_VERSION_PATCH")
    );
    let script = format!(
        r#"#pragma code_page(65001)
1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Prince of Persia Macintosh Native"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "pop1mac"
      VALUE "OriginalFilename", "pop1mac.exe"
      VALUE "ProductName", "Prince of Persia Macintosh Native"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let path = std::path::Path::new(&var("OUT_DIR")).join("pop1mac.rc");
    std::fs::write(&path, script).unwrap();
    embed_resource::compile(&path, embed_resource::NONE)
        .manifest_optional()
        .unwrap();
}
