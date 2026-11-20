fn main() {
    println!("cargo:rerun-if-changed=tml/tml_library.cpp");
    println!("cargo:rerun-if-changed=tml/tml_library.h");
    println!("cargo:rerun-if-changed=tml/tml_compat.h");
    cc::Build::new()
        .cpp(true)
        .file("tml/tml_library.cpp")
        .include("tml")
        .flag_if_supported("-std=c++17")
        .flag_if_supported("-Wno-write-strings")
        .flag_if_supported("-Wno-unused-variable")
        .flag_if_supported("-Wno-unused-but-set-variable")
        .flag_if_supported("-Wno-misleading-indentation")
        .flag_if_supported("-Wno-maybe-uninitialized")
        .flag_if_supported("-Wno-unused-parameter")
        .flag_if_supported("-Wno-sign-compare")
        .compile("tml");
}
