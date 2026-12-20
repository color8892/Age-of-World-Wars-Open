<a id="gui-與原生自動操作"></a>
# GUI and native automation

In gameplay, **F11** cycles through the last 32 visible command refusals, newest first.
The notice shows the ticket, zero-based batch index, command and rejection reason.
For movement and province-specific construction, the map jumps to the target when
available. Changing sessions clears the history. F1 through F10 still select map modes.


The v165 missile page shows the enable entry of the real SAM launcher, and a single-missile-type probability mapping option labeled "project assumption". Unknown original mappings are not enabled by default. The production page's energy section shows each actual coverage or specific unresolved error, and provides buttons to restore shared coverage and to set the six explicit civilian/military/dockyard priority orders. These orders are a project extension and are set only when clicked. All buttons generate Commands through semantic queries.

The diplomacy action list provides the faction folder sharing toggle and a delete entry for appointed theaters, and the error for insufficient FI on first unlock is visible. The full GUI selector for creating and editing theaters is still pending. The JSON manual member and region entry is connected, and the existing buttons must not be counted as complete GUI coverage.

## v165 controls

The diplomacy panel can send the selected eligible divisions as volunteers and recall an existing deployment. The intelligence panel can quiet or resume its bilateral network. The army ability panel includes actual HQ deployment, withdrawal, proximity and legal front-root choices. These controls consume semantic queries and issue the same validated commands as player JSON.

The supply map includes foreign routes at the intelligence gate. Unknown railway status uses neutral geometry, and unknown hub capacity has no numeric label. Numeric visibility is shared with the JSON projection. Desktop interaction and screenshot evidence remain a separate final acceptance requirement.

The current version and validation scope are in [current status](current-status.md). Each section describes rules, operations and explicit limits. The format version indicates the corresponding migration starting point; historical test results are not used as current acceptance.

- [UI function audit](#ui-function-audit)
- [State and selected-province information panel](#gui-state-province-info)
- [Province border display on the map](#gui-map-province-borders)
- [Manual mission completion interface](#gui-selectable-missions)
- [Native GUI automated acceptance and AccessKit](#native-gui-automation)

<a id="ui-function-audit"></a>

## UI function audit

<a id="ui-function-audit-状态含义"></a>

### Status meanings

| Status | Meaning | Code entry |
| --- | --- | --- |
| Wired | Clicking sends a command, switches a view or opens a panel | Click dispatch in `gpu/mod.rs` and each panel's `*_ui::click` |
| Hidden | The original element is hidden; original resource files are kept | Panel `hide_unsupported` and the global hidden list |
| Hint only | The control is shown; clicking explains a feature that is still missing | `UNSUPPORTED` and `UNSUPPORTED_SHOWN` |
| Display only | An icon or data box that only displays information | `DISPLAY_ONLY` |
| Not wired | Visible and clickable, but has no registered branch | Click fallback and `gpu/audit.rs` |

Multiplayer, platform accounts, cloud, telemetry, subscription stores and external network entry points are removed from the runtime tree under the project's single-player scope. These controls are not listed as gameplay to be added.

<a id="ui-function-audit-行内控件"></a>

### Inline controls

`close_production_line_7`, `recruit_3`, `research_slot_2`, `event_option_0`, `advisor_pick_42` and similar are generated dynamically from simulation state. The original GUI has only templates, so these are not all counted in the static control count; the list gives the dynamic prefixes separately. Engine-drawn controls such as the language selector also need to be checked separately.

<a id="ui-function-audit-维护与生成"></a>

### Maintenance and generation

After wiring a control, record the gameplay it affects. Select the layout explicitly when regenerating the [project control list](ui-controls-own.md) or the [original layout inventory](ui-controls.md). Do not edit generated rows by hand.

```powershell
cargo run --locked --release -p aoww -- ui --game content/own --ui own --ui-dir ui --audit --out docs/ui-controls-own.md
cargo run --locked --release -p aoww --features original-data -- ui --game "$env:AOWW_DATA_DIR" --ui original --audit --out docs/ui-controls.md
```

The own layout reads its interface translations from `content/own/localisation` next to the selected `ui` directory. An executable installed separately still checks its installation tree when the layout has no sibling pack. Building into an external Cargo target no longer leaves raw `M3_ST_*` keys on a mounted map. During a language change the selector shows the pending choice. The rest of the window uses the loaded interface language until restart.

`ui --window menu_settings_ingame` draws the entire template, including the children of all four tabs. To inspect the active tab and its current values, use `shot --panel settings_game` for Game or `shot --panel settings` for Video with a render-ready data pack. The minimal headless pack lacks eleven map render files.

```powershell
cargo run --locked --release -p aoww --features original-data -- shot --game "$env:AOWW_DATA_DIR" --ui own --ui-dir ui --art original --panel settings_game --lang english --size 1920x1080 --out target/settings-game.png
cargo run --locked --release -p aoww --features original-data -- shot --game "$env:AOWW_DATA_DIR" --ui own --ui-dir ui --art original --panel settings --lang simp_chinese --size 1920x1080 --out target/settings-video.png
```

The second command requires a local data directory. To exercise the original layout guards, set `AOWW_DATA_DIR` and `AOWW_REQUIRE_DATA=1`, then run `cargo test --locked --release -p aoww --features original-data,real-data-tests --lib gpu::audit::`. The ignored test `regenerate_ui_controls_report` writes the original layout report.

`--art-audit` uses the same selected layout, UI directory, fonts and locale as preview. The JSON field `ui_source` identifies the selected layout. The `--art` and `--art-dir` flags select artwork independently. Test dynamic controls against actual state changes and verify clicks on a desktop.

Hiding currently takes effect globally by name and may affect other windows, so the guard `a_hide_never_removes_a_wired_control_from_another_window` should be kept. New hint text should not write "GUI not connected" when the meaning is "the simulation does not exist".

<a id="gui-state-province-info"></a>

## State and selected-province information panel

Map clicks still select by Province, and the panel expands to the State that province belongs to. This adds state-level and province-level information, so that partial occupation and whole-state transfer can be told apart directly.

<a id="gui-state-province-info-显示内容"></a>

### Display contents

- State name, original state ID, number of land provinces, state owner country, and the controlling country of the state capital.
- The number of provinces in the state actually controlled by each party. The two parties controlling the most provinces are shown first; additional parties are merged into a count of remaining parties and their provinces. Provinces with no controller are also counted.
- Selected province ID, city name if present, current controlling country, terrain, and the province's victory points.
- Dynamic cores and claims, population, factories, reserves of the six basic resources, and the state's largest-city victory points, marked separately.
- Country names and flags for the owner, the selected province's controller, and the control distribution link to diplomacy panel navigation.

For example, Brandenburg state 64 contains 16 land provinces. The test scenario keeps Germany owning the state and controlling its capital, but Poland controls province 375. The panel shows Germany 15/16 and Poland 1/16, and the selected province's control is Poland. When the capital is re-selected as 6521, the selected province's control is Germany, and the whole-state split statistics stay unchanged. After the whole state is transferred to the Soviet Union, the owner, capital control, selected-province control and the 16/16 distribution all update together.

Resources are read from `World::state_resource_deposits`. These are base reserves, not usable output after infrastructure, policy and trade calculations. Population follows the state data's population and does not represent the manpower the current country can conscript. Compliance follows the existing display rule for when the state capital is occupied.

<a id="gui-state-province-info-边界"></a>

### Boundaries

This batch changes only GUI display and navigation. No focus, decision, event, territory-transfer or simulation rule was changed. The full building list and building damage, weather, garrison organization and occupation decree entry are still not connected to this panel. Core and claims are currently a fixed single row, so a country with many claims has no expanded list. Coal and energy are already settled on the economic path, but this information panel does not mean that every economic detail is visible.

<a id="gui-state-province-info-所有權與控制權操作約定2026-10-03"></a>

### Ownership and control operation convention (2026-10-03)

`state_owner` is the legal owner. `World::state_holder` is the controller of the state capital. This batch fixes only the GUI. The save stays at v106, and the next new field starts from v107.

Air-wing transfers, air deployment, training deployment locations, right-click construction entries and the construction screenshot samples were corrected to judge by controller. Naval bases are still judged by the controller of the selected coastal province. Scorched earth requires owning and controlling the state at the same time. When control is lost, the notice that an order was issued successfully is no longer shown.

The owner field of the state panel keeps the legal owner, while the selected province's controller and the control distribution among the state's provinces are still displayed separately. The total state count of countries in the occupation list keeps the legal-ownership basis. Old occupation-list tests no longer assume that production overwrites the owner every day.

New regression with real game data: occupying only one non-capital province does not grant state operation rights. After occupying the capital, Germany can transfer air wings to a Polish state and specify a training deployment location, while the legal owner is still Poland. At this point neither side can scorch earth; scorched earth becomes possible only after the capital is returned to Poland. It also checks that map points with no state, and NONE, do not gain permission.

After coal was added as the seventh resource, the CLI's illegal-resource message was changed to `0–6`. This batch also corrects the validation script's assertion that still required `0–5`, keeping the check that an illegal command fails and does not run the next line.

<a id="gui-map-province-borders"></a>

## Province border display on the map

Players reported that the interiors of large map regions lack small-tile detail. This batch checked the original province bitmap and adjusted the contrast and zoom fade of the GPU province and state borders, so that the provinces inside a state are easier to recognize in common regional views.

<a id="gui-map-province-borders-数据核对"></a>

### Data check

`game-data/map/provinces.bmp` is a 5632×2048 province colour bitmap, matched to `definition.csv` by RGB. All **13,413 real provinces** appear in the bitmap: 10,154 land provinces, 3,133 sea provinces and 126 lake provinces. There are no unrecognized colours and no provinces that are defined but have no pixels. The 13,414 in the engine log is the array length including placeholder 0.

Taking state 64 (Brandenburg) as an example, all 16 provinces in its `provinces` list have actual pixels. The engine decodes the province number per pixel, and the GPU uploads a same-size R16Uint texture. A single state's number is not used in place of all provinces inside states. This batch did not change the bitmap, the state list, adjacency, movement selection or simulation rules.

Audit script and results: `target/verification/province-borders-20261002/audit-data.py`, `data-audit.json`.

<a id="gui-map-province-borders-绘制调整"></a>

### Drawing adjustments

Previously, province borders were completely hidden once one screen pixel corresponded to more than 0.7 map pixels, and mid-range borders had only low contrast. Province borders now use a smooth fade range of 0.45–1.4, and the maximum darkening ratio was raised from 30% to 50%. State borders use a fade range of 0.8–1.8 and higher bright-line contrast.

The effect is that more small provinces inside a state are visible in regional views, and province borders fade gradually when zooming further out. National borders still use the original dark core and shadow. State borders are bright lines and province borders are dark lines. Existing river, coast and front-line drawing continues to use its own paths.

<a id="gui-selectable-missions"></a>

## Manual mission completion interface

Active `selectable_mission = yes` missions now appear in the decision panel under their own category. Each mission shows its display name, remaining days and completion status. On the right, the original decision button art is used: lit when the mission can be completed, grey when it cannot. A category shows its manual missions even when it has no ordinary decisions.

Eligibility is provided uniformly by `World::mission_completion_eligibility`. When the deadline has passed, a cancellation condition holds, the completion condition is not met, or the status cannot be determined, the list and hover tooltip show the reason, and clicking only shows a notice. A successful click sends the existing `CountryCommand::CompleteMission`. The simulation side revalidates, so an old snapshot or a repeated click cannot run the completion effect twice.

Missions and ordinary decisions use different button IDs, so the two index types cannot be confused. The scroll range includes missions and categories, and when the list shortens, drawing positions are automatically limited to the existing items. Non-manual missions are still handled by the existing simulation rules.

The new data exists only in the display snapshot and does not change the save format, which remains v109. Mission end, cancellation, timeout and completion rules follow the [decision lifecycle](country.md#decision-lifecycle).

<a id="native-gui-automation"></a>

## Native GUI automated acceptance and AccessKit

<a id="native-gui-automation-使用方式"></a>

### Usage

Windowed UI scaling accepts 80% to 150% in 5% steps. The effective scale is limited to fit the 1280 by 720 logical workspace. For full 150% coverage use at least 1920 by 1080. The desktop runner accepts `--ui-scale 1.5 --cases layout-1920x1080,layout-2560x1440`. Use a fresh output directory per run. The optional `advisor` case hires a political advisor, saves with Ctrl+S and checks the appointment and cost after loading.

Build the program, export the dedicated real-data fixtures, then replay the three GUI acceptance runs (PowerShell):

```powershell
$env:AOWW_DATA_DIR = "$PWD\game-data"; $env:AOWW_REQUIRE_DATA = "1"
$env:AOWW_CLOUD_DESKTOP_DIR = "$PWD\target\verification\gui\fixtures"
cargo build --locked --offline --profile fast --features original-data
cargo test --locked --offline -p aoww-core --lib --profile fast --features original-data,real-data-tests --no-run   # use the printed core test executable
<test-binary> cloud_desktop_export_fixtures --ignored --nocapture
python scripts/accept-gui.py --binary target\fast\aoww.exe --test-binary <test-binary> `
  --game $env:AOWW_DATA_DIR --fixtures $env:AOWW_CLOUD_DESKTOP_DIR `
  --out target\verification\gui\replay --lang simp_chinese   # or english
```

Requires Rust, Python 3, the project's `game-data`, and a usable desktop/GPU. Before an offline build, run `cargo fetch` the first time to obtain dependencies. `accept-gui.py` depends only on the Python standard library. It outputs `replay\summary.json`, JSON request/reply logs, engine logs, GPU screen captures and save audits, and does not add original data or images to Git.

To launch the game alone for test-agent control:

```powershell
target\fast\aoww.exe play --automation --game game-data --country GER --load FILE.aoww
```

`--automation` is an explicitly enabled test mode. It uses the parent and child processes' stdin/stdout pipes, so it is itself local IPC. Engine logs are sent to stderr, and stdout carries only JSON lines. There is no network listener. Ordinary `play` does not enable this channel.

<a id="native-gui-automation-協議-v1"></a>

### Protocol v1

Each line is one JSON object. Requests may not exceed 64 KiB, and the pending-request queue is capped at 16. The client sends requests in order and reads back the replies. EOF ends the test session. An over-long request returns an error and then closes the session.

```json
{"id":1,"method":"ui.snapshot"}
{"id":2,"method":"ui.click","params":{"node":"production_button"}}
{"id":3,"method":"ui.key","params":{"key":"S","modifiers":["Control"]}}
```

A successful reply contains `protocol:1`, the same `id`, `ok:true` and `result`. An error contains `ok:false` and `error`. A malformed request has no usable id, so the reply uses `id:null`.

| Method | Parameters | Behavior |
|---|---|---|
| `ui.snapshot` | None | Current window size, controls, root node, control version and rendered frames |
| `ui.click` | `node`; optional `revision` | Hit-tests at the centre of the control's visible area, then goes through the normal press and release flow |
| `ui.pointer` | `x`, `y`; optional `button: left/right` | Uses the current in-window coordinates and goes through the normal cursor and mouse flow |
| `ui.scroll` | `x`, `y`, `steps` | Same as the normal mouse wheel, up to ±100 steps |
| `ui.key` | `key`; optional `modifiers` array | Same as the normal keyboard. Keys and modifiers are pressed and released in pairs |
| `ui.text` | `text` | Writes into the focused supported text field, up to 4096 characters |
| `ui.screenshot` | `path` | Captures the window content as actually rendered by the GPU, excluding OS decoration |
| `world.snapshot` | None | Read-only: player agents, the post-draft model after commit, production lines, targeted missions, flags and events, and the checksum |
| `sim.advance` | `days: 1..365` | When paused and no menu is open, runs the normal `step_day` one day at a time; stops at a player event |
| `file.save` / `file.load` | `path` | Existing save and transactional load paths; replies with the actual result. A load error does not overwrite the world |
| `app.quit` | None | Confirms the earlier requests, then ends the game |

`ui.key` currently supports Escape, Enter, Backspace, Tab, Space, Control, Shift, Alt, A, S, the four arrow keys, Delete, Home and End. `ui.text` supports aircraft model names, the save dialog and the search field. Input for other editors is still to be extended.

Coordinates are **actual pixels of the window content**, as given by `ui.snapshot.window`, not absolute screen coordinates. The window manager may adjust the size when scaling. If a control's centre is covered by another hit area, the click is rejected. Hidden or missing controls, duplicate IDs, or a stale `revision` are also rejected.

A control contains an id, name, role, visible rectangle, actions, an optional value and a focus state. `enabled: true/false` means the panel supplies an explicit eligibility. `null` means it has not yet been supplied, and it cannot be used as an assertion that game eligibility is satisfied. Connected panels publish their state from the actual draw data. Icon controls with no text temporarily get an English name generated from the control name, which is not yet a complete localized accessibility description.

Airframes use `airframe/<original airframe ID>`. Targeted missions use `targeted/<category>/<decision>/<target>`. Named agents use `intel_hire_<ID>`, which contains a stable candidate ID. Other controls keep the existing handler names. Variable screens such as lists and events should carry a `revision`, and old names should not be treated as permanent object identities.

<a id="native-gui-automation-操作完成的定義"></a>

### Definition of a completed operation

The GUI, the test protocol and AccessKit share the cursor, mouse, keyboard and wheel handling functions. Test clicks do not modify the World directly, and no interface for arbitrary script execution or for bypassing eligibility is provided.

Simulation commands, load and reset, test barriers and day-by-day advancement are placed in the **same ordered queue**. After a GUI request is added with a ticket, the reply is sent only after the simulation thread publishes the processed ticket and the new world, and the frontend has obtained the same version and successfully rendered one frame. The reply records `ticket`, `simulation_version`, `frame`, `revision` and `day`. A wait longer than 60 seconds replies with an error and ends the session, so that an unconfirmed operation is not counted as successful.

`ok:true` means the input or request was handled, not that the game effect took place. For example, a greyed-out targeted mission still accepts an ordinary mouse click to explain the refusal reason, so the agent must check `notice`, eligibility and the actual state. Save and load additionally report file-operation errors. The acceptance script compares state, frame order and the actually reloaded save together, and does not check only the button's reply.

`sim.advance` does not automatically ignore player events. It replies with `advanced` and `blocked_on_event`. The script selects the first visible option from the drawn `event_option_*` controls, records the action, and continues to day 30. Ordinary play still uses the original speed and pause loop.

<a id="native-gui-automation-accesskit-與-os-檢查"></a>

### AccessKit and OS checks

The default feature `accessibility` uses AccessKit 0.21.1, accesskit_winit 0.29.2 and winit 0.30, and creates the native accessibility adapter for the window frontend. The adapter is created before the window is first shown and is updated after native window events are received. The same control data is converted into window, button, text-field and label nodes. Native button and focus requests are queued back onto the GUI thread, which rechecks the current control and does not reuse a node that has disappeared.

The Windows adapter's UI Automation SetValue integration has been written but has not been verified on Windows hardware.

This is the first stage of control exposure. Roles, selection state, keyboard navigation, character coordinates and text selection, and full screen-reader acceptance for all panels are not yet complete. `--no-default-features` disables the OS adapter; the JSON test interface remains usable.

GPU screenshots and virtual input cannot cover all compositor, focus and window-scaling problems, so genuine OS mouse and window checks may still be kept. The ordinary replay flows do not call external computer-use automation.

<a id="native-gui-automation-傳輸層後續選擇"></a>

### Transport layer: later options

The current pipeline is enough to support the parent process launching the game and replaying the acceptance. If an agent needs to attach to an already running game, reconnect after a disconnect, or use multiple clients, add a dedicated IPC with the same protocol, such as a Windows named pipe.

Shared memory suits separately transferring large volumes of continuous frames or telemetry. It requires read and write synchronization, frame versioning and buffer-lifetime management, and it does not remove the cost of GPU readback itself. Measure the image-transfer bottleneck first before adding it, and do not replace the current small command and state channel. Reference: [Windows named pipe](https://learn.microsoft.com/en-us/windows/win32/ipc/named-pipes).

<a id="最終檢查點"></a>
### Final checkpoint

Historical batch verification records and candidate receipts from 2026-10-04 have been moved to batch notes.


<a id="state-occupation-refit-v158"></a>
## State damage, garrison selection and refit preview (v158, pending unified validation)

The state panel adds a separate information card that reads the selected province's current `World.weather` cache. Mud, deep snow, desert heat and monsoon rain are no longer guessed by the interface from terrain. What is shown here is the actual result of the current engine weather model; the full original temperature, precipitation and weather-evolution model has not been restored.

The card shows, in six paged rows, the operating throughput, actual damage records and queued repair counts for civilian and military factories, docks, refineries, airfields, anti-air, radar, infrastructure, fortresses, ports, supply depots, railways, reactors and special facilities. It shows only physical buildings controlled by this country. State-level buildings require the state capital to be controlled by this country, and province-level totals include only provinces this country controls. Foreign damage is hidden. Infrastructure values come from the existing damage counts, and the same nuclear-strike damage ledger is not counted twice. A railway is counted under the state of its smaller endpoint, and a cross-state segment is not double-counted. Reactor damage that has accumulated below one level has not yet shut down a whole operating level. Any damage to a special facility pauses its research, so operating throughput and damage records cannot always be added as complementary quantities.

"Repair this state's damage" is validated by a read-only query and then submits the command for the specified state, using the existing damage and repair queues. Infrastructure under the existing nuclear-strike ledger, and provinces with only the old damage count, can both be repaired, and no duplicate projects are generated. Damage already queued still shows as damage. Repeated clicks, when there is no new project to add, show the reason and cancel the clickable state. The ordinary GUI keeps its paused or running state; a click only shows that the command was submitted. After waiting for the published result through an ordered command barrier, the actual repair queue, decree or garrison organization is read back to confirm. Completion of the actual repair follows the construction queue process. The occupation-decree button on the state panel selects the decree of the originally occupied country. The garrison-organization button acts on the whole country explicitly. The occupation management panel also switches to a complete organization list with eight items per page: mixed armored organizations show the reason they are not supported and cannot be selected, while legal organizations in the rear remain accessible. Organization selection uses the current read-only list to validate the legal index. After submission, both the actual index and the template identity are checked. The same projection also provides a player-protocol action mapping that carries the real template identity.

The division designer directly consumes the existing `division_refit_preview`, showing the number of affected divisions, personnel to be supplemented, personnel returned, branch experience retained, and the reset of the training manpower reservation. The interface explains that subsequent new recruits dilute experience only when they actually enlist, and that compatible equipment is retained while shortages wait for replenishment. The branch experience weights are still a [labelled engine approximation](equipment.md#equipment-refit-progressive). The preview is a read-only query. A newly created organization does not show invented refit figures for old divisions.

This group adds no persistent state. It adds **15 NOT_RUN** fixtures: nine for the state query, one for the state card, three for occupation selection and release confirmation, and two for the designer. They cover the selected province's weather, the damage and repair scope, hiding of the split control, infrastructure de-duplication, the score-based damage run threshold, legal options and identity, paging and clicking, preview consumption, and clearing the old preview when a new organization is created. As requested by the user, these are deferred to unified validation after all features are complete. This section makes no screenshot acceptance or test-pass claim. Smaller viewports and graphical coverage of the original full building status still await dedicated GUI acceptance.

<a id="intel-player-visibility-v159"></a>
## Player intelligence display (v159, pending unified validation)

Counts in the diplomacy, intelligence, war and faction panels use the same `Unknown / Range / Exact` projection. Unknown numbers are not shown as zero, and a total military strength that includes unknown members stays unknown. Foreign factories in the old state left column are also shown as ranges according to the controlling country's intelligence. Foreign population, resources, compliance and other details that have no original threshold yet show `???`, and show actual values only under this country's control. The new damage card still lists only physical buildings controlled by this country.

Map units are grouped by the country they actually belong to. This country's counts and health bars are visible, and foreign health and organization bars are hidden. Counters with legal contact but no exact number use a question-mark glyph, and hovering a province can show the permitted quantity range. Turning off the surface-fog display option does not grant new unit identity, and the default visibility flag does not mean discovered. The 3D unit models and counters consume the same contact projection, so visiting friendly units cannot be used to disclose exact forces in provinces this country controls. The existing two-province adjacency vision is still an engine approximation. Actual air reconnaissance observations remain valid, and sharing national faction values does not automatically share observation identity.

The air and naval map colours express the mission activity that is allowed to be public. This country's actual bases and mission-assigned assets remain visible. Foreign air mission counts consume the original eighteen-item array, with a 30% start range and exact at 60%. For the foreign navy, 50% reveals visible mission types and 80% reveals the exact task-force count. The middle range lacks a confirmed fuzzy amplitude, so values stay unknown. The current map marks legal activity with fixed colour intensity; areas with no eligibility for activity are unknown grey, and colour does not encode the raw exact advantage ratio. The full original advantage error, mission icons and region hover details remain open. Legal ship-by-ship discovery keeps the actual identity, and surface discovery does not reveal submarines in the same task force that have not been discovered.

Supply colours show real supply only in provinces this country controls or where it has actual own forces. Unknown foreign colours do not keep the raw RGB. Railway status and hub numeric primitives are generated only within this country's controlled range, and unknown damage, transition periods and demand are not written as zero. The original foreign-route thresholds of 50% and 70% for the tooltip have been read, but the primitives do not yet have an optional numeric structure, so full foreign route display remains open.

The intelligence page adds four categories of contribution from radar, combat and captured-agent sources. The old unlocated networks clearly note that they do not count toward country or port intelligence. v160 adds actual networks and target-token sources; see the next section. The core saves the real source-day ledger through v159, and the GUI itself adds no persistent field. The scope and rule sources for this group's **29 NOT_RUN** fixtures are in [country intelligence](country.md#intel-visibility-v156). All new fixtures and desktop display are deferred to the final unified validation.

After selecting a target country, the country intelligence overview on the reconnaissance or cipher page can open "Research intelligence" details. The details switch between civilian, army, navy and air, and show, with paging, the number researched, the researched items and the items in progress. Unknown and known-empty values are displayed separately, and item names are shown in the current language. Research progress is not disclosed on this page.

<a id="intel-network-gui-v160"></a>
## Intelligence network and action page (v160, pending unified validation)

A separate "Networks and actions" page is added at the top of the intelligence panel, so that the complete list of ten agents does not push the network buttons below the screen. First select the target country, then choose a specific state from the paged anchor list. The list shows the original state ID, the local actual strength and this country's dispatched agents. Non-eligible states that already have a network also show their stock, while the deploy button stays unselectable. Switching country clears the earlier anchor selection. Dispatch and recall generate legal Commands through government queries and submit them; the GUI cannot modify the World directly. When there is no explicit anchor, no eligible slot, or the control state is stale, the reason for refusal is shown.

The page shows the actual coverage ratio, the number of correctly controlled actual state networks, and the action tokens for that target. Old unlocated networks and unbound tokens are marked as archived. The network strength required by an action card comes from this target's actual state networks. The token blocker and held forbidden tokens both check the same target, and another country's tokens do not unlock the action. The country overview shows the contribution of networks and target tokens to the four intelligence categories; for source and derivation boundaries see geographic networks. The anchor list uses stable state-ID order and paging. Recall withdraws only this country's missions, and actual state strength then decays according to the rules.

The CLI `intel anchors TAG` and `intel network TAG STATE_ID SLOTS`, the JSON `intel_network_assign` and `intel_network_recall`, and the `intel_networks` and `intel_tokens` queries share target binding and anchor checks. Queries publish only this player's networks and tokens, and do not expose other countries' agent links. The 2 new GUI fixtures and 2 new JSON fixtures are included in the domain total of **23 NOT_RUN**. Actual display, mouse interaction and all tests are deferred to the final unified validation.
