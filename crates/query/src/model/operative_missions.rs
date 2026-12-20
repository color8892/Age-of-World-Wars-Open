//! Read-only persistent operative mission drafts, effects and shared preflight.
use crate::view::operative_missions::*;
use crate::view::presentation::CountryAppearance;
use aoww_commands::Command;
use aoww_sim_intel::operative_missions::OperativeMissionKind;
use aoww_sim_intel::{IntelCommandError, IntelHost};
use aoww_types::CountryId;
use aoww_world::World;
pub trait MissionRules {
    fn host() -> &'static dyn IntelHost;
    fn appearance(w: &World, owner: u16) -> Option<CountryAppearance>;
    fn reason(error: IntelCommandError) -> String;
}

pub struct OperativeMissionQueries<'a, R> {
    world: &'a World,
    rules: std::marker::PhantomData<R>,
    owner: u16,
}
impl<'a, R: MissionRules> OperativeMissionQueries<'a, R> {
    pub fn new(world: &'a World, owner: u16) -> Self {
        Self { world, owner, rules: std::marker::PhantomData }
    }
    pub fn owner(&self) -> u16 {
        self.owner
    }
    pub fn open(&self, slot: u8, target: Option<u16>) -> OperativeMissionDraft {
        if let Some(post) = self.assigned(slot) {
            let mission = OperativeMissionKind::ALL.iter().find(|kind| kind.id() == post.key).map_or(0, |kind| kind.code());
            return OperativeMissionDraft { slot, mission, target: Some(post.target), state: post.state };
        }
        let target = target.filter(|&c| self.world.alive.get(c as usize) == Some(&true)).unwrap_or(self.owner);
        OperativeMissionDraft {
            slot,
            mission: u8::from(target != self.owner),
            target: Some(target),
            state: if target == self.owner { None } else { self.anchors(target).first().map(|a| a.state) },
        }
    }
    pub fn targets(&self) -> Vec<CountryAppearance> {
        (0..aoww_types::cast::to_u16(self.world.st.n_countries))
            .filter(|&c| self.world.alive.get(c as usize).copied().unwrap_or(false))
            .filter_map(|c| R::appearance(self.world, c))
            .collect()
    }
    pub fn anchors(&self, target: u16) -> Vec<OperativeMissionAnchor> {
        if self.world.alive.get(target as usize) != Some(&true) {
            return Vec::new();
        }
        self.world
            .st
            .states
            .iter()
            .enumerate()
            .filter(|(s, _)| aoww_world::state_holder(self.world, *s) == target)
            .map(|(s, state)| OperativeMissionAnchor {
                state: aoww_types::cast::to_u16(s),
                name: format!("STATE_{}", state.id),
                strength: aoww_sim_intel::intel_networks::intel_network_strength_in(
                    self.world,
                    CountryId(self.owner),
                    target,
                    aoww_types::cast::to_u16(s),
                ),
            })
            .collect()
    }
    pub fn choose_mission(&self, draft: &mut OperativeMissionDraft, mission: u8) -> Result<(), String> {
        let kind = OperativeMissionKind::from_code(mission).ok_or("unknown operative mission")?;
        draft.mission = mission;
        if kind == OperativeMissionKind::CounterIntelligence {
            draft.target = Some(self.owner);
            draft.state = None;
        } else {
            if draft.target == Some(self.owner) || draft.target.is_none() {
                draft.target = self.targets().into_iter().find(|c| c.country != self.owner).map(|c| c.country);
            }
            draft.state = draft.target.and_then(|t| self.anchors(t).first().map(|s| s.state));
        }
        Ok(())
    }
    pub fn choose_target(&self, draft: &mut OperativeMissionDraft, target: u16) -> Result<(), String> {
        if !self.targets().iter().any(|c| c.country == target) {
            return Err("mission requires live target country".into());
        }
        draft.target = Some(target);
        if target == self.owner {
            draft.mission = 0;
            draft.state = None;
        } else {
            if draft.mission == 0 {
                draft.mission = 1;
            }
            draft.state = self.anchors(target).first().map(|s| s.state);
        }
        Ok(())
    }
    pub fn choose_anchor(&self, draft: &mut OperativeMissionDraft, state: u16) -> Result<(), String> {
        if draft.mission == 0 || !draft.target.is_some_and(|target| self.anchors(target).iter().any(|a| a.state == state)) {
            return Err("mission state is not controlled by target".into());
        }
        draft.state = Some(state);
        Ok(())
    }
    pub fn choices(&self, draft: &OperativeMissionDraft) -> Vec<OperativeMissionChoice> {
        OperativeMissionKind::ALL
            .into_iter()
            .map(|kind| {
                let mut choice = draft.clone();
                let _ = self.choose_mission(&mut choice, kind.code());
                let blocker = self.plan(&choice).err();
                OperativeMissionChoice { mission: kind.code(), key: kind.id().into(), blocker }
            })
            .collect()
    }
    pub fn assigned(&self, slot: u8) -> Option<AssignedOperativeMission> {
        let (key, target, state) = aoww_sim_intel::operative_missions::operative_assigned_mission(self.world, CountryId(self.owner), slot)?;
        let post = self.world.intel.operative_mission_state.missions.iter().find(|p| p.owner == self.owner && p.slot == slot)?;
        Some(AssignedOperativeMission {
            slot,
            identity: post.identity,
            key: key.into(),
            target,
            state,
            active: self.world.people.agency.get(self.owner as usize).and_then(Option::as_ref).is_some_and(|a| a.building.is_none()),
        })
    }
    pub fn assignments(&self) -> Vec<AssignedOperativeMission> {
        self.world
            .intel
            .operative_mission_state
            .missions
            .iter()
            .filter(|p| p.owner == self.owner)
            .filter_map(|p| self.assigned(p.slot))
            .collect()
    }
    pub fn plan(&self, draft: &OperativeMissionDraft) -> Result<Command, String> {
        let target = draft.target.ok_or("choose a mission target")?;
        aoww_sim_intel::operative_missions::can_assign_operative_mission(
            self.world,
            CountryId(self.owner),
            draft.slot,
            draft.mission,
            target,
            draft.state,
        )
        .map_err(R::reason)?;
        Ok(Command::OperativeMission(aoww_commands::OperativeMissionCommand::AssignOperativeMission {
            owner: CountryId(self.owner),
            slot: draft.slot,
            mission: draft.mission,
            target,
            state: draft.state,
        }))
    }
    pub fn recall(&self, slot: u8) -> Result<Command, String> {
        if !self.world.intel.operative_mission_state.missions.iter().any(|p| p.owner == self.owner && p.slot == slot) {
            return Err("operative has no persistent mission".into());
        }
        Ok(Command::OperativeMission(aoww_commands::OperativeMissionCommand::RecallOperativeMission { owner: CountryId(self.owner), slot }))
    }
    pub fn preview(&self, draft: &OperativeMissionDraft) -> Option<OperativeMissionPreview> {
        let owner = R::appearance(self.world, self.owner)?;
        let op = self
            .world
            .people
            .agency
            .get(self.owner as usize)
            .and_then(Option::as_ref)
            .and_then(|a| a.operatives.iter().find(|o| o.slot == draft.slot));
        let name = op
            .and_then(|o| aoww_sim_intel::operative_recruitment::operative_name(self.world, CountryId(self.owner), o))
            .map(str::to_owned)
            .unwrap_or_else(|| format!("#{}", draft.slot + 1));
        let target = draft.target.and_then(|c| R::appearance(self.world, c));
        let target_id = draft.target.unwrap_or(self.owner);
        let (daily_first, daily_second) = aoww_sim_intel::operative_missions::operative_mission_daily_effect(
            R::host(),
            self.world,
            CountryId(self.owner),
            draft.slot,
            draft.mission,
            target_id,
            draft.state,
        );
        let (diplomatic_acceptance, diplomatic_tension_reduction) =
            aoww_sim_intel::operative_missions::operative_diplomatic_pressure(self.world, CountryId(self.owner), target_id);
        Some(OperativeMissionPreview {
            operative_name: name,
            owner,
            target,
            assigned: self.assigned(draft.slot),
            key: OperativeMissionKind::from_code(draft.mission).map_or("", |kind| kind.id()).into(),
            daily_first,
            daily_second,
            detection_chance: draft.state.map_or(0.0, |s| {
                aoww_sim_intel::operative_missions::operative_mission_detection_chance(
                    R::host(),
                    self.world,
                    CountryId(self.owner),
                    draft.slot,
                    target_id,
                    s,
                    Some(draft.mission),
                )
            }),
            target_defense: aoww_sim_intel::operative_missions::operative_agency_defense(R::host(), self.world, target_id),
            trade_influence: aoww_sim_intel::operative_missions::operative_trade_influence(self.world, CountryId(self.owner), target_id),
            diplomatic_acceptance,
            diplomatic_tension_reduction,
            network_coverage: aoww_sim_intel::intel_networks::intel_network_coverage(self.world, CountryId(self.owner), target_id),
            blocker: self.plan(draft).err(),
            can_recall: self.recall(draft.slot).is_ok(),
        })
    }
}
