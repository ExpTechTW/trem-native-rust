# trem-native-rust

TREM 各個原生桌面 app（Rust + winit + wgpu，不用 WebView）共用的底層：TREM-Lite 的 native 版與 TREM Monitor 的 native 版都建立在這上面。

程式碼最早從 [TREM-Lite](https://github.com/ExpTechTW/TREM-Lite) 的 `apps/native` 抽出來（`native/winit-wgpu` 分支，`43b2d23`），更早的歷史在那邊的 commit 裡。

## Crate

| crate | 內容 | features |
|---|---|---|
| `trem-core` | 純計算，瀏覽器也能跑：地區與警戒框、走時表、震度換算與色票、版本標籤、強度模型的執行器與各鄉鎮預估、SSE 的格式。地區資料跟著它 | `ml`（預設）：強度模型執行器<br>`rayon`：大批模型輸入分給執行緒池<br>`encode`：從 JSON 產生內嵌的 `.bin` |
| `trem-io` | 不碰 GPU 的 I/O：async 工作在哪裡跑（`exec`）、計時器、桌面的 HTTP 快取代理（http、cache、endpoints）與瀏覽器的 fetch、fixture、檔案日誌、資料目錄 | `cache`（預設）：桌面的 SQLite 快取代理<br>`testing`：計時器的虛擬時鐘 |
| `trem-gfx` | 畫面與它周圍的系統：GPU device、文字、UI 與通用元件、向量地圖（相機、圖磚、map pass 的 pipeline 與 draw 基本操作、sprite）、視窗、平台層、金檔測試工具。重新匯出 `wgpu` 與 `winit` | `dem`：地形陰影<br>`tray`、`autostart`、`notify`、`speech`：系統匣、開機啟動、通知、語音<br>`awake`：隱藏時不降速<br>`testing`：金檔工具與地圖的虛擬時鐘 |

相依方向：`trem-core` ← `trem-io` ← `trem-gfx`。不需要畫面的程式（例如 app 的後端）只依賴前兩個。

### 要改的東西在哪裡

每個檔案開頭的註解說明它的職責，這裡只列入口。

| 位置 | 內容 |
|---|---|
| `trem-core/src/ml` | 強度模型（`mod.rs`）與各鄉鎮預估（`area.rs`） |
| `trem-core/src/region.rs`、`travel_time.rs`、`bindata.rs` | 內嵌資料表與解碼。原始檔在 `trem-core/assets/data` |
| `trem-io/src/net/http` | HTTP 代理：流程在 `proxy.rs`，重試與冷卻在 `retry.rs`，新鮮度在 `freshness.rs` |
| `trem-io/src/net/cache`、`endpoints.rs` | SQLite 快取（多個讀取端、一個寫入執行緒）、選擇區域節點 |
| `trem-io/src/logging` | 日誌檔、過期清理、瀏覽器版的 console |
| `trem-gfx/src/render` | GPU device、UI 與地圖的繪製；文字引擎在 `text/`，地圖的 pipeline 在 `map_pass/` |
| `trem-gfx/src/map` | 相機、圖磚的下載與切割（`tiles/`）、地形陰影、指標操作 |
| `trem-gfx/src/ui` | 立即模式 UI：樣式、裁切、輸入、繪製、圖示 |
| `trem-gfx/src/platform` | 各系統的差異：單一實例、開機啟動、剪貼簿、系統匣、通知、語音。瀏覽器版在 `web/` |

## 規則

- **lib 不認得任何 app**：名稱、識別碼、單一實例的 port、URL、字型、顏色、圖層順序都由 app 傳入（`Paths::new`、`ProxyConfig`、`LogConfig`、`FontConfig`、`MapConfig`、`InstanceConfig`、`TrayConfig`……）。地圖只提供基本操作，圖層順序由各 app 的 `Overlay` 實作自己組。
- **給 app 測試用的東西不能用 `#[cfg(test)]`**：app 跑測試時，lib 的 `cfg(test)` 不成立。要用 `testing` feature，由 app 在 `[dev-dependencies]` 打開。
- **`env!` 在 lib 裡讀到的是 lib 自己的值**：版本、`CARGO_MANIFEST_DIR` 都是 lib 的。要用 app 的值，就由 app 傳進來（例如 User-Agent）。
- **log target**：模組路徑維持 `render::`、`map::`、`ui::`、`net::` 等。app 的 `LogConfig.own_crates` 要列出 `trem_core`、`trem_io`、`trem_gfx`，否則它們的 debug log 會消失，target 也不會縮短。一個模組拆成多個檔時，子檔用上層的 `LOG`（`module_path!()`）當 target，log 不會因拆檔而改名。
- **錯誤處理**：不可用 `unwrap`/`expect` 處理執行期資料（網路、檔案、JSON）。一個模組失敗不能拖垮其他模組。
- **註解與 log**：註解用英文，log 訊息用繁體中文。
- **檢查**：`cargo fmt` 要乾淨；`cargo clippy` 在桌面與 `--target wasm32-unknown-unknown` 都不能有警告；`cargo test` 要過。

## 在 app 裡使用

三個 crate 釘**同一個 rev**。`[dev-dependencies]` 打開 `testing` 時也要用同一個 git 來源與 rev，否則 Cargo 會把它們當成兩個不相容的 crate。

```toml
[dependencies]
trem-core = { git = "https://github.com/ExpTechTW/trem-native-rust", rev = "<commit>" }
trem-io   = { git = "https://github.com/ExpTechTW/trem-native-rust", rev = "<commit>" }
trem-gfx  = { git = "https://github.com/ExpTechTW/trem-native-rust", rev = "<commit>", features = ["tray"] }

[dev-dependencies]
trem-gfx  = { git = "https://github.com/ExpTechTW/trem-native-rust", rev = "<commit>", features = ["testing"] }
```

要同時改 lib 與 app 時，在 app 寫一份**不進版控**的 `.cargo/config.toml`，把依賴 patch 到本機的這個 repo：

```toml
[patch."https://github.com/ExpTechTW/trem-native-rust"]
trem-core = { path = "../trem-native-rust/trem-core" }
trem-io   = { path = "../trem-native-rust/trem-io" }
trem-gfx  = { path = "../trem-native-rust/trem-gfx" }
```

lib 的改動 push 之後，把 app 裡三個 crate 的 `rev` 一起升上來，關掉 patch 再建置一次，讓 `Cargo.lock` 跟著更新。不要提交 patch 狀態下的 `Cargo.lock`。

改 lib 時，兩個 app 的測試也要跑：它們的金檔（畫面、事件軌跡）才是 lib 行為的最終規格。

## 開發

CI 在 Linux、macOS、Windows 跑測試，並檢查以下各項。CI 固定用 Rust 1.96.0，版本不同時 clippy 的警告可能不一樣：

```sh
cargo fmt --all --check
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo clippy --workspace --target wasm32-unknown-unknown -- -D warnings
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps --all-features
```

第一次檢查 wasm 前先執行 `rustup target add wasm32-unknown-unknown`。Linux 另外需要：

```sh
sudo apt-get install libspeechd-dev libdbus-1-dev libfontconfig1-dev clang fonts-noto-cjk fonts-noto-core
```

### 內嵌資料

改了 `trem-core/assets/data/*.json` 就要重新產生 `.bin`，並一起提交；兩者不一致時測試會失敗：

```sh
UPDATE_GOLDEN=1 cargo test -p trem-core encoded_data
```

### 環境變數

| 變數 | 作用 |
|---|---|
| `UPDATE_GOLDEN=1` | 改寫金檔，不做比對。改寫後要看過 diff 再提交 |
| `TREM_SKIP_PICTURES=1` | 跳過畫面比對。畫面只在 macOS 上比對，CI 也會跳過 |
| `TREM_FIXTURE_DIR=<目錄>` | HTTP 層只讀這個目錄的檔案，完全不連網。檔名規則見 `trem-io/src/net/fixture.rs` |

## 授權

程式碼以 [AGPL-3.0](LICENSE) 授權。`trem-gfx/testdata/fonts` 的 Manrope 與 Noto Sans TC 只供測試使用，以 [SIL Open Font License 1.1](trem-gfx/testdata/fonts/OFL.txt) 授權。
