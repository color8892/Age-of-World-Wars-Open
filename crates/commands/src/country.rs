use super::{ConscriptionLaw, CountryId, PeaceAction};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum CountryCommand {
    /// Prefer a tactic: it costs command power each time and the tactic is drawn more often in the country's battles.
    SetPreferredTactic {
        owner: CountryId,
        tactic: String,
    },
    /// Annex a subject of `owner` whose autonomy has run out (0 freedom) for political power.
    AnnexSubject {
        owner: CountryId,
        subject: u16,
    },
    /// Recruit a navy leader for `owner` for political power; its levels follow the `navy_leader_start_*` modifiers.
    RecruitNavyLeader {
        owner: CountryId,
    },
    /// Give medal `medal` (an index in `st.unit_medals`) to one of `owner`'s divisions for command power.
    AwardMedal {
        owner: CountryId,
        division: u32,
        medal: u16,
    },
    /// Make a new corps commander for `owner` (political power; start levels from the country's
    /// `army_leader_start_*` modifiers).
    RecruitLeader {
        owner: CountryId,
    },
    /// Promote one of `owner`'s corps commanders to field marshal (political power).
    PromoteLeader {
        owner: CountryId,
        character: u32,
    },
    /// The player picks `owner`'s national focuses from now on (the AI stops).
    ManualFocus {
        owner: CountryId,
    },
    /// Start this focus (index in the country's tree) if it is available.
    StartFocus {
        owner: CountryId,
        focus: u16,
    },
    BypassFocus {
        owner: CountryId,
        focus: u16,
    },
    /// Answer the oldest event waiting for `owner`'s player with this option.
    EventChoice {
        owner: CountryId,
        option: u16,
    },
    /// Enact a conscription law for a country.
    Conscription {
        owner: CountryId,
        law: ConscriptionLaw,
    },
    /// Research this technology (index in `TechData::techs`) in this slot,
    /// if it is available; the player then picks all research.
    Research {
        owner: CountryId,
        slot: u8,
        tech: u16,
    },
    /// Start research with a matching domestic MIO design team (v134).
    ResearchWithMio {
        owner: CountryId,
        slot: u8,
        tech: u16,
        organization: String,
    },
    /// Change the team of this active technology, retaining completed work.
    ChangeResearchMio {
        owner: CountryId,
        slot: u8,
        tech: u16,
        organization: Option<String>,
    },
    /// Stop the research in this slot.
    CancelResearch {
        owner: CountryId,
        slot: u8,
    },
    SetHumanCountry {
        owner: CountryId,
    },
    /// Set a game rule (`common/game_rules`) to one of its options.
    SetGameRule {
        rule: String,
        option: String,
    },
    /// Take this decision (index in `DecisionData::decisions`).
    TakeDecision {
        owner: CountryId,
        decision: u16,
    },
    UseDoctrineMasteryBank {
        owner: CountryId,
        track: String,
        amount: f64,
    },
    /// Take a targeted decision (category and decision ids) against a country or state.
    TakeTargetedDecision {
        owner: CountryId,
        category: String,
        decision: String,
        target: aoww_types::TargetId,
    },
    /// Complete a selectable targeted mission against its target by hand.
    CompleteTargetedMission {
        owner: CountryId,
        category: String,
        decision: String,
        target: aoww_types::TargetId,
    },
    /// Complete this selectable mission (index in `DecisionData::missions`).
    CompleteMission {
        owner: CountryId,
        mission: u16,
    },
    /// Adopt this law (an idea in a `law = yes` category), replacing the
    /// law of its group, if allowed, available and affordable.
    SetLaw {
        owner: CountryId,
        idea: String,
    },
    /// Appoint this character (index in `CharacterData::characters`) to
    /// `seat` of their slot, replacing whoever holds that seat.
    SetAdvisor {
        owner: CountryId,
        character: u32,
        advisor: u32,
        seat: u32,
    },
    /// Choose the default law (target=None) or a law for one occupied tag.
    SetOccupationLaw {
        owner: CountryId,
        target: Option<u16>,
        law: u16,
    },
    /// Save the whole simulation state to this path (the in-game save key).
    SaveGame {
        path: String,
    },
    /// Cancel the country's current national focus.
    CancelFocus {
        owner: CountryId,
    },
    /// Order scorched earth in one of the country's states: its industry burns
    /// when the enemy takes it (see `apply_scorched_earth`).
    ScorchedEarth {
        owner: CountryId,
        state: u16,
    },
    /// Adopt a grand doctrine (replacing whatever the country holds in that
    /// doctrine's folder). The game charges army/navy/air XP for this; the
    /// engine does not model XP yet.
    SetGrandDoctrine {
        owner: CountryId,
        doctrine: String,
    },
    SetSubDoctrine {
        owner: CountryId,
        track: String,
        doctrine: String,
    },
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum PeaceCommand {
    /// Submit annexation demands for these state indices through the conference.
    PeaceTake { owner: CountryId, defeated: u16, states: Vec<u32> },
    /// Queue a demand; legal ownership changes when the conference finishes.
    PeaceDemand { owner: CountryId, defeated: u16, state: u32, recipient: u16, action: PeaceAction },
    /// Resolve the current conference round, or pass when no demand is queued.
    PeaceSubmit { owner: CountryId, defeated: u16 },
    /// Withdraw a demand for a state, releasing its reserved points.
    PeaceWithdraw { owner: CountryId, defeated: u16, state: u32 },
    /// Leave the conference and settle accepted demands through the same path.
    PeaceDone { owner: CountryId, defeated: u16 },
}
