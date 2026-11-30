use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::{Html, IntoResponse, Json},
    routing::{delete, get},
    Router,
};
use rust_embed::RustEmbed;
use serde::{Deserialize, Serialize};
use sqlx::{sqlite::SqlitePoolOptions, FromRow, SqlitePool};
use std::{env, net::SocketAddr};

#[derive(RustEmbed)]
#[folder = "static/"]
struct Assets;

#[derive(Clone)]
struct AppState {
    db: SqlitePool,
    pin_kasir: String,
    sheets_webhook: Option<String>,
    http_client: reqwest::Client,
}

#[derive(Serialize, FromRow)]
struct MenuItem {
    id: i64,
    nama: String,
    kategori: String,
    harga: i64,
    hpp: i64,
}

#[derive(Deserialize)]
struct CreateMenuRequest {
    nama: String,
    kategori: String,
    harga: i64,
    hpp: i64,
}

#[derive(Deserialize, Serialize, Clone)]
struct OrderItem {
    menu_id: i64,
    nama: String,
    varian: String,
    qty: i64,
    harga: i64,
    hpp: i64,
}

#[derive(Deserialize)]
struct CreateOrderRequest {
    items: Vec<OrderItem>,
    total: i64,
    total_hpp: i64,
    bayar: i64,
    kembalian: i64,
    metode_bayar: String,
}

#[derive(Serialize)]
struct OrderResponse {
    id: i64,
    status: String,
}

#[derive(Serialize, FromRow)]
struct TransaksiItem {
    id: i64,
    waktu: String,
    detail_json: String,
    total: i64,
    total_hpp: i64,
    bayar: i64,
    kembalian: i64,
    metode_bayar: String,
}

#[derive(Serialize)]
struct SheetsPayload {
    waktu: String,
    detail: String,
    total: i64,
    bayar: i64,
    kembalian: i64,
    metode_bayar: String,
    total_hpp: i64,
}

#[derive(Serialize)]
struct SyncMenuPayload {
    action: String,
    menus: Vec<MenuItem>,
}

#[tokio::main]
async fn main() {
    let port: u16 = env::var("PORT")
        .unwrap_or_else(|_| "3000".to_string())
        .parse()
        .expect("PORT harus berupa angka");
    let db_path = env::var("DB_PATH").unwrap_or_else(|_| "kasir.db".to_string());
    let pin_kasir = env::var("PIN_KASIR").unwrap_or_else(|_| "123456".to_string());
    let sheets_webhook = env::var("SHEETS_URL").ok().filter(|s| !s.is_empty());

    if sheets_webhook.is_some() {
        println!("Auto-sync Google Sheets: AKTIF");
    } else {
        println!("Auto-sync Google Sheets: NONAKTIF (set env SHEETS_URL untuk mengaktifkan)");
    }

    let db_url = format!("sqlite:{}?mode=rwc", db_path);
    let pool = SqlitePoolOptions::new()
        .max_connections(5)
        .connect(&db_url)
        .await
        .expect("Gagal koneksi ke SQLite");

    sqlx::query(
        r#"
        CREATE TABLE IF NOT EXISTS menu (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            nama TEXT NOT NULL,
            kategori TEXT NOT NULL,
            harga INTEGER NOT NULL,
            hpp INTEGER NOT NULL DEFAULT 0
        );
        CREATE TABLE IF NOT EXISTS transaksi (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            waktu DATETIME DEFAULT (datetime('now', 'localtime')),
            detail_json TEXT NOT NULL,
            total INTEGER NOT NULL,
            total_hpp INTEGER NOT NULL DEFAULT 0,
            bayar INTEGER NOT NULL,
            kembalian INTEGER NOT NULL,
            metode_bayar TEXT NOT NULL
        );
        "#,
    )
    .execute(&pool)
    .await
    .expect("Gagal migrasi tabel");

    let count: (i64,) = sqlx::query_as("SELECT COUNT(*) FROM menu")
        .fetch_one(&pool)
        .await
        .unwrap();

    if count.0 == 0 {
        let initial_menus = vec![
            ("Kopi Susu Gula Aren", "Kopi Susu", 18000, 7500),
            ("Kopi Sanger", "Kopi Susu", 16000, 6500),
            ("Manual Brew V60", "Manual Brew", 22000, 8000),
            ("Vietnam Drip", "Manual Brew", 17000, 6000),
            ("Americano", "Espresso Base", 15000, 5000),
            ("Caffe Latte", "Espresso Base", 20000, 7500),
            ("Matcha Latte", "Non-Kopi", 20000, 8500),
            ("Donat Kentang Gula", "Snack", 8000, 3500),
        ];

        for (nama, kategori, harga, hpp) in initial_menus {
            sqlx::query("INSERT INTO menu (nama, kategori, harga, hpp) VALUES (?, ?, ?, ?)")
                .bind(nama)
                .bind(kategori)
                .bind(harga)
                .bind(hpp)
                .execute(&pool)
                .await
                .unwrap();
        }
    }

    let state = AppState {
        db: pool,
        pin_kasir,
        sheets_webhook,
        http_client: reqwest::Client::new(),
    };

    let app = Router::new()
        .route("/", get(serve_index))
        .route("/api/menu", get(get_menu).post(create_menu))
        .route("/api/menu/:id", delete(delete_menu))
        .route("/api/transaksi", get(get_transaksi).post(create_transaksi))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("Server Kasir Jogan berjalan di http://localhost:{}", port);

    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn serve_index() -> impl IntoResponse {
    match Assets::get("index.html") {
        Some(content) => Html(String::from_utf8_lossy(&content.data).into_owned()).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

fn cek_pin(headers: &HeaderMap, expected_pin: &str) -> bool {
    headers
        .get("X-Pin-Kasir")
        .and_then(|v| v.to_str().ok())
        .map(|pin| pin == expected_pin)
        .unwrap_or(false)
}

fn trigger_sync_menu(state: &AppState) {
    if let Some(webhook_url) = state.sheets_webhook.clone() {
        let client = state.http_client.clone();
        let db = state.db.clone();

        tokio::spawn(async move {
            if let Ok(menus) = sqlx::query_as::<_, MenuItem>(
                "SELECT id, nama, kategori, harga, hpp FROM menu ORDER BY kategori, nama",
            )
            .fetch_all(&db)
            .await
            {
                let payload = SyncMenuPayload {
                    action: "sync_menu".to_string(),
                    menus,
                };

                match client.post(&webhook_url).json(&payload).send().await {
                    Ok(resp) => println!("Sync Menu ke Sheets selesai: {}", resp.status()),
                    Err(e) => eprintln!("Gagal sync Menu ke Sheets: {}", e),
                }
            }
        });
    }
}

async fn get_menu(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<MenuItem>>, StatusCode> {
    if !cek_pin(&headers, &state.pin_kasir) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let items = sqlx::query_as::<_, MenuItem>(
        "SELECT id, nama, kategori, harga, hpp FROM menu ORDER BY kategori, nama",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(items))
}

async fn create_menu(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateMenuRequest>,
) -> Result<StatusCode, StatusCode> {
    if !cek_pin(&headers, &state.pin_kasir) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    sqlx::query("INSERT INTO menu (nama, kategori, harga, hpp) VALUES (?, ?, ?, ?)")
        .bind(payload.nama)
        .bind(payload.kategori)
        .bind(payload.harga)
        .bind(payload.hpp)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    trigger_sync_menu(&state);

    Ok(StatusCode::CREATED)
}

async fn delete_menu(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<StatusCode, StatusCode> {
    if !cek_pin(&headers, &state.pin_kasir) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    sqlx::query("DELETE FROM menu WHERE id = ?")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    trigger_sync_menu(&state);

    Ok(StatusCode::NO_CONTENT)
}

async fn get_transaksi(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<TransaksiItem>>, StatusCode> {
    if !cek_pin(&headers, &state.pin_kasir) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let rows = sqlx::query_as::<_, TransaksiItem>(
        "SELECT id, waktu, detail_json, total, total_hpp, bayar, kembalian, metode_bayar FROM transaksi ORDER BY id DESC LIMIT 200",
    )
    .fetch_all(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    Ok(Json(rows))
}

async fn create_transaksi(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(payload): Json<CreateOrderRequest>,
) -> Result<Json<OrderResponse>, StatusCode> {
    if !cek_pin(&headers, &state.pin_kasir) {
        return Err(StatusCode::UNAUTHORIZED);
    }

    let detail_json =
        serde_json::to_string(&payload.items).map_err(|_| StatusCode::BAD_REQUEST)?;

    let res = sqlx::query(
        "INSERT INTO transaksi (detail_json, total, total_hpp, bayar, kembalian, metode_bayar) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(&detail_json)
    .bind(payload.total)
    .bind(payload.total_hpp)
    .bind(payload.bayar)
    .bind(payload.kembalian)
    .bind(&payload.metode_bayar)
    .execute(&state.db)
    .await
    .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let inserted_id = res.last_insert_rowid();

    // Kirim ke Google Sheets di background jika SHEETS_URL diatur
    if let Some(webhook_url) = state.sheets_webhook.clone() {
        let client = state.http_client.clone();
        let db = state.db.clone();
        let ringkas = payload
            .items
            .iter()
            .map(|i| format!("{} ({}) x{}", i.nama, i.varian, i.qty))
            .collect::<Vec<_>>()
            .join("; ");

        let sheets_data = SheetsPayload {
            waktu: String::new(),
            detail: ringkas,
            total: payload.total,
            bayar: payload.bayar,
            kembalian: payload.kembalian,
            metode_bayar: payload.metode_bayar,
            total_hpp: payload.total_hpp,
        };

        tokio::spawn(async move {
            let waktu_db: (String,) = sqlx::query_as("SELECT waktu FROM transaksi WHERE id = ?")
                .bind(inserted_id)
                .fetch_one(&db)
                .await
                .unwrap_or_else(|_| ("-".to_string(),));

            let mut body = sheets_data;
            body.waktu = waktu_db.0;

            match client.post(&webhook_url).json(&body).send().await {
                Ok(resp) => println!("Sync Sheets #{} selesai: {}", inserted_id, resp.status()),
                Err(e) => eprintln!("Gagal sync Sheets #{}: {}", inserted_id, e),
            }
        });
    }

    Ok(Json(OrderResponse {
        id: inserted_id,
        status: "sukses".to_string(),
    }))
}
