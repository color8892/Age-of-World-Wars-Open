# 編譯時間與效能基準

重構（例如 World 拆分、ID 型別、core 索引清理）是否真的加快編譯或開發回饋，要有同一台機器上的前後對照數字。本文件記錄目前基準與重新量測方法。

## 如何重新量測

```
python scripts/aoww.py baseline                  # 預設 --profile iterate --repeat 3
python scripts/aoww.py baseline --jobs 16 --repeat 5
python scripts/aoww.py baseline --profile release  # 很慢，只在要比較發佈建置時用
```

- 腳本使用獨立的 `target/baseline/<profile>`，不動日常暖快取；每次先清掉再冷建置。
- 結果寫到 `target/baseline/results/baseline.json` 與 `baseline.md`（可用 `--out` 改）。
- 量測期間會暫時在 `crates/core/src/sim.rs` 結尾加一個無用函式來模擬真實修改，結束後一定還原原始位元組；量測時請不要同時編輯該檔。
- 這是 Cargo 重度工作，依專案規則請走單一佇列，不要與其他驗證同時跑。
- 不需要遊戲資料；跑的是合成 12×6 世界。需要本機地圖的整份 `--lib` 測試在沒有內容包的建置下會失敗，此時「全部測試」一列記為未量測，其餘照常產出。

量測項目：

| 項目 | 意義 |
|---|---|
| 冷建置 aoww-core lib | 含所有相依與 15 個 workspace crate 的最壞情況，附 `cargo --timings` 每 crate 耗時 |
| touch / 改 sim.rs 後重建 core lib | 日常改 core 後 `check/build` 的等待時間 |
| 冷建置與重建 core 測試執行檔 | 改測試或實作後重跑測試前的等待時間 |
| 合成世界整引擎測試 | 無資料的模擬執行速度代理指標：`synthetic_day_golden_tests`（4 種 WarMode × 7 天，各跑兩次） |
| core `--lib` 全部合成測試 | 整個測試套件牆鐘時間 |

## 目前基準

目前沒有記錄基準。先前記錄的數字是在 4 CPU 的 Linux 雲端容器、重構前的提交上量的；專案只支援 Windows，那些數字不能和 Windows 本機或 CI 比較，已於 2026-11-21 刪除（git 歷史仍可查）。要驗證一次重構是否加快建置，請在同一台 Windows 機器上，重構前量一次、重構後量一次，再比對 `target/baseline/results/baseline.json`。

說明與限制：

- 合成世界只有 12×6 格，執行時間幾乎被啟動與固定成本主導（約 2 秒、7 天）。它能抓出「明顯變慢」，不能代表真實資料的每日模擬成本；真實資料的效能請用既有的 `aoww bench`（見[模擬與效能比較](development.md#simulation-and-performance-comparison)），那需要本機遊戲資料，且只在排定的候選驗收執行。
- `[profile.release]` 的 `overflow-checks = true` 速度成本仍未量測，需要資料才能量，不在本基準內。
- 單次量測有數個百分點的雜訊；改善小於 5% 不要當成有效成果。
