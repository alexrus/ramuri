fn main() {
    // `generate_context!` embeds the icons (incl. the dev Dock icon, `icons/icon.icns`)
    // when the crate compiles; without this, changing only the icons keeps the old ones.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
