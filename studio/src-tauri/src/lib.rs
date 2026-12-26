mod ai;
mod commands;
mod device;
mod store;

pub mod pb {
    tonic::include_proto!("lazypock.studio.v1");
}

use tauri::Manager;
use tauri::http::{Response, StatusCode, header};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            app.manage(store::Client::new(dir));
            app.manage(commands::LogWatch::default());
            Ok(())
        })
        // Images live on the server, so the webview asks for them through this
        // scheme; the bytes come over gRPC like everything else.
        .register_asynchronous_uri_scheme_protocol("lz", |ctx, request, responder| {
            let path = request.uri().path().to_owned();
            let app = ctx.app_handle().clone();
            tauri::async_runtime::spawn(async move {
                responder.respond(match commands::read_file(&app, &path).await {
                    Ok((mime, bytes)) => Response::builder()
                        .header(header::CONTENT_TYPE, mime)
                        // A name embeds a random id, so the bytes never change.
                        .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
                        .body(bytes)
                        .unwrap_or_else(|_| Response::new(Vec::new())),
                    Err(err) => Response::builder()
                        .status(StatusCode::NOT_FOUND)
                        .header(header::CONTENT_TYPE, "text/plain")
                        .body(err.into_bytes())
                        .unwrap_or_else(|_| Response::new(Vec::new())),
                });
            });
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_projects,
            commands::add_project,
            commands::remove_project,
            commands::project_device,
            commands::forget_device,
            commands::health,
            commands::overview,
            commands::sign_out,
            commands::enroll,
            commands::sign_in,
            commands::list_collections,
            commands::create_collection,
            commands::update_collection,
            commands::delete_collection,
            commands::list_records,
            commands::get_record,
            commands::create_record,
            commands::update_record,
            commands::delete_record,
            commands::list_files,
            commands::upload_file,
            commands::delete_file,
            commands::get_file_rules,
            commands::set_file_rules,
            commands::list_logs,
            commands::watch_logs,
            commands::unwatch_logs,
            commands::clear_logs,
            commands::log_retention,
            commands::set_log_retention,
            commands::realtime,
            commands::set_realtime,
            commands::cors,
            commands::set_cors,
            commands::hooks,
            commands::save_hooks,
            commands::test_hook,
            commands::storage,
            commands::save_storage,
            commands::test_storage,
            commands::get_mail_settings,
            commands::set_mail_settings,
            commands::get_oauth2,
            commands::set_oauth2,
            commands::list_system_tables,
            commands::sql_schema,
            commands::run_sql,
            commands::list_api_keys,
            commands::create_api_key,
            commands::revoke_api_key,
            commands::list_crons,
            commands::get_cron,
            commands::create_cron,
            commands::update_cron,
            commands::delete_cron,
            commands::run_cron,
            commands::preview_cron,
            commands::list_plugins,
            commands::install_plugin,
            commands::set_plugin_enabled,
            commands::delete_plugin,
            commands::get_plugin_setting,
            commands::set_plugin_setting,
            commands::set_plugin_secret,
            commands::delete_plugin_secret,
            commands::preview_backup,
            commands::export_backup,
            commands::import_backup,
            ai::ai_config,
            ai::set_ai_config,
            ai::ai_chat,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
