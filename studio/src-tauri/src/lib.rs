mod commands;
mod device;
mod store;

pub mod pb {
    tonic::include_proto!("lazypock.studio.v1");
}

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            app.manage(store::Client::new(dir));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_projects,
            commands::add_project,
            commands::remove_project,
            commands::project_device,
            commands::forget_device,
            commands::health,
            commands::sign_out,
            commands::enroll,
            commands::sign_in,
            commands::list_collections,
            commands::create_collection,
            commands::update_collection,
            commands::list_records,
            commands::get_record,
            commands::create_record,
            commands::update_record,
            commands::delete_record,
            commands::watch_logs,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
