//! Plugin developer CLI: scaffold, sign and pack Lazypock WASM components.

use std::fs;
use std::path::{Path, PathBuf};

use clap::{Parser, Subcommand};
use ed25519_dalek::SigningKey;
use lazypock_plugins::{PluginManifest, sign_bundle};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;

#[derive(Parser)]
#[command(name = "lazypock-plugin", about = "Build and sign Lazypock plugins")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Generate an Ed25519 signing keypair.
    Keygen,
    /// Scaffold a new guest plugin crate and manifest.
    New {
        #[arg(long)]
        id: String,
        #[arg(long)]
        name: String,
        #[arg(long, default_value = ".")]
        out: PathBuf,
    },
    /// Sign a manifest + wasm pair into a raw 64-byte signature file.
    Sign {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        wasm: PathBuf,
        #[arg(long, env = "LAZYPOCK_PLUGIN_SIGNING_KEY")]
        key: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
    /// Sign and pack into one JSON bundle for the Studio installer.
    Pack {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        wasm: PathBuf,
        #[arg(long, env = "LAZYPOCK_PLUGIN_SIGNING_KEY")]
        key: String,
        #[arg(long)]
        out: Option<PathBuf>,
    },
}

fn main() {
    if let Err(error) = run() {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    match Cli::parse().command {
        Command::Keygen => {
            let mut seed = [0u8; 32];
            getrandom::fill(&mut seed).map_err(|e| format!("os random: {e}"))?;
            let key = SigningKey::from_bytes(&seed);
            println!(
                "LAZYPOCK_PLUGIN_SIGNING_KEY={}",
                STANDARD.encode(key.to_bytes())
            );
            println!(
                "LAZYPOCK_PLUGIN_KEYS={}",
                STANDARD.encode(key.verifying_key().to_bytes())
            );
        }
        Command::New { id, name, out } => scaffold(&out, &id, &name)?,
        Command::Sign {
            manifest,
            wasm,
            key,
            out,
        } => {
            let (_, _, signature) = signed(&manifest, &wasm, &key)?;
            let out = out.unwrap_or_else(|| wasm.with_extension("sig"));
            fs::write(&out, &signature).map_err(|e| format!("{}: {e}", out.display()))?;
            println!("wrote {}", out.display());
            println!("signature={}", STANDARD.encode(&signature));
        }
        Command::Pack {
            manifest,
            wasm,
            key,
            out,
        } => {
            let (manifest_text, wasm_bytes, signature) = signed(&manifest, &wasm, &key)?;
            let bundle = serde_json::json!({
                "manifest": manifest_text,
                "wasm": STANDARD.encode(&wasm_bytes),
                "signature": STANDARD.encode(&signature),
            });
            let out = out.unwrap_or_else(|| wasm.with_extension("bundle.json"));
            fs::write(&out, serde_json::to_vec_pretty(&bundle).unwrap())
                .map_err(|e| format!("{}: {e}", out.display()))?;
            println!("wrote {}", out.display());
        }
    }
    Ok(())
}

fn signing_key(text: &str) -> Result<SigningKey, String> {
    let raw = STANDARD
        .decode(text.trim())
        .map_err(|e| format!("signing key is not base64: {e}"))?;
    let seed: [u8; 32] = raw
        .try_into()
        .map_err(|_| "signing key must be 32 bytes".to_owned())?;
    Ok(SigningKey::from_bytes(&seed))
}

fn signed(manifest: &Path, wasm: &Path, key: &str) -> Result<(String, Vec<u8>, Vec<u8>), String> {
    let manifest_bytes = fs::read(manifest).map_err(|e| format!("{}: {e}", manifest.display()))?;
    let text = String::from_utf8(manifest_bytes.clone())
        .map_err(|_| "manifest must be UTF-8".to_owned())?;
    PluginManifest::parse(&text).map_err(|e| e.to_string())?;
    let wasm_bytes = fs::read(wasm).map_err(|e| format!("{}: {e}", wasm.display()))?;
    if wasm_bytes.is_empty() {
        return Err("wasm file is empty".into());
    }
    let signature = sign_bundle(&signing_key(key)?, &manifest_bytes, &wasm_bytes);
    Ok((text, wasm_bytes, signature))
}

fn scaffold(out: &Path, id: &str, name: &str) -> Result<(), String> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        return Err("id must be lowercase letters, digits, '-' or '_'".into());
    }
    fs::create_dir_all(out.join("src"))
        .and_then(|_| fs::create_dir_all(out.join("wit")))
        .map_err(|e| format!("{}: {e}", out.display()))?;
    let manifest = format!(
        "id = \"{id}\"\nname = \"{name}\"\nversion = \"0.1.0\"\napi = 1\nentry = \"plugin.wasm\"\n\n[permissions]\n# network = [\"api.example.com\"]\n# kv = true\n# settings = true\n# secrets = true\n\n# [[hooks]]\n# event = \"record.create\"\n# collection = \"posts\"\n\n# [[crons]]\n# name = \"heartbeat\"\n# schedule = \"0 * * * *\"\n"
    );
    fs::write(out.join("manifest.toml"), manifest).map_err(|e| e.to_string())?;
    fs::write(
        out.join("wit/plugin.wit"),
        include_str!("../../wit/plugin.wit"),
    )
    .map_err(|e| e.to_string())?;
    let guest = include_str!("../../tests/fixtures/guest/src/lib.rs")
        .replace("path: \"../../../wit\"", "path: \"wit\"");
    fs::write(out.join("src/lib.rs"), guest).map_err(|e| e.to_string())?;
    let cargo = format!(
        "[package]\nname = \"plugin-{id}\"\nversion = \"0.1.0\"\nedition = \"2024\"\npublish = false\n\n[lib]\ncrate-type = [\"cdylib\"]\n\n[dependencies]\nwit-bindgen = {{ version = \"0.57.1\", default-features = false, features = [\"macros\", \"realloc\", \"bitflags\"] }}\n\n[profile.release]\nopt-level = \"s\"\nstrip = true\n\n[workspace]\n"
    );
    fs::write(out.join("Cargo.toml"), cargo).map_err(|e| e.to_string())?;
    let readme = "# Guest plugin\n\n```sh\nrustup target add wasm32-wasip2\ncargo build --release --target wasm32-wasip2\ncp target/wasm32-wasip2/release/plugin___ID__.wasm plugin.wasm\nlazypock-plugin pack --manifest manifest.toml --wasm plugin.wasm\n```\n\nThe manifest starts deny-by-default. Add only the routes, hooks, crons and permissions the plugin needs.\n"
        .replace("__ID__", &id.replace('-', "_"));
    fs::write(out.join("README.md"), readme).map_err(|e| e.to_string())?;
    println!("created plugin at {}", out.display());
    Ok(())
}
