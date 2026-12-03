use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(out) = Command::new("where.exe").arg("rc.exe").output() {
        if out.status.success() {
            if let Some(line) = String::from_utf8_lossy(&out.stdout).lines().next() {
                let p = PathBuf::from(line.trim());
                if p.exists() {
                    return Some(p);
                }
            }
        }
    }

    let kits_bin = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = std::fs::read_dir(kits_bin) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        versions.reverse();
        for v in versions {
            let candidate = v.join("x64").join("rc.exe");
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }
    None
}

fn write_ver_header(out_dir: &Path) {
    let ver = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let mut parts = ver.split('.');
    let major: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let patch: u32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let content = format!(
        "#define VER_MAJOR {major}\n#define VER_MINOR {minor}\n#define VER_PATCH {patch}\n#define VER_STR \"{ver}\"\n#define VER_STR_4 \"{major}.{minor}.{patch}.0\"\n"
    );
    let _ = std::fs::write(out_dir.join("ver.h"), content);
}

fn main() {
    // Release manifests are embedded by the MSVC linker. Debug test runners
    // remain runnable while the optional UIAccess binary awaits signing.
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("PROFILE").as_deref() == Ok("release")
    {
        let uiaccess = env::var_os("CARGO_FEATURE_UIACCESS").is_some();
        let level = if uiaccess { "requireAdministrator" } else { "asInvoker" };
        let access = false;
        println!("cargo:rustc-link-arg-bin=wyndial-setup=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bin=wyndial-setup=/MANIFESTUAC:level='{level}' uiAccess='{access}'");
    }
    println!("cargo:rerun-if-env-changed=WYNDIAL_APP_PAYLOAD");
    let payload = env::var_os("WYNDIAL_APP_PAYLOAD")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap())
            .join("../target/release/wyndial.exe"));
    let payload = payload.canonicalize().expect("Build the app first or set WYNDIAL_APP_PAYLOAD");
    println!("cargo:rerun-if-changed={}", payload.display());
    println!("cargo:rustc-env=WYNDIAL_APP_PAYLOAD={}", payload.display());
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=assets/setup.rc");
    println!("cargo:rerun-if-changed=../assets/Wyndial.ico");


    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    if let Some(rc) = find_rc_exe() {
        let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());
        write_ver_header(&out_dir);
        let res_path = out_dir.join("setup.res");
        let status = Command::new(rc)
            .args(["/nologo", "/DHAVE_VER_H", "/I"])
            .arg(&out_dir)
            .arg("/fo")
            .arg(&res_path)
            .arg("assets/setup.rc")
            .status();
        if let Ok(s) = status {
            if s.success() && res_path.exists() {
                println!("cargo:rustc-link-arg={}", res_path.display());
            }
        }
    }
}
