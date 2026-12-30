use std::process::Command;

fn main() {
    for path in [
        "src",
        "build.mjs",
        "tsconfig.json",
        "package.json",
        "package-lock.json",
    ] {
        println!("cargo:rerun-if-changed=frontend/{path}");
    }
    let npm = if cfg!(windows) { "npm.cmd" } else { "npm" };
    let status = Command::new(npm)
        .current_dir("frontend")
        .args(["run", "build"])
        .status()
        .expect("Install Node.js and npm to build PCstation");
    assert!(
        status.success(),
        "Frontend build failed. Run npm ci --prefix frontend to install dependencies."
    );
}
