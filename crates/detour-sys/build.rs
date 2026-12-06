//! Builds the vendored Detour sources and the C shim.

/** @brief Compiles Detour without FMA contraction, like the reference build. */
fn main() {
    let sources = [
        "DetourAlloc",
        "DetourAssert",
        "DetourCommon",
        "DetourNavMesh",
        "DetourNavMeshBuilder",
        "DetourNavMeshQuery",
        "DetourNode",
    ];
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .include("detour/Include")
        .file("shim.cpp")
        .flag_if_supported("-std=c++17")
        .flag_if_supported("-ffp-contract=off")
        .warnings(false);
    for s in sources {
        build.file(format!("detour/Source/{s}.cpp"));
    }
    build.compile("detour");
    println!("cargo:rerun-if-changed=shim.cpp");
    println!("cargo:rerun-if-changed=detour");
}
