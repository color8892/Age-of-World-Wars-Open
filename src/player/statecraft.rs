//! Player diplomacy beyond requests (treaties, relations, embargo, subjects, exiles), the
//! equipment market, naval and airborne invasions, politics (laws, decisions, doctrines, MIOs)
//! and scorched earth. Each action is tried on a copy of the world first: a command the game's
//! rules refuse leaves that copy unchanged, and the action is refused without touching World.
use super::{Action, diplomacy};
use crate::sim::CountryId;
use crate::sim::{Command, World};

fn tag(w: &World, id: &str) -> Result<u16, String> {
    w.st.tags
        .iter()
        .position(|t| t.eq_ignore_ascii_case(id))
        .map(|c| aoww_types::cast::to_u16(c))
        .ok_or_else(|| "unknown country tag".into())
}

fn equipment(id: &str) -> Result<u8, String> {
    crate::sim::EquipmentType::from_id(id)
        .filter(|k| !k.is_missile() && crate::sim::lend_lease_kind(*k as u8).is_some())
        .map(|k| k as u8)
        .ok_or_else(|| "unknown market equipment category".into())
}
/// Exact-model trade also covers trains, named-model land families and missiles.
fn market_equipment(id: &str, model: u32) -> Result<u8, String> {
    if model == 0 {
        return equipment(id);
    }
    crate::sim::EquipmentType::from_id(id)
        .filter(|k| crate::sim::market_model_kind(*k as u8).is_some())
        .map(|k| k as u8)
        .ok_or_else(|| "unknown market equipment category".into())
}

fn state(w: &World, id: u32) -> Result<u16, String> {
    crate::query::client::state_index(w, id).and_then(|i| u16::try_from(i).ok()).ok_or_else(|| "unknown state id".into())
}

pub(super) fn plan(w: &World, owner: u16, action: &Action) -> Result<Command, String> {
    let command = match action {
        Action::DiplomacyBreakNonAggression { target } => {
            let target = diplomacy::target(w, owner, target)?;
            aoww_core::sim::non_aggression::can_break_non_aggression(w, owner, target)
                .map_err(|e| format!("cannot break the pact: {e:?}"))?;
            Command::Diplomacy(crate::sim::DiplomacyCommand::BreakNonAggression { owner: CountryId(owner), target })
        }
        Action::DiplomacyImproveRelations { target, enabled } => {
            let target = diplomacy::target(w, owner, target)?;
            if *enabled {
                aoww_core::sim::relations::can_start_improving_relations(w, owner, target)
                    .map_err(|e| format!("cannot improve relations: {e:?}"))?;
            } else if !aoww_core::sim::relations::is_improving_relations(w, owner, target) {
                return Err("not improving relations with that country".into());
            }
            Command::Diplomacy(crate::sim::DiplomacyCommand::ImproveRelations { owner: CountryId(owner), target, on: *enabled })
        }
        Action::DiplomacyEmbargo { target, enabled } => {
            let target = diplomacy::target(w, owner, target)?;
            if aoww_core::sim::market::is_embargoed_by(w, target, owner) == *enabled {
                return Err("embargo already in that state".into());
            }
            Command::Diplomacy(crate::sim::DiplomacyCommand::Embargo { owner: CountryId(owner), target, on: *enabled })
        }
        Action::DiplomacyRecallAttache { target } => {
            let target = tag(w, target)?;
            if !aoww_core::sim::attache::has_attache_from(w, CountryId(target), CountryId(owner)) {
                return Err("no attaché of ours in that country".into());
            }
            Command::Diplomacy(crate::sim::DiplomacyCommand::RecallAttache { owner: CountryId(owner), target })
        }
        Action::DiplomacyReleaseCountry { target, puppet } => {
            let target = tag(w, target)?;
            Command::Diplomacy(crate::sim::DiplomacyCommand::ReleaseCountry { owner: CountryId(owner), target, puppet: *puppet })
        }
        Action::SubjectAutonomy { subject, increase } => {
            let subject = diplomacy::target(w, owner, subject)?;
            aoww_core::sim::world_autonomy::check_subject_autonomy_change(w, CountryId(owner), CountryId(subject), *increase)
                .map_err(|e| format!("cannot change autonomy: {e:?}"))?;
            Command::Diplomacy(crate::sim::DiplomacyCommand::ChangeSubjectAutonomy {
                owner: CountryId(owner),
                subject: CountryId(subject),
                increase: *increase,
            })
        }
        Action::ExileReinstate { exile } => {
            let exile = tag(w, exile)?;
            aoww_core::sim::exile::check_reinstate_exile(w, owner, exile).map_err(|e| format!("cannot reinstate: {e:?}"))?;
            Command::Diplomacy(crate::sim::DiplomacyCommand::ReinstateExile { owner: CountryId(owner), exile: CountryId(exile) })
        }
        Action::ExileEquip { exile } => {
            let exile = tag(w, exile)?;
            aoww_core::sim::exile::check_equip_exile(w, owner, exile).map_err(|e| format!("cannot equip: {e:?}"))?;
            Command::Diplomacy(crate::sim::DiplomacyCommand::EquipExile { owner: CountryId(owner), exile: CountryId(exile) })
        }
        Action::MarketOffer { equipment: id, model, amount, price, captured } => {
            let kind = market_equipment(id, model.unwrap_or(0))?;
            let price = match price.as_str() {
                "low" => 0,
                "normal" => 1,
                "high" => 2,
                _ => return Err("price must be low, normal or high".into()),
            };
            if !aoww_core::sim::market::market_open(w, owner) {
                return Err("this country cannot use the equipment market".into());
            }
            let model = model.unwrap_or(0);
            if model == 0 && !*captured {
                Command::Economy(crate::sim::EconomyCommand::SetMarketOffer { owner: CountryId(owner), kind, amount: *amount, price })
            } else {
                aoww_core::sim::market_models::check_market_pool_offer(w, CountryId(owner), kind, model, *amount, price, *captured)
                    .map_err(|e| format!("market offer refused: {e:?}"))?;
                Command::Economy(crate::sim::EconomyCommand::SetMarketModelOffer {
                    owner: CountryId(owner),
                    kind,
                    model,
                    amount: *amount,
                    price,
                    captured: *captured,
                })
            }
        }
        Action::MarketBuy { seller, equipment: id, model, amount, factories, captured } => {
            let seller = diplomacy::target(w, owner, seller)?;
            let model = model.unwrap_or(0);
            let kind = market_equipment(id, model)?;
            aoww_core::sim::market_models::check_pool_purchase(
                w,
                CountryId(owner),
                CountryId(seller),
                kind,
                model,
                *amount,
                *factories,
                *captured,
            )
            .map_err(|e| format!("purchase refused: {e:?}"))?;
            if model == 0 {
                Command::Economy(crate::sim::EconomyCommand::BuyFromMarket {
                    owner: CountryId(owner),
                    seller: CountryId(seller),
                    kind,
                    amount: *amount,
                    factories: *factories,
                })
            } else {
                Command::Economy(crate::sim::EconomyCommand::BuyModelFromMarket {
                    owner: CountryId(owner),
                    seller: CountryId(seller),
                    kind,
                    model,
                    amount: *amount,
                    factories: *factories,
                    captured: *captured,
                })
            }
        }
        Action::MarketCancel { contract } => {
            if !w.commerce.equipment_market.purchase_contracts.iter().any(|p| p.id == *contract && p.buyer == owner) {
                return Err("purchase contract not found".into());
            }
            Command::Economy(crate::sim::EconomyCommand::CancelPurchase { owner: CountryId(owner), contract: *contract })
        }
        Action::NavalInvasionCreate { target, divisions } => {
            Command::NavalInvasion(crate::sim::NavalInvasionCommand::CreateNavalInvasion {
                owner: CountryId(owner),
                target: *target,
                divisions: divisions.clone(),
            })
        }
        Action::NavalInvasionExecute { plan } => {
            Command::NavalInvasion(crate::sim::NavalInvasionCommand::ExecuteNavalInvasion { owner: CountryId(owner), plan: *plan })
        }
        Action::NavalInvasionCancel { plan } => {
            Command::NavalInvasion(crate::sim::NavalInvasionCommand::CancelNavalInvasion { owner: CountryId(owner), plan: *plan })
        }
        Action::AirInvasionCreate { target, divisions } => Command::Paradrop(crate::sim::ParadropCommand::CreateAirInvasion {
            owner: CountryId(owner),
            target: *target,
            divisions: divisions.clone(),
        }),
        Action::AirInvasionExecute { plan } => {
            Command::Paradrop(crate::sim::ParadropCommand::ExecuteAirInvasion { owner: CountryId(owner), plan: *plan })
        }
        Action::AirInvasionTransports { plan, wings } => {
            let command = Command::Paradrop(crate::sim::ParadropCommand::SetAirInvasionTransports {
                owner: CountryId(owner),
                plan: *plan,
                wings: wings.clone(),
            });
            crate::query::paradrop::validate_command(&crate::query::RULES, w, &command)?;
            command
        }
        Action::AirInvasionCancel { plan } => {
            let command = Command::Paradrop(crate::sim::ParadropCommand::CancelAirInvasion { owner: CountryId(owner), plan: *plan });
            crate::query::paradrop::validate_command(&crate::query::RULES, w, &command)?;
            command
        }
        Action::AirborneFlightCancel { flight } => return crate::query::paradrop::cancel_flight_command(w, owner, *flight),
        Action::Paradrop { division, target } => {
            Command::Paradrop(crate::sim::ParadropCommand::Paradrop { owner: CountryId(owner), division: *division, target: *target })
        }
        Action::ScorchedEarth { state: id } => {
            Command::Country(crate::sim::CountryCommand::ScorchedEarth { owner: CountryId(owner), state: state(w, *id)? })
        }
        Action::MilitarySpiritSet { idea } => {
            aoww_core::sim::military_spirits::military_spirit_check(w, CountryId(owner), idea)?;
            Command::Operations(crate::sim::OperationsCommand::SetMilitarySpirit { owner: CountryId(owner), idea: idea.clone() })
        }
        Action::LawSet { idea } => Command::Country(crate::sim::CountryCommand::SetLaw { owner: CountryId(owner), idea: idea.clone() }),
        Action::ConscriptionSet { law } => {
            aoww_core::sim::world_commands::check_conscription(w, CountryId(owner), *law)?;
            Command::Country(crate::sim::CountryCommand::Conscription { owner: CountryId(owner), law: *law })
        }
        Action::DecisionTake { decision } => {
            let d = w.st.decision_data.decisions.iter().position(|d| d.id == *decision).ok_or("unknown decision id")?;
            Command::Country(crate::sim::CountryCommand::TakeDecision { owner: CountryId(owner), decision: aoww_types::cast::to_u16(d) })
        }
        Action::MissionComplete { mission } => {
            let m = w.st.decision_data.missions.iter().position(|m| m.id == *mission).ok_or("unknown mission id")?;
            Command::Country(crate::sim::CountryCommand::CompleteMission { owner: CountryId(owner), mission: aoww_types::cast::to_u16(m) })
        }
        Action::TargetedDecisionTake { category, decision, country, state: target_state }
        | Action::TargetedMissionComplete { category, decision, country, state: target_state } => {
            let target = match (country, target_state) {
                (Some(t), None) => crate::targeted_decision_candidates::TargetId::Country(tag(w, t)?),
                (None, Some(s)) => crate::targeted_decision_candidates::TargetId::State(*s),
                _ => return Err("select exactly one of country or state".into()),
            };
            let (owner, category, decision) = (CountryId(owner), category.clone(), decision.clone());
            Command::Country(if matches!(action, Action::TargetedDecisionTake { .. }) {
                crate::sim::CountryCommand::TakeTargetedDecision { owner, category, decision, target }
            } else {
                crate::sim::CountryCommand::CompleteTargetedMission { owner, category, decision, target }
            })
        }
        Action::DoctrineGrand { doctrine } => {
            Command::Country(crate::sim::CountryCommand::SetGrandDoctrine { owner: CountryId(owner), doctrine: doctrine.clone() })
        }
        Action::DoctrineSub { track, doctrine } => Command::Country(crate::sim::CountryCommand::SetSubDoctrine {
            owner: CountryId(owner),
            track: track.clone(),
            doctrine: doctrine.clone(),
        }),
        Action::MioAssign { line_id, organization } => Command::Economy(crate::sim::EconomyCommand::AssignMio {
            owner: CountryId(owner),
            line_id: *line_id,
            organization: organization.clone(),
        }),
        Action::MioUnlockTrait { organization, trait_token } => {
            return crate::query::economy_ui::mio_trait_command(&crate::query::RULES, w, owner, organization, trait_token);
        }
        Action::MioPolicy { organization, policy } => {
            return crate::query::economy_ui::mio_policy_command(&crate::query::RULES, w, owner, organization, policy.as_deref());
        }
        Action::OccupationLaw { target, law } => {
            let target = target.as_deref().map(|t| tag(w, t)).transpose()?;
            aoww_core::sim::occupation_rules::occupation_law_check(w, CountryId(owner), target, *law).map_err(|error| error.to_string())?;
            Command::Country(crate::sim::CountryCommand::SetOccupationLaw { owner: CountryId(owner), target, law: *law })
        }
        _ => return Err("unsupported statecraft action".into()),
    };
    // Refusals, including requests that would change nothing, come from
    // `World::try_apply_statecraft_command` when the runtime applies it.
    Ok(command)
}
