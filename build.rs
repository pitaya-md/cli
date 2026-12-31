use std::{error::Error, fs};

const PACKAGE: &str = "npm/package.json";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo:rerun-if-changed={PACKAGE}");
    let package: serde_json::Value = serde_json::from_str(&fs::read_to_string(PACKAGE)?)?;
    let version = package["version"]
        .as_str()
        .ok_or("npm/package.json has no version")?;
    println!("cargo:rustc-env=PITAYA_CLI_VERSION={version}");
    Ok(())
}
