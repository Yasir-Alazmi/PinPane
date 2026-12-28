//! Which C runtime the library uses when Microsoft's linker builds it. The part that Windows has
//! had since version 10 comes from Windows; the rest goes inside, because a machine may lack it.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        for arg in [
            "/NODEFAULTLIB:msvcrt",
            "/NODEFAULTLIB:libucrt",
            "/DEFAULTLIB:libcmt",
            "/DEFAULTLIB:libvcruntime",
            "/DEFAULTLIB:ucrt",
        ] {
            println!("cargo:rustc-cdylib-link-arg={arg}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
}
