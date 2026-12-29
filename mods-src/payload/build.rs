// Compiles the native bridge (native\bridge.cpp and its entry stub) into the DLL.
fn main() {
    println!("cargo:rerun-if-changed=native/bridge.cpp");
    println!("cargo:rerun-if-changed=native/entry.asm");
    println!("cargo:rerun-if-changed=native/persistent_makeup.cpp");
    println!("cargo:rerun-if-changed=native/frame_close.cpp");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .flag("/utf-8")
        .flag("/EHsc")
        .define("WIN32_LEAN_AND_MEAN", None)
        .define("NOMINMAX", None)
        .define("bbc_mod_init", "toji_frame_init")
        .file("native/frame_close.cpp")
        .compile("toji_frame");
    cc::Build::new()
        .cpp(true)
        .std("c++17")
        .flag("/utf-8")
        .flag("/EHs-c-")
        .file("native/bridge.cpp")
        .file("native/persistent_makeup.cpp")
        .file("native/entry.asm")
        .compile("toji_bridge");
}
