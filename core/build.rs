use std::{env, path::PathBuf, process::Command};
fn main() {
    println!("cargo:rerun-if-changed=native");
    println!("cargo:rerun-if-changed=../tool/codec.py");
    println!("cargo:rerun-if-env-changed=ROSAVIA_CLANG_CL");
    if !PathBuf::from("native/etsi/source.h").exists() {
        let py = if cfg!(windows) { "python" } else { "python3" };
        assert!(
            Command::new(py)
                .arg("../tool/codec.py")
                .status()
                .unwrap()
                .success(),
            "Falta el códec ETSI"
        );
    }
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    let options = |cpp| {
        let mut b = cc::Build::new();
        b.cpp(cpp).warnings(false).define("NDEBUG", None);
        for path in [
            "native",
            "native/compat",
            "native/osmo",
            "native/pol",
            "native/etsi",
        ] {
            b.include(path);
        }
        if os == "windows" {
            if let Some(msvc) =
                cc::windows_registry::find_tool(&env::var("TARGET").unwrap(), "cl.exe")
            {
                for (key, value) in msvc.get_envs() {
                    if key.to_string_lossy().eq_ignore_ascii_case("INCLUDE") {
                        for p in env::split_paths(value) {
                            b.include(p);
                        }
                    }
                }
            }
            let clang=env::var_os("ROSAVIA_CLANG_CL").map(PathBuf::from).unwrap_or_else(||PathBuf::from(env::var_os("LOCALAPPDATA").unwrap()).join(r"Android\Sdk\ndk\28.2.13676358\toolchains\llvm\prebuilt\windows-x86_64\bin\clang-cl.exe"));
            b.compiler(if clang.is_file() {
                clang
            } else {
                PathBuf::from("clang-cl.exe")
            });
            b.flag("/clang:-fwrapv")
                .flag("/clang:-fno-strict-aliasing")
                .flag("/utf-8")
                .define("_CRT_SECURE_NO_WARNINGS", None);
            if cpp {
                b.flag("/std:c++17")
                    .flag("/EHsc")
                    .define("_USE_MATH_DEFINES", None);
            } else {
                b.flag("/clang:-std=gnu11");
            }
        } else {
            if os == "android" {
                let clang = PathBuf::from(
                    env::var_os("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER").expect("Android NDK"),
                )
                .parent()
                .unwrap()
                .to_path_buf();
                b.compiler(clang.join(if cpp { "clang++" } else { "clang" }))
                    .archiver(clang.join("llvm-ar"))
                    .flag("--target=aarch64-linux-android28");
                if cpp {
                    let libdir = clang.join("../sysroot/usr/lib/aarch64-linux-android");
                    // Prefer the API stubs (libc.so, libm.so and libdl.so) to
                    // Bionic's static archives alongside libc++_static.a.
                    println!(
                        "cargo:rustc-link-search=native={}",
                        libdir.join("28").display()
                    );
                    println!("cargo:rustc-link-search=native={}", libdir.display());
                    b.cpp_link_stdlib(None);
                }
            }
            b.flag("-fwrapv").flag("-fno-strict-aliasing").flag(if cpp {
                "-std=c++17"
            } else {
                "-std=gnu11"
            });
        }
        b
    };
    let mut c = options(false);
    for name in [
        "radio",
        "voz",
        "pol_radio",
        "direct",
        "pol/frame",
        "pol/bit_utils",
    ] {
        c.file(format!("native/{name}.c"));
    }
    for name in "tetra_scramb tetra_conv_enc tetra_interleave crc_simple viterbi viterbi_cch"
        .split_whitespace()
    {
        c.file(format!("native/osmo/lower_mac/{name}.c"));
    }
    for name in "cdec_tet sub_cd sdec_tet sub_sc_d sub_dsp fbas_tet fexp_tet fmat_tet tetra_op scod_tet ccod_tet sub_cc".split_whitespace(){
  c.file(format!("native/etsi/{name}.c"));
 }
    options(true)
        .files(["native/mobile.cpp", "native/pol_voz.cpp"])
        .compile("rv_mobile");
    c.compile("rv_air");
    if os == "android" {
        println!("cargo:rustc-link-lib=static=c++_static");
        println!("cargo:rustc-link-lib=static=c++abi");
    }
}
