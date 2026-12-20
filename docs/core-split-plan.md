# aoww-core 拆分規劃

> **進度（2026-12-07）**：
> - **階段 3a（`World` 狀態搬遷與 `impl World` 歸零）已完成（PR #134，`696bce4f`）**：
>   - `crates/core` 剩餘的 `impl World` 方法已全數轉為自由函式，`IMPL_WORLD_METHOD_LIMIT` 已降為 **`0`**（原 3,335 → 795 → 449 → **0**）。
>   - `World` 本體、28 個子狀態結構與其 `Saveable` 實作已搬入 `crates/world`（`aoww-world`），`crates/core` 透過 `pub use` 重新匯出維持路徑相容。
>   - `RAW_COUNTRY_PARAM_LIMIT` 已降為 **`0`**（ID 型別阻礙已清除）。
> - **階段 3b（六大領域模擬兄弟 crate 切出）已完成**：
>   - `aoww-sim-intel`、`aoww-sim-economy`、`aoww-sim-politics`、`aoww-sim-naval-air`、`aoww-sim-land` 與 `aoww-sim-ai` 皆已切出至 `crates/sim-*`，`crates/core/src/sim/` 透過對應 `*Host` trait 與拆細後的 `*_wrappers/` 薄包裝維持舊路徑相容；`aoww-data`、`aoww-rules`、`aoww-operatives`、`aoww-world`、`aoww-sim-*` 與 `aoww-core` 入口（`sim.rs`、`save_state/sections.rs`、`world/start.rs`）之大型檔案亦已完成拆分整理（`c3eac3b7`）。
> - **後續重心**：補齊工具鏈覆蓋、清零 `unwrap_used`（`aoww_core` 與 `aoww`）並持續壓低 `indexing_slicing`／`cast_*` 與統一指令原子性契約。
>
> **歷史進度（2026-11-22）**：
> - 階段 1 已徹底收尾（commit `23d2000b`）：`query`、`view`、`map_colors` 已搬到下游 crate `aoww-query`，且已移除 `crates/core/src/lib.rs` 的 `#[path = "../../query/src"]` 測試掛載與 `check_architecture.py` 的 `TEST_SOURCE_MOUNTS` 例外（`TEST_SOURCE_MOUNTS = set()`），詳見[階段 1](#階段-1view-與-query-成為-core-的下游-crate約-14-萬行)。
> - 階段 2 已完成往 `aoww-data` 的無風險抽離（12 個無 `World` 頂層模組，約 3,600 行，見[階段 2](#階段-2資料載入-crate約-14-萬行可選)）。
> - 階段 0 棘輪已進一步收緊：`CORE_WILDCARD_IMPORT_LIMIT = 0`（已全數歸零）、`RAW_COUNTRY_PARAM_LIMIT = 129`、`IMPL_WORLD_METHOD_LIMIT = 795`、`sim → query/view = 0`；全 workspace（含 `aoww-core`、`aoww-data`、`aoww-query`、`aoww` 與 14 個 leaf crates）皆已達 Clippy 0 警告。最新 Windows 基準見[現況數字](#現況數字)。

目的：評估把 `aoww-core` 拆成較小的 crate 能不能明顯縮短編譯時間，找出可拆的群組、阻礙與合理的順序。本文件只含分析與計畫；**不搬任何程式**，因為 ID 型別（`CountryId` 等）正在大範圍改寫 core 欄位，現在搬模組會造成大量衝突。實作排在 ID 型別工作完成之後。

量測與統計都是 2026-11-20 在 Linux 雲端容器（4 CPU、rustc 1.100.0、`--profile iterate`）、commit 4613c01 上做的。絕對秒數不能直接換算成 Windows 24 jobs 的數字，請把它們當相對比例。數字的重現方式見[附錄](#附錄分析方法)。

## 結論

1. **能拆的部分大多已經拆完了。** 15 個 leaf crate 已經在外面（data 26.8k 行、navy 10.5k 行、air-service 3.4k 行……）。`aoww-core` 目前還剩約 **29.8 萬行**，其中正式程式 17.8 萬行、測試 12.1 萬行；其中 **約 15.8 萬行（89%）綁在 `World` 上**（`sim/` 12.9 萬、`script/` 1.5 萬、`query/` 1.1 萬、`view/` 0.3 萬）。其餘約 1.9 萬行是頂層資料載入與規則模組（其中完全不碰 `World` 的約 1.4 萬行），沒有被 `World` 綁住的 sim 檔案總共只有 4.6k 行。
2. **「串成一條鏈」的拆法幾乎不會縮短冷建置。** core 的 110 秒裡，前端（型別檢查、借用檢查、metadata、單態化收集）約 50 秒，而且是單執行緒；LLVM 後端約 58 秒，但在 24 個 jobs 的機器上會被攤平。把 core 切成 A→B→C 三個 crate，前端時間加總不變，Cargo 的 pipelining 只能讓下游在上游 metadata 完成後提早開始，與上游後端重疊。**要真的縮短牆鐘時間，必須讓各 crate 變成互不依賴的兄弟 crate，才能平行跑前端。**
3. **兄弟式拆分的最大阻礙是 `World`。** Rust 的 inherent `impl World` 必須與 `World` 同一個 crate；目前有 **3335 個方法**散在 `impl World` 區塊裡（其中 1684 個是 `pub(crate)`/`pub(super)`，634 個是模組私有），各領域之間互相呼叫密度很高（見下節矩陣），而且 `script` 與 `sim` 互相依賴（循環）。這不是搬檔案，是把「World 方法」改成「領域 trait／純函式＋狀態切片」的重寫。
4. **估算**（假設前端時間與程式行數成正比，約 0.28 秒／千行，誤差很大）：
   - 階段 1–2（把 `view`/`query`、頂層資料模組切出去）：冷建置牆鐘約 **0–5%**，但修改 `query` 或資料載入程式時不必重建 core；測試執行檔可以和 core 測試平行建置。
   - 階段 3（`World` 狀態 crate＋領域兄弟 crate）：前端關鍵路徑約 50 秒 → **約 30 秒**，冷建置約 **15–30%**、核心測試執行檔約 **25–40%** 的牆鐘縮短。增量重建（現在 lib 約 9 秒、測試約 19 秒）預期只有 **幾秒** 的改善，改 state crate 時反而會重建全部兄弟。
   - 這是多個批次的大工程。**建議先做階段 0（零風險、可量測）與階段 1，階段 3 只有在 CI 冷建置時間確實是瓶頸時才投入。**
5. **不拆結構也能先拿到的收益**（見[不拆也能做的事](#不拆也能做的事)）：core 用 opt-level 0 做測試建置，在本機量到 lib 110 秒 → 56 秒（4 CPU），但測試跑得比較慢；先量測再決定。

## 現況數字

### 最新 Windows 基準（2026-11-22，commit `e9ff77fa`）

由 `python scripts/aoww.py baseline --profile iterate --repeat 1 --time-passes` 實測（Windows 11、24 CPU、rustc 1.100.0、jobs default）：

| 項目 | 之前 (`23d2000b`) | 現在 (`e9ff77fa`) | 變化 |
|---|---:|---:|---|
| 冷建置 `aoww-core` lib（含相依） | 183.3s | **162.4s**（`aoww-core` 143.0s） | -11.4% |
| 只 touch `sim.rs` 後重建 core lib | 8.1s | **7.0s** | -13.6% |
| 改 `sim.rs` 一個函式後重建 core lib | 9.7s | **9.2s** | -5.2% |
| 只 touch `sim.rs` 後 `cargo check` core lib | 45.3s | **39.6s** | -12.6% |
| 改 `sim.rs` 一個函式後 `cargo check` core lib | 4.5s | **4.4s** | -2.2% |
| 冷建置 core 測試執行檔（相依已建） | 219.5s | **211.0s**（`aoww-core` 203.5s） | -3.9% |
| 改 `sim.rs` 後重建 core 測試執行檔 | 23.3s | **23.0s** | -1.3% |
| core `--lib` 全部測試（`original-data`） | 未量測 | **436.3s** | 首次完整測得 |

`rustc -Z time-passes` 對 `aoww-core` lib（total **141.0s**，原 143.9s）：`type_check_crate` 14.7s、`MIR_borrow_checking` 18.5s、`monomorphization_collector_graph_walk` 19.8s、`generate_crate_metadata` 23.8s、`codegen_to_LLVM_IR` 13.4s、`LLVM_passes` 77.4s。

### 2026-11-20 Linux 容器基準（歷史對照）

來自 2026-11-20 當日的 `aoww baseline` 與本次重現（冷建置 `aoww-core` lib 2 分 24 秒，4 jobs，與當日基準 143 秒一致；該基準的原始記錄已從 `performance-baseline.md` 移除，只剩這裡的數字，且是 Linux 容器上的相對比例）：

| 項目 | 秒 |
|---|---|
| 冷建置 core lib（含所有相依） | 143 |
| 其中 `aoww-core` 本身 | 110–115 |
| 冷建置 core 測試執行檔 | 215（core 單元 204） |
| 改 `sim.rs` 後重建 lib／測試執行檔 | 8.9／19.3 |

`rustc -Z time-passes` 對 `aoww-core` lib（`RUSTC_BOOTSTRAP=1`，iterate，opt-level 1）：

| 階段 | 秒 | 性質 |
|---|---|---|
| type_check_crate | 12.4 | 前端，序列 |
| MIR_borrow_checking | 14.4 | 前端（可部分平行，目前為單執行緒） |
| monomorphization_collector_graph_walk | 14.8 | 前端／單態化 |
| generate_crate_metadata | 17.7 | 前端；下游 crate 要等它 |
| codegen_to_LLVM_IR | 10.3 | 後端，序列 |
| LLVM_passes | 58.1 | 後端，256 個 codegen unit 可平行 |
| **total** | **110.4** | |

同一個 crate 用 `-C opt-level=0`：total 55.7 秒（前端幾乎不變：type_check 11.5、borrowck 13.9、metadata 15.1；LLVM_passes 58.1 → 9.2）。所以前端地板約 **50 秒**；24 jobs 時後端大致只剩十幾秒，前端占了冷建置 core 的一大半。`cargo check` 冷建置含相依約 42 秒，增量約 5 秒。

測試也是同一個 crate 的一部分：core 目前有 12.1 萬行測試（占 41%），所以測試執行檔（204 秒）比 lib（110 秒）慢將近一倍；有 420 個檔案使用 `testkit` 建立世界。

## 模組相依關係

### 已經在外面的 leaf crate

`types`、`rules`、`air-combat`（零相依）→ `save`、`script`（語言與 parser）、`data`（26.8k）→ `logistics`、`economy`、`intel`、`diplomacy`、`country`、`tactics`、`navy`（10.5k）、`operatives`、`air-service`。core 以 `pub use` 重新匯出它們（見 `lib.rs`）。這些 crate 的特徵是**狀態不需要 `World`**；凡是需要 `World` 的領域規則仍留在 core。

### core 內部的分佈（正式程式行數／測試行數）

| 區域 | 正式 | 測試 | 備註 |
|---|---:|---:|---|
| `sim/naval` | 19.4k | 19.6k | 與 `sim/air` 互相呼叫（航艦、艦載機） |
| `sim/economy` | 17.3k | 6.8k | 大量用 `testkit`、`equipment` |
| `sim/world` | 16.8k | 7.8k | `World` 定義、初始化、每小時／每日排程、命令處理 |
| `sim/air` | 15.9k | 13.5k | |
| `sim/land` | 15.1k | 12.2k | 用 `units_data`、`naval_ship_runtime`（艦艇資料） |
| `sim/politics` | 14.9k | 11.0k | 用 `script`、`targeted_decision_*` |
| `sim/` 根目錄檔案 | 14.2k | 21.1k | `sim.rs` 與約 35 個 `impl World` 檔案 |
| `sim/intel` | 8.1k | 8.2k | |
| `script/` | 13.4k | 5.8k | 與 `sim` 循環（36 個檔案含 `impl World`） |
| `query/`＋`view/` | 13.9k | 1.8k | 唯讀，下游性質最明顯 |
| 頂層資料／規則檔 | 19.8k | 7.0k | `game_data`、`dlc*`、`tech`、`map`、`mio`、`events`… |
| `sim/ai`＋`combat`＋`commands`＋`country_ai` | 7.0k | 1.7k | |

### 領域之間的耦合（粗略矩陣）

做法：收集每個領域獨有（只在一個領域定義）的 9 字元以上函式／型別名稱，統計其他領域的檔案提到它們的次數。列＝使用者，欄＝被使用者（`world` 欄是 `World` 本身的輔助型別與方法）：

```
             naval  air  land  politics  economy  intel  world  script  query  view
naval            0  189   195        92       83     29    384       9     62    56
air            273    0   223       119      139     48    635       8    109   177
land            41   73     0       190      158      3    529      26    209   385
politics        31   35   103         0       85      6    243     144    151    73
economy         84  139   292       125        0      8    415      65    173   944*
intel           75   57   105        65       34      0    135      45     43   130
world          162  135   303       392      233    125      0      96    243   158
script          30   19   106       245       63     69    253       0    148    56
query          149  123   312       159      161    142    306      27      0   778
```

（`*` economy→view 的 944 次主要是名稱撞到通用字，視為噪音；數字只用來看趨勢，不是精確計數。）

觀察：

- 沒有任何一個領域是「乾淨的葉子」。`naval↔air`（189／273）、`land→naval/air/politics/economy`、`economy→land`（292）都雙向使用。
- 所有領域都重度依賴 `world` 欄，也就是 `World` 的欄位與共用輔助型別；`world` 領域（排程與命令）又依賴所有領域。這正是「樞紐」結構。
- `query`／`view` 對 sim 單向使用（讀取）；sim 對它們的**正式程式**依賴只有：`view::naval_invasion`、`view::paradrop` 的錯誤／路線型別、`view::TargetedRow`、`view::army::LeaderHealthView`、`query::operative_events::player_operative_event`（1 處）、`query::event_from_state`（3 處）。其餘（約 15 處）都是測試。
- `script` 與 `sim` 循環：`script` 內 36 個檔案是 `impl World`，並且在 `sim` 內被呼叫 53 次以上（效果執行、事件派發）；`script` 還用 `world as *const World as usize` 當 thread-local 識別（`script.rs` 166、294、317 行）。

### 與 World 完全無關的部分

- 頂層（不含 `sim`／`script`／`query`／`view`）約 1.4 萬行不碰 `World`，但其中許多仍會引用 `crate::sim::{res, NONE, …}` 或 `crate::save`，因此需要先把那些共用常數／型別往下游移到 `aoww-types`／`aoww-save`。完全沒有 `sim`／`World` 依賴的檔案目前只有 3.8k 行（`data_mount_cache`、`raids`、`data_mount_fingerprint`、`history_oob*`、`unit_medals`、`strategic_regions`、`ideas_data`…）。
- `sim/` 內不含 `World` 字樣的檔案只有 18 個、4.6k 行（`combat/side.rs` 1179、`world/start.rs` 820、`hot_profile.rs` 563 …），其中 4.3k 行用 `use super::*` 取 `sim` 的名稱。

## 阻礙清單

1. **`impl World` 的孤兒規則。** 領域程式拆到別的 crate 後，不能再寫 `impl World { fn … }`。選項：(a) 每個領域一個擴充 trait（`trait NavalWorld { … }` ＋ `impl NavalWorld for World`；呼叫語法 `world.method()` 不變，但每個方法要在 trait 中重複簽名，且必須 `use` 該 trait）；(b) 改成「領域狀態＋唯讀 context」的純函式（leaf crate 已經用這個模式：`aoww-navy`、`aoww-logistics`），需要把這些方法借用的 `World` 欄位拆成 context 參數，3335 個方法逐個評估。
2. **可見性。** 3257 處 `pub(crate)`、1718 處 `pub(super)`、634 個私有 `impl World` 方法；`World` 本身有 `pub(crate)` 欄位（`state_owner`、`state_grid`）。跨 crate 後都要升成 `pub` 或改成存取器，並且要重新定義「哪些是對外 API」。`CLAUDE.md` 的不變量（`state_owner`／`state_holder`）會因此需要用型別而不是可見性來保護。
3. **484 個 `use super::*`／`use crate::sim::*` 萬用匯入**（其中 384 個在 `sim/`）。萬用匯入把整個 `sim` 命名空間當成一個大型別庫，拆 crate 前要先把它們改成顯式匯入，否則無法知道真實相依。
4. **`script` ↔ `sim` 循環。** 需要在下層放 `ScriptHost`／`EffectContext` 之類的 trait，由 core 實作；或把 `script` 的 `impl World` 整批併入頂層膠水 crate。
5. **`World` 初始化與 `testkit`。** `world_initialization`／`start`／`save_state`（約 2.4k 行）會建立所有領域狀態；領域 crate 的測試要能建一個最小 `World`，所以必須把「建構」與「測試用合成世界」放在狀態 crate 之下，否則領域 crate 的 12 萬行測試只能留在最上層，測試建置時間沒有改善。目前 420 個檔案用 `testkit`。
6. **測試和私有存取。** 單元測試放在 `*_tests.rs` 並直接呼叫私有函式（`pub(super)`）；跨 crate 後只能用公開介面，部分測試要改寫或留在原 crate。
7. **效能與位元組一致性。** 跨 crate 後 `iterate` profile（`lto = "off"`）失去跨 crate 內聯；`release`（thin LTO、CGU=1）可恢復多數，但每小時的熱迴圈（land combat、supply）需要用 `aoww bench` 與 5 天動態／12 天 chaos 校驗碼確認**結果位元組一致**、速度不退步（`CLAUDE.md` 的效能不變量）。熱路徑函式需要 `#[inline]` 或搬進同一個 crate。
8. **泛型與單態化。** `aoww-rules` 已證明：泛型規則在消費者端單態化，拆 crate 只對局部測試有益，不保證縮短整體編譯（`docs/architecture.md`）。拆出的 crate 若內含大量泛型，收益會被抵銷。
9. **存檔格式不變。** `state_all` 欄位順序就是格式；狀態 crate 必須維持 `Saveable` 讀寫順序，並保留 round-trip 與「存檔後繼續＝不存檔繼續」測試。
10. **與 ID 型別工作的衝突。** 在 ID 型別轉換期間搬模組會讓兩條線每個檔案都衝突；第一個實作階段必須等 `CountryId` 等欄位轉換合併後再開始。

## 分階段計畫

每一階段都應該是**純搬移或機械改寫**，結果位元組一致，並以同一台機器上的 `python scripts/aoww.py baseline` 前後對照（見 `performance-baseline.md`；小於 5% 的改善視為雜訊）。

### 階段 0：準備（零風險，可在 ID 型別工作期間做只讀部分）

- 擴充 `aoww baseline`：加入 `-Z time-passes`（`RUSTC_BOOTSTRAP=1`）的前端／後端拆分與 `cargo check` 增量時間，讓之後每階段都有前端關鍵路徑的數字（這是決定拆分值不值得的主要指標）。
- 用 `cargo --timings` 或 `-Z self-profile` 取得每個模組的實際編譯成本，替換本文用行數推估的前端時間。這一步決定階段 3 的邊界，應該比猜行數準。
- 把 `use super::*` 逐步改成顯式匯入（可在 ID 型別工作後做，機械式、不改行為）。
- 寫 `check_architecture.py` 規則：禁止新增 `sim → query/view` 的正式程式依賴，禁止新增 `script → sim` 以外的往回依賴。

### 階段 1：`view` 與 `query` 成為 core 的下游 crate（約 1.4 萬行）

**已完成（2026-11-22）。** 實際做法與原計畫的差異：

- `view` 沒有往下放，而是和 `query`、`map_colors` 一起搬進 `aoww-query`（約 1.57 萬行）。`sim` 的正式程式碼已不再引用 `view`；唯一的正式依賴 `event_from_state` 移到 `aoww_core::sim`，`aoww-query` 重新匯出，路徑不變。
- `aoww-query` 讀取的 core 項目（約 290 個欄位、方法、型別）由 `pub(crate)`／`pub(super)` 放寬為 `pub`，全部由編譯器錯誤驅動，不改邏輯。
- **測試已徹底解耦（commit `23d2000b`）**：原過渡期的 `#[path = "../../query/src"]` 掛載與 `check_architecture.py` 的 `TEST_SOURCE_MOUNTS` 例外已全數移除（`TEST_SOURCE_MOUNTS = set()`）。所有透過 `query`/`view`/`map_colors` 斷言的測試已搬至 `crates/query/src/core_query_tests/` 或改寫為純核心斷言；`aoww-query --lib` 獨立執行（84 passed; 21 ignored），`aoww-core --lib` 獨立執行（2815 passed; 794 ignored），不再重複編譯與執行 `aoww-query` 測試。

- `aoww-view`（3k 行，多為資料型別與錯誤列舉）放在 core 下面，或併入 `aoww-types`；`sim` 目前引用的 `NavalInvasionError`、`RouteView`、`ParadropError`、`TargetedRow`、`LeaderHealthView` 要往下放。
- `aoww-query`（11k 行）依賴 core，只讀 `World`。`player_operative_event` 與 `event_from_state` 這 4 處正式程式呼叫需要往下移或反轉。
- 約 15 個以 `take_snapshot`、`trade_offers` 為斷言的 sim 測試要搬到 query crate。
- 預期收益：冷建置牆鐘約 0–5%（鏈式）；修改 `query`／`view` 不再重建 core（約 8% 的程式）；`cargo test --no-run` 時 query 測試與 core 測試平行。風險低，外部使用者（`src/`）只經 `aoww_core::query`，保留 `pub use` 重新匯出即可。

### 階段 2：資料載入 crate（約 1.4 萬行，可選）

- 把完全不碰 `World` 的頂層模組（`dlc*`、`game_data`、`tech`、`map`、`mio`、`special_projects`、`sea_route`、`occupation_laws`、`opinions`、`events`、`history_oob*`、`ideas_data`、`characters`…）併入或新增在 `aoww-data` 旁。先要打斷它們對 `crate::sim::{res, NONE, …}`、`crate::save`、`script` 的少量依賴（`game_data` 目前引用了 37 個頂層模組與 `sim`）。
- 這是「串鏈」型拆分：核心前端時間減少約 4 秒，但新 crate 在 core 之前序列編譯，冷建置牆鐘約持平；主要價值是改動資料載入程式時只重建它與下游，以及資料測試可獨立跑（`docs/architecture.md` 已有此方向）。如果階段 0 的量測顯示收益不明顯，可略過。

### 階段 3：`aoww-world` 狀態 crate＋領域兄弟 crate（大工程，主要收益）

目標形狀：

```
aoww-world        World、Static、各子狀態（NavalState 等）、Saveable、合成世界建構
    ├─ aoww-sim-naval-air   （naval＋air 先合併，耦合太高）
    ├─ aoww-sim-land        （land＋combat）
    ├─ aoww-sim-economy
    ├─ aoww-sim-politics    （politics＋commands 的一部分）
    └─ aoww-sim-intel
aoww-core         排程（hourly／daily）、命令分派、script、AI、初始化、重新匯出
aoww-query        （階段 1）
```

做法：

1. 先把 `World` 與 `World` 的 sub-struct 定義（`sim/world/*state*.rs`、`types.rs`、`world_static.rs`、領域 State 的定義與 `Saveable`）移到 `aoww-world`，欄位全部改為 `pub`，用型別而不是可見性維持不變量。`CLAUDE.md` 已規定新欄位放進子結構，所以 `World` 現在是 37 個欄位，邊界清楚。
2. 一次一個領域：從耦合最少的 `intel`（互相引用最少）和 `economy` 開始，把 `impl World` 區塊改成系統函式（做法見下方[系統函式模式](#系統函式模式)）；只有在改寫成本過高時，才退而用領域擴充 trait 保留 `world.method()` 呼叫語法。
3. `script` 留在 core（它本來就是 `World` 的解譯器），並把 `sim` 對 `script` 的呼叫反轉成 trait（`EffectHost`）。
4. `naval`／`air` 先合併成一個 crate，避免雙向依賴。
5. 每個領域搬完後立刻跑單日 1／8 執行緒一致性與 5 天動態校驗碼，確認位元組一致。

#### 系統函式模式

問題不在 `World` 這個資料結構，而在 3335 個方法都掛在 `impl World` 上：每個方法拿到 `&mut self` 就能讀寫整個世界，所以相依關係看不見、測試只能建整個 `World`、借用檢查無法拆分狀態、也無法跨 crate。目標是 **`World` 只放資料，邏輯改成簽名寫明讀寫範圍的系統函式**：

- `World` 保持現在的子結構容器（`naval`、`air`、`commerce`…），只負責持有資料與 `Saveable` 讀寫順序。
- 每個領域的邏輯寫成函式，可變借用只拿自己的狀態，其他領域用唯讀 context，例如：

  ```rust
  pub struct NavalCtx<'a> {
      pub st: &'a Static,
      pub controller: &'a [u16],
      pub wars: &'a Wars,
      pub air: &'a AirState, // 只讀
  }
  pub fn naval_hourly(naval: &mut NavalState, ctx: &NavalCtx) -> NavalOutcome { … }
  ```

- 跨領域的修改（例如擊沉航艦影響艦載機）不直接改別人的狀態，而是放進回傳的 `Outcome`，由排程器依固定順序套用。這就是現在平行階段「讀快照、各寫各的、事後依固定順序合併」的做法，只是推廣到全部領域，因此結算順序與結果可以保持位元組一致。
- 排程器（每小時／每日）是唯一知道所有領域的地方；它從 `World` 拆借出各子結構、建 context、呼叫系統函式、套用 `Outcome`。
- 這是 `aoww-navy`、`aoww-logistics` 等 leaf crate 已經在用的模式；做到之後，領域 crate 只依賴 `aoww-world`，可以拿最小狀態做單元測試，不必建整個世界（同時解決阻礙 1、5）。

不建議改用 ECS（例如 bevy_ecs）：資料大多是按國家／省份索引的陣列，已接近 ECS 的布局；換成 ECS 會打亂存檔位元組順序與結算順序，風險大、收益小。

轉換節奏：

- 在 `check_architecture.py` 加 `impl World` 方法數上限（類似 `WORLD_FIELD_LIMIT`），先停止增長，每轉完一批就下修。
- 不一次大改；ID 型別完成後，每次碰到某個領域就順手轉換，從 `intel`、`economy` 開始。
- 每一步都以單日 1／8 執行緒一致性與 5 天動態、12 天 chaos 校驗碼確認結果位元組一致，熱路徑另用 `aoww bench` 確認速度不退步。

收益估算（行數比例法；誤差大，階段 0 的實測會取代它）：前端關鍵路徑＝`aoww-world`（約 1 萬行）＋最大兄弟（`naval-air` 約 3.5 萬行）＋膠水（`sim/world`、`sim` 根、`script`、`ai` 約 5 萬行）≈ 9.5 萬行，現在是 17.8 萬行，即 **前端約 50 秒 → 約 27–30 秒**；後端因各 crate 各自平行而大致不變。冷建置牆鐘縮短約 15–30%，測試執行檔因測試跟著領域走、可平行建置，縮短約 25–40%（前提：阻礙 5 解決）。增量重建沒有明顯增益，改 `aoww-world` 時還會重建所有兄弟。

### 階段 4：收尾

更新 `docs/architecture.md`、`scripts/check_architecture.py` 的 crate 依賴白名單，並移除不再需要的重新匯出；重新跑完整驗證與 `aoww baseline` 並覆蓋 `performance-baseline.md` 的基準。

## 不拆也能做的事

這些不動結構，可以與 ID 型別工作並行，建議先量測：

- **core 的測試建置用 opt-level 0。** 本次量到 core lib：opt-level 1 的 110 秒變 56 秒（4 CPU）。代價是跑測試變慢（要用 `synthetic_day_golden_tests` 等實測），可以做成 `iterate-fast` profile，只給「只想知道能不能編譯／跑單元測試」的情境。`Cargo.toml` 的 `iterate` 註解已經記錄過 opt-level 與 CGU 的取捨（2026-11-01），可延伸那份量測。
- **`cargo check` 當作預設的內圈**：冷建置約 42 秒（含相依）、增量約 5 秒，遠快於 lib 建置。
- **metadata 17.7 秒**偏高：檢查有沒有大量 `pub`／`#[inline]` 的泛型或巨集展開物件被匯出；縮小對外 API 或把不需要對下游公開的項目降為 `pub(crate)`，可能直接降低 metadata 與下游等待時間。需先用 `-Z self-profile` 驗證。
- **單態化 14.8 秒**：找出被多次實例化的大型泛型（例如對 `Profiler` 的泛型），評估改為 `dyn` 或加上 `#[inline(never)]`。

## 風險摘要

- 結構性風險：3335 個方法的改寫、可見性大幅放寬、需要新的 trait 層；每一步都要維持位元組一致與存檔格式。
- 效能風險：跨 crate 失去內聯，熱迴圈要重新驗證。
- 收益風險：領域耦合高，若兄弟 crate 最後被迫合併成 2–3 個大 crate，前端關鍵路徑縮短幅度會比估算小。

## 附錄：分析方法

- 行數：`find crates/core/src -name '*.rs'`，測試檔以檔名（`*_test(s).rs`、`tests*`、`testkit`、`*fixture*`、`test_support`）區分，不含內嵌在正式檔內的 `#[cfg(test)]` 區塊，因此「測試行數」略為低估。
- 領域耦合矩陣：見[領域之間的耦合](#領域之間的耦合粗略矩陣)；以唯一定義的識別字出現次數代表依賴強度，是趨勢指標，不是 `rustc` 的實際依賴圖。
- `World` 方法數：以正規表示式在非測試檔的 `impl World { … }` 區塊中計算縮排一層的 `fn`；巨集產生的方法未計入。
- 編譯時間：`cargo build -p aoww-core --profile iterate --jobs 4 --timings`（冷）；`RUSTC_BOOTSTRAP=1 cargo rustc -p aoww-core --lib --profile iterate -- -Z time-passes [-C opt-level=0]`；`cargo check -p aoww-core --profile iterate`。每項只量一次，雜訊約數個百分點。
- 估算：假設前端時間與行數成正比（110 秒中前端約 50 秒，約 0.28 秒／千行）；實際請以階段 0 的 `self-profile` 取代。
