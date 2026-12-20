"""Core tests long enough to set a test step's wall clock on their own.

Each runs in its own process from the start while the shared process skips it
(2026-12-01, same core test executable: the suite took 610 s in one process and
236 s with the ITA journey split out; the Anschluss slow test alone took about
2271 s on 2026-11-28). `final_accept.py` and the `validation.py full` core suite
both read this list.
"""

CORE_ISOLATED_TESTS = (
    "focus::historical_plan_tests::historical_germany_reaches_anschluss",
    "sim::intel_wrappers::intel_core::intel_visibility::native_state_intel_journey_tests::"
    "ita_focus_event_produces_state_intel_and_holder_change_survives_header_one_eight",
)
