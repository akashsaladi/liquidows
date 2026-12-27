//! Gives the program its icon, its manifest and what Explorer says about it.
fn main() {
    println!("cargo:rerun-if-changed=res");
    let mut r = winresource::WindowsResource::new();
    r.set_icon("res/liquidows.ico")
        .set_manifest_file("res/liquidows.manifest")
        .set("ProductName", "Liquidows")
        .set("FileDescription", "Liquidows")
        .set("CompanyName", "Liquidows")
        .set("OriginalFilename", "liquidows.exe")
        .set("InternalName", "liquidows")
        .set("LegalCopyright", "Copyright (c) 2026 Smooth contributors and akashsaladi, GPL-3.0");
    if let Err(e) = r.compile() {
        // The program works without it, for those who build without the resource compiler.
        println!("cargo:warning=no icon: {e}");
    }
}
