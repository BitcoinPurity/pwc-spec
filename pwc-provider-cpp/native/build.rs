//! Names the shared library so that programs find it next to them or through their run path.

fn main() {
    match std::env::var("CARGO_CFG_TARGET_OS").as_deref() {
        Ok("linux") => println!("cargo:rustc-cdylib-link-arg=-Wl,-soname,libpwc_provider_c.so"),
        Ok("macos") => println!("cargo:rustc-cdylib-link-arg=-Wl,-install_name,@rpath/libpwc_provider_c.dylib"),
        _ => {}
    }
}
