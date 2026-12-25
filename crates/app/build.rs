use std::error::Error;

/// Only the editor needs these. Loading them with the first clip keeps the
/// window small and quick to open.
const LOADED_LATER: [&str; 7] = [
    "avcodec-63.dll",
    "avformat-63.dll",
    "avutil-61.dll",
    "d3d11.dll",
    "d3dcompiler_47.dll",
    "dxgi.dll",
    "swresample-7.dll",
];

fn main() -> Result<(), Box<dyn Error>> {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".to_owned());
    slint_build::compile_with_config("ui/main.slint", config)?;

    println!("cargo::rustc-link-lib=delayimp");
    for library in LOADED_LATER {
        println!("cargo::rustc-link-arg-bins=/DELAYLOAD:{library}");
    }

    println!("cargo::rerun-if-changed=../../assets/icon.ico");
    winresource::WindowsResource::new()
        .set_icon("../../assets/icon.ico")
        .set("ProductName", "ShadowCut")
        .set("FileDescription", "ShadowCut")
        .compile()?;
    Ok(())
}
