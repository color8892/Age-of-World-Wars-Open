//! Opt-in trade diagnostics from the actual settlement, before production.
use aoww_core::sim::{World, world_day::MarketAccount};
use aoww_types::res;

pub(super) fn emit(day: u32, world: &World, accounts: &[MarketAccount]) {
    let trade = &world.commerce.trade;
    for (country, deals) in trade.trades.iter().enumerate() {
        for (i, deal) in deals.iter().enumerate() {
            let Some(resource) = res::NAMES.get(deal.res as usize) else { continue };
            let Some(receipt) = accounts.get(country).and_then(|a| a.receipts.get(i)) else {
                eprintln!("MARKET_ERROR,{day},{country},{resource},missing receipt {i}");
                continue;
            };
            eprintln!(
                "MARKET_DEAL,{day},{country},{resource},{},{},{},{},{},{}",
                deal.seller, deal.factories, deal.sea, deal.manual, receipt.awarded, receipt.received
            );
        }
    }
    for (r, resource) in res::NAMES.iter().enumerate() {
        let mut global = [0i64; 6];
        for (country, account) in accounts.iter().enumerate() {
            let value = |rows: &[[i32; res::N]]| i64::from(rows.get(country).and_then(|row| row.get(r)).copied().unwrap_or(0));
            let produced = value(&trade.res_production);
            let (Some(&required), Some(&lost), Some(&naval), Some(&reason)) =
                (account.required.get(r), account.undelivered.get(r), account.naval.get(r), account.stopped.get(r))
            else {
                eprintln!("MARKET_ERROR,{day},{country},{resource},incomplete account");
                continue;
            };
            let (required, lost, naval) = (i64::from(required), i64::from(lost), i64::from(naval));
            let imported = value(&trade.res_imported);
            let exported = value(&trade.res_exported);
            let shortage = (required - produced - imported + exported).max(0);
            let mut lines = 0i64;
            for line in &account.lines {
                let Some(&units) = line.units.get(r) else {
                    eprintln!("MARKET_ERROR,{day},{country},{resource},incomplete production line");
                    continue;
                };
                if units == 0 {
                    continue;
                }
                lines += i64::from(units);
                eprintln!(
                    "MARKET_LINE,{day},{country},{resource},{},{},{},{},{},{},{units}",
                    line.id, line.design, line.kind, line.factories, line.efficiency, line.working_milli
                );
            }
            let energy = match r {
                res::COAL => i64::from(account.energy_coal),
                res::OIL => i64::from(account.fuel_oil),
                _ => 0,
            };
            let geography = value(&trade.res_need) - naval - energy - lines;
            let projects = required - value(&trade.res_need);
            if (produced, required, imported, exported, geography, lost) == (0, 0, 0, 0, 0, 0) {
                continue;
            }
            eprintln!(
                "MARKET_ACCOUNT,{day},{country},{resource},{produced},{naval},{energy},{lines},{geography},{projects},{required},{imported},{exported},{shortage},{lost},{reason:?}"
            );
            for (cell, n) in global.iter_mut().zip([produced, required, imported, exported, shortage, lost]) {
                *cell += n
            }
        }
        let [made, need, imports, exports, short, lost] = global;
        let physical = (need - made).max(0);
        eprintln!("WORLD_MARKET,{day},{resource},{made},{need},{imports},{exports},{short},{physical},{lost}");
    }
}
