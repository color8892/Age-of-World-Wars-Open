//! The one source of simulation randomness.
//!
//! A draw is a pure function of a [`Stream`] and the keys that identify the
//! event (day or hour, ids, an ordinal). Nothing is stored or consumed, so a
//! result cannot depend on the worker count, the order systems run in, or on
//! whether the game was saved and loaded in between.
//!
//! Each system has its own [`Stream`]. Its salt comes from the stream's name,
//! so two systems that key a draw with the same `(day, id)` still get
//! unrelated numbers, and reordering the enum changes nothing. Simulation
//! crates do not write their own multiply-xorshift mixers;
//! `scripts/check_architecture.py` enforces that.
//!
//! Presentation code (GUI, audio) keeps its own randomness and does not use
//! these streams, so a cosmetic change can never move a simulation result.

/// The SplitMix64 increment (2^64 / golden ratio).
const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

/// The SplitMix64 finalizer: a bijective, full-avalanche 64-bit mix.
#[must_use]
pub const fn mix64(mut z: u64) -> u64 {
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Advances SplitMix64 by one word, retaining wrapping u64 arithmetic.
pub fn splitmix64_next(state: &mut u64) -> u64 {
    *state = (*state).wrapping_add(GOLDEN);
    mix64(*state)
}

/// FNV-1a over bytes: turns a script key or other text into a draw key.
#[must_use]
pub const fn str_key(s: &str) -> u64 {
    let mut rest = s.as_bytes();
    let mut h = 0xCBF2_9CE4_8422_2325u64;
    while let [b, tail @ ..] = rest {
        h = (h ^ *b as u64).wrapping_mul(0x0000_0100_0000_01B3);
        rest = tail;
    }
    h
}

/// A signed key, bit for bit.
#[must_use]
pub const fn signed_key(v: i64) -> u64 {
    v.cast_unsigned()
}

macro_rules! streams {
    ($($(#[$doc:meta])* $name:ident = $tag:literal,)*) => {
        /// One independent random stream per simulation system.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub enum Stream {
            $($(#[$doc])* $name,)*
        }

        impl Stream {
            /// Every stream, in declaration order.
            pub const ALL: &'static [Stream] = &[$(Stream::$name,)*];

            /// The stable name its salt is derived from. Renaming a stream
            /// changes its numbers; reordering the enum does not.
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $(Stream::$name => $tag,)*
                }
            }
        }
    };
}

streams! {
    /// Script `random_events`, `mean_time_to_happen` and weighted on-action picks.
    ScriptEvent = "script.event",
    /// Script effects and values that pick or roll (`random`, `random_list`, `random_*` scopes).
    ScriptEffect = "script.effect",
    /// Operative script `random` blocks, one draw per roll index.
    ScriptOperative = "script.operative",
    /// The AI's weighted choice of an event option.
    EventAiOption = "event.ai_option",
    /// Random delays of scheduled script events.
    EventDelay = "event.delay",
    /// Rounding dither of fractional air-combat plane losses.
    AirCombatDither = "air.combat_dither",
    /// Ace generation, promotion and death.
    AirAces = "air.aces",
    /// Air wing accidents.
    AirAccident = "air.accident",
    /// Anti-air plane losses of air missions.
    AirDefence = "air.defence",
    /// The random part of air detection efficiency.
    AirDetection = "air.detection",
    /// Air mission picks.
    AirMission = "air.mission",
    /// Air reconnaissance spotting.
    AirRecon = "air.recon",
    /// Paratrooper landing penalty noise.
    Paradrop = "air.paradrop",
    /// Port strike target and success rolls.
    PortStrike = "air.port_strike",
    /// Transport flight losses and deliveries.
    TransportFlight = "air.transport_flight",
    /// Interception rolls of SAM launches.
    SamIntercept = "air.sam_intercept",
    /// Damage fractions of nuclear strikes.
    NuclearStrike = "strike.nuclear",
    /// Casualty settlement of divisions hit by nuclear strikes.
    NuclearCasualty = "strike.nuclear_casualty",
    /// Land combat rolls.
    LandCombat = "land.combat",
    /// Reinforcement rolls in land combat.
    LandReinforce = "land.reinforce",
    /// Daily battle events.
    LandBattle = "land.battle",
    /// Land anti-air plane kills.
    LandAntiAir = "land.anti_air",
    /// Movement rolls.
    LandMovement = "land.movement",
    /// Land battle tactic picks.
    LandTactics = "land.tactics",
    /// Equipment lost to training exercises.
    ExerciseAttrition = "land.exercise_attrition",
    /// Equipment lost to province attrition.
    ProvinceAttrition = "land.province_attrition",
    /// Automatic division medals.
    UnitMedals = "land.unit_medals",
    /// Ship-to-ship combat: target, hit, damage and critical rolls.
    NavalCombat = "naval.combat",
    /// Daily submarine detection in ship combat.
    NavalSubDetection = "naval.sub_detection",
    /// Hourly submarine reveal in an engagement.
    NavalSubReveal = "naval.sub_reveal",
    /// Naval search contacts.
    NavalSearch = "naval.search",
    /// Maritime air reconnaissance of ships.
    MaritimeRecon = "naval.maritime_recon",
    /// Retreat rolls of ships in combat.
    NavalRetreat = "naval.retreat",
    /// Recovery of sunk ships by support crews.
    NavalRecovery = "naval.recovery",
    /// Mine contact and critical hits.
    NavalMines = "naval.mines",
    /// Daily naval accidents.
    NavalAccident = "naval.accident",
    /// Generated admiral names.
    NavyLeaderName = "naval.leader_name",
    /// Intelligence gathered from captured sources.
    IntelSources = "intel.sources",
    /// Operative capture, escape, traits and mission outcomes.
    Operatives = "intel.operatives",
    /// Intelligence operation preparation, risk and outcome picks.
    IntelOperations = "intel.operations",
    /// Leader traits and promotion rolls.
    PoliticsLeaders = "politics.leaders",
    /// Leader sickness.
    LeaderSickness = "politics.leader_sickness",
    /// Occupation resistance attacks and their targets.
    Occupation = "politics.occupation",
    /// Generated exile army leader names.
    ExileLeaderName = "politics.exile_leader_name",
    /// Special project scientists, prototype rewards and outcomes.
    SpecialProject = "politics.special_project",
    /// The AI's pick among near-best research.
    AiResearch = "ai.research",
    /// Whether a hesitant AI calls an ally into a war.
    AiCallAlly = "ai.call_ally",
    /// The AI's weighted factory build strategy.
    AiBuildStrategy = "ai.build_strategy",
    /// Days on which a cautious AI recruits.
    AiRecruitment = "ai.recruitment",
}

impl Stream {
    /// The stream's salt: a mix of its name, so it never depends on enum order.
    #[must_use]
    pub const fn salt(self) -> u64 {
        mix64(str_key(self.name()))
    }
}

/// A uniform 64-bit draw from `stream` for the event identified by `keys`.
///
/// Keys are order sensitive and their count is part of the identity, so
/// `[a, b]`, `[b, a]` and `[a, b, 0]` are three unrelated draws.
#[must_use]
pub fn roll(stream: Stream, keys: &[u64]) -> u64 {
    let mut h = stream.salt();
    for &k in keys {
        h = mix64(h.wrapping_add(GOLDEN) ^ mix64(k));
    }
    mix64(h ^ (keys.len() as u64).wrapping_mul(GOLDEN))
}

/// A uniform draw in `[0, 1)` with 53 bits of precision.
#[must_use]
pub fn unit(stream: Stream, keys: &[u64]) -> f64 {
    to_unit(roll(stream, keys))
}

/// `true` with probability `p` (`p <= 0` never, `p >= 1` always).
#[must_use]
pub fn chance(stream: Stream, keys: &[u64], p: f64) -> bool {
    unit(stream, keys) < p
}

/// A uniform integer in `0..n`, or 0 when `n` is 0.
#[must_use]
pub fn below(stream: Stream, keys: &[u64], n: u64) -> u64 {
    to_below(roll(stream, keys), n)
}

/// A uniform index in `0..len`, or 0 when `len` is 0.
#[must_use]
pub fn index(stream: Stream, keys: &[u64], len: usize) -> usize {
    to_index(roll(stream, keys), len)
}

fn to_unit(x: u64) -> f64 {
    (x >> 11) as f64 / (1u64 << 53) as f64
}

fn to_below(x: u64, n: u64) -> u64 {
    // Multiply-high maps the uniform word into the interval without a modulo bias.
    let high = (u128::from(x) * u128::from(n)) >> 64;
    u64::try_from(high).unwrap_or(0)
}

fn to_index(x: u64, len: usize) -> usize {
    usize::try_from(to_below(x, len as u64)).unwrap_or(0)
}

/// A short sequence of draws for one event that needs several numbers in a
/// fixed order (one battle round, one generated name). It is seeded from a
/// stream and keys, lives on the stack and is never saved.
#[derive(Clone, Debug)]
pub struct StreamRng(u64);

impl StreamRng {
    #[must_use]
    pub fn new(stream: Stream, keys: &[u64]) -> Self {
        Self(roll(stream, keys))
    }

    pub fn next_u64(&mut self) -> u64 {
        splitmix64_next(&mut self.0)
    }

    /// Uniform in `[0, 1)` with 53 bits.
    pub fn unit(&mut self) -> f64 {
        to_unit(self.next_u64())
    }

    /// Uniform in `[0, 1)` with 24 bits.
    pub fn unit_f32(&mut self) -> f32 {
        (self.next_u64() >> 40) as f32 / (1u32 << 24) as f32
    }

    /// Uniform in `0..n`, or 0 when `n` is 0.
    pub fn below(&mut self, n: u64) -> u64 {
        to_below(self.next_u64(), n)
    }

    /// Uniform index in `0..len`, or 0 when `len` is 0.
    pub fn index(&mut self, len: usize) -> usize {
        to_index(self.next_u64(), len)
    }
}

#[cfg(test)]
#[path = "rng_unit_tests.rs"]
mod tests;
