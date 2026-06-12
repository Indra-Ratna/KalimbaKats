use actix_web::{App, HttpServer};
use kalimba_kats_backend::api;

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    tracing_subscriber::fmt::init();

    let bind_address =
        std::env::var("BIND_ADDRESS").unwrap_or_else(|_| "127.0.0.1:8080".to_string());

    tracing::info!("starting kalimba backend on {bind_address}");

    HttpServer::new(|| {
        App::new()
            .app_data(actix_web::web::PayloadConfig::new(
                api::MAX_UPLOAD_BYTES + 1024,
            ))
            .configure(api::configure_routes)
    })
    .bind(bind_address)?
    .run()
    .await
}
