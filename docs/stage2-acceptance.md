# 第二階段 P0／P1 驗收交接

2026-12-12，Windows，基於 514de47e 的工作樹。Release SHA-256 為 `4a145cee09c686a1f2820cd711b5cf1d2b176a29afa6c19a96e117e6a21d9ab1`。測試結束後暫停開發。下列 target 路徑為本機產物，清除建置目錄會一併移除。

## 驗收範圍

- 正式驗收 (`target/verification/20261212-183017-301843-final-accept/summary.json`) PASS。主套件 5,011 項、獨立 2 項通過，32 項略過。4 名 libtest 工作者。含 GUI 稽核、100 天、1,100 天、存讀、截斷檔拒絕、60 天單／八執行緒及命令列。另有 Python 靜態檢查、4 項效能工具測試通過。
- 首輪第 507 天錯誤 (`target/verification/20261212-173645-834396-final-accept/isolated-0.log`) 源於複製國家時帶入原國家顧問效果。新國家繼承國家精神，顧問需自行任命。新測試、歷史國策和正式版 1,100 天重跑均通過。
- 桌面紀錄 (`target/validation/stage2-integrated/`) 的 checked-*-cases/summary.json 包含六組 PASS。定向決策、飛機、情報與 1280×720、1600×900、1920×1080 的顧問操作、捲動和截圖尺寸。最小視窗另驗證自動存檔與前一日備份回讀。暫停地圖約兩秒的幀數換算為 96.6、94.6、96.1 FPS，不能推論遊玩中幀率。
- 跨執行緒校驗一致，但舊版基準比對 (`target/validation/stage2-integrated/matrix/scheduled.stderr.log`) FAIL。Dynamic 第 1、3、60 天與 Chaos 第 3、12 天符合舊版。Dynamic 第 150 天在 1、4、8 執行緒皆為 `28b02e3f921c1eb4`，舊版為 `2e9ab01e125a577b`。基準未覆寫。可用 `python scripts/aoww.py determinism --exe target/release/aoww.exe --threads 1,4,8` 重現。

## 效能

各版各組 2 輪 × 2 次，第二輪對調版本和執行緒順序。下表為每次總經過時間除以天數的中位數，P95 取新版所有單日樣本，單位均為毫秒。比較雙方的最終校驗碼相同。舊版為[上一輪 Release](architecture-p0-p1.md)。未隔離其他系統負載。

| 模式 | 執行緒 | 舊版 | 新版 | 耗時變化 | 新版 P95 | 目標 |
|---|---:|---:|---:|---:|---:|---:|
| Dynamic 20 天 (`target/validation/stage2-integrated/pair-dynamic/matrix.csv`) | 4 | 327.35 | 321.37 | −1.82% | 356.9 | <250 |
| Dynamic | 8 | 323.18 | 330.45 | +2.25% | 482.2 | <220 |
| Chaos 5 天 (`target/validation/stage2-integrated/pair-chaos/matrix.csv`) | 4 | 929.81 | 924.98 | −0.52% | 1847.2 | <650 |
| Chaos | 8 | 902.49 | 880.05 | −2.49% | 1148.7 | <550 |

四組均未達絕對目標。Dynamic 八執行緒仍有小幅退步，未超過工具預設的 3% 警戒線。樣本少，無法確認長期趨勢。可執行 `python scripts/aoww.py perf-matrix --before target/validation/stage2-integrated/before.exe --wars dynamic --days 20 --threads 4,8`，Chaos 使用 `--wars chaos --days 5`。matrix.json 另含各次執行的 CPU 秒數、記憶體取樣與校驗碼。

三模式各七組執行緒 (`target/validation/stage2-integrated/sweep/matrix.csv`) 各跑一次五天。三模式內各自結果一致。Dynamic 最快為 4，Historical 為 2，Chaos 為 8。未修改預設執行緒數。

## 長局觀察與未結項目

新版 AI (`target/validation/stage2-integrated/ai.csv`) 對照舊版 AI (`target/validation/p0p1-combined/final-ai.csv`)，第 150 天有 43 國政治點數不同，符合顧問與徵兵規則調整方向，未逐項歸因。第 1,100 天存活國家從 87 變 88，政治點數至少 2,000 的國家從 76 變 39，有缺料懲罰的國家從 80 變 81，受影響產線從 149 變 145。僅為兩次長局的觀察。

長跑紀錄 (`target/verification/20261212-183017-301843-final-accept/chronicle1100.log`) 仍有六筆建築或損壞效果未套用，涉及省份選擇器、州界、容量與實體建築條件。尚未確認哪些為合理拒絕。未放寬驗證或修改遊戲資料。
