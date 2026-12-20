# 模擬與快速回歸

在 Windows 工作區根目錄執行。日常修改先看 `python scripts/aoww.py smoke --dry-run`，確認後用 `python scripts/aoww.py smoke`。預設比較 HEAD，包含暫存、未暫存與未追蹤檔案。可用 `--base origin/master` 納入分支上的提交。工具依已知模組、整合測試目標和套件相依關係選取測試。未知變更會擴大範圍。原始資料測試、固定摘要與 GUI 驗收需另行執行。

改動單一整合測試檔時，smoke 會檢查宿主中的明確模組宣告。若宿主也變更則執行整個目標。相同套件的函式庫篩選共用一次程序，每個篩選都要有通過的案例。若想納入已提交的修改，請指定 `--base`。在同一終端比較時間時，分開記錄首次編譯和快取命中的結果。

## 狀態摘要與每小時錯誤

決定性摘要 v2 使用 SHA-256 的前 8 個位元組，按大端序顯示為 16 個十六進位數字。模擬摘要延用原有的正規化範圍，排除資料配置。存檔狀態雜湊仍包含資料配置。存檔格式及檔尾完整性驗證維持原樣。歷史報告的 v1 數值只能與同版本比較。

每次軍事截止結算最多執行 1,024 輪，這是防止跨系統回呼循環的保護值。每輪可處理多個事件。若仍有事件到期，錯誤會附上軍事時刻與待處理類型。陸戰批次在準備前核對省份陣列，準備後再核對師名冊與索引。錯誤回傳後，`try_step_day` 保留原世界，使用 `try_step_day_in_transaction` 的外層交易須還原檢查點或丟棄工作副本。

### v1 到 v2 的基準核對

從 `3079fec4` 的基準檔遷移時，先在同一份正規化資料上並算舊摘要和新摘要。1、8 緒分別使用獨立行程，兩種演算法各自的 10 個檢查點均跨緒一致。舊演算法有 7 個值與既有檔案不同，另做了兩次單緒對照。

- 暫時將飽和日的動員餘額改回舊規則，Dynamic 第 1 天、Chaos 第 12 天及 20 倍陸軍 Chaos 第 1、6、12 天都重現原值。短測其餘 3 個檢查點也保持一致。
- Dynamic 第 60、150 天還需一併使用 `e76fa0b4` 的 `production_plan.rs` 才重現原值。這個對照定位到生產排程模組，未區分模組中的個別公式。

正式基準保留現行動員與排程規則。使用 `python scripts/aoww.py determinism --threads 1,8 --isolated --land-stress` 重播全部檢查點。

試玩中的命令可用 `--record` 記下，再以 `aoww replay` 逐筆核對摘要，見[命令流記錄與重播](replay.md)。

## 桌面編輯模式

Windows 快速試玩可用 `python scripts/aoww.py desktop --edit -- play`。只建置時用 `cargo desktop-edit`。這個選項只對最後的執行檔加上 `/OPT:NOICF,NOREF` 與 `/DEBUG:NONE`，會增加檔案大小。預設 `python scripts/aoww.py desktop` 仍使用原本的 desktop-fast。需要完整除錯資訊或發行驗收時請使用對應的建置設定。

## 建立與重播

需要本機遊戲資料。日常使用 iterate，長跑可用 fast。先完成建置，避免跑到舊版執行檔。

```powershell
cargo build --locked --profile iterate -p aoww --no-default-features --features app,original-data
python scripts/aoww.py sim-run --days 12 --checkpoints 3,12
```

工具輸出本次資料夾。把路徑存為 `$run`，即可從其第 3 天存檔再推進 9 天。比對兩次 `run.log` 中第 12 天的 `verified` 摘要。

```powershell
python scripts/aoww.py sim-run --load "$run/end.day-3.aoww" --days 9 --checkpoints 9 --threads 8
```

天數與檢查點都從本次開始算，檔名使用世界的實際日數。每個檢查點都執行正式存檔、回讀及摘要比對。只有看到對應的 `verified` 才表示檢查通過。沿用相同資料及版本，若改動會影響存檔前的行為，應從開局重新驗證。編年史會消費事件，其摘要只能與同模式比較。固定基準使用 `bench`。

### 合併確定性、效能與市場驗收

先把 `$current` 設為本次建好的執行檔完整路徑，`$runs` 設為專案外的紀錄目錄。

日常修改若只需核對 3 天和 12 天，可以使用下列指令。加上 `--land-stress` 也會核對陸軍 20 倍的四個檢查點。短跑仍逐一檢查固定摘要，不允許搭配 `--record`。輸出會標明未執行 Dynamic 150 天。完整驗收維持原有範圍。

```powershell
python scripts/aoww.py determinism --exe "$current" --threads 1,8 --isolated --short --land-stress
```

下例只啟動一輪。每個場景各自用 1 緒和 8 緒依序執行。一般矩陣包含 Dynamic 3 天、Chaos 12 天、Dynamic 150 天。加上 `--land-stress` 後，在長跑之前插入 Chaos 12 天的 20 倍陸軍測試，增加第 1、3、6、12 天四個檢查點，空軍和海軍維持原數量。下方的 `perf-matrix --force-scale 20` 則同時放大三軍。

```powershell
$log = Join-Path $runs ("matrix-" + (Get-Date -Format "yyyyMMdd-HHmmss"))
$oldMarket = $env:AOWW_MARKET_DAYS
$oldCpu = $env:AOWW_BENCH_CPU
try {
    $env:AOWW_MARKET_DAYS = '1,3,6,12,30,31,60,61,90,91,120,121,150'
    $env:AOWW_BENCH_CPU = '1'
    python scripts/aoww.py determinism --exe "$current" --threads 1,8 --isolated --land-stress --log-dir "$log"
    if ($LASTEXITCODE) { throw "確定性檢查失敗，保留紀錄以便定位" }
    python scripts/aoww.py market-audit "$log/hist150-threads-1.log" --compare "$log/hist150-threads-8.log" --days $env:AOWW_MARKET_DAYS
    if ($LASTEXITCODE) { throw "市場帳目核對失敗" }
} finally {
    $env:AOWW_MARKET_DAYS = $oldMarket
    $env:AOWW_BENCH_CPU = $oldCpu
}
```

加 `--force-parallel` 會在每場設定 `AOWW_FORCE_PARALLEL=1`，打開所有平行規模門檻（見 [`aoww_types::parallel`](../crates/types/src/parallel.rs)），讓未達門檻的階段也走平行路徑。結果仍須等於基準，此選項不能和 `--record` 一起使用。`aoww bench` 在強制時會印出 `parallel size gates forced open`。

`--log-dir` 必須是新目錄。即使某一場失敗，其他已完成的紀錄仍會保留。Windows 單一執行緒組合的程序可用 `AOWW_BENCH_CPU=1` 觀察 `process_window`。從輸出表頭到第一個檢查點，將程序使用者及核心模式 CPU 秒數之和除以實際經過秒數。此數值包含建池、複製世界及所有程序執行緒，無法直接代表某個工作池的忙碌率。比較模擬耗時仍以 `sample` 的 `elapsed_ms` 為準。

<a id="market-audit"></a>

### 確認摘要變化和物資收支

`AOWW_TRACE_DAYS=1` 會在指定日輸出各階段的 `DAY_PHASE` 摘要。先用同一場景比對第一個差異，再以單一規則開關或對照程式驗證原因。此選項會增加耗時，不用於效能比較。只有確認玩法有意改變時，才在確定性命令加上 `--record`。遺漏、重複、程序失敗或執行緒間不一致均會阻止寫入。未選取的 20 倍檢查點會保留。

`AOWW_MARKET_DAYS` 選的是實際結算日。各日七種資源都要有世界總額。工具逐筆核對成交、收貨、運損、買賣雙方帳目及工業、海軍、能源、地區和專案需求。另列物理缺口、各國缺口合計及未成交原因。單一紀錄只能包含一個模擬程序的一輪資料，避免混入多輪相同日期。加 `--compare 第二份紀錄` 可直接核對兩次執行的市場列順序及內容，略過載入、執行緒與計時訊息。工具會列出第一筆差異，即使兩邊世界總量相同也會報錯。加 `--json` 可另存摘要。原始紀錄、資產和存檔留在專案外。

### Chaos 跨執行緒續跑

`sim-run` 預設為 `historical`。`--war` 也支援 `chaos`、`none`。將執行檔、資料目錄和外部輸出目錄分別存為 `$current`、`$data`、`$runs`。保留直跑的第 1,080 天存檔，每次續跑都使用同一份，分別比對第 1,100 天的 `verified` 摘要及 `end.aoww` 的 SHA-256。

```powershell
$base = @("scripts/aoww.py", "sim-run", "--exe", $current, "--data", $data, "--out-root", $runs, "--war", "chaos")
$result = @(python @base --days 1100 --threads 8 --checkpoints "1,3,5,8,12,32,60,96,150,180,365,730,1080,1100")
if ($LASTEXITCODE) { throw "Direct run failed. See $($result[0])" }
$run = $result[0]
$expected = (Get-FileHash -LiteralPath "$run/end.aoww").Hash
foreach ($n in 1,8) {
    $resume = @(python @base --load "$run/end.day-1080.aoww" --threads $n --days 20 --checkpoints 20)
    if ($LASTEXITCODE) { throw "Resume failed. See $($resume[0])" }
    if ((Get-FileHash -LiteralPath "$($resume[0])/end.aoww").Hash -ne $expected) { throw "Different save at $n threads" }
}
```

### Chaos 逐日冷讀

單一檢查點讀回成功，仍可能在隔日因快取重建而分歧。下列測試每一天都從開局世界的副本讀取控制組前一日的正式存檔，以 1 緒推進一天，再和 8 緒連續推進的完整檔案逐位元組比較。兩個分支依序執行，重複使用兩個暫存檔。設定 `AOWW_DATA_DIR` 指向本機資料，使用外部建置目錄時可將 `AOWW_CACHE_DIR` 指向既有掛載快取。

```powershell
$env:AOWW_CHAOS_DAYS = '96'
cargo test --locked --release -p aoww-core --test sim_contracts --features test-support,real-data-tests,slow-tests -- chaos_daily_cold_reload_matches_uninterrupted_parallel_run --ignored --nocapture
cargo test --locked --release -p aoww-core --test sim_contracts --features test-support,real-data-tests,slow-tests -- chaos_core_daily_cold_reload_without_startup --ignored --nocapture
```

第一組使用命令列開局的資料掛載及 `on_startup`，可將天數改為 `1100`。第二組沿用 Core 測試初始化方式，直接載入基礎資料，固定 96 天。兩組各自比對，摘要不能混用。分開執行以隔離資料掛載。若失敗，先記錄第一個日期與錯誤，再用同一種開局重現。

## 正式版效能對照

以相同工具鏈、功能組合及資料建立兩個執行檔，將各自的絕對路徑存入 `$before` 和 `$current`，資料目錄存入 `$data`。效能驗收只跑正常兵力與 20 倍兵力，兩者各跑 12 個遊戲日。每次使用獨立的輸出目錄，避免同時建置或執行其他模擬。

```powershell
cargo build --locked --release -p aoww --no-default-features --features app,original-data
python scripts/aoww.py perf-matrix --exe "$current" --before "$before" --data "$data" --wars historical,chaos --threads 1,8 --days 12 --rounds 1 --repeat 2
python scripts/aoww.py perf-matrix --exe "$current" --before "$before" --data "$data" --wars chaos --force-scale 20 --threads 1,8 --days 12 --rounds 1 --repeat 2
```

- 預設只跑一輪，先測新版，再測對照版。各版本依序跑 1、8 緒。同一組的重複次數由 `--repeat` 指定。手動增加 `--rounds` 時，所有輪次都維持相同順序。每組的 `median_ms` 取各次模擬的平均每日時間再求中位數，`p95_day_ms` 取所有單日樣本的第 95 百分位。兩者單位均為毫秒。若含 1 緒，`speedup_vs_one` 以同版同場景的 1 緒中位數除以該組中位數。
- `median_hourly_phase_ms` 涵蓋一天內所有逐時工作，包括當中的補給刷新。`median_supply_phase_ms` 僅計每日補給階段。舊版未輸出階段時間時欄位留空。程序記憶體峰值涵蓋該輪同一版本的所有執行緒設定。
- `--force-scale` 接受 1～20 的整數，同時套用師、空軍與海軍的開局倍率。以 `matrix.json` 的實際兵力核對壓力負載。艦載機聯隊、油料與港口等資源沒有等比增加，單位分組和執行時間也未必等比變化。大倍率應先用短跑確認資源足夠。
- 優先檢查摘要。版本間摘要不同或耗時中位數退步超過預設 3% 時，配對比較以失敗結束。一般負載另列 `goal_met`，壓力負載不套用一般目標。保留 `matrix.csv`、`matrix.json` 和各輪原始紀錄以便追查。

### 最高速時的世界更新

下列測試使用與視窗相同的 `SimRunner` 迴圈，在無玩家、無繪圖的情況下以速度 5 推進。先設定 `AOWW_DATA_DIR` 和掛載快取。每次使用獨立測試程序，避免影響其他需要不同掛載設定的測試。

```powershell
$previous = $env:AOWW_RUNNER_PROFILE
try {
    $env:AOWW_RUNNER_PROFILE = '1'
    cargo test --release --locked -p aoww --lib --no-default-features --features app,real-data-tests,slow-tests -- --ignored --exact entry::argument_tests::chaos_runner_publishes_the_same_world_on_one_and_eight_workers --nocapture --test-threads=1
} finally {
    $env:AOWW_RUNNER_PROFILE = $previous
}
```

測試依序使用 1、8 緒。觀察端每 5 毫秒讀取一次共享狀態，取得第 24 天的世界後比對存檔狀態摘要。以 `runner_begin` 和 `runner_end` 分組。計時只取第 1～24 天，排除關閉執行緒時已開始的下一天。`runner_advance` 為每日推進，`runner_publish` 分列快照、世界副本、鎖定與交換、釋放舊副本，單位為微秒。視窗繪圖、實際輸入與音訊延遲需另測。

## 背景長跑

```powershell
cargo build --locked --profile fast -p aoww --no-default-features --features app,original-data
python scripts/aoww.py sim-run --exe target/fast/aoww.exe --days 1100 --checkpoints 900,1080,1100 --background
```

每次執行都會複製執行檔至獨立的 `run-*` 資料夾，預設放在 `target/sim-runs`，也可用 `--out-root` 指定父目錄。背景程序等候重型作業鎖，啟動後每 30 天更新 `run.log`。在會回收子程序的終端環境，保持同一個工作階段並用 `Wait-Process -Id` 等候輸出的 worker PID，或直接在持久終端省略 `--background`。

檢查 `worker.log`、`run.log` 與 `exit.txt`。只有回傳碼 0 表示完成，缺少回傳碼可能仍在執行或已中斷。從第 1,080 天重現最後 20 天時使用 `--load "$run/end.day-1080.aoww" --days 20`。效能量測分別記錄建置、載入和模擬時間，並保留執行緒數、資料來源與檢查點清單。
