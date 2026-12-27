use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=shaders/motion.glsl");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    for name in ["text.vert", "text.frag"] {
        let source = format!("shaders/{name}");
        println!("cargo:rerun-if-changed={source}");
        let status = Command::new("glslangValidator")
            .args(["-V", &source, "-o"])
            .arg(out.join(format!("{name}.spv")))
            .status()
            .expect("install glslangValidator or build inside nix-shell");
        assert!(status.success(), "failed to compile {source}");
    }
}
