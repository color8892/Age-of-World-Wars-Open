# P0、P1 整合驗收與架構審查

2026-12-12，Windows，工作樹基於 514de47e。最終 Release SHA-256 為 633e3c1be9c7a806327ff3d92082340fc60391948119f2e0597e3bc61907c391。下列 target 路徑保留本機報告，清除建置目錄後不再可用。

## 結論

正式驗收 (`target/verification/20261212-160929-432189-final-accept/summary.json`) 主套件 4,999 項通過，兩個隔離案例各 1 項通過，共 5,001 項通過、32 項略過、零失敗。使用 4 個 libtest 工作者。100 天、1,100 天、UI 稽核、存讀、損壞存檔拒絕、CLI 均通過。另跑 1、4、8 模擬執行緒矩陣 (`target/validation/p0p1-combined/final-matrix/scheduled.stdout.log`)，Dynamic 第 1、3、60、150 天及 Chaos 第 3、12 天與既有基準相同。未改寫真實資料基準。

- 劇本暫存陣列在使用當下解析國家，區隔同名區域變數與持久陣列。讀寫、刪除、索引、條件和遍歷遵守同一遮蔽規則。目標生成後凍結，讀檔驗證通過。1,100 天紀錄 (`target/verification/20261212-160929-432189-final-accept/chronicle1100.log`) 的 PREV.PRC_chinese_target_states_array 警告從三次降到零。未逐項證明兩份國策的所有分支均觸發，資料載入仍有 NOR 歷史檔警告。
- AI 不再代玩家或已退出國家升級徵兵法，費用採用設定值。陸戰索引會考慮僅有空運的情形。高階徵兵的戰時限制仍需統一，尚未確認部隊跨小時增援語義。
- GUI 自動存檔輪替保留 autosave.previous.aoww，從讀檔選單復原。備份先暫存，主檔提交失敗不替換舊備份。主檔校驗失敗時不把它升為備份。備份最後改名若失敗會報錯，此時新主檔可能已經提交。版本仍為 230，不遷移舊格式。
- 定向決策 (`target/validation/p0p1-combined/checked-targeted-cases/summary.json`)、飛機生產 (`target/validation/p0p1-combined/checked-aircraft-cases/summary.json`)、情報 (`target/validation/p0p1-combined/checked-intel-cases/summary.json`) 分別通過。政治頁加捲動位置提示，Esc 先關閉顧問或法律清單。1280×720 (`target/validation/p0p1-combined/final-layout-1280x720/summary.json`)、1600×900 (`target/validation/p0p1-combined/final-layout-1600x900/summary.json`)、1920×1080 (`target/validation/p0p1-combined/final-layout-1920x1080/summary.json`) 有實機截圖，通過顧問清單、Esc 和底部入口檢查。最小尺寸另推進三天，重載主檔後四幀兩檔雜湊不變，讀備份回到前一天。測試使用預置 GER 場景。T13 人工清單的部隊、集團軍、顧問任免、警示及全頁面操作仍不完整。

## 多核心結果

同機前一輪 Release 與最終 Release，各場景 4 輪交錯先後順序，每輪兩次且交替 4、8 順序。單位為每遊戲日毫秒，取 8 筆中位數，負值表示耗時減少。比較對象已包含前一輪補給優化。

| 情境 | 執行緒 | 前一輪 | 最終 | 耗時變化 | 最終較快輪數 |
|---|---:|---:|---:|---:|---:|
| Chaos 5 天 | 4 | 785.27 | 783.51 | −0.23% | 2/4 |
| Chaos 5 天 | 8 | 821.50 | 815.40 | −0.74% | 4/4 |
| Dynamic 5 天 | 4 | 278.74 | 284.27 | +1.99% | 1/4 |
| Dynamic 5 天 | 8 | 283.88 | 285.13 | +0.44% | 1/4 |
| Dynamic 20 天 | 4 | 291.51 | 291.05 | −0.16% | 3/4 |
| Dynamic 20 天 | 8 | 297.19 | 297.85 | +0.22% | 2/4 |

短測 64 筆 (`target/validation/p0p1-combined/final-performance.csv`) 與 長測 32 筆 (`target/validation/p0p1-combined/long-performance.csv`) 各情境終點一致。實驗中的 Rayon 最小批次限制在短測退步，已撤回。含 1、16、24 執行緒的實驗 (`target/validation/p0p1-combined/performance.csv`) 只適用於被撤回的候選版本。最終 8 執行緒在 Dynamic 20 天仍比 4 執行緒慢約 2.34%。多核心擴展目標未達，暫不提高預設上限。下一步先量測每小時工作量、等待和兩次 World 複製的成本，再考慮分離只讀快照與可回復的模擬狀態。

## AI 自然開局

設定 AOWW_AI_REPORT=1 後執行 chronicle --war dynamic --days 1100，資料列以 AI_REPORT 開頭。355 筆原始觀測 (`target/validation/p0p1-combined/final-ai.csv`) 的政治點數原值以百分之一點為單位。生產線懲罰有恢復時間，不能用它判定當天所有工廠都缺資源。

| 天數 | 存續國家 | 至少一條生產線有資源懲罰 | 政治點數至少 2,000 |
|---:|---:|---:|---:|
| 40 | 90 | 23 | 0 |
| 150 | 89 | 32 | 0 |
| 365 | 89 | 59 | 0 |
| 1,100 | 87 | 80 | 76 |

下一步應區分可進口但未採購、貿易受阻、低優先級缺料與懲罰恢復中，另列政治點可用支出和拒絕原因。一次自然開局不足以證明普遍策略品質。

## 架構審查

三個 6.3 Astra 審查角色分看引擎、開發工具及跨模組邊界。開發工具已修正查詢套件缺漏、路徑分隔符、重型命令排隊和驗收租約驗證。編譯基準改用獨立副本和唯一建置目錄，禁止路徑形式的 profile。相關 Python 測試 91 項通過，另以模擬 Cargo 呼叫確認原始 sim.rs 內容與時間不變。未做完整冷建置計時。

建議下一批依序做以下工作。

1. 比對一次推進兩小時與分兩次推進一小時，釐清 world_hourly.rs 在批次末交換 active_battles 是否影響第二小時增援。先建立可重現案例，再調整交換位置。
2. 將 AI 和玩家的徵兵資格條件整合到共用規則，驗證和平期、高階法律、支援度門檻及自訂費用。變更結果時獨立審核校驗碼。
3. 量測玩家日推進複製與 runner 發布的複製成本，避免犧牲失敗回復和讀者一致性。以 Cargo metadata 驗證工具維護的反向相依清單。
4. 釐清 Windows 高並行測試偶發無效控制代碼問題。現有四工作者通過只代表可用的驗收設定。
