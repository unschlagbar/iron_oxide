//! Compiles shaders to SPIR-V from a build script, for this crate and the apps
//! built on it. The output is written next to the sources and checked in, so a
//! build without the Vulkan SDK still works with the last compiled version.
//!
//! `glslc` handles `.vert`, `.frag`, `.comp` and `.geom`; `slangc` handles
//! `.slang`. Subdirectories of the source dir are mirrored in the output dir.
//! A Slang file without an entry point is a module that others import; it is
//! not compiled on its own.

use std::{
    fs, io,
    path::{Path, PathBuf},
    process::Command,
};

#[cfg(target_os = "windows")]
const GLSLC: &str = "Bin/glslc.exe";
#[cfg(target_os = "windows")]
const SLANGC: &str = "Bin/slangc.exe";
#[cfg(not(target_os = "windows"))]
const GLSLC: &str = "bin/glslc";
#[cfg(not(target_os = "windows"))]
const SLANGC: &str = "bin/slangc";

/// Compiles every shader below `shader_dir` into `spv_dir`. Without `VULKAN_SDK`
/// it only warns and leaves the existing SPIR-V in place.
pub fn compile_dir(shader_dir: &str, spv_dir: &str) {
    println!("cargo::rerun-if-changed={shader_dir}");
    println!("cargo::rerun-if-env-changed=VULKAN_SDK");

    let Some(sdk) = std::env::var_os("VULKAN_SDK") else {
        println!("cargo::warning=VULKAN_SDK not set, shaders in {shader_dir} not compiled");
        return;
    };
    let sdk = PathBuf::from(sdk);
    let compilers = (sdk.join(GLSLC), sdk.join(SLANGC));

    let mut shaders = Vec::new();
    collect(Path::new(shader_dir), &mut shaders).unwrap();

    for shader in shaders {
        if is_module(&shader) {
            continue;
        }
        let relative = shader.strip_prefix(shader_dir).unwrap();
        let output = spv_path(Path::new(spv_dir), relative);
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        compile(&shader, &output, &compilers);
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, out)?;
        } else if path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ["frag", "vert", "comp", "geom", "slang"].contains(&ext))
        {
            out.push(path);
        }
    }
    Ok(())
}

/// A Slang file without a `[shader(...)]` entry point.
fn is_module(shader: &Path) -> bool {
    shader.extension().is_some_and(|ext| ext == "slang")
        && !fs::read_to_string(shader).unwrap().contains("[shader(")
}

/// `a.vert` becomes `a.vert.spv`, `a.slang` becomes `a.spv`.
fn spv_path(spv_dir: &Path, relative: &Path) -> PathBuf {
    let name = relative.file_name().unwrap().to_str().unwrap();
    let name = name.strip_suffix(".slang").unwrap_or(name);
    spv_dir
        .join(relative.parent().unwrap())
        .join(format!("{name}.spv"))
}

fn compile(shader: &Path, output: &Path, (glslc, slangc): &(PathBuf, PathBuf)) {
    let result = if shader.extension().is_some_and(|ext| ext == "slang") {
        Command::new(slangc)
            .arg(shader)
            .args(["-target", "spirv", "-o"])
            .arg(output)
            .output()
    } else {
        Command::new(glslc)
            .arg(shader)
            .arg("-o")
            .arg(output)
            .output()
    };

    match result {
        Ok(out) if !out.status.success() => println!(
            "cargo::error=shader compilation failed for {}: {}",
            shader.display(),
            String::from_utf8_lossy(&out.stderr)
        ),
        Ok(_) => {}
        Err(e) => println!("cargo::warning=could not run the shader compiler: {e}"),
    }
}
