use std::error::Error;

fn main() -> Result<(), Box<dyn Error>> {
    // No system protoc is assumed; ship one with the build.
    let protoc = protoc_bin_vendored::protoc_bin_path()?;
    // SAFETY: build scripts are single-threaded here and nothing else reads the env.
    unsafe { std::env::set_var("PROTOC", protoc) };

    tonic_prost_build::configure()
        .build_server(true)
        .build_client(false)
        .compile_protos(&["../../proto/studio.proto"], &["../../proto"])?;

    println!("cargo:rerun-if-changed=../../proto/studio.proto");
    Ok(())
}
