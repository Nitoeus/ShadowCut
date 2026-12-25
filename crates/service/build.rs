fn main() -> std::io::Result<()> {
    println!("cargo::rerun-if-changed=../../assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon_with_id("../../assets/icon.ico", "1")
        .set("ProductName", "ShadowCut")
        .set("FileDescription", "ShadowCut background recorder")
        .compile()
}
