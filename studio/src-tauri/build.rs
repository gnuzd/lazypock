fn main() {
    tauri_build::build();

    // No system protoc is assumed; ship one with the build.
    let protoc = protoc_bin_vendored::protoc_bin_path().expect("vendored protoc");
    // SAFETY: build scripts are single-threaded here and nothing else reads the env.
    unsafe { std::env::set_var("PROTOC", protoc) };

    tonic_prost_build::configure()
        .build_server(false)
        .build_client(true)
        .compile_protos(&["../../proto/studio.proto"], &["../../proto"])
        .expect("compile studio.proto");

    println!("cargo:rerun-if-changed=../../proto/studio.proto");
}
