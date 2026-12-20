# World 拆分：領域邊界與視圖

`World` 的欄位各有一個擁有的領域。模擬 crate 改寫別的領域的欄位時，要透過明確借出的視圖，而不是在各處直接寫 `w.欄位`。這份文件記錄目前的歸屬、檢查方式和視圖的寫法。整體順序與每一步的驗證方式見拆分計畫（Claude Doc「Age of World Wars：World 拆分計畫」）。

## 欄位歸屬

| 領域 | 欄位 |
| --- | --- |
| sim-land | `divisions`、`combat`、`army_command` |
| sim-naval-air | `naval`、`air`、`strategic` |
| sim-economy | `logistics`、`supply`、`resources`、`buildings`、`production`、`commerce`、`equipment`、`pools` |
| sim-politics | `politics`、`focus`、`diplomacy`、`statecraft`、`occupation`、`script_vars`、`people`、`research`、`war`、`wars`、`experience` |
| sim-intel | `intel` |
| sim-personnel | `training_state` |
| Core | `st`、`day`、`controller`、`state_owner`、`alive`、`capital`、`event_queue`、`session`、`countries`、`state_grid` |

另有兩個子欄位只由 sim-naval-air 改動，歸它所有：`war.zones`（戰爭的海空戰區）和 `logistics.transit`（海上運輸中的部隊）。`strategic.special_projects`（特殊計畫）歸 sim-politics（第 7 步特殊計畫那一批）。`people.agency`（各國情報局）歸 sim-intel（情報局歸屬那一批）。範本鎖（`equipment.template_locks`、`country_template_locks`）、每日的單位與準則精通（`experience.unit_mastery_daily`）、師的勳章（`people.unit_medals_awarded`）和邊境戰爭（`war.conflicts.border_wars`）歸 sim-land（第 4 步陸軍零星寫入那一批）；邊境戰爭在第三層，鍵寫成 `('war', 'conflicts.border_wars')`。AI 借出部隊去登陸和空降的收據（`naval.ai_naval_staging`、`army_command.ai_airborne_operations`）歸 sim-ai（AI 的登陸與空降那一批）。欄位本身沒有搬動，存檔格式不變。

歸屬寫在 `scripts/check_architecture.py` 的 `WORLD_FIELD_OWNERS`，子欄位的例外寫在 `WORLD_SUBFIELD_OWNERS`。`World` 新增欄位時必須同時指定歸屬，否則架構檢查失敗。

## 架構檢查的上限與規則

`python scripts/aoww.py check` 執行的架構檢查有兩個只能下降的上限和一條國家庫存帳的規則：

- **跨領域寫入**（`CROSS_DOMAIN_WRITE_LIMITS`）：每個模擬 crate 在正式程式裡寫入非自己欄位的次數。寫入指 `&mut w.欄位`、對 `w.欄位` 賦值，或對它呼叫會改變內容的方法（`push`、`get_mut`、`entry` 等）。測試程式不算。
- **host 方法**（`HOST_METHOD_LIMITS`）：各 crate `*Host` trait 的方法數。Core 透過這些方法把整個 World 借給領域 crate。
- **所屬領域的方法**（`owner_method_violations`）：`OWNER_METHODS` 必須和 `OWNER_METHODS_FILES` 列的檔案（`crates/world/src/owner_methods.rs`，以及 `aoww-country` 的 `crates/country/src/experience/owner_methods.rs` 和 `crates/country/src/owner_methods.rs`）裡的 `pub fn` 一一對上。
- **國家庫存帳**（`stock_ledger_violations`）：除了 sim-economy，模擬 crate 不能直接寫 `pools`、`equipment` 的庫存欄位（`stockpiles`、`captured`、`train_stockpiles`、`named_inventory`）或 `logistics.train_inventory`，要呼叫帳本方法。`LEDGER_METHODS` 必須和帳本檔案裡的 `pub fn` 一一對上。修正計數時新找到的 11 處直接寫入曾列在 `STOCK_LEDGER_BACKLOG`，之後都改成帳本方法，清單現在是空的；之後若有檔案非留直接寫入不可，要列進清單，處數不能增加，減少時要把清單一起調低或刪掉。

數字下降時把上限一起調低。要調高必須在提交訊息說明原因。計數從 `w.` 或 `world.` 開頭的欄位往後讀整條呼叫鏈（`field_chain`），參數和索引裡的巢狀括號、閉包、字元常值和換行都會跳過，只看鏈上每一段是不是會改變內容的呼叫。它仍只認得這兩種開頭，經過區域變數或函式參數的寫入不算，所以是近似值，用來看趨勢和擋住新增。

`python scripts/check_architecture.py --domain-table` 印出目前誰寫誰的欄位：

| writer | sim-land | sim-naval-air | sim-economy | sim-politics | sim-intel | sim-personnel | core | total | ledger calls | owner-method calls | host methods |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| sim-land | - | 2 | 7 | 0 | 0 | 0 | 1 | 10 | 41 | 18 | 126 |
| sim-naval-air | 1 | - | 9 | 4 | 0 | 0 | 3 | 17 | 35 | 24 | 165 |
| sim-economy | 0 | 11 | - | 8 | 1 | 0 | 12 | 32 | - | 29 | 132 |
| sim-politics | 2 | 4 | 10 | - | 0 | 1 | 7 | 24 | 40 | 0 | 154 |
| sim-intel | 0 | 7 | 0 | 5 | - | 0 | 1 | 13 | 15 | 35 | 57 |
| sim-personnel | 1 | 0 | 0 | 1 | 0 | - | 3 | 5 | 1 | 0 | 0 |
| sim-ai | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 9 | 80 | 0 |

（2026-12-16，修正計數之後，見下面「計數修正」。修正前依序是 59、55、47、43、57、5、79。第 7 步政治第三批把 sim-politics 從修正後的 49 降到 25。第 6 步戰略武器部分把 sim-naval-air 從修正後的 68 降到 35。11 處直接寫國家庫存改走帳本方法後，sim-land 73 → 72、sim-naval-air 35 → 27、sim-intel 75 → 73。特殊計畫改歸政治那一批把 sim-land 降到 68、sim-politics 降到 24、sim-ai 降到 103。第 6 步戰略武器第二批把 sim-naval-air 從 27 降到 23，海空零星寫入那一批再降到 17。陸軍燃料帳本那一批把 sim-land 從 68 降到 53，第 4 步陸軍零星寫入那一批再降到 12。情報局改歸情報把 sim-intel 從 73 降到 56。情報的突襲那一批再降到 21。經濟的訓練佇列和研究那一批把 sim-economy 從 53 降到 35。師的所屬方法那一批把 sim-economy 從 35 降到 32、sim-intel 從 21 降到 18、sim-ai 從 103 降到 95。存讀檔段落改由 Core 讀寫那一批把 sim-intel 降到 13、sim-land 降到 10。AI 的建造寫入那一批把 sim-ai 從 95 降到 64，AI 的登陸與空降那一批再降到 42，AI 的外交、戰爭與投降那一批降到 0。這段括號裡其餘的數字都是修正前的算法。第 6 步海軍第二批、空軍兩批與第 7 步政治三批之後。空軍第二批之前 sim-naval-air 是 65。第 7 步政治第二批之前 sim-politics 是 90，第一批之前是 127，host 方法 171。第 6 步海軍部分之前是 135，host 方法 194。第 3 步之前 sim-intel 是 64，host 方法 115；第 5 步之前 sim-economy 是 57；第 4 步之前 sim-land 是 68、sim-politics 是 129；第 2 步之前的合計依序是 95、187、57、180、75、6、89。sim-personnel 改用視圖前是 19。`ledger calls` 是呼叫帳本方法的次數，`owner-method calls` 是呼叫別的領域所屬方法的次數，兩者都不算進跨領域寫入。）

## 延後效果的決定（計畫第 8 節第 1 題）

有些跨領域寫入要改成「階段裡先記下，階段結束才一起套用」才能拆開。改了以後，同一階段後面的國家會讀到舊值，所以結果會和以前不同，但仍然確定，1 和 8 執行緒一樣。

2026-12-16 Tim 的決定：接受這個差異，但全部留到最後一起做。

- 在那之前，每一步、每一批都必須結果不變：跑分矩陣和 master 逐位元相同，重播在 1 和 8 執行緒都通過。
- 要延後效果才能拆的部分先不動，各節寫「要等決定後另外做」的都屬於這一類：空襲、核打擊和飛彈對 `buildings` 的損傷、占領對建築和資源的損傷、腳本效果退出時對 `event_queue` 的寫入，以及 AI 改成送 Command。
- 結果不變的批次全部做完後，再集中處理這些，只重錄一次基準，並附上關鍵數字的前後比較。

## 陸軍的零星寫入（第 4 步）

這一批把陸軍剩下、可以照原樣立即寫入的規則改走所屬領域，結果位元相同：

- 只有陸軍規則在改、Core 只負責重置和存檔的欄位，改歸 sim-land（`WORLD_SUBFIELD_OWNERS`）：範本鎖 7 處（`template_locks.rs`）、每日精通 6 處（`unit_doctrine_mastery.rs`）、師的勳章 2 處（`unit_medals.rs`）、邊境戰爭 10 處（`border_war.rs`、`border_war/hour_and_state.rs`）。別的模擬 crate 只讀這些欄位，其他列的數字沒有變。邊境戰爭在 `war.conflicts` 底下，跟突襲、內戰放在一起，所以架構檢查多認一層：子欄位鍵可以寫成 `'conflicts.border_wars'`。
- 其餘改呼叫所屬方法（上面「所屬領域的方法」）：指揮點數 3 處（陸軍能力啟用與每日收費、頒發勳章）、戰爭支持度 1 處（陸軍能力的傷亡）、軍事精神的三種經驗 3 處、鐵道砲徵召後還原手動旗標 1 處、腳本範本 2 處、刪掉範本時的訓練和駐軍人力 2 處、輕戰車偵察的歷史型號和生產線 2 處、志願軍的緊張度 1 處、邊境戰爭事件 1 處。
- 戰爭支持度原本是 `(*ws - drop).max(0)`，改用 `cut_war_support` 是 `saturating_sub(drop).max(0)`。戰爭支持度不會是負的、`drop` 是正數，兩者只有在溢位時才不同，實際算出來的值一樣。
- 計數：sim-land 53 → 12（燃料帳本那一批之後），`owner-method calls` 3 → 18。其他 crate 不變，host 方法不變。

還沒拆、留待之後的部分：

- 陸戰對要塞的損傷（`combat/battle.rs` 2 處）屬於延後效果，放到最後一起做。
- `support_companies.rs`（傷亡回流）和 `supportive_scientists.rs` 的存檔讀寫各 1 處已改由 Core 讀寫（見下面「存讀檔段落改由 Core 讀寫」）；`world_view.rs` 的 8 處是借出別人欄位的視圖（每小時批次 3 處、燃料帳本 5 處）。

## 每小時階段的讀寫表

`python scripts/phase_table.py` 印出 `crates/core/src/sim/hourly.rs` 每一個階段會讀（R）和寫（W）哪些領域的欄位。腳本從每個階段呼叫的函式出發，沿著把 `w` 或 `world` 傳下去的呼叫找遍各 crate 的正式程式碼，用和架構檢查一樣的規則數 `w.欄位`、`world.欄位`。加 `--fields` 會再列出每個階段寫的欄位，以及欄位完全不重疊的兩個迴圈階段。

| 階段 | 頻率 | sim-land | sim-naval-air | sim-economy | sim-politics | sim-intel | sim-personnel | core | 腳本效果 | 函式數 |
| --- | --- | :---: | :---: | :---: | :---: | :---: | :---: | :---: | :---: | ---: |
| day start | 每天 | R | W | W | R |  |  | R |  | 137 |
| unit fuel | 每小時 | R | R | W | R |  | R | R |  | 126 |
| naval navigation | 每小時 |  | W | W | W |  |  | R |  | 303 |
| naval search and operations | 每小時 | W | W | W | W |  |  | W |  | 600 |
| air and carriers | 每小時 | R | W | W | W | R |  | W |  | 480 |
| air and naval losses | 每小時 |  | W |  | W |  |  | R |  | 2 |
| military deadlines | 每小時 | W | W | W | W | W | R | W | 有 | 896 |
| sea refuel deliveries | 每小時 |  | W | W |  |  |  | R |  | 8 |
| hourly supply demand | 每小時 | R | W | W | R |  |  | R |  | 119 |
| next boundary | 每小時 |  | W | W | R |  |  | R |  | 106 |
| land battle batch | 每小時 | W | W | W | W | W | R | W | 有 | 972 |
| naval support wear | 每小時 |  | W | W | R |  |  | R |  | 163 |
| refit port captures | 每小時 |  | W | W | W |  |  | R |  | 166 |
| air invasion preparation | 每小時 | R | W |  | R |  |  | R |  | 16 |
| border wars | 每小時 | W |  | R | W |  | R | R |  | 61 |
| day end | 每天 | W |  | W | W |  | R | R |  | 100 |

（2026-12-16，第 6 步海軍部分之後。英文階段名是腳本輸出裡的名字。）

- 呼叫是照名字找的：`use` 或路徑決定模組，沒有路徑的名字先找同檔、同模組、同 crate，方法呼叫取所有同名方法（超過 8 個就不追）。所以表可能比實際多。換了變數名、透過函式指標或欄位裡的閉包做的存取看不到，所以也可能漏。表是用來挑值得人工細看的階段，不能證明兩個階段可以並行。
- 碰到腳本效果（`crates/core/src/script/effect_dispatch*`）就停，在「腳本效果」欄標記，因為腳本效果什麼欄位都能改。其他欄只算階段自己的規則。
- 靜態資料 `st` 每個階段都讀、沒有人寫，不算。
- `hours()` 多了一個沒列在 `PHASES` 的呼叫，或 `PHASES` 裡的名字找不到函式，腳本會報錯並以 1 結束；`scripts/test_phase_table.py` 在現在的程式碼上檢查這兩件事，所以小時流程改了要一起更新表。
- 目前沒有腳本效果、欄位又完全不重疊的迴圈階段只有兩對：「next boundary」和「air invasion preparation」、「next boundary」和「border wars」。其他配對都有一邊寫了另一邊會讀或寫的欄位，最常見的是 `pools`、`naval` 和 `logistics`。

## 重播語料

拆分的每一步都要確認既有對局的走向不變。`scripts/replay_corpus.json` 列出固定的一組對局配方（國家、戰爭模式和文字命令列的步驟），`scripts/replay_corpus.py` 依配方錄檔並檢查每個錄檔在不同執行緒數下都能零分歧重播：

```powershell
python scripts/replay_corpus.py list
python scripts/replay_corpus.py record --exe 從master建置的aoww.exe
python scripts/replay_corpus.py check --exe 從這個分支建置的aoww.exe --threads 1,8
```

- `own` 開頭的三個用倉庫自帶的 `content/own`，任何電腦都能跑：訓練佇列與部署、三國混戰、歷史開局中途換玩家國家。
- `game` 開頭的三個用原版資料（`--data`、`AOWW_DATA_DIR` 或 `game-data/`），要用 `--features original-data` 建置的執行檔：德國歷史 180 天、日本混戰 120 天、蘇聯動態 150 天。沒有資料時報告 NOT_RUN。
- 錄檔放在 `--dir`，預設是 `AOWW_REPLAY_CORPUS` 或 `target/replay-corpus`，分成 `own/` 和 `game/` 兩個資料夾。`game/` 的錄檔含原版資料的存檔，不能放進倉庫、日誌或上傳。`check` 會重播兩個資料夾裡所有的 `.aowwrpl`，所以 `play --record` 錄下的試玩也可以放進去一起檢查。
- 要證明改動不影響結果，就用 master 的執行檔錄、用分支的執行檔檢查。別的版本錄的檔會帶警告照樣核對；存檔格式改過之後舊錄檔讀不回，要用 master 重錄。
- 原版資料錄檔長期放在哪裡還沒決定（拆分計畫的待決問題之一），所以預設先放在不進版控的 `target/`。

## 國家庫存帳

國家的兵力、燃料、飛機、船艦、運輸船和裝備庫存屬於 sim-economy，但戰鬥、內戰、流亡、突襲、投降都會動到它們。第 2 步把這些寫入集中到兩個檔案的帳本方法：

- `crates/country/src/pools/ledger.rs`：`PoolState` 的 `count_mut(Asset, 國家)`、`credit`、`debit`、`debit_floored`、`manpower_mut`、`fuel_mut`、`air_columns_mut` 等。`Asset` 列出飛機、船艦、潛艇和運輸船八種計數。
- `crates/world/src/ledger.rs`：`EquipmentState` 的 `stock_row_mut`、`captured_row_mut`、`train_stock_mut`、`named_stock_mut`、`take_division_equipment`、`assign_division_equipment` 等，以及兩個欄位要同時借出時用的 `captured_and_named_mut`、`named_garrison_and_stock_mut`。

帳本方法仍然立即寫入，呼叫端的先後順序和算式（`checked_add`、下限 0、合併）都沒改，所以模擬結果位元相同。

第 4 步加了兩組跟著庫存走的方法：`EquipmentState` 的 `set_division_deficit`、`clear_division_deficit`（師的裝備缺額），以及 `LogisticsState` 的 `train_lots_mut`、`replace_train_lots`（已知的列車批次）。sim-land 和 sim-politics 已改用它們，第 3 步也把 sim-intel 突襲裡的兩處缺額寫入改成這兩個方法。`equipment_designs`、範本鎖這些不是庫存的欄位不在帳本裡。

## 視圖的寫法

第一個示範是 `crates/sim-personnel/src/world_view.rs`：

- 模組叫 `world_view`，不叫 `view`，因為 `crate::view` 是留給畫面的名字，架構檢查不准葉 crate 引用它。
- `PersonnelMut` 放規則會改的欄位，`PersonnelRead` 放規則會讀的欄位，`split(w)` 一次借出兩者，兩邊不重疊。
- 只需要視圖的規則叫 `規則_in(&mut PersonnelMut, &PersonnelRead, ..)`。
- 原本的 `規則(w: &mut World, ..)` 保留成兩行的轉接，給還拿著整個 World 的呼叫端用。等呼叫端自己持有視圖後再刪除。
- 只有 `split` 這類函式會寫 `&mut w.別人的欄位`，所以跨領域寫入集中在一處，檢查也只算這幾處。
- 不搬欄位：`World` 結構、存檔位元組和每一筆寫入的先後順序都不變，所以模擬結果位元相同。

## 陸軍每小時批次的視圖

第 4 步把 Core `hours_batch` 原本就地切出的切片正式化成 `crates/sim-land/src/world_view.rs`：

- `LandMut` 是每小時戰鬥會改的部分：師、兩份控制權緩衝、戰術狀態、陸地要塞與要塞損傷，以及 `combat` 裡的每小時工作緩衝。
- `LandRead` 是同一段會讀的部分（靜態資料、日期、國家修正、研究、範本、補給、天氣、戰爭、空中優勢等），可以複製給平行的工作者。`tactic_world_view()` 和 `preferred_tactics()` 由它組出戰術環境。
- `split_hourly(w)` 一次借出兩者。`controller`（Core）和 `buildings.land_forts`、`land_fort_damage`（sim-economy）的可變借用集中在這裡，算進 sim-land 的跨領域寫入。
- 迴圈本體、平行切分和 `commit_hourly_batch` 的順序都沒改，所以結果位元相同。

## 陸軍燃料帳本的視圖

師和艦隊的燃料規則（`crates/sim-land/src/unit_fuel/`）改的是別的領域的帳本：`logistics.unit_fuel_buffers`、`unit_fuel_last_hour`、`repair_ship_fuel`（sim-economy）、`naval.fuel_activity` 和 `air.fuel_carry`（sim-naval-air）。照海空燃料的做法，這五個欄位由 sim-land `world_view.rs` 的 `split_fuel(w)` 一次借出成 `LandFuelMut`，讀的靜態資料放在 `LandFuelRead`：

- 改走視圖的有：燃料帳本的歸屬整理（`reconcile_unit_fuel_buffers`）、艦隊拆併時的燃料轉移（`transfer_unit_fuel_in`）、艦隊油量上限、退回國家的燃料（`return_unit_fuel_share`）、每小時補給與消耗（`prepare_unit_fuel_at_mode`）、海軍燃料活動的扣款（`pay_naval_fuel_activity_checked_in`），以及兩段存讀檔。
- 呼叫 host 和讀 World 其他部分的地方都在借出視圖之前或之後，位置和原本一樣；國家燃料仍用帳本方法 `fuel_mut` 寫，排在同樣的位置。原本收 `&mut World` 的函式保留原簽名，改成轉呼叫，所以寫入的先後和算式都沒變，結果位元相同。
- 計數：sim-land 68 → 53（20 處寫入改走視圖，`split_fuel` 的 5 個借用算進去）。

`train_queued_divisions` 不再碰 World 的欄位：它收一個不透明的呼叫端狀態 `W`，佇列、範本、人力和部署地的讀寫都經過 `TrainingHooks::views` 借出的 `PersonnelMut`、`PersonnelRead`（Core 傳 `world_view::split`）。每天的訓練進度和裝備抽取（sim-economy 的 `advance_training`）、首都和新師的部署仍是 Core 的回呼，因為它們需要整個 World。呼叫和寫入的先後順序照舊，所以結果位元相同。

## 經濟的視圖（第 5 步第一批）

`crates/sim-economy/src/world_view.rs` 照人事的寫法：

- `EconomyMut` 是經濟擁有的八個欄位：`logistics`、`supply`、`resources`、`buildings`、`production`、`commerce`、`equipment`、`pools`。
- `EconomyRead` 是這些規則會讀的 Core 欄位：靜態資料、日期、`controller`、`state_owner`、`alive`、`capital`。
- 不需要 host 回呼的規則已改成 `規則_in(&mut EconomyMut, &EconomyRead, ..)`，例如工廠轉換、授權生產、市場補貼、MIO、鐵路修復、補給比例和卡車磨損。原本收 `&mut World` 的函式留成轉接。
- 經濟的大部分規則（在 638 個收 World 的函式中有 254 個要寫）還會呼叫收 `&World` 的 host 方法，所以還不能只拿視圖。這些要等 host 方法改收視圖後分批處理。

第二批再改了 22 個只碰經濟狀態的規則：

- 存檔段落：建築目錄、裝備轉換、廠外建築、樞紐卡車、租借來源與命名經驗、授權、物流建築、資源權、補給公平、卡車磨損。
- 裝備的抽取與移轉（`draw_equipment_named`、`send_stock_equipment`、`send_named_model_stock`、內戰分家時的命名裝備）、建築目錄的取消與排序、租借按型號的產量、市場俘獲裝備入庫、MIO 研究隊、陸路貿易連線。
- 這些規則原本要呼叫收 `&World` 的讀取，所以加了只收那一塊狀態的版本：`aoww_world::shared_reads` 的 `equipment_design_any_of`、`named_equipment_kinds_of`，經濟自己的 `equipment_design_of`、`named_lend_lease_xp_valid_of`，以及給只讀不寫的呼叫者用的 `world_view::read`。原本收 `&World` 的函式改成轉接，行為不變。
- 還沒改的經濟規則多半要讀訓練佇列、空軍庫存、師或國家修正，或要走 host 回呼；它們要等那些領域的視圖或讀取方法到位。

第三批在人事、海空軍和政治的視圖到位後，再改了 9 條規則：

- `EconomyRead` 多了兩個只讀欄位：`country_mods`（`countries.country_mods`，人事重算的國家修正）和 `templates`（`training_state.templates`，人事的師編制）。經濟只讀它們，不寫。
- 裝備政策：`set_equipment_priority`、`set_equipment_policy`、`set_equipment_policy_mode`、`clear_incompatible_equipment_policies`，以及訓練中部隊的裝備升級 `upgrade_training_equipment`。
- 每月的工廠免費修復 `tick_free_repair`、據點易手時的卡車俘獲 `settle_captured_hub_trucks`、MIO 的資金 `add_mio_funds` 和 `earn_mio_funds`。
- 新加的只讀版本：`model_fits_of`、`preferred_equipment_of`、`validate_equipment_priority_of`、`mio_def_of`、`mio_size_up_cost_of`，以及 MIO 內部的 `mio_traits_of`、`mio_modifier_of`。原本收 `&World` 的函式改成轉接。
- 沒改的：訓練佇列的優先度與部署地（`queues.rs` 的 `set_priority`、`set_location`）改的是人事的 `training_state`，能源優先度（`set_energy_priorities`）改的是 `countries`，不是經濟自己的欄位，所以不收 `EconomyMut`。

第四批再改了 6 條規則，都跟師身上的裝備有關：

- `EconomyRead` 再加五個只讀欄位：`divisions`、`volunteer_deployments`（陸軍的師和隨志願軍出國的師）、`training`（人事的訓練佇列）、`garrison_equipment`（占領駐軍保留的裝備）、`aircraft_service`（空軍的飛機庫存與聯隊）。`EconomyRead::equipment_live_divisions` 列出身上有裝備的師。
- 師的裝備短缺對帳 `reconcile_equipment_deficits`、命名裝備對帳 `reconcile_named_divisions`、志願軍返國的裝備 `settle_volunteer_return_equipment`、師的裝備損失 `lose_division_equipment_reconciled`、租借來源的對帳與登記 `reconcile_in_batch`、`note_in_batch`。
- 新加的只讀版本：`division_equipment_required_of`、`division_equipment_held_of`、`division_equipment_missing_from`、`deficit_missing_of`，以及租借持有量的 `lend_lease_holdings_in`。原本收 `&World` 的函式改成轉接。
- 還沒改的經濟規則幾乎都要走 host 回呼（例如補充裝備要問師在不在海上、空運中），或要寫別的領域的欄位（租借經驗寫陸軍和空軍的經驗值），要等 host 方法改收視圖，或等延後效果一起做。

經濟的 host 方法批次只做結果不變的部分，`EconomyHost`、`EconomyEquipmentHost` 和 `EconomyProductionHost` 從 179 個方法減到 132 個，跨領域寫入不變（53）：

- 39 個在 Core 裡只是轉呼叫 sim-economy 自己的函式（例如貿易船隊需求、燃料上限、能源報表、授權費用與生產速度、卡車磨損的取樣與結算），或 `aoww_world` 的 `inspection`、`shared_reads`、`is_ally`、`same_faction`，現在直接呼叫。只有 Core 實作這些 trait，所以行為不變。`license_civs_paid` 和 `licensed_equipment_production_speed` 留著，因為呼叫端只拿到 `EconomyProductionHost`。
- 8 個純讀取搬進 `aoww_world::shared_reads`，改收它讀的那一塊狀態：師在不在海上（`logistics.transit.sailings`）、在不在空降途中（`air.airborne_runtime.flights`）、有沒有被突襲佔用（`war.conflicts.active_raids`）、飛機設計的性能（`air.air_service.aircraft_design_profiles`）、飛彈庫存（`strategic.missile_stock`）、飛彈型號是否有效、裝甲型號（`equipment.equipment_designs`）和地圖邊長。sim-land、sim-naval-air、sim-intel 原本的函式改成轉呼叫，本體照舊。
- 跟著用不到的 `host` 參數也拿掉了，收 World 的經濟函式中不帶 host 的從 279 個增加到 299 個。要寫的規則裡有 10 條因此不再碰 host：`upgrade_equipment`、`request_license_access`、`reply_license_access`、`state_production_licensing`、`loss_hub_trucks`、`resize_hub_trucks` 只寫經濟自己的欄位，下一批可以改成視圖（要在 `EconomyRead` 加上空降航班、意識形態、戰爭和外交的只讀欄位）；`draw_missile_stock`、`draw_cargo_missiles`、`state_missile_lend_lease_origins` 會改戰略武器的飛彈庫存與來源，`draw_cargo_aircraft` 會改空軍的飛機庫存，要多借那一塊可變狀態或等延後效果。
- 留下的 host 方法大多需要整個 World：腳本（`mio_effects`、`mio_trigger`、`script_trigger`，卡住 86 條要寫的規則）、空軍庫存的來源（`aircraft_inventory`，要海空軍的規則）、海峽通行（`sea_edge_allowed`，會跑腳本條件），以及要寫別的領域的回呼。

第五批把 host 方法批次解開的 6 條只寫經濟的規則改成收視圖，結果不變：

- `EconomyRead` 再加八個只讀欄位：`aircraft_design_profiles`、`airborne_flights`（空軍的飛機設計和空降途中的航班）、`naval_designs`（海軍的艦艇設計）、`ideology`（政治的意識形態）、`faction_leader`（外交的陣營領袖）、`wars`、`game_rules`（Core 的 `session.game_rules`）和 `script_military_hour`（Core 的 `event_queue`，腳本效果執行中的軍事小時）。`EconomyRead` 也有 `military_hour`、`game_rule` 和 `same_faction` 三個讀取方法。
- 改成 `規則_in` 的規則：裝備自動升級 `upgrade_equipment`、授權的申請和回覆 `request_license_access`、`reply_license_access`、授權的存檔段落 `state_production_licensing`、樞紐卡車的損失和調整 `loss_hub_trucks`、`resize_hub_trucks`。原本收 `&mut World` 的函式留成轉接。
- 新加的只讀版本：`aoww_world` 的 `military_hour_of`、`same_faction_of`、`shared_reads::game_rule_of`，經濟的 `can_request_production_license_in`、`has_license_access_of`、`production_licensing_valid_of`，以及授權檢查內部用的 `licensed_origin_of`、`licensed_mio_is_buyer_bound_of`、`licensed_foreign_equipment_snapshot_of`、`licensed_design_mio_valid_of`、`license_local_matches_of`。原本收 `&World` 的函式改成轉接。
- 跨領域寫入和 host 方法數都不變（53、132），因為這些規則本來就只寫經濟自己的欄位；改的是編譯器能檢查它們只碰借出的狀態。

## 所屬領域的方法

有些規則寫在經濟模組裡，實際上只改別的領域的狀態，例如禁運、市場准入（外交）、租借的戰爭貢獻（戰爭）、租借飛彈的來源批次（戰略武器）和訓練佇列一段的優先度與部署地（人事）。第 5 步把這些改動放到該狀態型別自己的方法，集中在 `crates/world/src/owner_methods.rs`：

- `DiplomacyState::set_embargo`、`open_market_access`
- `WarState::add_war_contribution`、`cut_war_contribution`
- `StrategicWeaponsState::draw_missile_origins`、`take_missile_stock`、`add_missile_origins`
- `TrainingState::training_run_mut`
- 第 6 步空軍部分加上：`LogisticsState::add_supply_disruption`、`carry_train_loss`（空襲造成的補給中斷和列車損失），`CombatScratch::add_front_province`（傘兵落地的戰線），`PeopleState::set_exile_air_crews`（飛機補充失敗時還原流亡空勤人員）
- 空軍第二批加上：`CountryRuntime::add_weekly_bombed`、`add_weekly_convoys_lost`、`decay_bombing_war_score`（每週轟炸和船隊損失統計、轟炸戰爭分數的每月遞減），`WarState::cut_first_war_contribution`（遞減時扣戰爭貢獻的第一筆），以及放在 `aoww-country` 的 `ExperienceState::spend_command_power`、`refund_command_power`（空降飛行付出和退還指揮點數；`ExperienceState` 不在 `aoww-world`，方法寫在 `crates/country/src/experience/owner_methods.rs`）
- 第 7 步特殊計畫那一批加上：`SpecialProjectState::wreck_facilities_at`（核打擊毀掉省份裡的設施）、`repair_damaged_facility`（AI 修復設施）、`bind_support_scientist`、`unbind_support_scientist`、`keep_support_bindings`（陸軍規則裡的支援科學家綁定）。這是子欄位的方法，呼叫寫成 `w.strategic.special_projects.方法(..)`，在 `OWNER_METHODS` 以 `('strategic', 'special_projects')` 為鍵
- 第 6 步戰略武器第二批加上：`WarState::drop_raid_cargo_wings`（核打擊毀掉地面聯隊時從突襲貨物移除）、`for_each_raid_missile_origins`（重置飛彈擁有國時清理突襲攜帶飛彈的來源），`Commerce::for_each_passing_missile_origins`（同上，清理途中租借船貨的飛彈來源），以及放在 `aoww-country` 的 `PoliticsState::cut_war_support`（核打擊落地前扣受害國的戰爭支持度；方法寫在 `crates/country/src/owner_methods.rs`）
- 第 6 步海空零星寫入那一批加上：`CountryRuntime::add_tension_generated`（派遣空軍志願軍時記下派遣國造成的世界緊張度）、`LogisticsState::supply_by_sea`（海上補給送到港口，提高補給中心的補給並標成海路連通），以及 `ExperienceState::spend_navy_experience`（船艦設計和建造工單付海軍經驗，3 處）
- 情報局歸屬那一批加上：`PeopleState::clear_agency_collaboration_with`（清除國家合作時刪掉該國情報局的合作清單，以及其他情報局對它的合作）
- 情報的突襲那一批加上：`ConflictState` 的突襲佇列方法 `raid_mut`、`raid_by_id_mut`、`take_raid`、`put_raid_back`、`record_raid`、`forget_raid_history_of`（在 `OWNER_METHODS` 以 `('war', 'conflicts')` 為鍵），`AirState::add_raid_cargo_wing`、`remove_wing`、`lose_wing_planes`、`restore_wing_mission`，`StrategicWeaponsState::return_nuclear_stock`、`draw_nuclear_stock`、`reset_nuclear_of`，`ArmyCommandState::drop_division_from_armies`、`return_division_to_army`，以及 `ExperienceState::refund_command_power_capped`
- 第 4 步陸軍零星寫入那一批加上：`ExperienceState::spend_army_experience`（軍事精神付陸軍經驗），`AirState::spend_air_experience`（軍事精神付空軍經驗），`TrainingState::set_recruit_manual`、`add_template`、`drop_training_of_template`（鐵道砲徵召後還原手動旗標、腳本給的範本、刪掉範本時清掉它的訓練），`OccupationState::clear_garrison_manpower`，`EventQueueState::queue_event`（邊境戰爭的事件），`EquipmentState::allow_designs_without_tech` 和 `ProductionState::assign_unset_tank_lines`（新遊戲的輕戰車偵察歷史型號與生產線）。指揮點數、戰爭支持度、緊張度和海軍經驗沿用已有的方法
- 經濟的訓練佇列和研究那一批加上：`TrainingState::set_recruit_manual`、`queue_training`、`insert_training`、`replace_training_queue`、`clear_training_origin_sender`、`push_template`（招募、訓練段加一師、殖民地範本、裝備重整重寫佇列、移除租借來源），以及放在 `aoww-country` 的 `ResearchState::set_tech_manual`、`set_research_slot`、`take_research_slot`、`ensure_research_slot`、`spend_research_bonus`（MIO 規則開始、更換和取消研究，用掉一次研究加成；方法寫在 `crates/country/src/owner_methods.rs`）
- 師的所屬方法那一批加上：`DivisionOwnerMethods`，師的清單（`Vec<Division>`）的方法組，寫在 `crates/world/src/division_owner_methods.rs`。師沒有自己的型別，所以方法放在一個 trait 上，替 `Vec<Division>` 實作；呼叫寫成 `w.divisions.方法(..)`，要先 `use aoww_world::DivisionOwnerMethods`。架構檢查把 `pub trait` 裡宣告的方法也當成所屬方法
- AI 的建造寫入那一批加上：`BuildingState::repair_infra_damage`、`raise_infra_bonus`、`repair_factory`、`repair_land_fort`、`convert_factory`、`add_state_building`、`add_fort_level`（完工和修復建築、工廠改建），`ProductionState::take_build_queue`、`set_build_queue`、`push_build_project`、`prepend_build_projects`、`set_build_manual`（取出和放回建造佇列、排入修復工程）
- AI 的登陸與空降那一批加上：`AirState::remove_air_invasion_divisions`、`drop_air_invasion`（從空降計畫拿掉師、取消空降計畫），`NavalState::drop_naval_invasion`（取消登陸計畫）
- AI 的外交、戰爭與投降那一批加上：`DiplomacyState::add_guarantee`、`remove_guarantee`、`expire_truces`，`FactionState::clear_joined_day`、`clear_faction_rules`，`WarGoalState::set_justifying`，`Statecraft::ease_world_tension`，`WarState::log_war`、`retain_war_log`、`forget_goal_origins_between`，`PoliticsState::spend_political_power`（寫在 `aoww-country`），`EventQueueState::log_event`，`CountryRuntime::set_construction`、`set_last_war`、`take_construction_target`、`clear_construction_progress`，`OccupationState::raise_state_compliance`、`set_state_compliance_owner`。Core 的 `controller`、`state_owner`、`alive`、`capital` 是一般的 `Vec`，方法放在 `crates/world/src/core_owner_methods.rs` 的三個 trait 上（`set_holder`、`reassign_holders`、`mark_dead`、`seat_capital`），做法和師的清單相同

這樣擁有那個狀態的領域在一個檔案就看得到外面怎麼改它。方法本體就是原本的程式，仍然立即寫入、照呼叫端的順序，所以結果位元相同。這些呼叫不算跨領域寫入，另外算在表裡的 `owner-method calls`（目前 sim-economy 29 次，sim-naval-air 24 次，sim-intel 35 次，sim-land 18 次，sim-ai 80 次），所以總數下降不代表寫入消失，而是改成經過擁有者的方法。

## 情報的視圖與 host 方法

第 3 步只做結果不變的部分：

- `IntelHost` 從 115 個方法減到 57 個。只讀共用資料的函式（飛機批次、艦載機所屬艦、飛彈據點、海路搜尋、國家修正來源、空軍預備等）原樣搬進 `aoww-world`（`shared_reads`、`sea_paths`、`id_hash`），原本的路徑改成重新匯出，所以 sim-intel 直接呼叫，不必經過 host。需要 sim-naval-air 的檢查合併成一次詢問：`covert_strike_wing_error`、`raid_ship_origin`、`carrier_raid_wing_ready` 放在 sim-naval-air，判斷順序和錯誤文字照舊。
- `crates/sim-intel/src/world_view.rs` 的 `IntelMut`（`intel`、`people.agency`、`air`）和 `IntelRead`（`alive`、`wars`）照前面的寫法。密碼進度、情報網和國家清理、聯隊經驗改成 `規則_in` 只改借出的欄位。
- 突襲對 `war.conflicts` 的寫入（`raids/execution.rs`、`raid_returns.rs`）仍然立即寫，沒有改成延後的效果。後來在「情報的突襲」那一批改成所屬方法，照樣立即寫入，所以不必延後；對 `air`、`strategic`、`army_command` 的寫入也在那一批改成所屬方法。

## 海軍的視圖與 host 方法（第 6 步第一批）

第 6 步先做海軍，只做結果不變的部分，空軍和戰略武器另外做：

- `war.zones` 和 `logistics.transit` 改歸 sim-naval-air（見上面的欄位歸屬），sim-naval-air 對它們的寫入不再算跨領域。sim-politics 內戰時改 `logistics.transit` 的兩處，從寫經濟改成寫海空，總數不變。
- `NavalAirHost` 和 `NavalAirLogisticsHost` 少了 12 個方法。這些方法在 Core 裡只是轉呼叫 sim-naval-air 自己的函式（獨立艦燃料的分出、併入、結算和比例，海路導航與護航航線的搜尋）或 `aoww_world::sea_paths`，現在 sim-naval-air 直接呼叫。`convoy_raid` 是純計算，原樣搬到 `air_navy::navy_ops`。
- `crates/sim-naval-air/src/world_view.rs` 的 `NavalFuelMut`（`logistics.repair_ship_fuel`、`logistics.unit_fuel_buffers`）和 `NavalRead`（靜態資料、`naval`、`alive`）照前面的寫法。獨立艦燃料的分出、併入、換主人、遺失和補給請求只改借出的帳。原本夾在寫入之間的 host 讀取（艦隊和艦艇的耗油、港口、當地補給）不讀這兩本帳，所以先算好再借出，寫入的順序和數值都不變。

## 登陸、海軍將領與海上加油（第 6 步海軍第二批）

第二批照第一批的寫法，仍然只做結果不變的部分：

- `world_view.rs` 新增 `LandingMut`（`divisions`）和 `NavyLeaderMut`（`naval`、`people`、`politics.political_power`、`diplomacy.factions`，讀取用 `NavyLeaderRead`）。登陸作戰的登船、運輸艦損失、折返、上岸和留在海上，海軍將領的特質變更、招募、任命和解職，都只改借出的欄位。原本夾在寫入之間的 host 讀取先算好再借出，寫入的順序和數值不變。
- `sea_refuel.rs` 把油送進艦隊的那一段改用第一批的 `NavalFuelMut`。
- `NavalAirHost` 少了 5 個方法：`army_leader_available`、`timed_unit_leader_trait_active`、`timed_unit_leader_traits_valid`、`push_generated_navy_character`、`generated_navy_leaders_valid`。`army_leader_available` 改呼叫原本就在 `aoww_world::inspection` 的同名函式；兩個限時特質的讀取是純讀取，原樣搬進 `aoww_world::shared_reads`；後兩個搬進 sim-naval-air 的 `navy_leader_recruit`。Core 原本的路徑改成重新匯出，sim-politics 用的 `PoliticsHost` 版本不受影響。
- 合成世界沒有具名的艦艇和海軍將領，所以將領特質、招募和任命的改動只有契約測試涵蓋，要靠實際資料的重播確認。

還沒拆、留待之後的部分：

- 核打擊對建築的損傷（`nuclear_strikes.rs`）和其他空襲、飛彈對 `buildings` 的寫入，要改成延後的效果才能拆，結果會變，要等決定後另外做。
- 海上補給對 `logistics.hub_supply` 和 `rail_connected` 的 2 處寫入（`sea_supply.rs` 的 `deliver_sea_supply_projection`）這一批沒有改，後來在海空零星寫入那一批改成 `LogisticsState::supply_by_sea`。這兩個欄位屬於經濟，換成視圖只是把同樣的 2 處寫入搬進 `world_view.rs`，計數不會下降；真正拆開要讓經濟自己收下送達的補給，那會改到 sim-economy，不在這一批。
- `host.is_ally`、`army_ability_hour`、`unit_leader_has_trait`、`division_amphibious_movement`、`detach_from_plans` 和 `faction_theaters_valid` 仍走 host：前兩個空軍也在用，留給空軍那一批；`faction_theaters_valid` 屬於 sim-politics；其餘要等陸軍的讀取方法到位。
- 港口打擊的 host 往返（`naval_strike`、`port_strike`、艦艇防空等）已在空軍那一批拆掉，見下一節。

## 空軍的視圖與 host 方法（第 6 步第二批）

同樣只做結果不變的部分：

- `NavalAirHost` 和 `NavalAirLogisticsHost` 再少 12 個方法（182 → 170）。神風攻擊、海軍和港口打擊、艦艇空襲分數與防空比例、偵察範圍、機場所在省份、鐵路中斷係數和突襲距離，在 Core 裡都只是轉呼叫 sim-naval-air 自己的函式或只讀共用資料。偵察範圍的本體搬進 `air_recon`，鐵路中斷係數搬進 `air_navy::air_ops`，突襲距離搬進 `aoww_world::shared_reads`（sim-intel 原路徑改成重新匯出），機場位置直接用 `air_base_location_static`。傘兵航程和航線函式本來就沒用到 host，參數拿掉了。
- `world_view.rs` 加上 `AirportFuelMut`（`logistics.airport_fuel_buffers`）和 `AirRead`（靜態資料、`day`）。機場燃料的消耗、遺失、容量和補給只改借出的帳。補給時從國家燃料帳扣款仍照原順序呼叫 `debit_national`，扣到的量先記下再一次補進機場，因為判斷機場是否有效和扣款都不讀機場燃料帳，寫入的數值和順序不變。
- 空襲的補給中斷和列車損失、傘兵落地加入戰線、飛機補充失敗時還原流亡空勤人員，改成上一節列的所屬領域方法，本體就是原本的程式。

還沒拆、留待之後的部分：

- 空襲、核打擊和飛彈對 `buildings` 的損傷仍立即寫入。改成延後的效果結果會變，要等決定後另外做；戰略武器也另外一個 PR。
- 戰爭分數、傘兵、空運補給和指揮點數的寫入在下一批（見下一節）。

## 戰爭分數、傘兵、空運補給與指揮點數（第 6 步空軍第二批）

仍然只做結果不變的部分，sim-naval-air 跨領域寫入 65 → 55：

- **戰爭分數**（`air_war_score.rs`）：每週轟炸量和船隊損失改呼叫 `CountryRuntime` 的所屬方法。轟炸戰爭分數的每月遞減改成 `decay_bombing_war_score`，它照原本的順序逐列扣減、刪掉歸零的列，並回傳每列扣了多少；呼叫端再依同樣的順序用 `cut_first_war_contribution` 扣戰爭貢獻。原本兩者交錯寫入，但每列扣多少只看經濟和該列分數，不讀戰爭貢獻，所以分開後數值和順序都不變。扣減仍只改第一筆相符的列，和原本一樣，不必先確定沒有重複列。
- **傘兵**（`paradrop.rs`）：起飛時讓師脫離命令、落地、貨物損失削減兵力，改成只改 `LandingMut`（海軍第二批的 `divisions` 視圖）的 `lift_in`、`set_down_in`、`keep_personnel_in`。需要的讀取（落地組織度、補給寬限、損失比例）都先算好。
- **空運補給**（`air_transport.rs`）：`world_view.rs` 新增 `AirSupplyMut`（經濟的 `supply` 和海空自己的 `air.supply_drops`）。重新套用仍有效的空投時，先算好每個省份的上限再一次寫入；每個省份只出現一次，需求函式也不讀 `supply`，所以數值不變。新空投的存檔和補給增加改成 `deliver_in`，順序照舊。
- **指揮點數**（`paradrop.rs`、`airborne_flight.rs`）：付出和退還改呼叫 `ExperienceState` 的所屬方法。
- 同幾個檔案裡對國家燃料和人力庫存的直接寫入改用既有的帳本方法（`debit_fuel`、`manpower_mut`），本體相同。這幾處原本沒被計數，原因見下面。

計數的已知盲點：架構檢查的正規表示式遇到參數裡還有括號的呼叫（例如 `w.pools.fuel.get_mut(owner.index())`）就停下，不會把它算成寫入。這一批改到的檔案裡有 5 處是這樣（燃料 2、指揮點數 2、人力 1），已經改成帳本或所屬方法；其他檔案（例如 `air_defense.rs` 對 `pools` 的寫入）還有同樣的情況。這個盲點已在下一節修正。

合成世界的聯隊沒有飛機燃料資料，不會真的空降或空投，所以傘兵、空運補給和指揮點數這幾條路徑主要靠合約測試和真實資料比對。

還沒拆、留待之後的部分：

- 空襲、核打擊和飛彈對 `buildings` 的損傷（改成效果會改結果，等決定）。
- `training_missions.rs` 對 `experience.army_training_divisions` 的 1 處寫入是存檔讀寫，不是規則；海上補給的 2 處後來在海空零星寫入那一批改成所屬方法。


## 核打擊、飛彈與轟炸對建築的損傷（第 6 步戰略武器部分）

仍然只做結果不變的部分，sim-naval-air 跨領域寫入 68 → 35（修正後的算法）：

- `world_view.rs` 新增 `StrikeDamageMut`：經濟的 `buildings`，和海空自己的 `strategic.nuclear_building_damage`（核打擊拿掉、還沒修回的等級）。
- 核打擊拿掉建築等級（`take_nuclear_levels_in`）、記下損傷（`record_nuclear_damage_in`）、把要塞夷平（`raze_land_forts_in`），以及修回一級（`restore_nuclear_level_in`、`consume_nuclear_damage_at_in`），都只改借出的欄位。
- 飛彈命中對要塞和工廠的損傷改成 `strike_missile_buildings_in`。
- 轟炸整級拿掉工廠和要塞改成 `take_bombed_levels_in`。
- 損傷仍然立即寫入。原本夾在寫入之間的讀取（海軍基地和補給中心等級、州的控制者）不讀 `buildings`，所以先算好再借出。host 回呼（`refresh_infra_at`）在歸還視圖之後才呼叫，位置和原本一樣在寫入損傷之後、記錄損傷之前，所以寫入的數值和順序都不變。

還沒拆、留待之後的部分：

- 核打擊對 `politics.war_support` 和 `war.conflicts` 的寫入、飛彈重置時對 `war.conflicts` 和 `commerce.lend_lease` 的寫入，已在第二批改成所屬領域的方法（見「所屬領域的方法」），sim-naval-air 27 → 23。方法本體就是原本的程式，呼叫的位置和順序不變。
- 建築損傷改成延後的效果會改變結果，照計畫第 8 節第 1 題的決定放到最後一起做。
- `air_defense.rs`、`missile_sites.rs` 對 `buildings` 的寫入是存檔讀寫，不是規則。

## 海空剩下的零星寫入（第 6 步）

結果不變的部分做完之前不做延後的效果，這一批把海空剩下、可以照原樣立即寫入的規則改成所屬領域的方法：

- 派遣空軍志願軍時記下派遣國造成的緊張度（`air_volunteers.rs`）改呼叫 `CountryRuntime::add_tension_generated`。
- 船艦設計和建造工單付的海軍經驗（`designs.rs` 1 處、`work_orders.rs` 2 處）改呼叫 `ExperienceState::spend_navy_experience`。
- 海上補給送到港口（`sea_supply.rs`）改呼叫 `LogisticsState::supply_by_sea`，補給量照原本的算式在呼叫端算好。
- 計數：sim-naval-air 23 → 17，`owner-method calls` 19 → 24。方法本體就是原本的程式，呼叫的位置和順序不變，所以結果位元相同。

還沒拆、留待之後的部分：

- 剩下的 9 處不是規則：`air_defense.rs`、`missile_sites.rs`、`nuclear_strikes.rs`、`repair_ship_fuel.rs`、`training_missions.rs` 的存檔讀寫，以及 `naval_assessment.rs` 測試用的 `seed_for_test`。另外 8 處是 `world_view.rs` 借出別人欄位的視圖，本來就該留著。
- 建築損傷和占領的寫入要改成延後的效果，結果會變，照計畫第 8 節第 1 題的決定放到最後一起做。突襲對 `war.conflicts` 的寫入後來在「情報的突襲」那一批改成所屬方法，不必延後。

## 計數修正（2026-12-16）

架構檢查原本用一條正規表示式讀 `w.欄位` 後面的呼叫鏈，參數裡只要還有括號就停下，所以 `get_mut(owner.index())`、`retain(|r| w.wars.at_war(r.a, r.b))` 這類寫入沒被算到。另一方面它把迭代器的 `take(n)` 當成寫入。改成 `field_chain` 逐段讀整條鏈之後：

| crate | 修正前 | 修正後 | 新算到的寫入 | 不再誤算的讀取 |
| --- | ---: | ---: | ---: | ---: |
| sim-land | 59 | 73 | 14 | 0 |
| sim-naval-air | 55 | 68 | 13 | 0 |
| sim-economy | 47 | 53 | 8 | 2 |
| sim-politics | 43 | 49 | 6 | 0 |
| sim-intel | 57 | 75 | 18 | 0 |
| sim-personnel | 5 | 5 | 0 | 0 |
| sim-ai | 79 | 104 | 25 | 0 |

上限一次調到修正後的數字，Rust 程式沒有改，模擬結果不變。sim-economy 少掉的 2 處是補給網路對 `st.naval_bases`、`st.hub` 的 `iter().take(n)`，只是讀取。host 方法數、帳本呼叫和所屬方法呼叫的計數都沒有變。

同時找到 11 處其他領域直接寫國家庫存的地方，列在 `STOCK_LEDGER_BACKLOG`：`army_hq.rs` 1 處（`named_inventory`）、`air_defense.rs` 5 處（各機種飛機數）、`naval_invasion.rs` 1 處和 `sea_refuel.rs` 2 處（運輸船、燃料）、`intel_preparation.rs` 2 處（`stockpiles`、`named_inventory`）。

這 11 處後來都改成帳本方法，清單清空：飛機數和 `sea_refuel.rs` 清掉國家時的運輸船用 `count_mut`（保留原本的 `saturating_sub(...).max(0)`），兩棲登陸沉船用 `debit`（原本就是 `-=`），海上加油的燃料用 `fuel_mut`，情報準備退還的裝備用 `stock_mut` 和 `named_stock_mut`。`army_hq.rs` 清掉沒有裝備的師，用新增的帳本方法 `drop_empty_division_equipment`，做的事和原本的 `retain` 相同。寫入的時間點、順序和算式都沒變，所以結果不變。跨領域寫入上限跟著調低：sim-land 73 → 72、sim-naval-air 35 → 27（第 6 步戰略武器部分先把它從 68 降到 35）、sim-intel 75 → 73。

## 政治的視圖與 host 方法（第 7 步第一批）

第 7 步先做結果不變的部分，改變結果的效果延後要等決定後另外做：

- `PoliticsHost`、`PoliticsOccupationHost` 和 `PoliticsMilitaryHost` 從 171 個方法減到 154 個。拿掉的 17 個在 Core 裡只是轉呼叫 sim-politics 自己的函式（目標決議的修正數值、學說熟練度的存入和取用、互不侵犯條約的解除與能否撕毀）、`aoww_world::inspection`（州、被俘將領、將領能否任用、互不侵犯期限）、`aoww_world::shared_reads`（艦載機聯隊、遊戲規則、裝備設計、海上加油預留的船隊、武官修正、穩定度）或 `aoww_logistics::fuel`，現在 sim-politics 直接呼叫。跟著用不到的 `host` 參數也拿掉了。
- `crates/sim-politics/src/world_view.rs` 的 `SpecialProjectsMut`（`strategic.special_projects`）和 `SpecialProjectsRead`（靜態資料、`controller`、`people`），以及 `BranchExperienceMut`（`experience`、`air.experience`）和 `BranchExperienceRead`（靜態資料、`alive`、國家修正）照前面的寫法。突破點數、科學家經驗和等級、科學家紀錄、設施的增減、計畫進度、存讀檔和國家重置，以及海空經驗的累積、加減、每日增加和學說花費，都改成 `規則_in` 只改借出的欄位。夾在 host 呼叫之間的寫入（開始、取消、指派、招募、完成、占領設施、每日步驟）拆成先用 World 檢查和讀取，再用一個只改特殊計畫狀態的 `_in` 寫完，寫入的順序和數值都不變。
- 特殊計畫的狀態雖然在 `strategic` 底下，但主要是 sim-politics 在改。Tim 決定把它改歸政治，見後面「特殊計畫改歸政治」。

還沒拆、留待之後的部分：

- 內戰、流亡政府、和約、將領、裝備市場和玩家指令紀錄在第二批改成視圖，見下一節。
- 占領對建築和資源的損傷（`occupation.rs`）、腳本效果退出時對 `event_queue` 的寫入，要改成延後的效果才能拆，結果會變，要等決定後另外做。

## 內戰、流亡、和約與將領（第 7 步政治第二批）

第二批仍然只做結果不變的部分，sim-politics 的跨領域寫入從 90 降到 43，host 方法不變（154）：

- `world_view.rs` 新增 `ForcesMut`（`divisions`、`army_command`、`air`、`naval`、`logistics.transit`、`training_state.templates`，讀取用 `ForcesRead`：靜態資料、`controller`、國家修正）和 `CountryBooksMut`（Core 的 `alive`、`capital`、`countries`，讀取用 `CountryBooksRead`：靜態資料、`controller`、`state_owner`）。內戰分家和繼承的部隊、空軍聯隊、艦隊、運輸中的部隊、海上運補、燃料零頭、師範本和將領指派，流亡時的撤退部隊、軍隊、前線和聯隊改駐，和約的部隊解散、國家存活和首都，以及將領解職、晉降和退休時清掉的軍隊與集團軍指揮官，都只改借出的欄位。
- 這些寫入原本夾在 host 呼叫之間，所以視圖是在每段寫入當下借出、寫完就還，host 呼叫照舊拿整個 World，寫入的順序和數值都不變。只有一處先算後寫：內戰時母國首都要不要搬，原本在設定叛軍首都之後才讀母國首都；兩國不同，叛軍首都的寫入不影響這個讀取，所以改成先算好。
- 裝備市場記住的租借 IC（`commerce.equipment_market.leased_ic`）改用 `LeasedIcMut`，玩家指令紀錄（`session.player_command_journal`）改用 `PlayerJournalMut`，各自只借出那一塊。
- 流亡將領的 `gie_army_leader_levels.clone().iter().take(8)` 原本被計數規則誤算成一次寫入（`take`），先複製到區域變數後不再誤算，行為相同。
- 和約對 `countries.bombing_war_score` 的清理（轟炸戰爭分數）也改經過 `CountryBooksMut`。這一處原本因為閉包裡有括號沒被計數規則數到，空軍那一批要改的戰爭分數寫入在 sim-naval-air，兩邊不重疊。
- 自有資料包沒有發動內戰的腳本，所以內戰的分家和繼承只有契約測試涵蓋。和約在合成對局的三國混戰裡會走到（重播語料 `own-chaos` 有一場和談），流亡政府和將領變動是否走到沒有確認。這些都要靠實際資料的重播確認。

還沒拆、留待之後的部分：

- 內戰在觸發條件和腳本效果前後暫存、還原 `event_queue.script_from`（4 處），以及省份修正、占領交還控制權、國家重置、選舉、勝利點、決議和陣營的 Core 欄位寫入，在第三批改成視圖，見下一節。

## 事件佇列、省份修正、國家重置、選舉、決議與陣營（第 7 步政治第三批）

第三批仍然只做結果不變的部分，sim-politics 的跨領域寫入從 49 降到 25（修正後的計數；用修正前的算法是 43 降到 23），host 方法不變（154）：

- `world_view.rs` 新增三個小視圖：`EventQueueMut`（Core 的 `event_queue`）、`ProvinceModifiersMut`（`state_grid.province_modifiers`，讀取用 `ProvinceModifiersRead`：靜態資料、`controller`）和 `ControlMut`（`controller`）。
- 內戰判斷保留哪些將領和科學家時、內戰分家後執行腳本效果時，以及任務完成執行 `complete_effect` 時，把 `FROM` 設進 `event_queue.script_from`（和 `script_from_state`），執行完再還原。這些寫入原本就在 host 呼叫前後立刻寫，現在每次寫入當下借出 `EventQueueMut`、寫完就還，時間點和數值都不變，沒有延後任何效果。換國策樹時補上舊通知的國策 id（`event_queue.events`）也走同一個視圖。決定延後的是「腳本效果退出時對 `event_queue` 的寫入」，這一批沒有碰。
- 將領的 `add_province_modifier`／`remove_province_modifier` 和省份修正的存讀檔改經過 `ProvinceModifiersMut`。
- 國家重置清掉的範本戰鬥紀錄、首都和動態國家的原國，選舉的初始化、腳本設定和改選，決議獎勵加到國家修正，加入陣營時歸零、腳本加減的陣營影響力，勝利點的增減，以及有限和約清掉的轟炸戰爭分數，都改經過第二批的 `CountryBooksMut`。原本在寫入中途讀的 `w.day` 先放進區域變數，值相同。
- 陣營戰區編號（`army_command.next_faction_theater_id`）的遞增和存讀檔改經過 `ForcesMut`。
- 占領交還控制權（`return_control`）的控制者改經過 `ControlMut`。誰的師要撤回首都原本是邊改邊判斷；判斷只讀外交、首都、控制者和那個師自己的位置與所屬，撤回只改那個師的位置和行軍，所以改成先找出所有要撤回的師、再依原順序用 `ForcesMut` 撤回，結果相同。
- 計數規則看不到參數裡有括號的寫入（例如 `get_mut(country.index())`）。這一批順手把 sim-politics 這類寫入也改成視圖（選舉的腳本設定、陣營影響力、勝利點插入、有限和約的轟炸戰爭分數），所以架構檢查修正後 sim-politics 的數字只會因為占領的破壞多出來。
- 只有契約和單元測試涵蓋、合成對局是否走到沒有確認的部分：內戰的 `FROM` 暫存還原（自有資料包沒有發動內戰的腳本）、任務完成、換國策樹、國家重置、選舉、決議獎勵、陣營影響力和戰區、勝利點和省份修正。和約在 `own-chaos` 會走到，所以交還控制權可能有走到，但沒有確認。這些都要靠實際資料的重播確認。

還沒拆、留待之後的部分：

- 占領對建築和資源的損傷（`occupation.rs` 的 7 處，計數規則修正後是 9 處：工廠和船塢的損壞、基礎建設損壞、州的破壞和資源破壞的到期與新增），要改成延後的效果才能拆，結果會變，要等決定後另外做。
- 特殊計畫改歸政治，見下一節。
- 剩下的 16 處是 `world_view.rs` 裡各視圖借出別人欄位的地方，本來就該留著（特殊計畫改歸政治後是 15 處）。

## 特殊計畫改歸政治（第 7 步）

2026-12-16 Tim 決定把特殊計畫的狀態（`strategic.special_projects`：突破點數、科學家、設施、計畫進度、支援科學家綁定）改歸 sim-politics，做法和 `war.zones` 改歸海空一樣：

- 架構檢查的 `WORLD_SUBFIELD_OWNERS` 加上 `('strategic', 'special_projects'): 'sim-politics'`。欄位沒有搬動，`World` 和存檔格式都不變，舊存檔照常讀。
- 其實不只政治在改它。另外有 7 處：sim-land 的支援科學家綁定（`supportive_scientists.rs`，5 處，其中 1 處是存讀檔）、sim-naval-air 的核打擊毀掉設施（1 處，原本算它自己的欄位）和 sim-ai 的設施修復（1 處）。除了存讀檔，這些都改成 `SpecialProjectState` 的所屬方法（上面「所屬領域的方法」），本體就是原本的程式，呼叫的位置和順序不變，結果位元相同。
- 架構檢查的 `OWNER_METHODS` 可以用子欄位當鍵（`is_owner_method` 會看鏈的第二段），這樣子欄位的方法也算所屬方法呼叫，不算跨領域寫入。
- 計數：sim-politics 25 → 24（`SpecialProjectsMut` 借出的不再是別人的欄位），sim-land 73 → 69，sim-ai 104 → 103，sim-naval-air 維持 68（`owner-method calls` 14 → 15）。host 方法不變。每小時階段的讀寫表以整個欄位計，沒有變。
- 存讀檔時直接借出 `sp_support` 的 1 處，後來改由 Core 讀寫（見下面「存讀檔段落改由 Core 讀寫」）。支援科學家的規則整個放在 sim-land，但它其實是特殊計畫的功能；要不要把這個模組搬到 sim-politics，可以之後再決定。

## 情報局改歸情報

各國情報局（`people.agency`，裡面有特工、行動和合作清單）放在 `people`，但除了 Core 之外只有情報的規則在改它，所以在 `WORLD_SUBFIELD_OWNERS` 改成歸 sim-intel，和特殊計畫改歸政治的做法一樣。欄位沒有搬動，存檔格式不變。

- 情報的 16 處規則寫入和 `world_view.rs` 借出情報局的 1 處都變成情報自己的欄位：sim-intel 73 → 56。情報的程式沒有改，只改了視圖的註解。
- 政治原本有 1 處改情報局：清除國家合作時（`country_collaboration.rs` 的 `clear_country_collaboration`）。這段改成呼叫 `PeopleState::clear_agency_collaboration_with`，方法本體就是原本的迴圈，順序不變，所以 sim-politics 維持 24。
- AI、經濟和陸軍對情報局只有讀取，不受影響。

## 情報的突襲

突襲的佇列和歷史（`war.conflicts` 的 `active_raids`、`raid_history`）放在政治的 `war` 裡，突襲的規則還會改飛機聯隊、核彈庫存、軍團和指揮點數。這些寫入原本以為要改成延後的效果才能拆，其實都可以照原樣立即寫入，只是改成呼叫擁有那個狀態的方法：

- 突襲佇列：取出、放回、就地修改和記入歷史改走 `ConflictState` 的方法（execution 和 raid_returns 共 22 處）。
- 飛機聯隊：突襲貨物的聯隊加入和移除、損失飛機、歸還原本任務改走 `AirState` 的方法。
- 核彈：突襲帶走和歸還的核彈、重置國家時清空核彈改走 `StrategicWeaponsState` 的方法；重置時判斷打擊落點的控制者照舊讀 `controller`。
- 軍團和指揮點數：師離開和回到軍團、歸還指揮點數（不超過上限）改走 `ArmyCommandState` 和 `ExperienceState` 的方法。
- 計數：單獨這一批 sim-intel 73 → 38，和上面情報局那一批合起來 56 → 21，`owner-method calls` 0 → 32。方法本體就是原本的程式，呼叫的位置和順序不變，所以結果位元相同。

還沒拆、留待之後的部分：

- 突襲對 `divisions` 的 3 處（出發時移出師、恢復原本命令、回來時放回師）：`divisions` 是 `Vec`，沒有自己的型別可以放方法，要另外決定怎麼處理。
- `state_raids` 的 5 處是存檔讀寫，不是規則，後來改由 Core 讀寫（見下面「存讀檔段落改由 Core 讀寫」）。
- 突襲的佇列本來就是情報的資料，只是放在 `war.conflicts` 裡。架構檢查的子欄位歸屬只看兩層（`war.conflicts`），內戰和邊境戰爭也在同一層，所以這次用所屬方法，沒有改歸屬；要真正歸給情報，得讓檢查看到第三層，或把突襲搬出 `war.conflicts`。

## 師的所屬方法

師（`divisions`）歸 sim-land，但它是一般的 `Vec<Division>`，沒有自己的型別可以掛所屬方法，所以情報、經濟和 AI 一直直接改它。這一批在 `aoww-world` 加了 `DivisionOwnerMethods` trait，替 `Vec<Division>` 實作，存檔和 `World` 的欄位都不變：

- 情報的突襲：帶走師（`take_division`）、還原出發前的命令（`restore_orders_of`）、把師放回清單（`add_division`）。
- 經濟：換編制（`retemplate_where`）、整補後的兵力和經驗（`set_strength_and_exp_of`）、新兵部署（`add_division`）。
- AI：空降和登陸借調師與歸還（`set_manual_order_where`、`set_manual_order_of_first`、`set_manual_order_at`）、投降國的師歸零（`wipe_out_divisions_of`）、戰術指令（`set_directives_where`）。
- 計數：sim-economy 35 → 32、sim-intel 21 → 18、sim-ai 103 → 95。方法本體就是原本的迴圈，走訪順序、`find` 只改第一個、按索引改的都照舊，所以結果位元相同。
- 還沒改的：海空的 `LandingMut` 和政治的 `split_forces` 仍各借出整個清單一次，借出後的寫入（各約 9 處）不在計數裡；要改成方法可以之後再做。Core 對師的寫入不算跨領域，沒有動。

## 存讀檔段落改由 Core 讀寫

讀檔時有三個段落在改別的領域的欄位：情報的突襲（`state_raids`，`war.conflicts`、`air.wing_experience`、`strategic.nuclear_stock` 共 5 處）、陸軍的傷亡回流（`countries.trickle_carry`）和支援科學家綁定（`strategic.special_projects.sp_support`）各 1 處。

- 三個段落搬到 Core 的 `crates/core/src/sim/world/save_state/sections/cross_domain.rs`（PR #187）。欄位的順序和 `Bin` 寫法逐字照舊，在 `state_all_with_tech_count` 裡的呼叫順序也不變，所以存檔位元組相同，舊存檔照常讀。
- 領域只留唯讀檢查：`raids_valid`（sim-intel）、`trickleback_valid` 和 `supportive_scientists_valid`（sim-land），由 Core 的段落在原本的位置呼叫，失敗訊息照舊。
- 計數：sim-intel 18 → 13、sim-land 12 → 10。上限在後續的小 PR 一起調低。
- 情報和陸軍讀檔時不再寫別的領域的欄位。其他 crate 還有類似的存讀檔段落（sim-naval-air 6 處、sim-economy 6 處、sim-ai 2 處），可以照同樣做法再搬。

## AI 的建造寫入

AI 的建造規則（`crates/sim-ai/src/country_ai/construction.rs` 和 `country_ai.rs`）一直直接改經濟的 `buildings` 和 `production`，共 31 處，是 sim-ai 跨領域寫入最大的一塊。這一批改成呼叫經濟狀態型別的所屬方法，寫在 `crates/world/src/owner_methods.rs`，存檔和 `World` 的欄位都不變：

- 完工：`add_state_building` 依建築種類加一級州建築（能源和工業基礎建設、火箭基地、防空、雷達、民用和軍用工廠、船塢、空軍基地、煉油廠；空軍基地照舊最多 10 級），`add_fort_level` 加一級陸上或海岸要塞，`raise_infra_bonus` 加一級遊戲中蓋的基礎建設，`convert_factory` 把一座工廠改成另一種。
- 修復：`repair_infra_damage`（被破壞的基礎建設）、`repair_factory`（受損的工廠回到可用）、`repair_land_fort`（受損的陸上要塞）。
- 建造佇列：`take_build_queue` 和 `set_build_queue` 取代原本的 `std::mem::take` 與寫回，`push_build_project` 把進行中的目標排回佇列，`prepend_build_projects` 把修復工程排在前面，`set_build_manual` 標成玩家自己排。
- 原本先借出 `&mut` 再讀的地方（工廠改建、要塞）改成先用唯讀借用檢查，通過後才呼叫方法；中間沒有其他寫入，所以讀到的值一樣。方法本體就是原本的程式，仍然立即寫入、照呼叫端的順序，所以結果位元相同。
- 計數：sim-ai 95 → 64，`owner-method calls` 9 → 28。剩下的 64 處分兩批再做：海軍與空降（`ai_naval.rs`、`ai_airborne.rs` 對 `naval`、`air`、`army_command`、`training_state` 的 22 處），以及外交、戰爭與投降（`diplomacy_war.rs`、`capitulation.rs` 和 `country_ai.rs` 對政治與 Core 欄位的 42 處）。

## AI 的登陸與空降

AI 的登陸和空降規則（`crates/sim-ai/src/ai_naval.rs`、`ai_airborne.rs`）有 22 處寫別的領域，這一批全部處理完，存檔和 `World` 的欄位都不變：

- AI 借出部隊的收據：`naval.ai_naval_staging`（11 處，等船出海的師）和 `army_command.ai_airborne_operations`（6 處，AI 的空降行動）放在海軍和陸軍指揮的狀態裡，但除了 Core 重置國家時清掉、存讀檔時呼叫 AI 的段落之外，只有 AI 的規則在改。所以照特殊計畫和情報局的做法，在 `WORLD_SUBFIELD_OWNERS` 改歸 sim-ai，程式不用改。別的模擬 crate 都沒有改這兩個欄位，其他列的數字不變。
- 登陸和空降計畫：取消計畫改呼叫 `NavalState::drop_naval_invasion`（3 處）和 `AirState::drop_air_invasion`（2 處），從空降計畫拿掉師改呼叫 `AirState::remove_air_invasion_divisions`（1 處，回傳計畫是否空了，呼叫端照原本的分支繼續）。
- 訓練佇列：招募空降師之後放回玩家手動招募的旗標改呼叫既有的 `TrainingState::set_recruit_manual`，指定新師的部署州改用既有的 `training_run_mut`（2 處）。
- 方法本體就是原本的 `retain` 和 `find`，條件和順序照舊，所以結果位元相同。
- 計數：sim-ai 64 → 42，`owner-method calls` 28 → 36。剩下的 42 處是外交、戰爭與投降（`diplomacy_war.rs`、`capitulation.rs`、`country_ai.rs` 對政治的 25 處和 Core 欄位的 17 處）。

## AI 的外交、戰爭與投降

AI 剩下的 42 處跨領域寫入（`diplomacy_war.rs`、`capitulation.rs`、`country_ai.rs` 對政治的 25 處和 Core 欄位的 17 處）全部改走所屬方法，存檔和 `World` 的欄位都不變：

- 政治：宣戰理由的進行中紀錄與來源、政治點數、保證獨立、陣營的加入日期與規則、停戰、戰爭紀錄、合作度、世界緊張度的定期下降。扣指揮點數改用既有的 `ExperienceState::spend_command_power`。
- Core：事件紀錄、佔領省份的控制者、州的擁有者、國家存亡、首都，以及建造狀態（`countries.construction`）。
- 原本先借出 `&mut` 再判斷的地方（保證獨立、遷都）改成先用唯讀借用判斷，通過後才呼叫方法；中間沒有其他寫入。
- 方法本體就是原本的寫入，順序照舊，所以結果位元相同。
- 計數：sim-ai 42 → 0，`owner-method calls` 36 → 80。

## 局部更新依國家群分緒

原版資料的國內分配幾乎都走局部更新（`try_update_domestic`）。`crates/logistics/src/fairness/domestic.rs` 的 `allocate_split` 把需要重算的國家群分到最多 8 個執行緒：

- 群就是局部更新已在用的 `Groups`：會共用鐵路、收件省、根或公平餘數的國家在同一群，不同群的配給互不影響。
- 每個執行緒對完整的圖跑 `allocate_active`，只啟用自己那幾群，所以省、邊、節點的編號和平手規則都和單次計算相同，再把各部分相加。
- 啟用的節點少於 32 個或只有一群有節點時照舊單次計算。合成世界只有 3、4 個節點，不會走到分緒。
- 完整分配沒有分緒。2026-12-15 試過只分完整分配（PR 149），原版資料幾乎不走那條路，量不到加速而關閉。
- 進口階段（`try_update_imports`）不分緒：試過分緒，1 倍兵力 8 緒的額外分配反而較慢（12.8 對 7.0 毫秒／日）。
- `aoww-rules` 的緩衝池只收回配置過的路徑緩衝。每個分緒會拿一整套緩衝但只用到自己那幾群的根，空緩衝放回池裡會讓之後的單緒分配重新配置整張地圖大小的陣列（修正前額外分配從 6.7 升到 18.7 毫秒／日）。

2026-12-17 在 Windows 用原版資料量 12 天、8 緒（毫秒／日，各一輪）：

| | 1 倍 master | 1 倍分緒 | 20 倍 master | 20 倍分緒 |
| --- | ---: | ---: | ---: | ---: |
| 國內分配 | 10.99 | 8.75 | 29.89 | 18.01 |
| 額外分配 | 6.67 | 6.95 | 1.30 | 1.50 |
| 全部 | 328.96 | 320.65 | 2597.02 | 2601.75 |
