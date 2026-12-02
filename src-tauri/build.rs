fn main() {
    // Свой манифест команд: без него Tauri не пустит команду `pip`
    // со страниц сайтов (удалённое происхождение), только с локальных.
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(&["pip"])),
    )
    .expect("tauri-build");
}
